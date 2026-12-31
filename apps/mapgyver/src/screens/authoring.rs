use golden_core::{
    edit::{Edit, NodeTree},
    events::CustomEvent,
    node::{Node, NodeId},
    parameter::{ParamValue, ParameterEventBehaviour},
};
use serde_json::Value;

use super::{ScreenManagerNode, SurfaceNode, protocol::*};
use super::{inner_warp::InnerWarpHandle, warp_nodes};
use crate::app::{AppEngine, AppNode, labels};

pub fn initialize(engine: &mut AppEngine) {
    initialize_with_displays(engine, super::host_inventory::initial());
}

pub(crate) fn initialize_with_displays(engine: &mut AppEngine, displays: Vec<DisplayInfo>) {
    let initial = super::creation::initial_tree(&displays).as_user_item();
    let mut manager = ScreenManagerNode::new();
    manager.initial_editor_target = Some(SurfaceReference {
        screen: ScreenId(initial.node.node_data().meta.uuid),
        surface: SurfaceId(initial.children[0].node.node_data().meta.uuid),
    });
    manager.set_displays(displays.into());
    engine.edits.push(Edit::AddNodeTree {
        parent: engine.root,
        prev_sibling: None,
        tree: NodeTree::new(manager).with_child(initial),
    });
}

pub(super) fn manager(engine: &AppEngine) -> Result<NodeId, String> {
    let mut child = engine
        .nodes
        .get(engine.root)
        .and_then(|node| node.node_data().first_child);
    let mut found = None;
    while let Some(id) = child {
        let node = engine.nodes.get(id).ok_or("missing root child")?;
        if matches!(node, AppNode::ScreenManager(_)) {
            if found.is_some() {
                return Err("duplicate Screens".into());
            }
            found = Some(id);
        }
        child = node.node_data().next_sibling;
    }
    found.ok_or_else(|| "Screens is missing".into())
}

pub(super) fn screen_id(engine: &AppEngine, screen: ScreenId) -> Result<NodeId, String> {
    let id = engine.node_id_by_uuid(screen.0).ok_or("screen reference is missing")?;
    let Some(AppNode::Screen(node)) = engine.nodes.get(id) else {
        return Err("reference is not a Screen".into());
    };
    if node.node_data().parent != Some(manager(engine)?) {
        return Err("Screen is outside its manager".into());
    }
    Ok(id)
}

pub(super) fn surface_id(engine: &AppEngine, reference: SurfaceReference) -> Result<NodeId, String> {
    let parent = screen_id(engine, reference.screen)?;
    let id = engine
        .node_id_by_uuid(reference.surface.0)
        .ok_or("surface reference is missing")?;
    let Some(AppNode::Surface(node)) = engine.nodes.get(id) else {
        return Err("reference is not a Surface".into());
    };
    if node.node_data().parent != Some(parent) {
        return Err("Surface belongs to another Screen".into());
    }
    Ok(id)
}

fn append(engine: &mut AppEngine, parent: NodeId, tree: NodeTree) {
    engine.edits.push(Edit::AddUserItemTree {
        parent,
        prev_sibling: engine.nodes.get(parent).and_then(|node| node.node_data().last_child),
        tree,
    });
}

fn add_mask(engine: &mut AppEngine, parent: NodeId, shape: MaskShape) -> ScreenEditResult {
    let tree = super::MaskNode::tree(shape, shape.label().into());
    let mask = tree.node.node_data().meta.uuid;
    append(engine, parent, tree);
    ScreenEditResult::MaskCreated { mask }
}

pub fn apply_operation(engine: &mut AppEngine, operation: &str, payload: Value) -> Result<Value, String> {
    if operation != SCREEN_OPERATION {
        return Err("unsupported screen operation".into());
    }
    let edit: ScreenEdit = serde_json::from_value(payload).map_err(|error| error.to_string())?;
    let edit = match edit {
        ScreenEdit::DropSourceAt { screen, point, source } => ScreenEdit::DropSource {
            screen,
            surface: super::editor::hit_test(engine, screen, point)?,
            source,
        },
        edit => edit,
    };
    if let Some(result) = super::queries::read(engine, &edit)? {
        return serde_json::to_value(result).map_err(|error| error.to_string());
    }
    let pending = engine.edits.pending.len();
    // Geometry already publishes typed Parameter changes and a direct Surface reply.
    // A catalog-wide invalidation here makes every row/editor query compete with each sample.
    let geometry_sample = matches!(
        &edit,
        ScreenEdit::EditSurfaceGeometry { .. }
            | ScreenEdit::EditMaskPath {
                edit: MaskPathEdit::SetTangents { .. },
                ..
            }
    );
    let result = match edit {
        ScreenEdit::InspectScreenHandles { .. }
        | ScreenEdit::InspectRow { .. }
        | ScreenEdit::InspectRelatedSurfaces { .. }
        | ScreenEdit::InspectEditor { .. }
        | ScreenEdit::DropSourceAt { .. }
        | ScreenEdit::InspectManager
        | ScreenEdit::InspectSurface { .. }
        | ScreenEdit::InspectScreen { .. } => unreachable!("inspection handled before mutation dispatch"),
        ScreenEdit::AddMask { screen, shape } => {
            let parent = screen_id(engine, screen)?;
            add_mask(engine, parent, shape)
        }
        ScreenEdit::AddSurfaceMask { reference, shape } => {
            let parent = surface_id(engine, reference)?;
            add_mask(engine, parent, shape)
        }
        ScreenEdit::EditMaskPath { mask, edit } => super::mask_node::edit_path(engine, mask, edit)?,
        ScreenEdit::CreateScreen { label } => {
            let parent = manager(engine)?;
            let label = labels::unique(engine, parent, label, "Screen", &[])?;
            let lookup = |id| engine.nodes.get(id).map(|node| node as &dyn Node);
            let context = golden_core::node::UserItemCreationContext::new(engine.root, &lookup);
            let tree = super::creation::tree(&context, label)?;
            let id = ScreenId(tree.node.node_data().meta.uuid);
            let reference = SurfaceReference {
                screen: id,
                surface: SurfaceId(
                    tree.children
                        .first()
                        .ok_or("Screen factory omitted initial Surface")?
                        .node
                        .node_data()
                        .meta
                        .uuid,
                ),
            };
            append(engine, parent, tree);
            ScreenEditResult::ScreenCreated {
                screen: id,
                surface: reference,
            }
        }
        ScreenEdit::ConfigureScreen { screen, definition } => {
            let node = screen_id(engine, screen)?;
            definition.validate()?;
            let Some(AppNode::Screen(current)) = engine.nodes.get(node) else {
                unreachable!()
            };
            let sender_parameter = current.sender_parameter();
            let sender_mode = match &definition.target {
                Some(ScreenTarget::Spout { .. }) => Some(true),
                Some(ScreenTarget::AutomaticSpout { .. }) => Some(false),
                Some(ScreenTarget::Ndi { sender, .. } | ScreenTarget::Omt { sender, .. }) => Some(sender.is_some()),
                None if !current.is_fullscreen() => Some(true),
                _ => None,
            };
            if definition.enabled
                && let Some(sender) = definition
                    .target
                    .as_ref()
                    .and_then(|target| target.sender_identity(&current.node_data().meta.label))
            {
                let mut child = engine
                    .nodes
                    .get(manager(engine)?)
                    .and_then(|node| node.node_data().first_child);
                while let Some(other) = child {
                    let candidate = engine.nodes.get(other).ok_or("Screens child is missing")?;
                    child = candidate.node_data().next_sibling;
                    if other != node
                        && let AppNode::Screen(candidate) = candidate
                        && candidate.definition(engine).enabled
                        && candidate
                            .definition(engine)
                            .target
                            .as_ref()
                            .and_then(|target| target.sender_identity(&candidate.node_data().meta.label))
                            .as_ref()
                            == Some(&sender)
                    {
                        return Err("enabled Screens must have distinct sender names within each protocol".into());
                    }
                }
            }
            let Some(AppNode::Screen(current)) = engine.nodes.get(node) else {
                unreachable!()
            };
            let enabled = definition.enabled;
            let values = current.parameter_values(definition);
            // Parameter validation must see the requested mode, not the dormant endpoint.
            // The public operation keeps metadata and values in one history transaction.
            if let Some(enabled) = sender_mode {
                engine.edits.push(Edit::PatchMeta {
                    node: sender_parameter,
                    patch: golden_core::node::NodeMetaPatch {
                        enabled: Some(enabled),
                        ..Default::default()
                    },
                });
            }
            engine.edits.push(Edit::SetParamsAtomic {
                values,
                behaviour: ParameterEventBehaviour::Append,
            });
            engine.edits.push(Edit::PatchMeta {
                node,
                patch: golden_core::node::NodeMetaPatch {
                    enabled: Some(enabled),
                    ..Default::default()
                },
            });
            ScreenEditResult::Changed
        }
        ScreenEdit::DisableOutput {
            project,
            screen,
            target,
        } => {
            if crate::media::authoring::project_instance(engine)? != project {
                return Err("output belongs to a retired project".into());
            }
            let node = screen_id(engine, screen)?;
            let Some(AppNode::Screen(current)) = engine.nodes.get(node) else {
                unreachable!()
            };
            if current.definition(engine).target.as_ref() != Some(&target) {
                return Err("output target has changed".into());
            }
            if current.node_data().meta.enabled {
                engine.edits.push(Edit::PatchMeta {
                    node,
                    patch: golden_core::node::NodeMetaPatch {
                        enabled: Some(false),
                        ..Default::default()
                    },
                });
            }
            ScreenEditResult::Changed
        }
        ScreenEdit::RenameScreen { screen, label } => {
            let node = screen_id(engine, screen)?;
            labels::rename(engine, node, label)?;
            ScreenEditResult::Changed
        }
        ScreenEdit::ReorderScreen { screen, after } => {
            let node = screen_id(engine, screen)?;
            let parent = manager(engine)?;
            let previous = after.map(|id| screen_id(engine, id)).transpose()?;
            reorder(engine, node, parent, previous)?;
            ScreenEditResult::Changed
        }
        ScreenEdit::RemoveScreen { screen } => {
            let node = screen_id(engine, screen)?;
            engine.edits.push(Edit::RemoveNode { node });
            ScreenEditResult::Changed
        }
        ScreenEdit::AddSurface { screen, label } => add_surface(engine, screen, label, SurfaceDefinition::default())?,
        ScreenEdit::DropSource {
            screen,
            surface,
            source,
        } => {
            let source = crate::media::resolve_source_node(engine, source)?;
            let (edit, result) = prepare_source_drop(engine, screen, surface, source)?;
            engine.edits.push(edit);
            result
        }
        ScreenEdit::DropMediaFile {
            screen,
            point,
            surface,
            path,
        } => import_media(
            engine,
            screen,
            point,
            surface,
            crate::media::importing::ImportedMedia::file(path)?,
        )?,
        ScreenEdit::DropShader {
            screen,
            point,
            surface,
            shader,
        } => import_media(
            engine,
            screen,
            point,
            surface,
            crate::media::importing::ImportedMedia::shader(shader)?,
        )?,
        ScreenEdit::ConfigureSurface { reference, definition } => {
            let node = surface_id(engine, reference)?;
            definition.validate()?;
            let Some(AppNode::Surface(current)) = engine.nodes.get(node) else {
                unreachable!()
            };
            if definition.source != current.definition().source
                && let Some(source) = definition.source
            {
                crate::media::channel(engine, source)?;
            }
            let enabled = definition.enabled;
            engine.edits.push(Edit::SetParamsAtomic {
                values: current.parameter_values(definition),
                behaviour: ParameterEventBehaviour::Append,
            });
            engine.edits.push(Edit::PatchMeta {
                node,
                patch: golden_core::node::NodeMetaPatch {
                    enabled: Some(enabled),
                    ..Default::default()
                },
            });
            ScreenEditResult::Changed
        }
        ScreenEdit::SetScreenGrid { screen, enabled } => {
            set_screen_grid(engine, screen, enabled)?;
            ScreenEditResult::Changed
        }
        ScreenEdit::RenameSurface { reference, label } => {
            let node = surface_id(engine, reference)?;
            labels::rename(engine, node, label)?;
            ScreenEditResult::Changed
        }
        ScreenEdit::EditSurfaceGeometry { reference, edit } => {
            let node = surface_id(engine, reference)?;
            let extent = if matches!(edit, SurfaceGeometryEdit::QuadCornerPixels { .. }) {
                Some(
                    super::target::output_extent(engine, reference.screen)?
                        .unwrap_or_else(crate::media::resolution::default_canvas),
                )
            } else {
                None
            };
            let Some(AppNode::Surface(current)) = engine.nodes.get(node) else {
                unreachable!()
            };
            let mut definition = current.definition();
            match edit {
                SurfaceGeometryEdit::InnerWarpAnchor { id, point } => {
                    move_source_anchor(engine, reference, node, id, point)?
                }
                SurfaceGeometryEdit::InnerWarpHandle { handle, point } => {
                    move_inner_handle(engine, reference, node, handle, point)?
                }
                _ => {
                    edit.apply(&mut definition, extent)?;
                    let values = current.geometry_parameter_values(&definition, edit);
                    set_geometry(engine, reference, node, definition, values)
                }
            }
        }
        ScreenEdit::EditInnerWarp { reference, edit } => {
            let node = surface_id(engine, reference)?;
            edit_inner_warp(engine, reference, node, edit)?
        }
        ScreenEdit::LinkScreenCorners { source, target } => {
            super::handle_links::link(engine, source, target)?;
            ScreenEditResult::Changed
        }
        ScreenEdit::UnlinkScreenCorners { member } => {
            super::handle_links::unlink(engine, member)?;
            ScreenEditResult::Changed
        }
        ScreenEdit::FitSurface { reference, mode } => {
            let node = surface_id(engine, reference)?;
            let Some(AppNode::Surface(current)) = engine.nodes.get(node) else {
                unreachable!()
            };
            let mut definition = current.definition();
            match mode {
                SurfaceFitMode::Fill => definition.quad = Quad::default(),
                SurfaceFitMode::Fit => {
                    let output = super::target::output_extent(engine, reference.screen)?
                        .ok_or("output dimensions require a configured Screen target")?;
                    let source = definition.source.ok_or("Fit to Screen requires a Surface source")?;
                    let source = crate::media::resolution::channel_extent(engine, source)?;
                    super::geometry::fit(&mut definition, output, source)?;
                }
            }
            let values = current.quad_parameter_values(definition.quad).into();
            set_geometry(engine, reference, node, definition, values)
        }
        ScreenEdit::ReorderSurface { reference, after } => {
            let node = surface_id(engine, reference)?;
            let parent = screen_id(engine, reference.screen)?;
            let previous = after
                .map(|surface| surface_id(engine, SurfaceReference { surface, ..reference }))
                .transpose()?;
            reorder(engine, node, parent, previous)?;
            ScreenEditResult::Changed
        }
        ScreenEdit::RemoveSurface { reference } => {
            let node = surface_id(engine, reference)?;
            engine.edits.push(Edit::RemoveNode { node });
            ScreenEditResult::Changed
        }
    };
    if engine.edits.pending.len() != pending && !geometry_sample {
        let event = CustomEvent::from_latest_payload(SCREEN_NAMESPACE, None, &()).map_err(|error| error.to_string())?;
        engine.edits.push(Edit::EmitCustomEvent { event });
    }
    serde_json::to_value(result).map_err(|error| error.to_string())
}

fn set_screen_grid(engine: &mut AppEngine, screen: ScreenId, enabled: bool) -> Result<(), String> {
    let screen = screen_id(engine, screen)?;
    let mode = if enabled { Calibration::Grid } else { Calibration::Off };
    let mut values = Vec::new();
    let mut next = engine.nodes.get(screen).and_then(|node| node.node_data().first_child);
    while let Some(id) = next {
        let child = engine.nodes.get(id).ok_or("Screen child is missing")?;
        next = child.node_data().next_sibling;
        if let AppNode::Surface(node) = child
            && !node.has_calibration(mode)
        {
            values.push(node.calibration_parameter_value(mode));
        }
    }
    if !values.is_empty() {
        engine.edits.push(Edit::SetParamsAtomic {
            values,
            behaviour: ParameterEventBehaviour::Append,
        });
    }
    Ok(())
}

fn set_geometry(
    engine: &mut AppEngine,
    reference: SurfaceReference,
    node: NodeId,
    definition: SurfaceDefinition,
    values: Vec<(NodeId, ParamValue)>,
) -> ScreenEditResult {
    let Some(AppNode::Surface(current)) = engine.nodes.get(node) else {
        unreachable!()
    };
    let snapshot = current.snapshot(engine, reference, definition);
    engine.edits.push(Edit::SetParamsAtomic {
        values,
        behaviour: ParameterEventBehaviour::Append,
    });
    ScreenEditResult::SurfaceChanged { snapshot }
}

fn move_inner_handle(
    engine: &mut AppEngine,
    reference: SurfaceReference,
    node: NodeId,
    handle: InnerWarpHandle,
    point: Point,
) -> Result<ScreenEditResult, String> {
    let Some(AppNode::Surface(current)) = engine.nodes.get(node) else {
        unreachable!()
    };
    let definition = current.definition();
    let mut warp = current.inner_warp(engine);
    warp.move_handle(&definition, handle, point)?;
    let edit = inner_handle_edit(current, engine, &warp, handle)?;
    let snapshot = SurfaceSnapshot::with_warp(reference, current.node_data().meta.label.clone(), definition, warp);
    if let Some(edit) = edit {
        engine.edits.push(edit);
    }
    Ok(ScreenEditResult::SurfaceChanged { snapshot })
}

fn inner_handle_edit(
    current: &SurfaceNode,
    engine: &AppEngine,
    warp: &super::inner_warp::InnerWarp,
    handle: InnerWarpHandle,
) -> Result<Option<Edit>, String> {
    let nodes = current.warp_nodes(|id| engine.nodes.get(id).map(|node| node as &dyn Node));
    let edit = match handle {
        InnerWarpHandle::Grid { column, row, .. } => {
            let offset = warp_nodes::vector(warp.grid.offset(column, row));
            match nodes.slot(column, row) {
                Some(parameter) => warp_value(parameter, offset),
                None if offset == ParamValue::Vec2(0.0, 0.0) => return Ok(None),
                None => add_warp_child(
                    current.warp_group_id(engine),
                    engine,
                    super::WarpGridNode::tree(&warp.grid),
                )?,
            }
        }
        InnerWarpHandle::CustomPoint { id } => {
            let point = nodes.point(id).ok_or("Custom warp point no longer exists")?;
            let destination = warp
                .custom_points
                .iter()
                .find(|point| point.id == id)
                .ok_or("Custom warp point no longer exists")?
                .destination;
            warp_value(point.destination_id(), warp_nodes::vector(destination))
        }
    };
    Ok(Some(edit))
}

fn move_source_anchor(
    engine: &mut AppEngine,
    reference: SurfaceReference,
    node: NodeId,
    id: uuid::Uuid,
    source: Point,
) -> Result<ScreenEditResult, String> {
    let Some(AppNode::Surface(current)) = engine.nodes.get(node) else {
        unreachable!()
    };
    let mut warp = current.inner_warp(engine);
    warp.move_anchor(id, source)?;
    let nodes = current.warp_nodes(|id| engine.nodes.get(id).map(|node| node as &dyn Node));
    let point = nodes.point(id).ok_or("Custom warp point no longer exists")?;
    let edit = warp_value(point.anchor_id(), warp_nodes::vector(source));
    let snapshot = SurfaceSnapshot::with_warp(
        reference,
        current.node_data().meta.label.clone(),
        current.definition(),
        warp,
    );
    engine.edits.push(edit);
    Ok(ScreenEditResult::SurfaceChanged { snapshot })
}

fn edit_inner_warp(
    engine: &mut AppEngine,
    reference: SurfaceReference,
    node: NodeId,
    edit: InnerWarpEdit,
) -> Result<ScreenEditResult, String> {
    let Some(AppNode::Surface(current)) = engine.nodes.get(node) else {
        unreachable!()
    };
    let mut warp = current.inner_warp(engine);
    warp.edit(edit)?;
    let [mode, columns, rows] = current.warp_settings();
    let edit = match edit {
        InnerWarpEdit::SetMode { mode: value } => Some(warp_value(mode, ParamValue::Enum(value.key().into()))),
        InnerWarpEdit::ResizeGrid { x, y } => Some(Edit::SetParamsAtomic {
            values: vec![
                (columns, ParamValue::Int(i32::from(x))),
                (rows, ParamValue::Int(i32::from(y))),
            ],
            behaviour: ParameterEventBehaviour::Append,
        }),
        InnerWarpEdit::AddPoint { .. } => Some(add_warp_child(
            current.warp_points_id(engine),
            engine,
            super::WarpPointNode::tree(*warp.custom_points.last().expect("point appended")),
        )?),
        InnerWarpEdit::RemovePoint { id } => {
            let nodes = current.warp_nodes(|id| engine.nodes.get(id).map(|node| node as &dyn Node));
            let point = nodes.point(id).ok_or("Custom warp point no longer exists")?;
            Some(Edit::RemoveNode { node: point.id() })
        }
        InnerWarpEdit::ResetHandle { handle } => inner_handle_edit(current, engine, &warp, handle)?,
    };
    let snapshot = SurfaceSnapshot::with_warp(
        reference,
        current.node_data().meta.label.clone(),
        current.definition(),
        warp,
    );
    if let Some(edit) = edit {
        engine.edits.push(edit);
    }
    Ok(ScreenEditResult::SurfaceChanged { snapshot })
}

fn add_warp_child(parent: Option<NodeId>, engine: &AppEngine, tree: NodeTree) -> Result<Edit, String> {
    let parent = parent.ok_or("Surface Inner Warp settings are missing")?;
    let prev_sibling = engine.nodes.get(parent).and_then(|node| node.node_data().last_child);
    Ok(Edit::AddNodeTree {
        parent,
        prev_sibling,
        tree,
    })
}

fn warp_value(parameter: NodeId, value: ParamValue) -> Edit {
    Edit::SetParamsAtomic {
        values: vec![(parameter, value)],
        behaviour: ParameterEventBehaviour::Append,
    }
}

fn add_surface(
    engine: &mut AppEngine,
    screen: ScreenId,
    label: Option<String>,
    definition: SurfaceDefinition,
) -> Result<ScreenEditResult, String> {
    let (edit, result) = prepare_surface(engine, screen, label, definition)?;
    engine.edits.push(edit);
    Ok(result)
}

fn prepare_surface(
    engine: &AppEngine,
    screen: ScreenId,
    label: Option<String>,
    definition: SurfaceDefinition,
) -> Result<(Edit, ScreenEditResult), String> {
    let parent = screen_id(engine, screen)?;
    let surface = SurfaceNode::from_definition(labels::unique(engine, parent, label, "Surface", &[])?, definition);
    let reference = SurfaceReference {
        screen,
        surface: SurfaceId(surface.node_data().meta.uuid),
    };
    let edit = Edit::AddUserItemTree {
        parent,
        prev_sibling: engine.nodes.get(parent).and_then(|node| node.node_data().last_child),
        tree: NodeTree::new(surface),
    };
    Ok((edit, ScreenEditResult::SurfaceCreated { reference }))
}

fn import_media(
    engine: &mut AppEngine,
    screen: ScreenId,
    point: Point,
    surface: Option<SurfaceId>,
    media: crate::media::importing::ImportedMedia,
) -> Result<ScreenEditResult, String> {
    let target = match surface {
        Some(surface) => Some(surface),
        None => super::editor::hit_test(engine, screen, point)?,
    };
    let parent = crate::media::authoring::manager(engine)?;
    let (tree, source) = media.tree(engine, Some(parent))?;
    let (edit, result) = prepare_source_drop(engine, screen, target, source)?;
    append(engine, parent, tree);
    engine.edits.push(edit);
    crate::media::authoring::notify_changed(engine)?;
    Ok(result)
}

fn prepare_source_drop(
    engine: &AppEngine,
    screen: ScreenId,
    surface: Option<SurfaceId>,
    source: crate::media::protocol::ChannelReference,
) -> Result<(Edit, ScreenEditResult), String> {
    let Some(surface) = surface else {
        return prepare_surface(
            engine,
            screen,
            None,
            SurfaceDefinition {
                source: Some(source),
                ..Default::default()
            },
        );
    };
    let reference = SurfaceReference { screen, surface };
    let node = surface_id(engine, reference)?;
    let Some(AppNode::Surface(current)) = engine.nodes.get(node) else {
        unreachable!()
    };
    let mut definition = current.definition();
    definition.source = Some(source);
    let snapshot = current.snapshot(engine, reference, definition);
    let edit = Edit::SetParamsAtomic {
        values: current.source_parameter_values(Some(source)).into(),
        behaviour: ParameterEventBehaviour::Append,
    };
    Ok((edit, ScreenEditResult::SurfaceChanged { snapshot }))
}

fn reorder(engine: &mut AppEngine, node: NodeId, parent: NodeId, previous: Option<NodeId>) -> Result<(), String> {
    if previous == Some(node) {
        return Err("item cannot follow itself".into());
    }
    engine.edits.push(Edit::MoveNode {
        node,
        new_parent: parent,
        new_prev_sibling: previous,
    });
    Ok(())
}

pub fn inspect(engine: &AppEngine) -> Result<ScreenManagerSnapshot, String> {
    let manager = manager(engine)?;
    let mut child = engine.nodes.get(manager).and_then(|node| node.node_data().first_child);
    let mut screens = Vec::new();
    while let Some(id) = child {
        let node = engine.nodes.get(id).ok_or("missing manager child")?;
        if let AppNode::Screen(screen) = node {
            let owner = ScreenId(screen.node_data().meta.uuid);
            let mut surface = screen.node_data().first_child;
            let mut surfaces = Vec::new();
            while let Some(id) = surface {
                let child = engine.nodes.get(id).ok_or("missing Screen child")?;
                surface = child.node_data().next_sibling;
                if crate::parameters::is_parameter_folder(child) {
                    continue;
                }
                if matches!(child, AppNode::Mask(_) | AppNode::NdiAudioRoute(_)) {
                    continue;
                }
                let AppNode::Surface(node) = child else {
                    return Err("Screen children must be Surfaces".into());
                };
                surfaces.push(node.snapshot(
                    engine,
                    SurfaceReference {
                        screen: owner,
                        surface: SurfaceId(node.node_data().meta.uuid),
                    },
                    node.definition(),
                ));
            }
            screens.push(ScreenSnapshot {
                id: owner,
                label: screen.node_data().meta.label.clone(),
                definition: screen.definition(engine),
                surfaces,
            });
        }
        child = node.node_data().next_sibling;
    }
    Ok(ScreenManagerSnapshot { screens })
}

pub fn validate_project(engine: &AppEngine) -> Result<(), String> {
    let manager = manager(engine)?;
    let mut senders = std::collections::HashSet::new();
    for (_, node) in engine.nodes.iter() {
        match node {
            AppNode::ScreenManager(node) => {
                if node.node_data().parent != Some(engine.root) {
                    return Err("Screens must be a root child".into());
                }
            }
            AppNode::Screen(node) => {
                if node.node_data().parent != Some(manager) {
                    return Err("Screen is outside its manager".into());
                }
                let definition = node.definition(engine);
                definition.validate()?;
                if definition.enabled
                    && let Some(sender) = definition
                        .target
                        .as_ref()
                        .and_then(|target| target.sender_identity(&node.node_data().meta.label))
                    && !senders.insert(sender)
                {
                    return Err("enabled Screens must have distinct sender names within each protocol".into());
                }
                let mut child = node.node_data().first_child;
                while let Some(id) = child {
                    let node = engine.nodes.get(id).ok_or("missing Screen child")?;
                    child = node.node_data().next_sibling;
                    if crate::parameters::is_parameter_folder(node) {
                        continue;
                    }
                    if !matches!(node, AppNode::Surface(_) | AppNode::Mask(_) | AppNode::NdiAudioRoute(_)) {
                        return Err("Screen children must be Surfaces, Masks or NDI audio routes".into());
                    }
                }
            }
            AppNode::Surface(node) => {
                node.definition().validate()?;
                node.inner_warp(engine).validate()?;
                let parent = node.node_data().parent.and_then(|id| engine.nodes.get(id));
                if !matches!(parent, Some(AppNode::Screen(_))) {
                    return Err("Surface owner is not a Screen".into());
                }
                // A deleted or disconnected source remains an authored reference, so Undo/relink
                // can restore it. Resolution observes availability without mutating the project.
            }
            AppNode::Mask(_) | AppNode::MaskPoint(_) => super::mask_node::validate_owner(engine, node)?,
            _ => {}
        }
    }
    Ok(())
}
