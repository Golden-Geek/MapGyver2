//! MapGyver's media and audio layers. Timing and transport are shared Golden document nodes.
pub(crate) mod animation;
#[cfg(feature = "video-files")]
pub(crate) mod audio;
pub(crate) mod audio_clip;
mod block_layers;
pub(crate) mod preset_track;
#[cfg(feature = "video-files")]
mod video_lengths;
pub(super) mod waveforms;
#[cfg(feature = "video-files")]
pub(crate) use video_lengths::settle_video_lengths;
pub(super) mod instances;
pub(crate) mod outputs;
pub(super) mod positioning;
use super::protocol::{ChannelId, ChannelReference, MediaEditResult, MediaId, MediaKind};
use crate::app::{AppEngine, AppNode};
use audio_clip::{AUDIO_BLOCK, AUDIO_LAYER};
use golden_core::{
    edit::NodeTree,
    node,
    node::{
        Node, NodeId, NodeReference, NodeUserPermissions, NodeUuid, ParameterValidationContext, UserContainerRules,
        UserCreatableItem,
    },
    parameter::{Enum, ParamValue, ReferenceTargetKind},
};
use golden_timeline::nodes::{BlockNode, GENERIC_LAYERS, LAYER_KIND, LayerFactory, SequenceNode};
pub use positioning::PositioningNode;
pub(super) use positioning::set as set_positioning;
use std::sync::OnceLock;

pub const MEDIA_LAYER: &str = "mapgyver.sequence.media_layer";
pub const MEDIA_BLOCK: &str = "mapgyver.sequence.media_block";

const FILE_AUDIO: LayerFactory = LayerFactory {
    node_type: AUDIO_LAYER,
    label: "Audio Layer",
    create: || Box::new(audio_clip::AudioLayerNode::new()),
};
pub(super) const EXTENSION_TIMELINE_LAYERS: &[LayerFactory] = &[FILE_AUDIO];

fn editable() -> NodeUserPermissions {
    NodeUserPermissions {
        can_edit_name: true,
        can_edit_color: true,
        can_remove_and_duplicate: true,
        ..Default::default()
    }
}

pub(crate) fn timeline() -> SequenceNode {
    static LAYERS: OnceLock<Vec<LayerFactory>> = OnceLock::new();
    SequenceNode::with_layers(LAYERS.get_or_init(|| {
        GENERIC_LAYERS
            .iter()
            .map(|layer| match layer.node_type {
                "golden.timeline.video" => LayerFactory {
                    node_type: MEDIA_LAYER,
                    label: "Media Layer",
                    create: || Box::new(MediaLayerNode::new()),
                },
                "golden.timeline.audio" => FILE_AUDIO,
                _ => *layer,
            })
            .chain([LayerFactory {
                node_type: preset_track::LAYER,
                label: "Preset Layer",
                create: || Box::new(preset_track::PresetLayerNode::new()),
            }])
            .collect()
    }))
    .with_companion_layers(EXTENSION_TIMELINE_LAYERS)
}

#[node("mapgyver.sequence.media_layer", label = "Media Layer", user_permissions = editable())]
#[children(
    seek_policy: Enum = "Live" (label = "Seek Behavior", enum_options = crate::parameters::enum_options(&["Live","OnCommit","OnPlayback"]), constraint_policy = "reject");
    expose_channel: bool = false (label = "Expose Channel");
    node channel_output: super::ChannelNode = (outputs::channel()) (label = "Output", can_be_disabled = false);
    node positioning: PositioningNode = PositioningNode::new() (label = "Positioning", can_be_disabled = false);
)]
pub struct MediaLayerNode {}
#[node("mapgyver.sequence.media_layer", from_struct)]
impl Node for MediaLayerNode {
    fn user_item_kind(&self) -> &str {
        LAYER_KIND
    }
    fn user_container_rules(&self) -> Option<UserContainerRules> {
        Some(UserContainerRules::new(&[MEDIA_BLOCK]))
    }
    fn user_creatable_items(&self) -> Vec<UserCreatableItem> {
        vec![UserCreatableItem::new(MEDIA_BLOCK, MEDIA_BLOCK, "Media Block")]
    }
    fn create_user_item(&self, kind: &str) -> Option<Box<dyn Node>> {
        (kind == MEDIA_BLOCK).then(|| Box::new(MediaBlockNode::new()) as Box<dyn Node>)
    }
    fn create_user_item_tree(&self, kind: &str) -> Option<NodeTree> {
        (kind == MEDIA_BLOCK).then(|| {
            NodeTree::new(MediaBlockNode::new()).with_child(NodeTree::new(super::ReferenceNode::new()).as_user_item())
        })
    }
}

#[node("mapgyver.sequence.media_block", label = "Media Block", user_permissions = editable())]
#[children(
    folder(parameters, label = "Parameters", short_name = "parameters", can_be_disabled = false) {
    node timing: BlockNode = (block_layers::create_timing()) (label = "Block Timing");
    node positioning: PositioningNode = PositioningNode::new() (label = "Positioning", can_be_disabled = false);
    opacity: f64 = 1.0 [0.0..1.0] (label = "Opacity", description = "Clip opacity before timing fades.");
    output: NodeReference = NodeReference::empty() (label = "Output", show_in_nested_inspector = false, show_in_inspector_content = false, reference_target_kind = ReferenceTargetKind::AnyNode, reference_allowed_node_types = vec!["mapgyver.media.channel".into(), super::reference::OUTPUT_TYPE.into()]);
    fit_imported_video: bool = false (label = "Pending Video Fit", show_in_nested_inspector = false, show_in_inspector_content = false);
    }
)]
pub struct MediaBlockNode {
    #[cfg_attr(not(feature = "video-files"), allow(dead_code))]
    #[state(default = None)]
    length_registration: Option<std::sync::Arc<()>>,
}
#[node("mapgyver.sequence.media_block", from_struct)]
impl Node for MediaBlockNode {
    fn project_migrate_children<'a>(
        &self,
        children: &'a [golden_core::engine::ProjectNodeRecord],
    ) -> Result<std::borrow::Cow<'a, [golden_core::engine::ProjectNodeRecord]>, String> {
        positioning::migrate_block(children)
    }
    #[cfg(feature = "video-files")]
    fn on_node_ready(
        &mut self,
        ctx: &mut golden_core::process_ctx::ProcessCtx,
        _: golden_core::node::NodeCreationContext,
    ) {
        self.register_length_work(ctx);
    }
    #[cfg(feature = "video-files")]
    fn destroy(&mut self, _: &mut golden_core::process_ctx::ProcessCtx) {
        self.length_registration = None;
    }
    #[cfg(feature = "video-files")]
    fn on_structure_changed(&mut self, ctx: &mut golden_core::process_ctx::ProcessCtx) {
        if self.length_registration.is_some() {
            self.register_length_work(ctx);
        }
    }
    fn parameter_companion_changes(
        &self,
        change: &ParameterValidationContext<'_>,
    ) -> Result<Vec<(NodeId, ParamValue)>, String> {
        if self.fit_imported_video.get()
            && !matches!(
                change.proposed_value(self.fit_imported_video.id()),
                Some(ParamValue::Bool(false))
            )
            && change.node(change.parameter).is_some_and(|node| {
                node.node_data().parent == self.timing.current_id() && node.node_data().meta.decl_id.0 == "length_ms"
            })
        {
            return Ok(vec![(self.fit_imported_video.id(), ParamValue::Bool(false))]);
        }
        Ok(Vec::new())
    }
    fn user_container_rules(&self) -> Option<UserContainerRules> {
        Some(UserContainerRules::new(&[
            "mapgyver.media",
            super::reference::NODE_TYPE,
            animation::LANE,
        ]))
    }
    fn normalize_parameter_change(
        &self,
        change: &ParameterValidationContext<'_>,
    ) -> Result<Option<ParamValue>, String> {
        let ParamValue::Float(_) = *change.value else {
            return Ok(None);
        };
        let Some(_) = self.timing.current_id().filter(|id| {
            change
                .node(change.parameter)
                .is_some_and(|node| node.node_data().parent == Some(*id))
        }) else {
            return Ok(None);
        };
        let name = &change.node(change.parameter).unwrap().node_data().meta.decl_id.0;
        if !matches!(name.as_str(), "length_ms" | "offset_ms") {
            return Ok(None);
        }
        let Some(source) = self.validation_source(change) else {
            return Ok(None);
        };
        let Some(duration) = duration_from_node(
            change.resolve(source.media.0).and_then(|id| change.node(id)),
            source.channel,
            |id| change.node(id),
        ) else {
            return Ok(None);
        };
        Ok(block_layers::normalize_timing(
            self.node_data().parent,
            self.timing.current_id(),
            Some(duration),
            change,
        ))
    }
    fn validate_parameter_change(&self, change: &ParameterValidationContext<'_>) -> Result<(), String> {
        if change.parameter == self.output.id()
            && let ParamValue::Reference(output) = change.value
            && !output.uuid.0.is_nil()
        {
            let mut next = self.node_data().first_child;
            while let Some(id) = next {
                let child = change.node(id).ok_or("missing block child")?;
                next = child.node_data().next_sibling;
                if matches!(child.get_type(), "mapgyver.media" | "mapgyver.media.reference") {
                    return crate::parameters::reference_cycle::validate_output(
                        change,
                        child.node_data().meta.uuid,
                        output.uuid,
                    );
                }
            }
            return Err("select block media before choosing its output".into());
        }
        Ok(())
    }
}
impl MediaBlockNode {
    #[cfg(feature = "video-files")]
    fn register_length_work(&mut self, ctx: &mut golden_core::process_ctx::ProcessCtx) {
        let lifetime =
            std::sync::Arc::downgrade(self.length_registration.get_or_insert_with(|| std::sync::Arc::new(())));
        let block = self.node_data().meta.uuid;
        ctx.register_ancestor_runtime(self.id(), move |owner| {
            let Some(manager) = owner.as_any().downcast_ref::<super::MediaManagerNode>() else {
                return Ok(false);
            };
            manager.videos.register_sequence_block(block, lifetime.clone());
            Ok(true)
        });
    }

    fn fit_on_import(&mut self, video: bool) {
        self.fit_imported_video = golden_core::node::ParameterHandle::new(video);
    }
    fn validation_source(&self, change: &ParameterValidationContext<'_>) -> Option<ChannelReference> {
        let mut next = self.node_data().first_child;
        let output = self.output.get_ref().uuid;
        while let Some(id) = next {
            let node = change.node(id)?;
            next = node.node_data().next_sibling;
            let source = if let Some(reference) = node.as_any().downcast_ref::<super::ReferenceNode>() {
                reference.source_for_validation(change).ok().flatten()?
            } else if node.as_any().is::<super::MediaNode>() {
                let media = node.node_data().meta.uuid;
                let output = if output.0.is_nil() {
                    super::targeting::first_output(change, media).ok().flatten()?
                } else {
                    output
                };
                return Some(ChannelReference {
                    media: MediaId(media),
                    channel: ChannelId(output),
                });
            } else {
                continue;
            };
            let mut reference = source;
            let mut seen = std::collections::HashSet::new();
            while seen.insert(reference.media) {
                let node = change.node(change.resolve(reference.media.0)?)?;
                let Some(next) = node.as_any().downcast_ref::<super::ReferenceNode>() else {
                    return Some(reference);
                };
                reference = next.source_for_validation(change).ok().flatten()?;
            }
            return None;
        }
        None
    }

    pub(super) fn timing(&self, engine: &AppEngine) -> Result<golden_timeline::Block, String> {
        let Some(AppNode::SequenceBlock(timing)) = self.timing.current_id().and_then(|id| engine.nodes.get(id)) else {
            return Err("Media Block has no Timing".into());
        };
        let mut block = timing.block();
        block.id = self.node_data().meta.uuid.0;
        Ok(block_layers::bound(block, self.source_duration(engine)?.1))
    }
    pub(super) fn content(&self, engine: &AppEngine) -> Result<Option<NodeId>, String> {
        let mut source = None;
        for id in crate::parameters::domain_children(engine, self.id())? {
            if self.timing.current_id() == Some(id) {
                continue;
            }
            if matches!(engine.nodes.get(id), Some(AppNode::SequenceAnimationLane(_))) {
                continue;
            }
            if !matches!(
                engine.nodes.get(id),
                Some(AppNode::Media(_) | AppNode::ReferenceMedia(_))
            ) || source.replace(id).is_some()
            {
                return Err("a Media Block owns at most one media source".into());
            }
        }
        Ok(source)
    }
    pub(super) fn selection(&self, engine: &AppEngine) -> Result<Option<super::MediaSource>, String> {
        let output = self.output.get_ref().uuid;
        Ok(self.content(engine)?.map(|id| super::MediaSource {
            media: MediaId(engine.nodes.get(id).unwrap().node_data().meta.uuid),
            channel: (!output.0.is_nil()).then_some(ChannelId(output)),
        }))
    }
    fn source_duration(
        &self,
        engine: &AppEngine,
    ) -> Result<(Option<(ChannelReference, MediaKind)>, Option<f64>), String> {
        let Some(source) = self
            .selection(engine)?
            .and_then(|s| s.output(engine).transpose())
            .transpose()?
        else {
            return Ok((None, None));
        };
        let reference = super::reference::Resolver::new(engine).canonical(source)?;
        let owner = engine
            .node_id_by_uuid(reference.media.0)
            .and_then(|id| engine.nodes.get(id));
        let source = owner.map(|node| node as &dyn Node);
        let duration = duration_from_node(source, reference.channel, |id| {
            engine.nodes.get(id).map(|node| node as &dyn Node)
        });
        let source = match owner {
            Some(AppNode::Media(media)) => Some((reference, media.kind())),
            _ => None,
        };
        Ok((source, duration))
    }
    pub(crate) fn output_parameter(&self) -> NodeId {
        self.output.id()
    }
}

pub(super) fn set_block_timing(
    engine: &mut AppEngine,
    block: NodeUuid,
    timing_changes: [(&str, Option<f64>); 5],
    duration_extension: Option<(NodeId, f64)>,
) -> Result<MediaEditResult, String> {
    let timing = engine
        .node_id_by_uuid(block)
        .and_then(|id| block_layers::timing_id(engine, id))
        .and_then(|id| engine.nodes.get(id))
        .ok_or("Block Timing is missing")?;
    let mut child = timing.node_data().first_child;
    let mut values = Vec::new();
    while let Some(id) = child {
        let node = engine.nodes.get(id).ok_or("Block Timing parameter is missing")?;
        let metadata = node.node_data();
        if let Some((_, Some(value))) = timing_changes.iter().find(|(name, _)| *name == metadata.meta.decl_id.0) {
            values.push((id, ParamValue::Float(*value)));
        }
        child = metadata.next_sibling;
    }
    values.extend(duration_extension.map(|(id, end)| (id, ParamValue::Float(end))));
    if !values.is_empty() {
        // A left trim changes source offset and length together, so source validation sees both.
        engine.edits.push(golden_core::edit::Edit::SetParamsAtomic {
            values,
            behaviour: golden_core::parameter::ParameterEventBehaviour::Append,
        });
    }
    Ok(MediaEditResult::Changed)
}

fn duration_from_node<'a>(
    node: Option<&dyn Node>,
    channel: ChannelId,
    lookup: impl Fn(NodeId) -> Option<&'a dyn Node>,
) -> Option<f64> {
    let media = node?.as_any().downcast_ref::<super::MediaNode>()?;
    match media.kind() {
        MediaKind::Video => media.video_control()?.sequence_duration_ms(channel),
        MediaKind::Sequence => {
            let mut child = media.node_data().first_child;
            while let Some(id) = child {
                let node = lookup(id)?;
                if let Some(sequence) = node.as_any().downcast_ref::<SequenceNode>() {
                    let score = sequence.compile(Vec::new()).ok()?;
                    return (!score.looping).then(|| score.duration() as f64 / 1e6);
                }
                child = node.node_data().next_sibling;
            }
            None
        }
        _ => None,
    }
}

pub(super) fn inspect_block(engine: &AppEngine, id: NodeUuid) -> Result<super::protocol::MediaEditResult, String> {
    let (source, duration_ms) = match engine.node_id_by_uuid(id).and_then(|id| engine.nodes.get(id)) {
        Some(AppNode::SequenceMediaBlock(block)) => block.source_duration(engine)?,
        Some(AppNode::SequenceAudioBlock(block)) => (None, block.duration_ms(engine)),
        _ => (None, None),
    };
    let thumbnail_revision = source.and_then(|(reference, kind)| {
        let AppNode::Media(media) = engine.nodes.get(engine.node_id_by_uuid(reference.media.0)?)? else {
            return None;
        };
        if kind == MediaKind::Video {
            #[cfg(feature = "video-files")]
            return media.video_control()?.thumbnail_revision(reference.channel);
            #[cfg(not(feature = "video-files"))]
            return None;
        }
        let AppNode::MediaChannel(channel) = engine.nodes.get(engine.node_id_by_uuid(reference.channel.0)?)? else {
            return None;
        };
        Some(format!("{}.{}", media.preview_revision(), channel.preview_revision()))
    });
    Ok(super::protocol::MediaEditResult::SequenceBlock {
        video: source
            .filter(|(_, kind)| *kind == MediaKind::Video)
            .map(|(reference, _)| reference),
        duration_ms,
        preview: source.map(|(reference, _)| reference),
        preview_kind: source.map(|(_, kind)| kind),
        thumbnail_revision,
    })
}

/// Visit in Outliner order, descending only through the Sequence, groups and visual layers.
/// A block's owned media can itself contain an independent timeline.
pub(crate) fn visit_blocks<'a>(
    owner: NodeId,
    lookup: impl Fn(NodeId) -> Option<&'a dyn Node>,
    enabled_only: bool,
    budget: &mut usize,
    mut visit: impl FnMut(NodeId, &'a MediaBlockNode) -> Result<(), String>,
) -> Result<bool, String> {
    visit_block_nodes(
        owner,
        lookup,
        |node| !enabled_only || node.node_data().effective_enabled,
        false,
        budget,
        |layer, node| {
            let block = node
                .as_any()
                .downcast_ref::<MediaBlockNode>()
                .ok_or("invalid Media Block")?;
            visit(layer, block)
        },
    )
}

fn visit_block_nodes<'a>(
    owner: NodeId,
    lookup: impl Fn(NodeId) -> Option<&'a dyn Node>,
    enabled: impl Fn(&dyn Node) -> bool,
    include_audio: bool,
    budget: &mut usize,
    mut visit: impl FnMut(NodeId, &'a dyn Node) -> Result<(), String>,
) -> Result<bool, String> {
    let mut pending = Vec::new();
    if let Some(first) = lookup(owner).and_then(|node| node.node_data().first_child) {
        pending.push(first);
    }
    while let Some(id) = pending.pop() {
        let node = lookup(id).ok_or("missing timeline child")?;
        if let Some(next) = node.node_data().next_sibling {
            pending.push(next);
        }
        if !enabled(node) {
            continue;
        }
        let kind = node.get_type();
        match kind {
            "golden.timeline.sequence" | "golden.timeline.group" | MEDIA_LAYER | AUDIO_LAYER
                if kind != AUDIO_LAYER || include_audio =>
            {
                if *budget == 0 {
                    return Ok(false);
                }
                *budget -= 1;
                if let Some(first) = node.node_data().first_child {
                    pending.push(first);
                }
            }
            MEDIA_BLOCK | AUDIO_BLOCK if kind != AUDIO_BLOCK || include_audio => {
                if *budget == 0 {
                    return Ok(false);
                }
                *budget -= 1;
                visit(node.node_data().parent.ok_or("missing block layer")?, node)?;
            }
            _ => {}
        }
    }
    Ok(true)
}

pub(super) fn sources(engine: &AppEngine, owner: NodeId) -> Result<Vec<super::protocol::ChannelReference>, String> {
    let mut result = Vec::new();
    let mut budget = usize::MAX;
    visit_blocks(
        owner,
        |id| engine.nodes.get(id).map(|node| node as &dyn Node),
        false,
        &mut budget,
        |_, block| {
            if let Some(selection) = block.selection(engine)?
                && let Some(source) = selection.output(engine)?
            {
                result.push(source);
            }
            Ok(())
        },
    )?;
    Ok(result)
}

pub(crate) fn sequence_node(engine: &AppEngine, owner: NodeId) -> Result<&SequenceNode, String> {
    crate::parameters::domain_children(engine, owner)?
        .into_iter()
        .find_map(|id| match engine.nodes.get(id)? {
            AppNode::Sequence(node) => Some(node.as_ref()),
            _ => None,
        })
        .ok_or_else(|| "Sequence media has no timeline".into())
}

pub(crate) fn export_duration(
    engine: &AppEngine,
    reference: ChannelReference,
) -> Result<Option<std::time::Duration>, String> {
    let reference = super::reference::Resolver::new(engine).canonical(reference)?;
    let AppNode::Media(media) = engine
        .node_id_by_uuid(reference.media.0)
        .and_then(|id| engine.nodes.get(id))
        .filter(|node| node.node_data().effective_enabled)
        .ok_or("Choose an enabled media source")?
    else {
        return Err("Choose a media output with an assigned source".into());
    };
    match media.kind() {
        MediaKind::Sequence | MediaKind::Extension => Ok(sequence_node(engine, media.id())
            .ok()
            .filter(|node| node.node_data().effective_enabled)
            .map(|node| node.compile(Vec::new()))
            .transpose()?
            .map(|score| std::time::Duration::from_nanos(score.duration()))),
        MediaKind::Video if cfg!(feature = "video-files") => Ok(media
            .video_control()
            .and_then(|control| control.sequence_duration_ms(reference.channel))
            .filter(|&millis| millis > 0.0)
            .map(|millis| std::time::Duration::from_secs_f64(millis / 1000.0))),
        MediaKind::Composition
        | MediaKind::Picture
        | MediaKind::Shader
        | MediaKind::SolidColor
        | MediaKind::Text
        | MediaKind::ParticleSystem => Ok(None),
        _ => Err("This source requires Realtime recording".into()),
    }
}

pub(super) fn spatial_output(engine: &AppEngine, id: NodeId) -> Option<ChannelReference> {
    let AppNode::Media(node) = engine.nodes.get(id)? else {
        return None;
    };
    if node.kind() != MediaKind::Sequence {
        return None;
    }
    let media = MediaId(node.node_data().meta.uuid);
    let channel = super::reference::Resolver::new(engine).channels(media).ok()?.next()?;
    Some(ChannelReference {
        media,
        channel: ChannelId(channel.node_data().meta.uuid),
    })
}

#[derive(Default)]
pub(super) struct VisualInstances {
    pub instances: Vec<super::composition::protocol::InstanceDefinition>,
    pub placements: Vec<positioning::Placement>,
    #[cfg(feature = "video-files")]
    pub video_warmup: Option<instances::VideoWarmup>,
}

fn placement(
    engine: &AppEngine,
    id: Option<NodeId>,
    canvas: golden_video::Extent2D,
    values: &animation::Samples,
) -> Result<positioning::Placement, String> {
    match id.and_then(|id| engine.nodes.get(id)) {
        Some(AppNode::SequencePositioning(node)) => node.placement_with_samples(engine, canvas, values),
        _ => Ok(positioning::Placement::automatic(canvas)),
    }
}

/// Nested instances have their own time origin. Reading the child transport
/// here would make two parent blocks fight over one shared playhead.
pub(super) fn sample_position(
    timeline: &SequenceNode,
    parent: Option<u64>,
    observed: std::time::Instant,
) -> Result<u64, String> {
    let position = if let Some(position) = parent {
        bound_position(timeline, position)?
    } else {
        match timeline.playback_cursor() {
            Some(mut cursor) => cursor.sample_at(observed).map_err(|error| error.to_string())?,
            None => timeline.position_ns(),
        }
    };
    Ok(timeline.frame_position_ns(position))
}

pub(super) fn bound_position(timeline: &SequenceNode, position: u64) -> Result<u64, String> {
    let score = timeline.compile(Vec::new())?;
    Ok(if score.looping {
        position % score.duration()
    } else {
        position.min(score.duration())
    })
}

pub(super) fn capture(
    engine: &AppEngine,
    owner: NodeId,
    row: Option<NodeId>,
    canvas: golden_video::Extent2D,
    parent: Option<instances::BlockTime>,
    instances: &mut instances::PlaybackChannels,
    budget: &mut usize,
    guards: &mut Vec<golden_io::RevisionGuard>,
) -> Result<Option<VisualInstances>, String> {
    use super::composition::protocol::InstanceDefinition;
    let timeline = sequence_node(engine, owner)?;
    if let Some(AppNode::Media(media)) = engine.nodes.get(owner) {
        media.mark_sampled_timeline(engine, timeline.id());
    }
    let position = if let Some(export) = instances.export {
        bound_position(timeline, parent.map_or(export.position, |time| time.position))?
    } else {
        sample_position(timeline, parent.map(|time| time.position), instances.observed)?
    };
    let mut settings = instances.settings(parent).clone();
    if !preset_track::sample(engine, timeline.id(), position, budget, &mut settings)? {
        return Ok(None);
    }
    let mut layers = Vec::<(NodeId, Vec<golden_timeline::Block>)>::new();
    let mut selections = std::collections::HashMap::new();
    let admitted = visit_block_nodes(
        row.unwrap_or(owner),
        |id| engine.nodes.get(id).map(|node| node as &dyn Node),
        |node| settings.effective_enabled(engine, node),
        false,
        budget,
        |layer, node| {
            let Some(block) = node.as_any().downcast_ref::<MediaBlockNode>() else {
                return Err("invalid Media Block".into());
            };
            if layers.last().is_none_or(|(id, _)| *id != layer) {
                layers.push((layer, Vec::new()));
            }
            let timing = block.timing(engine)?;
            if let Some(selection) = block.selection(engine)? {
                selections.insert(
                    timing.id,
                    (selection, block.positioning.current_id(), block.id(), timing),
                );
                layers.last_mut().unwrap().1.push(timing);
            }
            Ok(())
        },
    )?;
    if !admitted {
        return Ok(None);
    }
    #[cfg(particle_gpu)]
    let live_clock = if instances.live {
        match parent {
            Some(time) => instances
                .live_block(time)
                .map(|clock| instances::LiveSequence::nested(timeline, clock))
                .transpose()?,
            None => instances::LiveSequence::playing(timeline),
        }
        .map(std::sync::Arc::new)
    } else {
        None
    };
    let mut active = VisualInstances {
        #[cfg(feature = "video-files")]
        video_warmup: {
            const VIDEO_PREROLL_NS: u64 = 500_000_000;
            let mut upcoming = layers
                .iter()
                .flat_map(|(_, blocks)| blocks)
                .filter_map(|block| {
                    let delay = block.start.checked_sub(position)?;
                    (delay <= VIDEO_PREROLL_NS).then_some((delay, block))
                })
                .collect::<Vec<_>>();
            upcoming.sort_by_key(|(delay, _)| *delay);
            upcoming.into_iter().find_map(|(delay, block)| {
                let (selection, ..) = selections[&block.id];
                let time = instances::BlockTime::new(parent, block.id, block.source_offset, 0);
                instances.warm_video(selection, time, delay, guards)
            })
        },
        instances: Vec::new(),
        placements: Vec::new(),
    };
    let mut samples = Vec::new();
    for (layer, blocks) in layers {
        let Some(AppNode::SequenceMediaLayer(node)) = engine.nodes.get(layer) else {
            continue;
        };
        let layer_placement = placement(engine, node.positioning.current_id(), canvas, &settings.values)?;
        let mut content = VisualInstances::default();
        golden_timeline::BlockLayer::new(blocks)?.sample(position, &mut samples);
        // Front-first within each layer, preserving front-first authored layer order.
        for sample in samples.iter().rev().filter(|sample| sample.opacity > 0.0) {
            let (selection, positioning, block, timing) = selections[&sample.id];
            if let Some(source) = selection.capture(engine, guards)? {
                let mut instance = InstanceDefinition::for_canvas(canvas);
                let elapsed = position - timing.start;
                let time = instances::BlockTime::new(parent, sample.id, sample.source_time, elapsed);
                let phase = elapsed as f64 / timing.length.max(1) as f64;
                let mut sampled = settings.clone();
                let values = &mut sampled.values;
                animation::samples(engine, block, phase, values, guards);
                let Some(AppNode::SequenceMediaBlock(node)) = engine.nodes.get(block) else {
                    continue;
                };
                let opacity = animation::read(values, &node.opacity);
                values.remove(&node.opacity.id());
                if opacity <= 0.0 {
                    continue;
                }
                content.placements.push(placement(engine, positioning, canvas, values)?);
                if let Some(positioning) = positioning {
                    values.retain(|id, _| {
                        engine.nodes.get(*id).and_then(|param| param.node_data().parent) != Some(positioning)
                    });
                }
                // A captured override and the pose must use the same local time.
                // Keep sampling such blocks in the authored capture until their
                // override tracks can also be evaluated on the render thread.
                #[cfg(particle_gpu)]
                if sampled.is_empty()
                    && let Some(clock) = &live_clock
                {
                    instances.set_live_block(time, clock.block(timing));
                }
                instances.set_settings(time, sampled);
                instance.source = Some(instances.source(source, time)?);
                instance.opacity = (sample.opacity * opacity) as f32;
                content.instances.push(instance);
            }
        }
        if content.instances.is_empty() {
            continue;
        }
        if layer_placement == positioning::Placement::automatic(canvas) {
            active.instances.extend(content.instances);
            active.placements.extend(content.placements);
        } else {
            let mut instance = InstanceDefinition::for_canvas(canvas);
            instance.source = Some(instances.layer(parent, node.node_data().meta.uuid, canvas, content));
            active.instances.push(instance);
            active.placements.push(layer_placement);
        }
    }
    Ok(Some(active))
}

pub(super) fn create_block(
    engine: &mut AppEngine,
    layer: NodeUuid,
    start_ms: f64,
    source: NodeTree,
) -> Result<super::protocol::MediaEditResult, String> {
    let layer = media_layer(engine, layer, start_ms)?;
    let media = MediaId(source.node.node_data().meta.uuid);
    let mut block = MediaBlockNode::new();
    block.fit_on_import(
        source
            .node
            .as_any()
            .downcast_ref::<super::MediaNode>()
            .is_some_and(|media| media.kind() == MediaKind::Video),
    );
    let label = source.node.node_data().meta.label.clone();
    block.node_data_mut().meta.label = crate::app::labels::unique(engine, layer, Some(label), "Media Block", &[])?;
    let block = attach_block(engine, layer, NodeTree::new(block).with_child(source.as_user_item()))?;
    set_block_start(engine, block, start_ms)?;
    Ok(super::protocol::MediaEditResult::SequenceBlockCreated { block, media })
}

pub(super) fn drop_file(
    engine: &mut AppEngine,
    layer: NodeUuid,
    path: golden_assets::AbsoluteAssetPath,
    start_ms: f64,
) -> Result<MediaEditResult, String> {
    if let Some(id) = engine.node_id_by_uuid(layer)
        && matches!(engine.nodes.get(id), Some(AppNode::SequenceFileAudioLayer(_)))
    {
        return audio_clip::create(engine, id, start_ms, path);
    }
    let source = super::importing::FileMedia::new(path)?.tree(engine, None)?.0;
    create_block(engine, layer, start_ms, source)
}

pub(super) fn replace_file(
    engine: &mut AppEngine,
    block: NodeUuid,
    path: golden_assets::AbsoluteAssetPath,
) -> Result<MediaEditResult, String> {
    if engine
        .node_id_by_uuid(block)
        .and_then(|id| engine.nodes.get(id))
        .is_some_and(|node| matches!(node, AppNode::SequenceAudioBlock(_)))
    {
        return audio_clip::replace(engine, block, path);
    }
    replace_video_file(engine, block, path)
}

pub(super) fn replace_video_file(
    engine: &mut AppEngine,
    block: NodeUuid,
    path: golden_assets::AbsoluteAssetPath,
) -> Result<MediaEditResult, String> {
    use golden_core::{edit::Edit, parameter::ParameterEventBehaviour};
    let Some(AppNode::SequenceMediaBlock(block)) = engine.node_id_by_uuid(block).and_then(|id| engine.nodes.get(id))
    else {
        return Err("Sequence media block is missing".into());
    };
    let (Some((reference, MediaKind::Video)), _) = block.source_duration(engine)? else {
        return Err("A Video block is required to replace its file".into());
    };
    let source = block.content(engine)?.ok_or("Video source is missing")?;
    let file = super::importing::FileMedia::video(path.clone())?;
    if engine.node_id_by_uuid(reference.media.0) == Some(source) {
        // Keep the block's owned Video and its existing channel settings.
        super::video::authoring::file(engine, reference, path.as_str())?;
    } else {
        // A linked Video belongs to another node. Give this block its own file without
        // changing the library Video or any other block that references it.
        let (tree, _) = file.tree(engine, None)?;
        let parent = block.id();
        if !block.output.get_ref().uuid.0.is_nil() {
            engine.edits.push(Edit::SetParam {
                node: block.output.id(),
                value: ParamValue::Reference(NodeReference::empty()),
                behaviour: ParameterEventBehaviour::Append,
            });
        }
        engine.edits.push(Edit::RemoveNode { node: source });
        engine.edits.push(Edit::AddUserItemTree {
            parent,
            prev_sibling: None,
            tree,
        });
    }
    Ok(MediaEditResult::Changed)
}

fn media_layer(engine: &AppEngine, layer: NodeUuid, start_ms: f64) -> Result<NodeId, String> {
    validate_start(start_ms)?;
    let id = engine.node_id_by_uuid(layer).ok_or("missing Media Layer")?;
    matches!(engine.nodes.get(id), Some(AppNode::SequenceMediaLayer(_)))
        .then_some(id)
        .ok_or_else(|| "drop media on a Media Layer".into())
}

fn validate_start(start_ms: f64) -> Result<(), String> {
    if !start_ms.is_finite() || !(0.0..=9_000_000_000_000.0).contains(&start_ms) {
        return Err("invalid sequence block start time".into());
    }
    Ok(())
}

fn attach_block(engine: &mut AppEngine, layer: NodeId, tree: NodeTree) -> Result<NodeUuid, String> {
    let block = tree.node.node_data().meta.uuid;
    engine.edits.push(golden_core::edit::Edit::AddUserItemTree {
        parent: layer,
        prev_sibling: engine.nodes.get(layer).unwrap().node_data().last_child,
        tree,
    });
    engine
        .settle_edit_notifications(64)
        .map_err(|error| error.to_string())?;
    Ok(block)
}

fn set_block_start(engine: &mut AppEngine, block: NodeUuid, start_ms: f64) -> Result<(), String> {
    set_block_timing(
        engine,
        block,
        [
            ("start_ms", Some(start_ms)),
            ("length_ms", None),
            ("offset_ms", None),
            ("fade_in_ms", None),
            ("fade_out_ms", None),
        ],
        None,
    )?;
    Ok(())
}

pub(super) fn drop_source(
    engine: &mut AppEngine,
    layer: golden_core::node::NodeUuid,
    source: golden_core::node::NodeUuid,
    start_ms: f64,
    copy: bool,
) -> Result<(), String> {
    use golden_core::{app::ProjectNode, edit::Edit, engine::ProjectImportSpec, parameter::ParameterEventBehaviour};
    let layer = media_layer(engine, layer, start_ms)?;
    let mut parent = engine.nodes.get(layer).unwrap().node_data().parent;
    let owner = loop {
        match parent.and_then(|id| engine.nodes.get(id)) {
            Some(AppNode::SequenceGroup(group)) => parent = group.node_data().parent,
            Some(AppNode::Sequence(sequence)) => break sequence.node_data().parent.ok_or("missing Sequence Media")?,
            _ => return Err("Media Layer is outside a Sequence".into()),
        }
    };
    let selection = super::source_selection(engine, source)?;
    let owner = super::resolve_source_node(
        engine,
        engine
            .nodes
            .get(owner)
            .ok_or("missing Sequence Media")?
            .node_data()
            .meta
            .uuid,
    )?;
    if let Some(output) = selection.output(engine)? {
        super::dependencies::reject_cycle(engine, owner, &[output])?;
    }
    let source_id = engine
        .node_id_by_uuid(selection.media.0)
        .ok_or("missing source media")?;
    let label = engine.nodes.get(source_id).unwrap().node_data().meta.label.clone();
    let mut block = MediaBlockNode::new();
    let video = super::reference::Resolver::new(engine)
        .leaf(selection.media)?
        .and_then(|media| engine.node_id_by_uuid(media.0))
        .is_some_and(
            |id| matches!(engine.nodes.get(id), Some(AppNode::Media(media)) if media.kind() == MediaKind::Video),
        );
    block.fit_on_import(video);
    block.node_data_mut().meta.label = label;
    let mut tree = NodeTree::new(block);
    let project = if copy {
        let mut project = engine
            .capture_project_subtree_with(source_id, Node::project_encode_data)
            .map_err(|error| error.to_string())?;
        project
            .root
            .children
            .retain(|node| node.node_type != super::composition::PLACEMENT_TYPE);
        Some(project)
    } else {
        tree = tree.with_child(
            NodeTree::new(super::ReferenceNode::from_source("Reference".into(), Some(selection))).as_user_item(),
        );
        None
    };
    let uuid = attach_block(engine, layer, tree)?;
    let block_id = engine.node_id_by_uuid(uuid).ok_or("block creation did not settle")?;
    let Some(AppNode::SequenceMediaBlock(block)) = engine.nodes.get(block_id) else {
        return Err("missing Media Block".into());
    };
    let output_parameter = block.output_parameter();
    if let Some(project) = project {
        let imported = engine
            .import_project_subtrees_with(
                vec![ProjectImportSpec {
                    project,
                    initial_params: Vec::new(),
                }],
                block_id,
                None,
                AppNode::project_decode_node,
                |_, _| Ok(()),
            )
            .map_err(|error| error.to_string())?;
        if let Some(channel) = selection.channel {
            let channel = imported
                .identities
                .iter()
                .find(|entry| entry.source_uuid == channel.0)
                .ok_or("copied output missing")?
                .uuid;
            engine.edits.push(Edit::SetParam {
                node: output_parameter,
                value: ParamValue::Reference(NodeReference::new(channel)),
                behaviour: ParameterEventBehaviour::Append,
            });
        }
    }
    set_block_start(engine, uuid, start_ms)
}
