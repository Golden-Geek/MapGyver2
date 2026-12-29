use golden_core::app::add_default_project_nodes;
use golden_core::edit::{Edit, NodeTree};
use golden_core::node::{Node, NodeId};
use serde_json::Value;

use super::{ChannelNode, MediaManagerNode, MediaNode};
use super::{creation, protocol::*};
use crate::app::labels::rename;
pub(super) use crate::app::labels::unique as label_with_reserved;
use crate::app::{AppEngine, AppNode};

pub(super) const MANAGER_DECL: &str = "mapgyver_media_manager";

pub fn initialize(engine: &mut AppEngine) {
    add_default_project_nodes(engine);
    engine.add_node(MediaManagerNode::new().into(), None);
}

pub(crate) fn manager(engine: &AppEngine) -> Result<NodeId, String> {
    let mut child = engine
        .nodes
        .get(engine.root)
        .and_then(|node| node.node_data().first_child);
    let mut found = None;
    while let Some(id) = child {
        let node = engine.nodes.get(id).ok_or("missing root child")?;
        if node.node_data().meta.decl_id.0 == MANAGER_DECL && matches!(node, AppNode::MediaManager(_)) {
            if found.is_some() {
                return Err("duplicate Medias".into());
            }
            found = Some(id);
        }
        child = node.node_data().next_sibling;
    }
    found.ok_or_else(|| "Medias is missing".into())
}

pub(crate) fn project_instance(engine: &AppEngine) -> Result<uuid::Uuid, String> {
    match engine.nodes.get(manager(engine)?) {
        Some(AppNode::MediaManager(manager)) => Ok(manager.instance),
        _ => Err("Medias is missing".into()),
    }
}

pub(crate) fn media(engine: &AppEngine, media: MediaId) -> Result<(NodeId, MediaKind), String> {
    let id = engine.node_id_by_uuid(media.0).ok_or("media reference is missing")?;
    let node = engine.nodes.get(id).ok_or("media is missing")?;
    let kind = match node {
        AppNode::Media(node) => node.kind(),
        AppNode::ReferenceMedia(_) => MediaKind::Reference,
        _ => return Err("reference is not media".into()),
    };
    if !super::folders::contains_parent(engine, node.node_data().parent, manager(engine)?) {
        return Err("media is outside its manager".into());
    }
    Ok((id, kind))
}

pub(super) fn channel_id(engine: &AppEngine, reference: ChannelReference) -> Result<NodeId, String> {
    let (parent, kind) = media(engine, reference.media)?;
    let id = engine
        .node_id_by_uuid(reference.channel.0)
        .ok_or("channel reference is missing")?;
    let node = engine.nodes.get(id).ok_or("channel is missing")?;
    if super::channels::owner(engine, node) != Some(parent) {
        return Err("channel belongs to another media".into());
    }
    let actual_kind = match node {
        AppNode::MediaChannel(node) => node.kind(),
        AppNode::ReferenceOutput(_) => MediaKind::Reference,
        _ => return Err("reference is not a channel".into()),
    };
    if actual_kind != kind {
        return Err("channel source does not match its media kind".into());
    }
    Ok(id)
}

pub fn channel(engine: &AppEngine, reference: ChannelReference) -> Result<ChannelSnapshot, String> {
    if !super::visibility::exposed(engine, reference) {
        return Err("Output is not exposed".into());
    }
    channel_internal(engine, reference)
}

pub(crate) fn channel_internal(engine: &AppEngine, reference: ChannelReference) -> Result<ChannelSnapshot, String> {
    if media(engine, reference.media)?.1 == MediaKind::Reference {
        return super::reference::channel(engine, reference);
    }
    let id = channel_id(engine, reference)?;
    let AppNode::MediaChannel(node) = engine.nodes.get(id).expect("validated channel") else {
        unreachable!()
    };
    Ok(ChannelSnapshot {
        reference,
        label: crate::media::channels::label(engine, node.as_ref()).into(),
        definition: effective_definition(engine, node.as_ref())?,
    })
}

fn label(engine: &AppEngine, parent: NodeId, requested: Option<String>, fallback: &str) -> Result<String, String> {
    label_with_reserved(engine, parent, requested, fallback, &[])
}

pub fn apply_operation(engine: &mut AppEngine, operation: &str, payload: Value) -> Result<Value, String> {
    #[cfg(particle_gpu)]
    if operation == "editSpatialStructure" {
        let result = super::extensions::edits::assembly::apply(engine, payload)?;
        notify_changed(engine)?;
        return Ok(result);
    }
    #[cfg(particle_gpu)]
    if matches!(operation, "editSpatialMotion" | "editSpatialGraph") {
        let edits = if operation == "editSpatialGraph" {
            super::extensions::edits::edit_graph(engine, payload)?
        } else {
            super::extensions::geometry::editor::prepare(engine, payload)?
        };
        for edit in edits {
            engine.edits.push(edit);
        }
        notify_changed(engine)?;
        return Ok(Value::Null);
    }
    #[cfg(browser_preview)]
    if operation == "editGenerationInputs" {
        for edit in super::extensions::edits::edit_generation_inputs(engine, payload)? {
            engine.edits.push(edit);
        }
        notify_changed(engine)?;
        return Ok(Value::Null);
    }
    if operation == "applyExtensionPatch" {
        let edits = super::extensions::edits::prepare(engine, &payload)?;
        for edit in edits {
            engine.edits.push(edit);
        }
        notify_changed(engine)?;
        return Ok(Value::Null);
    }
    if operation == "addKeyColor" {
        let effect = serde_json::from_value(payload).map_err(|error| error.to_string())?;
        super::fx::builtin::add_key_color(engine, effect)?;
        notify_changed(engine)?;
        return Ok(Value::Null);
    }
    if operation == "webInput" {
        return super::web::input_operation(engine, payload);
    }
    if operation != MEDIA_OPERATION {
        return Err("unsupported media operation".into());
    }
    let edit: MediaEdit = serde_json::from_value(payload).map_err(|error| error.to_string())?;
    if let MediaEdit::ExecuteCommand { command } = edit {
        let operation = super::commands::operation(engine, command)?;
        return apply_operation(
            engine,
            MEDIA_OPERATION,
            serde_json::to_value(operation).map_err(|error| error.to_string())?,
        );
    }
    if let MediaEdit::Applications {
        edit: operation @ crate::applications::protocol::ApplicationEdit::DispatchCallbacks { .. },
    } = edit
    {
        return serde_json::to_value(crate::applications::apply(engine, operation)?).map_err(|error| error.to_string());
    }
    if let MediaEdit::Matrix {
        media,
        edit:
            operation @ (crate::matrix::protocol::MatrixEdit::LaunchColumn { .. }
            | crate::matrix::protocol::MatrixEdit::NavigateColumn { .. }
            | crate::matrix::protocol::MatrixEdit::NavigateColumnGroup { .. }
            | crate::matrix::protocol::MatrixEdit::NavigateColumnGroupAtDepth { .. }
            | crate::matrix::protocol::MatrixEdit::ClearPlayback),
    } = edit
    {
        return serde_json::to_value(crate::matrix::apply(engine, media, operation)?)
            .map_err(|error| error.to_string());
    }
    let pending_before = engine.edits.pending.len();
    let live_parameter_edit = matches!(
        &edit,
        MediaEdit::MoveSequenceCue { .. }
            | MediaEdit::Composition {
                edit: super::composition::protocol::CompositionEdit::EditInstanceGeometry { .. },
                ..
            }
            | MediaEdit::Matrix {
                edit: crate::matrix::protocol::MatrixEdit::EditLayerGeometry { .. }
                    | crate::matrix::protocol::MatrixEdit::EditCellGeometry { .. },
                ..
            }
    );
    let result = match edit {
        MediaEdit::InstantiateParticleBehavior { definition } => MediaEditResult::ParticleBehaviorInstantiated {
            instance: super::particle::behavior::instantiate(engine, definition)?,
        },
        MediaEdit::DeclareParticleBehaviorInput {
            definition,
            symbol,
            input_type,
            role,
        } => {
            super::particle::behavior::declare(engine, definition, &symbol, input_type, role)?;
            MediaEditResult::Changed
        }
        MediaEdit::RemoveParticleBehaviorInput { definition, symbol } => {
            super::particle::behavior::remove_input(engine, definition, &symbol)?;
            MediaEditResult::Changed
        }
        MediaEdit::MoveSequenceCue { cue, time_ms, ripple } => {
            let id = engine.node_id_by_uuid(cue).ok_or("Missing cue")?;
            let edit = golden_timeline::nodes::cue_move(engine, id, time_ms, ripple)?;
            engine.edits.push(edit);
            MediaEditResult::Changed
        }
        MediaEdit::InspectSequenceBlock { block } => super::sequence::inspect_block(engine, block)?,
        MediaEdit::InspectSequenceAnimations { block } => MediaEditResult::SequenceAnimations {
            targets: super::sequence::animation::inspect(engine, block)?,
        },
        MediaEdit::AddSequenceAnimation { block, parameter } => MediaEditResult::SequenceAnimationAdded {
            lane: super::sequence::animation::add(engine, block, parameter)?,
        },
        MediaEdit::RemoveSequenceAnimation { block, lane } => {
            super::sequence::animation::remove(engine, block, lane)?;
            MediaEditResult::Changed
        }
        MediaEdit::InsertSequenceAnimationKey { block, lane, position } => {
            super::sequence::animation::insert_key(engine, block, lane, position)?;
            MediaEditResult::Changed
        }
        MediaEdit::InspectSequenceWaveform { block } => super::sequence::waveforms::inspect(engine, block),
        MediaEdit::SetSequenceBlockTiming {
            block,
            start_ms,
            length_ms,
            offset_ms,
            fade_in_ms,
            fade_out_ms,
        } => super::sequence::set_block_timing(
            engine,
            block,
            [
                ("start_ms", start_ms),
                ("length_ms", length_ms),
                ("offset_ms", offset_ms),
                ("fade_in_ms", fade_in_ms),
                ("fade_out_ms", fade_out_ms),
            ],
            None,
        )?,
        MediaEdit::SetSequencePositioning {
            media,
            item,
            position,
            size,
            rotation,
        } => super::sequence::set_positioning(engine, media, item, position, size, rotation)?,
        MediaEdit::CreateSequenceMedia {
            layer,
            media_type,
            start_ms,
        } => {
            let factory = creation::Factory::by_type(engine, &media_type)?;
            let label = factory.label().to_owned();
            let source = factory.tree(engine, label)?;
            super::sequence::create_block(engine, layer, start_ms, source)?
        }
        MediaEdit::DropSequenceFile { layer, path, start_ms } => {
            super::sequence::drop_file(engine, layer, path, start_ms)?
        }
        MediaEdit::DropSequenceShader {
            layer,
            shader,
            start_ms,
        } => {
            let source = super::importing::ImportedMedia::shader(shader)?.tree(engine, None)?.0;
            super::sequence::create_block(engine, layer, start_ms, source)?
        }
        MediaEdit::ReplaceSequenceVideoFile { block, path } => {
            super::sequence::replace_video_file(engine, block, path)?
        }
        MediaEdit::ReplaceSequenceFile { block, path } => super::sequence::replace_file(engine, block, path)?,
        MediaEdit::DropSequenceSource {
            layer,
            source,
            start_ms,
            copy,
        } => {
            super::sequence::drop_source(engine, layer, source, start_ms, copy)?;
            MediaEditResult::Changed
        }
        MediaEdit::Video { media, edit } => super::video::authoring::apply(engine, media, edit)?,
        MediaEdit::InspectVideo { media } => MediaEditResult::Video {
            snapshot: super::video::authoring::inspect(engine, media)?,
        },
        MediaEdit::InspectVideoFrame { reference } => MediaEditResult::VideoFrame {
            frame: super::video::authoring::inspect_frame(engine, reference)?,
        },
        MediaEdit::InspectVideoSource { reference } => MediaEditResult::VideoSource {
            status: super::video::authoring::inspect_source(engine, reference)?,
        },
        MediaEdit::ConfigureVideoFile { reference, file } => {
            super::video::authoring::file(engine, reference, &file)?;
            MediaEditResult::Changed
        }
        MediaEdit::ConfigureVideoSubtitles { reference, settings } => {
            super::video::authoring::configure_subtitles(engine, reference, settings)?
        }
        MediaEdit::InspectVideoSubtitles { reference } => {
            super::video::authoring::inspect_subtitles(engine, reference)?
        }
        MediaEdit::InspectTargetPicker { query } => MediaEditResult::TargetPicker {
            page: super::target_picker::read(engine, query)?,
        },
        MediaEdit::SelectTargetPickerChoice { parameter, target } => {
            super::target_picker::select(engine, parameter, target)?;
            MediaEditResult::Changed
        }
        MediaEdit::CreateReference { target, label } => {
            super::reference::create(engine, manager(engine)?, target, label)?
        }
        MediaEdit::ConfigureReference { media, target } => {
            super::reference::configure(engine, media, target)?;
            MediaEditResult::Changed
        }
        MediaEdit::SelectReferenceChannel { media: owner, channel } => {
            let (id, _) = media(engine, owner)?;
            let Some(AppNode::ReferenceMedia(node)) = engine.nodes.get(id) else {
                return Err("media is not Reference".into());
            };
            engine.edits.push(Edit::SetParam {
                node: node.channel_parameter(),
                value: golden_core::parameter::ParamValue::Reference(
                    channel.map_or_else(golden_core::node::NodeReference::empty, |id| {
                        golden_core::node::NodeReference::new(id.0)
                    }),
                ),
                behaviour: golden_core::parameter::ParameterEventBehaviour::Append,
            });
            MediaEditResult::Changed
        }
        MediaEdit::Applications { edit } => crate::applications::apply(engine, edit)?,
        MediaEdit::InspectChoices { query } => MediaEditResult::Choices {
            page: super::catalog::choices(engine, query)?,
        },
        MediaEdit::InspectChannels { query } => MediaEditResult::Channels {
            page: super::catalog::channels(engine, query)?,
        },
        MediaEdit::InspectMediaPreview { query } => MediaEditResult::MediaPreview {
            page: super::preview_selection::inspect(engine, query)?,
        },
        MediaEdit::InspectCompositionEditor { query } => MediaEditResult::CompositionEditor {
            page: super::composition::query::inspect(engine, query)?,
        },
        MediaEdit::InspectMatrixEditor { query } => MediaEditResult::MatrixEditor {
            page: crate::matrix::inspect_editor(engine, query)?,
        },
        MediaEdit::InspectMatrixCells { query } => MediaEditResult::MatrixCellLayout {
            page: crate::matrix::inspect_cells(engine, query)?,
        },
        MediaEdit::InspectSpatialEditor { query } => MediaEditResult::SpatialEditor {
            binding: super::spatial::inspect(engine, query)?,
        },
        MediaEdit::InspectParticleCamera { camera } => MediaEditResult::ParticleCamera {
            preview: super::particle::camera::inspect(engine, camera),
        },
        MediaEdit::InspectParticlePatterns { scene } => MediaEditResult::ParticlePatterns {
            preview: super::particle::groups::animation::inspect(engine, scene),
        },
        MediaEdit::Matrix { media, edit } => crate::matrix::apply(engine, media, edit)?,
        MediaEdit::Composition { reference, edit } => super::composition::apply(engine, reference, edit)?,
        MediaEdit::ImportPicture { locator, target, label } => {
            super::importing::picture(engine, locator, target, label)?
        }
        MediaEdit::InspectManager => MediaEditResult::Manager {
            snapshot: super::catalog::inspect(engine)?,
        },
        MediaEdit::InspectCommandCatalog => MediaEditResult::CommandCatalog {
            commands: super::commands::catalog(),
        },
        MediaEdit::CreateCommand {
            command_kind,
            label: requested,
        } => {
            let parent = manager(engine)?;
            let node = super::commands::MediaCommandNode::from_kind(
                label(engine, parent, requested, command_kind.label())?,
                command_kind,
            );
            let command = node.node_data().meta.uuid;
            engine.edits.push(Edit::AddUserItemTree {
                parent,
                prev_sibling: engine.nodes.get(parent).and_then(|node| node.node_data().last_child),
                tree: NodeTree::new(node),
            });
            MediaEditResult::CommandCreated { command }
        }
        MediaEdit::ExecuteCommand { .. } => unreachable!("command was projected above"),
        MediaEdit::CreateScript { label: requested } => {
            let parent = manager(engine)?;
            let node = golden_core::script::ScriptNode::new(
                label(engine, parent, requested, "Media Script")?,
                super::script_templates::config(),
            );
            let script = node.node_data().meta.uuid;
            engine.edits.push(Edit::AddUserItemTree {
                parent,
                prev_sibling: engine.nodes.get(parent).and_then(|node| node.node_data().last_child),
                tree: NodeTree::new(node),
            });
            MediaEditResult::ScriptCreated { script }
        }
        MediaEdit::ImportAsset {
            locator,
            label: requested,
        } => {
            let parent = manager(engine)?;
            let fallback = locator_label(&locator);
            let node =
                super::assets::AssetNode::from_locator(label(engine, parent, requested, fallback)?, Some(locator));
            let asset = node.id();
            engine.edits.push(Edit::AddUserItemTree {
                parent,
                prev_sibling: engine.nodes.get(parent).and_then(|node| node.node_data().last_child),
                tree: NodeTree::new(node),
            });
            MediaEditResult::AssetCreated { asset }
        }
        MediaEdit::RelinkAsset { asset, locator } => {
            let id = super::assets::node_id(engine, asset)?;
            let Some(AppNode::MediaAsset(node)) = engine.nodes.get(id) else {
                unreachable!()
            };
            for edit in node.locator_edits(locator) {
                engine.edits.push(edit);
            }
            MediaEditResult::Changed
        }
        MediaEdit::ReloadAsset { asset } => {
            super::assets::asset(engine, asset)?;
            let id = super::assets::node_id(engine, asset)?;
            let Some(AppNode::MediaAsset(node)) = engine.nodes.get_mut(id) else {
                unreachable!("validated asset");
            };
            node.reload();
            MediaEditResult::Changed
        }
        MediaEdit::RemoveAsset { asset } => {
            let id = super::assets::node_id(engine, asset)?;
            engine.edits.push(Edit::RemoveNode { node: id });
            MediaEditResult::Changed
        }
        MediaEdit::InspectAsset { asset } => MediaEditResult::Asset {
            record: super::assets::asset(engine, asset)?,
        },
        MediaEdit::CreateMedia {
            media_kind,
            label: requested,
        } => {
            let parent = manager(engine)?;
            create_media(engine, parent, creation::Factory::BuiltIn(media_kind), requested)?
        }
        MediaEdit::CreateMediaByType {
            media_type,
            folder,
            label,
        } => {
            let parent = super::folders::parent(engine, folder)?;
            let factory = creation::Factory::by_type(engine, &media_type)?;
            create_media(engine, parent, factory, label)?
        }
        MediaEdit::DropMediaFile { path, target } => super::importing::drop_file(engine, path, target)?,
        MediaEdit::ImportLibraryShader { shader, folder } => super::importing::library_shader(engine, shader, folder)?,
        MediaEdit::CreateMediaInFolder {
            folder,
            media_kind,
            label,
        } => {
            let parent = super::folders::parent(engine, Some(folder))?;
            create_media(engine, parent, creation::Factory::BuiltIn(media_kind), label)?
        }
        MediaEdit::CreateFolder {
            parent,
            label: requested,
        } => {
            let parent = super::folders::parent(engine, parent)?;
            let folder = super::MediaFolderNode::new(label(engine, parent, requested, "Folder")?);
            let uuid = folder.node_data().meta.uuid;
            engine.edits.push(Edit::AddUserItemTree {
                parent,
                prev_sibling: engine.nodes.get(parent).and_then(|node| node.node_data().last_child),
                tree: NodeTree::new(folder),
            });
            MediaEditResult::FolderCreated { folder: uuid }
        }
        MediaEdit::RenameFolder { folder, label } => {
            let node = super::folders::parent(engine, Some(folder))?;
            rename(engine, node, label)?;
            MediaEditResult::Changed
        }
        MediaEdit::RemoveFolder { folder } => {
            let node = super::folders::parent(engine, Some(folder))?;
            engine.edits.push(Edit::RemoveNode { node });
            MediaEditResult::Changed
        }
        MediaEdit::MoveEntry { entry, parent } => {
            let node = engine.node_id_by_uuid(entry).ok_or("media entry is missing")?;
            let entry_node = engine.nodes.get(node).ok_or("media entry is missing")?;
            if !matches!(
                entry_node,
                AppNode::Media(_) | AppNode::ReferenceMedia(_) | AppNode::MediaFolder(_)
            ) {
                return Err("only media and folders can be organized".into());
            }
            let manager = super::folders::parent(engine, None)?;
            if !super::folders::contains_parent(engine, entry_node.node_data().parent, manager) {
                return Err("media entry is outside Medias".into());
            }
            let new_parent = super::folders::parent(engine, parent)?;
            super::structure::validate_move(engine, node, new_parent)?;
            if entry_node.node_data().parent != Some(new_parent) {
                engine.edits.push(Edit::MoveNode {
                    node,
                    new_parent,
                    new_prev_sibling: engine
                        .nodes
                        .get(new_parent)
                        .and_then(|node| node.node_data().last_child),
                });
            }
            MediaEditResult::Changed
        }
        MediaEdit::AddChannel {
            media: owner,
            label: requested,
        } => {
            let (parent, kind) = media(engine, owner)?;
            if engine
                .nodes
                .get(parent)
                .is_some_and(|media| super::fx::owner(engine, media).is_some())
            {
                return Err("FX entries have one shader channel".into());
            }
            if !kind.has_authored_channel_variants() {
                return Err("this media derives its output channels; only source media can add variants".into());
            }
            let parent = super::channels::container(engine, parent)?;
            let channel = super::creation::channel(engine, kind, label(engine, parent, requested, "Channel")?);
            let reference = ChannelReference {
                media: owner,
                channel: ChannelId(channel.node_data().meta.uuid),
            };
            engine.edits.push(Edit::AddUserItemTree {
                tree: NodeTree::new(channel),
                parent,
                prev_sibling: engine.nodes.get(parent).and_then(|n| n.node_data().last_child),
            });
            MediaEditResult::Created { reference }
        }
        MediaEdit::ConfigureChannel { reference, source } => {
            configure_channel(engine, reference, source)?;
            MediaEditResult::Changed
        }
        MediaEdit::ConfigurePictureFile { reference, file } => {
            super::picture_file::configure(engine, reference, &file)?;
            MediaEditResult::Changed
        }
        MediaEdit::ReloadPicture { reference } => {
            super::picture_file::reload(engine, reference)?;
            MediaEditResult::Changed
        }
        MediaEdit::InspectPictureFile { reference } => MediaEditResult::PictureFile {
            binding: super::picture_file::inspect(engine, reference)?,
        },
        MediaEdit::ConfigureMediaSenderSelection { media: owner, mode } => {
            let (id, _) = media(engine, owner)?;
            let parameter = match engine.nodes.get(id) {
                Some(AppNode::Media(media)) => media.sender_selection_parameter(),
                _ => None,
            }
            .ok_or("sender selection requires Shared Texture, NDI or OMT media")?;
            engine.edits.push(Edit::SetParam {
                node: parameter,
                value: golden_core::parameter::ParamValue::Enum(mode.name().into()),
                behaviour: golden_core::parameter::ParameterEventBehaviour::Append,
            });
            MediaEditResult::Changed
        }
        MediaEdit::ConfigureMediaFitMode { media: owner, mode } => {
            let (id, _) = media(engine, owner)?;
            let parameter = match engine.nodes.get(id) {
                Some(AppNode::Media(media)) => media.fit_mode_parameter(),
                Some(AppNode::ReferenceMedia(media)) => Some(media.fit_mode_parameter()),
                _ => unreachable!(),
            }
            .ok_or("Fit Mode requires a Picture, Shared Texture or Reference media")?;
            engine.edits.push(Edit::SetParam {
                node: parameter,
                value: golden_core::parameter::ParamValue::Enum(mode.name().into()),
                behaviour: golden_core::parameter::ParameterEventBehaviour::Append,
            });
            MediaEditResult::Changed
        }
        MediaEdit::ConfigureMediaResolution { media: owner, size } => {
            configure_resolution(engine, owner, size)?;
            MediaEditResult::Changed
        }
        MediaEdit::RenameMedia { media: owner, label } => {
            let (id, _) = media(engine, owner)?;
            rename(engine, id, label)?;
            MediaEditResult::Changed
        }
        MediaEdit::RenameChannel { reference, label } => {
            let id = channel_id(engine, reference)?;
            rename(engine, id, label)?;
            MediaEditResult::Changed
        }
        MediaEdit::ReorderChannel { reference, after } => {
            let node = channel_id(engine, reference)?;
            let parent = engine
                .nodes
                .get(node)
                .and_then(|node| node.node_data().parent)
                .ok_or("channel has no container")?;
            let previous = after
                .map(|channel| channel_id(engine, ChannelReference { channel, ..reference }))
                .transpose()?;
            if previous == Some(node) {
                return Err("channel cannot follow itself".into());
            }
            engine.edits.push(Edit::MoveNode {
                node,
                new_parent: parent,
                new_prev_sibling: previous,
            });
            MediaEditResult::Changed
        }
        MediaEdit::MoveChannel { reference, direction } => {
            move_channel(engine, reference, direction)?;
            MediaEditResult::Changed
        }
        MediaEdit::RemoveChannel { reference } => {
            if media(engine, reference.media)?.1 == MediaKind::Matrix {
                return Err("remove the Matrix item to remove its export".into());
            }
            let node = channel_id(engine, reference)?;
            if super::reference::Resolver::new(engine)
                .channels(reference.media)?
                .count()
                <= 1
            {
                return Err("media must retain at least one channel".into());
            }
            engine.edits.push(Edit::RemoveNode { node });
            MediaEditResult::Changed
        }
        MediaEdit::RemoveMedia { media: owner } => {
            let (node, _) = media(engine, owner)?;
            // A Cell owns its media and its placement as a single authored entry.
            let node = engine
                .nodes
                .get(node)
                .and_then(|media| media.node_data().parent)
                .filter(|&parent| matches!(engine.nodes.get(parent), Some(AppNode::MatrixCell(_))))
                .unwrap_or(node);
            engine.edits.push(Edit::RemoveNode { node });
            MediaEditResult::Changed
        }
        MediaEdit::InspectChannel { reference } => super::queries::channel_result(engine, reference)?,
        MediaEdit::InspectShaderUniforms { reference } => super::shader::uniforms::inspect(engine, reference)?,
        MediaEdit::InspectWebcam { reference, refresh } => super::webcam::inspect(engine, reference, refresh)?,
        MediaEdit::InspectWebControls { reference } => super::web::inspect_controls(engine, reference)?,
    };
    if !live_parameter_edit && engine.edits.pending.len() != pending_before {
        // Published inside the atomic edit boundary, including script/headless callers.
        // Live geometry and timing already publish typed Parameter deltas.
        // Catalog discovery must not run for every pointer sample.
        notify_changed(engine)?;
    }
    serde_json::to_value(result).map_err(|error| error.to_string())
}

pub(crate) fn notify_changed(engine: &mut AppEngine) -> Result<(), String> {
    let event = golden_core::events::CustomEvent::from_latest_payload(MEDIA_NAMESPACE, None, &())
        .map_err(|error| error.to_string())?;
    engine.edits.push(Edit::EmitCustomEvent { event });
    Ok(())
}

pub(super) fn locator_label(locator: &AssetLocator) -> &str {
    match locator {
        AssetLocator::ProjectRelative { path } => path.as_str(),
        AssetLocator::Absolute { path } => path.as_str(),
    }
    .rsplit(['/', '\\'])
    .find(|segment| !segment.is_empty())
    .unwrap_or("Asset")
}

pub(crate) fn media_tree(label: String, definition: ChannelDefinition) -> (NodeTree, ChannelReference) {
    let matrix_canvas = match &definition.source {
        ChannelSource::Matrix {
            output: crate::matrix::protocol::MatrixOutput::Final { definition },
        } => Some(definition.canvas),
        _ => None,
    };
    let paired_export = !definition.media_kind().has_authored_channel_variants();
    let media = MediaNode::from_definition(label, &definition);
    let sequence = definition.media_kind() == MediaKind::Sequence;
    let particle = definition.media_kind() == MediaKind::ParticleSystem;
    let channel_label = if paired_export { "Final" } else { "Channel 1" };
    let channel = ChannelNode::from_definition(channel_label.into(), definition);
    let reference = ChannelReference {
        media: MediaId(media.node_data().meta.uuid),
        channel: ChannelId(channel.node_data().meta.uuid),
    };
    let channel = NodeTree::new(channel);
    let channel = if paired_export { channel } else { channel.as_user_item() };
    let (channel, exports) = match matrix_canvas {
        Some(canvas) => crate::matrix::defaults::initial_tree(reference.media, channel, canvas),
        None => (channel, Vec::new()),
    };
    let mut channels = super::channels::ChannelsNode::new();
    channels.node_data_mut().meta.decl_id = golden_core::node::DeclId("channels".into());
    let mut channels = NodeTree::new(channels).with_child(channel);
    channels.children.extend(exports);
    let mut tree = NodeTree::new(media).with_child(channels);
    if sequence {
        tree.children.push(timeline_tree(super::sequence::timeline()));
    }
    if matrix_canvas.is_some() {
        tree.children.push(NodeTree::new(MediaNode::matrix_app_control()));
    }
    if particle {
        tree.children.push(super::particle::tree());
    }
    (tree, reference)
}

pub(super) fn timeline_tree(mut sequence: golden_timeline::nodes::SequenceNode) -> NodeTree {
    let meta = &mut sequence.node_data_mut().meta;
    meta.decl_id = golden_core::node::DeclId("timeline".into());
    meta.label = "Timeline".into();
    meta.user_permissions = golden_core::node::NodeUserPermissions::none();
    NodeTree::new(sequence).as_user_item()
}

pub(super) fn configure_channel(
    engine: &mut AppEngine,
    reference: ChannelReference,
    source: ChannelSource,
) -> Result<(), String> {
    let id = channel_id(engine, reference)?;
    let (owner, kind) = media(engine, reference.media)?;
    let definition = ChannelDefinition {
        source,
        ..ChannelDefinition::default()
    };
    definition.validate()?;
    if definition.media_kind() != kind {
        return Err("channel source does not match its media kind".into());
    }
    if !kind.has_authored_channel_variants() {
        return Err("derived output sources are read projections; edit media Resolution or Matrix settings".into());
    }
    let Some(AppNode::MediaChannel(channel)) = engine.nodes.get(id) else {
        unreachable!()
    };
    let mode = match engine.nodes.get(owner) {
        Some(AppNode::Media(media)) => media.sender_selection().unwrap_or_default(),
        _ => SenderSelectionMode::default(),
    };
    for edit in channel.parameter_edits(engine, definition.source, mode)? {
        engine.edits.push(edit);
    }
    Ok(())
}

fn move_channel(
    engine: &mut AppEngine,
    reference: ChannelReference,
    direction: ChannelMoveDirection,
) -> Result<(), String> {
    let (media, kind) = media(engine, reference.media)?;
    let parent = super::channels::container(engine, media)?;
    if !kind.has_authored_channel_variants() {
        return Err("derived output channels cannot be reordered".into());
    }
    let id = channel_id(engine, reference)?;
    let node = engine.nodes.get(id).ok_or("channel is missing")?;
    let mut neighbor = match direction {
        ChannelMoveDirection::Earlier => node.node_data().prev_sibling,
        ChannelMoveDirection::Later => node.node_data().next_sibling,
    };
    while let Some(id) = neighbor {
        let node = engine.nodes.get(id).ok_or("media child is missing")?;
        if matches!(node, AppNode::MediaChannel(_)) {
            break;
        }
        neighbor = match direction {
            ChannelMoveDirection::Earlier => node.node_data().prev_sibling,
            ChannelMoveDirection::Later => node.node_data().next_sibling,
        };
    }
    let Some(neighbor) = neighbor else { return Ok(()) };
    let previous = match direction {
        ChannelMoveDirection::Earlier => engine.nodes.get(neighbor).unwrap().node_data().prev_sibling,
        ChannelMoveDirection::Later => Some(neighbor),
    };
    engine.edits.push(Edit::MoveNode {
        node: id,
        new_parent: parent,
        new_prev_sibling: previous,
    });
    Ok(())
}

pub(crate) fn effective_definition(engine: &AppEngine, channel: &dyn Node) -> Result<ChannelDefinition, String> {
    effective_definition_with_samples(engine, channel, &Default::default())
}

pub(super) fn effective_definition_with_samples(
    engine: &AppEngine,
    channel: &dyn Node,
    settings: &super::sequence::preset_track::SampledSettings,
) -> Result<ChannelDefinition, String> {
    match super::channels::owner(engine, channel).and_then(|id| engine.nodes.get(id)) {
        Some(AppNode::Media(media)) => {
            let channel = channel
                .as_any()
                .downcast_ref::<ChannelNode>()
                .ok_or("invalid source channel")?;
            let mut definition = channel.definition_with_samples(media, engine, settings);
            if let Some(camera) = super::particle::projection::camera(engine, media) {
                use super::particle::projection::{Face, Projection};
                let projection = Projection::read(camera);
                let face = Face::find(camera, channel.id());
                if projection == Projection::Room && face.is_none() {
                    // Private simulation owner. Each public face allocates its own render target.
                    definition.size = SizePolicy::Fixed {
                        extent: golden_video::Extent2D::new(1, 1).unwrap(),
                    };
                } else if face.is_none() {
                    projection.shape(&mut definition);
                }
            }
            if super::fx::owner(engine, media.as_ref()).is_some() {
                definition.size = SizePolicy::Automatic;
                if let ChannelSource::Shader { textures, .. } = &mut definition.source {
                    textures[0] = None;
                }
            }
            Ok(definition)
        }
        Some(AppNode::ReferenceMedia(media)) => Ok(media.definition(engine, ChannelId(channel.node_data().meta.uuid))),
        _ => Err("channel owner is not media".into()),
    }
}

fn configure_resolution(engine: &mut AppEngine, owner: MediaId, size: SizePolicy) -> Result<(), String> {
    let edits = resolution_edits(engine, owner, size)?;
    for edit in edits {
        engine.edits.push(edit);
    }
    Ok(())
}

pub(super) fn resolution_edits(engine: &AppEngine, owner: MediaId, size: SizePolicy) -> Result<Vec<Edit>, String> {
    let mut edits = Vec::new();
    let (id, _) = media(engine, owner)?;
    if engine
        .nodes
        .get(id)
        .is_some_and(|node| super::fx::owner(engine, node).is_some())
    {
        return Err("FX resolution follows the parent media".into());
    }
    let parameter = match engine.nodes.get(id) {
        Some(AppNode::Media(media)) => media.resolution_parameter(),
        Some(AppNode::ReferenceMedia(media)) => media.resolution_parameter(),
        _ => unreachable!(),
    };
    if let SizePolicy::Fixed { extent } = size {
        if extent.width() > 16384 || extent.height() > 16384 {
            return Err("Resolution must contain whole pixels in 1..16384 per axis".into());
        }
        edits.push(Edit::SetParam {
            node: parameter,
            value: golden_core::parameter::ParamValue::Vec2(extent.width().into(), extent.height().into()),
            behaviour: golden_core::parameter::ParameterEventBehaviour::Append,
        });
    }
    edits.push(Edit::PatchMeta {
        node: parameter,
        patch: golden_core::node::NodeMetaPatch {
            enabled: Some(matches!(size, SizePolicy::Fixed { .. })),
            ..Default::default()
        },
    });
    Ok(edits)
}

pub fn validate_project(engine: &AppEngine) -> Result<(), String> {
    // Whole-project validation belongs to detached load/preparation, never the frame loop.
    let manager = manager(engine)?;
    let managed = super::folders::entries(engine)?
        .into_iter()
        .collect::<std::collections::HashSet<_>>();
    for (id, node) in engine.nodes.iter() {
        if matches!(node, AppNode::Media(_) | AppNode::ReferenceMedia(_))
            && node
                .node_data()
                .parent
                .and_then(|id| engine.nodes.get(id))
                .is_some_and(|node| matches!(node, AppNode::Media(media) if media.kind() == MediaKind::Composition))
        {
            super::composition::children::placement(engine, id)?;
        }
        match node {
            AppNode::SequenceCue(_) | AppNode::SequenceClipLayer(_) | AppNode::SequenceClip(_) => {
                super::structure::validate_timeline_item(
                    engine,
                    id,
                    node.node_data().parent.ok_or("Missing timeline parent")?,
                )?;
            }
            AppNode::SequenceGoldenPresetLayer(_) | AppNode::SequenceGoldenPresetBlock(_) => {
                super::sequence::preset_track::validate_project_node(engine, node)?;
            }
            AppNode::SequenceAudioBlock(block) => {
                if !matches!(
                    block.node_data().parent.and_then(|id| engine.nodes.get(id)),
                    Some(AppNode::SequenceFileAudioLayer(_))
                ) || block.timing_id().is_none()
                {
                    return Err("Audio Blocks require Block Timing and belong to Audio Layers".into());
                }
            }
            AppNode::SequenceMediaBlock(block) => {
                if !matches!(
                    block.node_data().parent.and_then(|id| engine.nodes.get(id)),
                    Some(AppNode::SequenceMediaLayer(_))
                ) {
                    return Err("Media Blocks belong to Media Layers".into());
                }
                block.timing(engine)?;
                if let Some(source) = block.selection(engine)?
                    && let Some(output) = source.output(engine)?
                {
                    super::targeting::validate_existing_output(engine, output)?;
                }
            }
            AppNode::ReferenceMedia(reference) => {
                if reference.target().is_none() && reference.selected_channel().is_some() {
                    return Err("Reference Channel requires a Media target".into());
                }
                if let Some(source) = reference.source(engine) {
                    super::targeting::validate_existing_output(engine, source)?;
                }
                if !managed.contains(&id) {
                    return Err("Reference is outside its media hierarchy".into());
                }
                let mut outputs = 0;
                for child in crate::parameters::domain_children(engine, id)? {
                    match engine.nodes.get(child) {
                        Some(child) if child.node_data().meta.decl_id.0 == "channels" => outputs += 1,
                        Some(AppNode::CompositionPlacement(_) | AppNode::MediaFx(_)) => {}
                        _ => return Err("Reference owns only Parameters, one Output and optional Placement".into()),
                    }
                }
                if outputs != 1 {
                    return Err("Reference requires exactly one output".into());
                }
            }
            AppNode::MediaCommand(node) => {
                if node.node_data().parent != Some(manager) || crate::parameters::has_domain_children(engine, id) {
                    return Err("commands belong to Medias and contain only declared Parameters".into());
                }
            }
            AppNode::MediaFolder(_) if !managed.contains(&id) => {
                return Err("media folder is outside its manager".into());
            }
            AppNode::MediaAsset(node) => {
                if node.node_data().parent != Some(manager) {
                    return Err("asset is outside its catalog".into());
                }
            }
            AppNode::Media(node) => {
                if !managed.contains(&id) && super::fx::owner(engine, node.as_ref()).is_none() {
                    return Err("media is outside its manager".into());
                }
                let channels = super::channels::container(engine, id)?;
                if node.kind() == MediaKind::Extension {
                    let source = node.extension_source().ok_or("extension source is missing")?;
                    let settings =
                        super::extensions::settings_node(engine, id).ok_or("extension settings are missing")?;
                    let identity = engine
                        .authored_extension_type(settings)
                        .ok_or("extension settings require a Golden authored type")?;
                    if identity.id.owner() != source.owner() {
                        return Err("extension settings must belong to the media source's package".into());
                    }
                }
                let mut has_timeline = false;
                for child in crate::parameters::domain_children(engine, id)? {
                    if let Some(AppNode::Sequence(sequence)) = engine.nodes.get(child) {
                        let owner_matches = match (node.kind(), sequence.timeline_binding()) {
                            (MediaKind::Sequence, None) => true,
                            (MediaKind::Extension, Some(binding)) => node
                                .extension_source()
                                .is_some_and(|source| binding.belongs_to(&source)),
                            _ => false,
                        };
                        if !owner_matches || has_timeline || sequence.node_data().meta.decl_id.0 != "timeline" {
                            return Err("invalid Sequence timeline owner".into());
                        }
                        has_timeline = true;
                        continue;
                    }
                    if child == channels
                        || Some(child) == node.application_node()
                        || (node.kind() == MediaKind::ParticleSystem
                            && Some(child) == node.particle_scene_node()
                            && matches!(engine.nodes.get(child), Some(AppNode::ParticleScene(_))))
                        || matches!(
                            engine.nodes.get(child),
                            Some(AppNode::CompositionPlacement(_) | AppNode::MediaFx(_))
                        )
                    {
                        continue;
                    }
                    if node.kind() != MediaKind::Composition
                        || !matches!(
                            engine.nodes.get(child),
                            Some(AppNode::Media(_) | AppNode::ReferenceMedia(_))
                        )
                    {
                        return Err("invalid media child".into());
                    }
                }
                let children = crate::parameters::domain_children(engine, channels)?;
                if node.kind() == MediaKind::Sequence && !has_timeline {
                    return Err("Sequence media requires its Timeline".into());
                }
                if node.kind() == MediaKind::ParticleSystem
                    && (children.len() != 1
                        || !matches!(
                            node.particle_scene_node().and_then(|id| engine.nodes.get(id)),
                            Some(AppNode::ParticleScene(_))
                        ))
                {
                    return Err("Particle System requires its scene and exactly one output channel".into());
                }
                if children.is_empty()
                    || children
                        .iter()
                        .any(|id| !matches!(engine.nodes.get(*id), Some(AppNode::MediaChannel(_))))
                {
                    return Err("Channels must contain at least one source channel and no other nodes".into());
                }
                if node.kind() == MediaKind::Composition && children.len() != 1 {
                    return Err("Composition must expose exactly one output channel".into());
                }
                if node.kind() == MediaKind::Extension {
                    super::extensions::validate_channels(engine, &children)?;
                }
            }
            AppNode::ParticleScene(scene) => scene.validate(engine)?,
            AppNode::ParticleEmitterGroup(_) | AppNode::ParticleForceGroup(_) | AppNode::ParticleLightGroup(_) => {
                if node
                    .node_data()
                    .parent
                    .and_then(|id| super::particle::scene_for_container(engine, id))
                    .is_none()
                {
                    return Err("Particle Groups belong to a Particle Scene".into());
                }
                super::particle::groups::validate(engine, node)?;
            }
            AppNode::ParticleGroupPattern(_) if !super::particle::groups::is_fixed_child(engine, node) => {
                return Err("A Particle Group Pattern belongs to its declared Group slot".into());
            }
            AppNode::ParticleEmitter(_)
            | AppNode::ParticleLight(_)
            | AppNode::ParticleCamera(_)
            | AppNode::Particles(_)
            | AppNode::ParticleFolder(_)
            | AppNode::ParticleDirectionalForce(_)
            | AppNode::ParticleVortex(_)
            | AppNode::ParticleOpticalForce(_)
            | AppNode::ParticleOpticalEmitter(_)
            | AppNode::ParticleFieldForce(_)
            | AppNode::ParticleGroupPatternLayer(_)
            | AppNode::ParticleBehaviorDefinition(_)
            | AppNode::ParticleBehaviorInstance(_)
                if !super::particle::groups::is_fixed_child(engine, node)
                    && (matches!(node, AppNode::ParticleCamera(_) | AppNode::Particles(_))
                        || node
                            .node_data()
                            .parent
                            .and_then(|id| {
                                super::particle::groups::scene_for_object_parent(engine, id, node.get_type())
                            })
                            .is_none()) =>
            {
                return Err("Particle objects belong to a Particle Scene".into());
            }
            AppNode::MediaFx(node) => {
                if node
                    .node_data()
                    .parent
                    .and_then(|id| engine.nodes.get(id))
                    .and_then(super::fx::manager_id)
                    != Some(id)
                {
                    return Err("FX must occupy its owner's declared manager slot".into());
                }
                for child in crate::parameters::domain_children(engine, id)? {
                    if !super::fx::accepts_effect(engine, child, id) {
                        return Err("FX entries must be built-in effects or Shader Media with one channel".into());
                    }
                }
            }
            node if super::fx::is_builtin(node) && super::fx::owner(engine, node).is_none() => {
                return Err("Built-in effects belong to a Media FX stack".into());
            }
            AppNode::ReferenceOutput(node) => {
                if super::channels::owner(engine, node.as_ref()).is_none()
                    || node.node_data().meta.decl_id.0 != "channels/output"
                    || crate::parameters::has_domain_children(engine, id)
                {
                    return Err("Reference output must occupy its owner's declared output slot".into());
                }
            }
            AppNode::MediaChannel(node) => {
                effective_definition(engine, node.as_ref())?.validate()?;
                let parent = super::channels::owner(engine, node.as_ref())
                    .and_then(|id| engine.nodes.get(id))
                    .ok_or("channel owner is missing")?;
                let kind = match parent {
                    AppNode::Media(parent) => parent.kind(),
                    AppNode::ReferenceMedia(_) => MediaKind::Reference,
                    _ => return Err("channel owner is not media".into()),
                };
                if kind != node.kind() {
                    return Err("channel source does not match its media kind".into());
                }
                if kind == MediaKind::Ndi {
                    for route in crate::parameters::domain_children(engine, id)? {
                        if !matches!(engine.nodes.get(route), Some(AppNode::NdiAudioRoute(_))) {
                            return Err("NDI channels only accept additional audio routes".into());
                        }
                    }
                } else if kind == MediaKind::Text {
                    let children = crate::parameters::domain_children(engine, id)?;
                    if children.len() > 1
                        || children
                            .iter()
                            .any(|child| !matches!(engine.nodes.get(*child), Some(AppNode::TextEffects(_))))
                    {
                        return Err("Text channels accept one Text Effects container".into());
                    }
                } else if !node.is_matrix_final() && crate::parameters::has_domain_children(engine, id) {
                    return Err("this channel kind cannot own domain children".into());
                }
            }
            AppNode::TextEffects(node) => {
                if node.node_data().meta.decl_id.0 != "text_effects"
                    || !matches!(
                        node.node_data().parent.and_then(|id| engine.nodes.get(id)),
                        Some(AppNode::MediaChannel(channel)) if channel.kind() == MediaKind::Text
                    )
                {
                    return Err("Text Effects belongs to the declared Text channel slot".into());
                }
                if super::source_parameters::children(engine, id).any(|child| !super::text::is_effect(child.get_type()))
                {
                    return Err("Text Effects accepts only text effect items".into());
                }
            }
            node if super::text::is_effect(node.get_type()) => {
                let gradient = matches!(node, AppNode::TextGradientEffect(_));
                if !matches!(
                    node.node_data().parent.and_then(|id| engine.nodes.get(id)),
                    Some(AppNode::TextEffects(_))
                ) || super::source_parameters::children(engine, id).any(|child| {
                    !matches!(child, AppNode::Parameter(_))
                        && !(gradient
                            && child.get_type() == "gradient"
                            && child.node_data().meta.decl_id.0 == "gradient")
                }) {
                    return Err("Invalid Text Effect hierarchy".into());
                }
            }
            AppNode::NdiAudioRoute(node) => {
                match node.node_data().parent.and_then(|parent| engine.nodes.get(parent)) {
                    Some(AppNode::Screen(_)) => {}
                    Some(AppNode::MediaChannel(channel)) if channel.kind() == MediaKind::Ndi => {}
                    _ => return Err("additional audio routes belong to a Screen or NDI channel".into()),
                }
                node.validate(engine)?;
            }
            AppNode::CompositionPlacement(node) => {
                let parent = node.node_data().parent.ok_or("Placement has no media owner")?;
                let owner = engine.nodes.get(parent).ok_or("Placement media is missing")?;
                if !matches!(owner, AppNode::Media(_) | AppNode::ReferenceMedia(_)) {
                    return Err("Placement belongs to media".into());
                }
                if !owner
                    .node_data()
                    .parent
                    .and_then(|id| engine.nodes.get(id))
                    .is_some_and(|node| matches!(node, AppNode::Media(media) if media.kind() == MediaKind::Composition))
                {
                    return Err("Placement belongs to a Composition child".into());
                }
                super::composition::children::placement(engine, parent)?;
                node.definition(MediaId(owner.node_data().meta.uuid), owner.node_data().meta.enabled)
                    .validate()?;
                if let Some(source) = super::composition::children::definition(engine, parent)?.source {
                    super::targeting::validate_existing_output(engine, source)?;
                }
            }
            _ => {}
        }
    }
    crate::matrix::validate_project(engine)?;
    crate::applications::validate_project(engine)?;
    super::dependencies::validate_project(engine)
}

fn create_media(
    engine: &mut AppEngine,
    parent: NodeId,
    factory: creation::Factory<'_>,
    requested: Option<String>,
) -> Result<MediaEditResult, String> {
    if matches!(factory, creation::Factory::BuiltIn(MediaKind::Reference)) {
        return super::reference::create(engine, parent, None, requested);
    }
    let label = label(engine, parent, requested, factory.label())?;
    let tree = factory.tree(engine, label)?;
    let reference = creation::reference(&tree)?;
    engine.edits.push(Edit::AddUserItemTree {
        tree,
        parent,
        prev_sibling: engine.nodes.get(parent).and_then(|n| n.node_data().last_child),
    });
    Ok(MediaEditResult::Created { reference })
}
