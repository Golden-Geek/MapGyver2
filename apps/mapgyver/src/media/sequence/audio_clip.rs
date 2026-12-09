//! A file-backed Sequence clip. Golden owns timing, curve keys and authored parameter edits.
use super::{block_layers, editable};
#[cfg(feature = "video-files")]
use crate::media::protocol::AssetLocator;
use crate::{
    app::{AppEngine, AppNode},
    audio::voice,
    media::parse_file,
};
#[cfg(feature = "video-files")]
use golden_audio::GainDb;
use golden_core::{
    edit::{Edit, NodeTree},
    node,
    node::{
        Node, NodeId, NodeUuid, ParameterHandle, ParameterValidationContext, UserContainerRules, UserCreatableItem,
        curve::{CurveNode, CurveRangeConstraint},
    },
    parameter::{Enum, File, ParamValue, ParameterEventBehaviour},
    process_ctx::ProcessCtx,
};
#[cfg(feature = "video-files")]
use golden_core::{
    engine::SubtreeRevision,
    events::Event,
    node::curve::{Curve, curve_from_snapshot},
};
use golden_timeline::nodes::{BlockNode, LAYER_KIND};
use std::sync::Arc;
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
};

pub const AUDIO_LAYER: &str = "mapgyver.sequence.audio_layer";
pub const AUDIO_BLOCK: &str = "mapgyver.sequence.audio_block";
pub(super) const ENVELOPE_RANGE: CurveRangeConstraint = CurveRangeConstraint {
    x_min: 0.0,
    x_max: 1.0,
    y_min: -1.0,
    y_max: 0.0,
};

#[node("mapgyver.sequence.audio_layer", label = "Audio Layer", user_permissions = editable())]
#[children(
    gain: f64 = 0.0 [-120.0..24.0] (label = "Gain", unit = "dB", constraint_policy = "reject");
)]
pub struct AudioLayerNode {}
#[node("mapgyver.sequence.audio_layer", from_struct)]
impl Node for AudioLayerNode {
    fn user_item_kind(&self) -> &str {
        LAYER_KIND
    }
    fn user_container_rules(&self) -> Option<UserContainerRules> {
        Some(UserContainerRules::new(&[AUDIO_BLOCK]))
    }
    fn user_creatable_items(&self) -> Vec<UserCreatableItem> {
        vec![UserCreatableItem::new(AUDIO_BLOCK, AUDIO_BLOCK, "Audio Block")]
    }
    fn create_user_item(&self, kind: &str) -> Option<Box<dyn Node>> {
        (kind == AUDIO_BLOCK).then(|| Box::new(AudioBlockNode::new()) as Box<dyn Node>)
    }
}
#[cfg(feature = "video-files")]
impl AudioLayerNode {
    pub(super) fn gain(&self) -> GainDb {
        GainDb::new(self.gain.get() as f32).unwrap_or_default()
    }
}

fn envelope() -> CurveNode {
    // Both of Golden's default keys clamp to zero attenuation (unity).
    CurveNode::new_with_label("Gain Envelope")
        .with_user_editable_range(false)
        .with_range_constraint(Some(ENVELOPE_RANGE))
}

#[node("mapgyver.sequence.audio_block", label = "Audio Block", user_permissions = editable())]
#[children(
    folder(parameters, label = "Parameters", short_name = "parameters", can_be_disabled = false) {
        node timing: BlockNode = (block_layers::create_timing()) (label = "Block Timing");
        file: File = File::default() (label = "Audio File", file_allowed_extensions =
            golden_audio::supported_audio_extensions().iter().map(|ext| (*ext).into()).collect());
        volume: f64 = 0.0 [-120.0..24.0] (label = "Volume", unit = "dB", constraint_policy = "reject");
        left: Enum = voice::LEFT (label = "Left output", enum_domain = golden_core::parameter::ParameterEnumDomainPolicy::Open,
            enum_options = voice::default_options(), constraint_policy = "reject");
        right: Enum = voice::RIGHT (label = "Right output", enum_domain = golden_core::parameter::ParameterEnumDomainPolicy::Open,
            enum_options = voice::default_options(), constraint_policy = "reject");
        node envelope: CurveNode = (envelope()) (label = "Gain Envelope", description = "Relative gain across the clip. Zero is unity and -1 is silence.");
    }
)]
pub struct AudioBlockNode {
    #[state(default = PathBuf::new())]
    root: PathBuf,
    #[state(default = Mutex::new(None))]
    probe: Mutex<Option<(PathBuf, Result<Option<f64>, String>)>>,
    #[state(default = None)]
    source_duration: Option<f64>,
    #[cfg_attr(not(feature = "video-files"), allow(dead_code))]
    #[state(default = golden_io::RevisionSource::default())]
    contents: golden_io::RevisionSource,
    #[cfg_attr(not(feature = "video-files"), allow(dead_code))]
    #[state(default = Arc::new(voice::Binding::default()))]
    options: Arc<voice::Binding>,
    #[cfg_attr(not(feature = "video-files"), allow(dead_code))]
    #[state(default = None)]
    compiled_envelope: Option<(
        golden_core::engine::SubtreeRevision,
        Arc<golden_core::node::curve::Curve>,
    )>,
}

#[node("mapgyver.sequence.audio_block", from_struct)]
impl Node for AudioBlockNode {
    fn needs_update(&self) -> bool {
        false
    }
    fn execution_rule(&self) -> golden_core::engine::NodeExecutionRule {
        golden_core::engine::NodeExecutionRule::passive()
    }
    fn on_node_ready(&mut self, ctx: &mut ProcessCtx, _: golden_core::node::NodeCreationContext) {
        self.refresh_source(ctx);
        #[cfg(feature = "video-files")]
        {
            self.refresh_envelope(ctx);
            self.options.watch_options(ctx.node_waker().ok());
            let id = self.node_data().meta.uuid.0;
            let options = Arc::downgrade(&self.options);
            ctx.register_ancestor_runtime(self.id(), move |owner| {
                let Some(manager) = owner.as_any().downcast_ref::<crate::media::MediaManagerNode>() else {
                    return Ok(false);
                };
                manager.matrix_audio.register_options(id, options.clone());
                Ok(true)
            });
        }
    }
    #[cfg(feature = "video-files")]
    fn child_event_interest_depth(&self, _: &Event) -> u32 {
        // Parameters / Gain Envelope / Key / Easing / Parameter.
        5
    }
    #[cfg(feature = "video-files")]
    fn on_inbox(&mut self, ctx: &mut ProcessCtx) {
        self.dispatch_inbox(ctx);
        self.refresh_envelope(ctx);
    }
    #[cfg(feature = "video-files")]
    fn worker_wake_requires_tree_snapshot(&self) -> bool {
        true
    }
    #[cfg(feature = "video-files")]
    fn on_worker_wake(&mut self, ctx: &mut ProcessCtx) {
        voice::refresh_route_parameters(self.id(), &self.options, &[&self.left, &self.right], ctx);
    }
    fn worker_wake_when_disabled(&self) -> bool {
        true
    }
    fn on_param_change(&mut self, ctx: &mut ProcessCtx, parameter: NodeId, _: ParamValue) {
        if parameter == self.file.id() {
            self.refresh_source(ctx);
            #[cfg(feature = "video-files")]
            self.contents.advance();
        }
        #[cfg(feature = "video-files")]
        if [self.left.id(), self.right.id()].contains(&parameter) {
            voice::refresh_route_parameters(self.id(), &self.options, &[&self.left, &self.right], ctx);
        }
    }
    #[cfg(feature = "video-files")]
    fn on_effective_enabled_changed(&mut self, _: &mut ProcessCtx, enabled: bool) {
        if !enabled {
            self.contents.advance();
        }
    }
    fn engine_validate_project_candidate(&self) -> Result<(), String> {
        parse_file(self.file.get_ref().as_str())?;
        voice::parse_route(self.left.get_ref().as_str())?;
        voice::parse_route(self.right.get_ref().as_str())?;
        Ok(())
    }
    fn validate_parameter_change(&self, change: &ParameterValidationContext<'_>) -> Result<(), String> {
        if change.parameter == self.file.id()
            && let ParamValue::File(path) = change.value
        {
            parse_file(path)?;
        }
        if [self.left.id(), self.right.id()].contains(&change.parameter)
            && let ParamValue::Enum(choice) = change.value
        {
            voice::parse_route(choice)?;
        }
        Ok(())
    }
    fn parameter_companion_changes(
        &self,
        change: &ParameterValidationContext<'_>,
    ) -> Result<Vec<(NodeId, ParamValue)>, String> {
        let ParamValue::File(path) = change.value else {
            return Ok(Vec::new());
        };
        if change.parameter != self.file.id() || path == self.file.get_ref().as_str() {
            return Ok(Vec::new());
        }
        let Some(duration) = self.duration_for(path, &self.root).ok().flatten() else {
            return Ok(Vec::new());
        };
        let Some(timing) = self.timing_id() else {
            return Ok(Vec::new());
        };
        let lookup = |id| change.node(id);
        let Some(sequence) = self
            .node_data()
            .parent
            .and_then(|id| block_layers::sequence(id, lookup))
        else {
            return Ok(Vec::new());
        };
        let field = |key| -> Option<_> {
            let id = block_layers::field(timing, key, lookup)?;
            let ParamValue::Float(value) = change.parameter_value(id)? else {
                return None;
            };
            Some((id, value))
        };
        let (Some((offset_id, offset)), Some((length_id, length))) = (field("offset_ms"), field("length_ms")) else {
            return Ok(Vec::new());
        };
        let (next_offset, max_length) = block_layers::fit_source(duration, offset, f64::from(sequence.fps()));
        Ok([
            (offset_id, offset, next_offset),
            (length_id, length, length.min(max_length)),
        ]
        .into_iter()
        .filter(|(id, before, after)| !change.is_proposed(*id) && before != after)
        .map(|(id, _, value)| (id, ParamValue::Float(value)))
        .collect())
    }
    fn normalize_parameter_change(
        &self,
        change: &ParameterValidationContext<'_>,
    ) -> Result<Option<ParamValue>, String> {
        let Some(parameter) = change.node(change.parameter).map(Node::node_data) else {
            return Ok(None);
        };
        if parameter.parent != self.timing_id()
            || !matches!(parameter.meta.decl_id.0.as_str(), "length_ms" | "offset_ms")
        {
            return Ok(None);
        }
        let Some(ParamValue::File(path)) = change.parameter_value(self.file.id()) else {
            return Ok(None);
        };
        let duration = self.duration_for(&path, &self.root).ok().flatten();
        Ok(block_layers::normalize_timing(
            self.node_data().parent,
            self.timing_id(),
            duration,
            change,
        ))
    }
}

impl AudioBlockNode {
    pub(super) fn source_path(&self, engine: &AppEngine) -> Option<PathBuf> {
        let locator = parse_file(self.file.get_ref().as_str()).ok()??;
        Some(locator.resolve(engine.project_directory().unwrap_or_else(|| Path::new(""))))
    }

    fn refresh_source(&mut self, ctx: &ProcessCtx) {
        self.root = ctx.project_directory().unwrap_or_else(|| Path::new("")).to_owned();
        self.source_duration = self
            .duration_for(self.file.get_ref().as_str(), &self.root)
            .ok()
            .flatten();
    }

    pub(in crate::media) fn timing_id(&self) -> Option<NodeId> {
        self.timing.current_id()
    }

    fn duration_for(&self, file: &str, root: &Path) -> Result<Option<f64>, String> {
        let Some(locator) = parse_file(file)? else {
            return Ok(None);
        };
        let path = locator.resolve(root);
        let mut probe = self.probe.lock().unwrap();
        if let Some((cached, duration)) = probe.as_ref()
            && *cached == path
        {
            return duration.clone();
        }
        let duration = probe_duration(&path);
        *probe = Some((path, duration.clone()));
        duration
    }

    pub(super) fn duration_ms(&self, engine: &AppEngine) -> Option<f64> {
        let file = Path::new(self.file.get_ref().as_str());
        let root = engine.project_directory().unwrap_or_else(|| Path::new(""));
        if file.is_absolute() || root == self.root {
            self.source_duration
        } else {
            None
        }
    }

    #[cfg(feature = "video-files")]
    pub(super) fn playback(
        &self,
        engine: &AppEngine,
    ) -> Result<
        Option<(
            golden_timeline::Block,
            AssetLocator,
            voice::Routing,
            golden_io::RevisionGuard,
        )>,
        String,
    > {
        let Some(locator) = parse_file(self.file.get_ref().as_str())? else {
            return Ok(None);
        };
        let Some(AppNode::SequenceBlock(timing)) = self.timing_id().and_then(|id| engine.nodes.get(id)) else {
            return Err("Audio Block has no Timing".into());
        };
        let mut block = block_layers::bound(timing.block(), self.duration_ms(engine));
        block.id = self.node_data().meta.uuid.0;
        let routing = voice::Routing {
            enabled: true,
            destinations: [
                voice::parse_route(self.left.get_ref().as_str())?,
                voice::parse_route(self.right.get_ref().as_str())?,
            ],
            gain: GainDb::new(self.volume.get() as f32).map_err(|error| error.to_string())?,
        };
        let reader = self.contents.reader();
        Ok(Some((block, locator, routing, reader.guard_at(reader.current()))))
    }

    #[cfg(feature = "video-files")]
    fn refresh_envelope(&mut self, ctx: &ProcessCtx) {
        let Some(tree) = ctx.tree_snapshot() else { return };
        let Some(id) = self.envelope.current_id() else {
            self.compiled_envelope = None;
            return;
        };
        let revision = tree.subtree_revision(id);
        if self.compiled_envelope.as_ref().map(|(revision, _)| *revision) != revision {
            self.compiled_envelope = revision
                .and_then(|revision: SubtreeRevision| Some((revision, Arc::new(curve_from_snapshot(tree, id)?))));
        }
    }

    #[cfg(feature = "video-files")]
    pub(super) fn envelope(&self) -> Option<Arc<Curve>> {
        self.compiled_envelope.as_ref().map(|(_, curve)| curve.clone())
    }
}

/// Upgrade the former timing-only Golden placeholders when loading a MapGyver Sequence.
pub(in crate::media) fn migrate(
    children: &[golden_core::engine::ProjectNodeRecord],
) -> std::borrow::Cow<'_, [golden_core::engine::ProjectNodeRecord]> {
    use golden_core::{
        engine::{ProjectNodeMeta, ProjectNodeRecord},
        node::{DeclId, Folder},
    };
    use std::borrow::Cow;

    fn contains_legacy(record: &ProjectNodeRecord) -> bool {
        match record.node_type.as_str() {
            "golden.timeline.audio" => true,
            "golden.timeline.sequence" | "golden.timeline.group" => record.children.iter().any(contains_legacy),
            _ => false,
        }
    }
    fn upgrade(record: &mut ProjectNodeRecord) {
        match record.node_type.as_str() {
            "golden.timeline.sequence" | "golden.timeline.group" => {
                for child in &mut record.children {
                    upgrade(child);
                }
            }
            "golden.timeline.audio" => {
                record.node_type = AUDIO_LAYER.into();
                // The placeholder policy never drove audio. The file layer follows transport.
                record
                    .children
                    .retain(|child| child.meta.decl_id.as_ref().is_none_or(|decl| decl.0 != "seek_policy"));
                for clip in &mut record.children {
                    if clip.node_type != "golden.timeline.block" {
                        continue;
                    }
                    clip.node_type = AUDIO_BLOCK.into();
                    let mut timing = ProjectNodeRecord {
                        uuid: NodeUuid(uuid::Uuid::new_v4()),
                        node_type: "golden.timeline.block".into(),
                        user_role: Default::default(),
                        meta: ProjectNodeMeta {
                            decl_id: Some(DeclId("parameters/timing".into())),
                            ..Default::default()
                        },
                        data: clip.data.take(),
                        children: std::mem::take(&mut clip.children),
                    };
                    // Its authored fields keep their original UUIDs and declaration IDs.
                    timing.meta.label = Some("Block Timing".into());
                    clip.children = vec![ProjectNodeRecord {
                        uuid: NodeUuid(uuid::Uuid::new_v4()),
                        node_type: Folder::new("Parameters").get_type().to_owned(),
                        user_role: Default::default(),
                        meta: ProjectNodeMeta {
                            decl_id: Some(DeclId("parameters".into())),
                            ..Default::default()
                        },
                        data: None,
                        children: vec![timing],
                    }];
                }
            }
            _ => {}
        }
    }
    if !children.iter().any(contains_legacy) {
        return Cow::Borrowed(children);
    }
    let mut children = children.to_vec();
    for child in &mut children {
        upgrade(child);
    }
    Cow::Owned(children)
}

fn probe_duration(path: &Path) -> Result<Option<f64>, String> {
    let probe = golden_audio::probe_audio_file(path).map_err(|error| error.to_string())?;
    Ok(probe
        .duration_seconds
        .map(|seconds| seconds * 1000.0)
        .filter(|ms| ms.is_finite() && *ms > 0.0))
}

pub(super) fn create(
    engine: &mut AppEngine,
    layer: NodeId,
    start_ms: f64,
    path: golden_assets::AbsoluteAssetPath,
) -> Result<super::MediaEditResult, String> {
    super::validate_start(start_ms)?;
    let mut node = AudioBlockNode::new();
    let file = path.as_str();
    let duration = node.duration_for(file, Path::new(""))?;
    node.file = ParameterHandle::new(File::new(file));
    let label = Path::new(file)
        .file_stem()
        .and_then(|name| name.to_str())
        .map(str::to_owned);
    node.node_data_mut().meta.label = crate::app::labels::unique(engine, layer, label, "Audio Block", &[])?;
    let block = super::attach_block(engine, layer, NodeTree::new(node))?;
    let fit = duration.and_then(|duration| {
        let timeline = block_layers::sequence(layer, |id| engine.nodes.get(id).map(|node| node as &dyn Node))?;
        let length = block_layers::fit_source(duration, 0.0, f64::from(timeline.fps())).1;
        Some((
            length,
            block_layers::duration_extension(engine, timeline, start_ms, length),
        ))
    });
    super::set_block_timing(
        engine,
        block,
        [
            ("start_ms", Some(start_ms)),
            ("length_ms", fit.map(|(length, _)| length)),
            ("offset_ms", None),
            ("fade_in_ms", None),
            ("fade_out_ms", None),
        ],
        fit.and_then(|(_, extension)| extension),
    )?;
    Ok(super::MediaEditResult::SequenceAudioBlockCreated { block })
}

pub(super) fn replace(
    engine: &mut AppEngine,
    block: NodeUuid,
    path: golden_assets::AbsoluteAssetPath,
) -> Result<super::MediaEditResult, String> {
    let Some(AppNode::SequenceAudioBlock(node)) = engine.node_id_by_uuid(block).and_then(|id| engine.nodes.get(id))
    else {
        return Err("Audio Block is missing".into());
    };
    node.duration_for(path.as_str(), Path::new(""))?;
    engine.edits.push(Edit::SetParam {
        node: node.file.id(),
        value: ParamValue::File(path.as_str().into()),
        behaviour: ParameterEventBehaviour::Append,
    });
    Ok(super::MediaEditResult::Changed)
}
