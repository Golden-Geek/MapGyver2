//! Authored recorder settings and the per-project take mailbox.
use crate::{
    app::{AppEngine, AppNode},
    preview::protocol::PreviewSource,
};
use golden_core::{
    edit::{Edit, NodeTree},
    logger::{LogLevel, log_message},
    node::{Node, NodeId, NodeReference, NodeScriptDescriptor, NodeUuid, UserContainerRules},
    parameter::{Enum, ParamValue, ParameterEventBehaviour, ReferenceTargetKind},
    process_ctx::ProcessCtx,
};
use golden_video::Extent2D;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime},
};
use ts_rs::TS;
use uuid::Uuid;

#[cfg(browser_preview)]
mod audio;
#[cfg(browser_preview)]
pub(crate) mod desktop;
#[cfg(browser_preview)]
mod encode;
#[cfg(browser_preview)]
mod output;
#[cfg(browser_preview)]
mod service;
#[cfg(browser_preview)]
pub(crate) use service::{AudioHub, start};

pub(crate) const NAMESPACE: &str = "mapgyver.recorder";
const MAX_TRACKS: usize = 8;
const MIN_EXPORT_SIDE: u32 = 16;
const MAX_EXPORT_SIDE: u32 = 4096;
const MAX_RECORDING_PIXELS: u64 = 2 * 3840 * 2160;

#[golden_core::node("mapgyver.recorder", label = "Recorder")]
#[children(
    directory: String = "Recordings" (label = "Output folder", description = "Absolute or relative to the project folder.");
    folder_layout: Enum = "Per recording" (label = "Folder organization", enum_options = crate::parameters::enum_options(&["Per recording", "By hour", "By day", "Directly in output folder"]), constraint_policy = "reject");
    video_collision: Enum = "Add suffix" (label = "If video file exists", description = "Applies when recordings share an output folder.", enum_options = crate::parameters::enum_options(&["Add suffix", "Overwrite"]), constraint_policy = "reject");
    codec: Enum = "H.264" (label = "Video format", enum_options = crate::parameters::enum_options(&["H.264", "H.265", "ProRes", "HAP"]), constraint_policy = "reject");
    extent: golden_core::parameter::Vec2 = golden_core::parameter::Vec2::new(1920.0, 1080.0) [(16.0, 16.0)..(4096.0, 4096.0)] (label = "Resolution", step = 1.0, constraint_policy = "reject");
    fps: i32 = 30 [1..120] (label = "Frames per second", constraint_policy = "reject");
    realtime: bool = true (label = "Realtime", description = "Follow wall-clock time and repeat frames when rendering falls behind. Turn off to render every frame at the selected rate for particles and other render-clock sources.");
    audio_left: i32 = 0 [0..64] (label = "Audio left / mono", constraint_policy = "reject", description = "Virtual output number in Audio Preferences. 0 is off. One assignment records mono.");
    audio_right: i32 = 0 [0..64] (label = "Audio right", constraint_policy = "reject", description = "Virtual output number in Audio Preferences. 0 is off. Two assignments record stereo.");
    embed_audio: bool = true (label = "Embed audio in video files", description = "Copy the same take mix into each video as well as writing the separate WAV.");
    reset_time: bool = false (label = "Reset render time on start", description = "Reset the Realtime render clock when recording begins. Frame-perfect takes use a separate clock that starts at zero.");
    sequence: NodeReference = NodeReference::empty() (label = "Sequence on start", reference_target_kind = ReferenceTargetKind::AnyNode, reference_allowed_node_types = vec!["golden.timeline.sequence".into()]);
    sequence_action: Enum = "Restart" (label = "Sequence action", enum_options = crate::parameters::enum_options(&["Play", "Restart", "Stop"]), constraint_policy = "reject");
    matrix_column: NodeReference = NodeReference::empty() (label = "Launch Matrix column on start", reference_target_kind = ReferenceTargetKind::AnyNode, reference_allowed_node_types = vec!["mapgyver.matrix.column".into()]);
    record: ParamValue = ParamValue::Trigger() (label = "Record");
    stop: ParamValue = ParamValue::Trigger() (label = "Stop");
)]
pub struct RecorderNode {
    #[state(default = Controller::default())]
    controller: Controller,
    #[state(default = Arc::new(()))]
    owner: Arc<()>,
    #[state(default = false)]
    ready: bool,
}

#[golden_core::node("mapgyver.recorder.track", label = "Video Track", user_permissions = golden_core::node::NodeUserPermissions {
    can_edit_name: true, can_remove_and_duplicate: true, ..Default::default()
})]
#[children(
    source: NodeReference = NodeReference::empty() (label = "Source", reference_target_kind = ReferenceTargetKind::AnyNode, reference_allowed_node_types = vec![
        "mapgyver.media".into(), "mapgyver.media.reference".into(), "mapgyver.media.channel".into(),
        crate::media::reference::OUTPUT_TYPE.into(), "mapgyver.screen".into()
    ]);
)]
pub struct TrackNode {}

#[golden_core::node("mapgyver.recorder.track", from_struct)]
impl Node for TrackNode {
    fn needs_update(&self) -> bool {
        false
    }
}

#[golden_core::node("mapgyver.recorder", from_struct)]
impl Node for RecorderNode {
    fn needs_update(&self) -> bool {
        false
    }
    fn user_container_rules(&self) -> Option<UserContainerRules> {
        Some(UserContainerRules::new(&["mapgyver.recorder.track"]))
    }
    fn on_node_ready(&mut self, _: &mut ProcessCtx, _: golden_core::node::NodeCreationContext) {
        self.ready = true;
    }
    fn on_param_change(&mut self, ctx: &mut ProcessCtx, parameter: NodeId, _: ParamValue) {
        if self.ready && self.node_data().effective_enabled {
            let operation = if parameter == self.record.id() {
                "start"
            } else if parameter == self.stop.id() {
                "stop"
            } else {
                return;
            };
            if let Err(error) = self.enqueue(ctx, operation) {
                ctx.set_node_warning_with(self.id(), Some("recorder"), error, None);
            }
        }
    }
    fn engine_script_descriptor(&self) -> NodeScriptDescriptor {
        let mut descriptor = NodeScriptDescriptor::default();
        descriptor.add_method("record");
        descriptor.add_method("stop");
        descriptor
    }
    fn engine_call_custom_script_method(
        &mut self,
        ctx: &mut ProcessCtx,
        method: &str,
        args: &[ParamValue],
    ) -> Result<bool, String> {
        let operation = match method {
            "record" => "start",
            "stop" => "stop",
            _ => return Ok(false),
        };
        if !args.is_empty() || !self.ready || !self.node_data().effective_enabled {
            return Err("recorder methods take no arguments and require an enabled Recorder".into());
        }
        self.enqueue(ctx, operation)?;
        Ok(true)
    }
    fn on_custom_event(&mut self, ctx: &mut ProcessCtx, event: golden_core::events::CustomEvent) {
        if event.topic == golden_core::script::APP_OPERATION_RESULT_TOPIC && event.origin == Some(self.id()) {
            let reply = &event.payload["args"][0];
            if reply["status"] == "rejected" {
                ctx.set_node_warning_with(
                    self.id(),
                    Some("recorder"),
                    reply["message"].as_str().unwrap_or("Recorder request rejected"),
                    None,
                );
            } else {
                ctx.clear_node_warning(self.id(), Some("recorder"));
            }
        }
    }
    fn on_effective_enabled_changed(&mut self, _: &mut ProcessCtx, enabled: bool) {
        if !enabled {
            self.controller.stop();
            self.owner = Arc::new(());
        }
    }
    fn destroy(&mut self, _: &mut ProcessCtx) {
        self.controller.stop();
        self.ready = false;
        self.owner = Arc::new(());
    }
}

impl RecorderNode {
    fn enqueue(&self, ctx: &mut ProcessCtx, operation: &str) -> Result<(), String> {
        let request_id = format!("recorder-{}", Uuid::new_v4());
        let request = golden_core::script::ScriptAppOperationRequest::reserve(&request_id, NAMESPACE, operation)?
            .finish(json!({ "recorder": self.node_data().meta.uuid }))
            .map_err(|error| error.to_string())?;
        ctx.enqueue_app_operation(self.id(), Arc::downgrade(&self.owner), request);
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, TS)]
pub(super) enum Codec {
    H264,
    H265,
    ProRes,
    Hap,
}

impl Codec {
    fn extent_alignment(self) -> u32 {
        if matches!(self, Self::Hap) { 4 } else { 2 }
    }
}

#[derive(Clone)]
pub(super) struct Track {
    label: String,
    source: PreviewSource,
}

#[derive(Clone)]
pub(super) struct Spec {
    id: Uuid,
    requested_at: SystemTime,
    directory: PathBuf,
    folder_layout: FolderLayout,
    video_collision: VideoCollision,
    codec: Codec,
    extent: Extent2D,
    fps: u32,
    realtime: bool,
    tracks: Vec<Track>,
    audio: Vec<usize>,
    embed_audio: bool,
    reset_time: bool,
    sequence: Option<(NodeUuid, SequenceAction)>,
    column: Option<NodeUuid>,
    export: Option<ExportLimit>,
}

#[derive(Clone, Copy)]
struct ExportLimit {
    length: Duration,
    frames: u32,
}

#[derive(Clone, Copy)]
enum FolderLayout {
    PerRecording,
    Hour,
    Day,
    Direct,
}

#[derive(Clone, Copy)]
enum VideoCollision {
    AddSuffix,
    Overwrite,
}

#[derive(Clone, Copy)]
enum SequenceAction {
    Play,
    Restart,
    Stop,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum RecorderPhase {
    #[default]
    Idle,
    Arming,
    Recording,
    Finalizing,
    Saved,
    Failed,
}

#[derive(Clone, Default, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct TakeStatus {
    phase: RecorderPhase,
    frames: u32,
    repeated_frames: u32,
    folder: Option<String>,
    message: Option<String>,
    target_frames: Option<u32>,
}

#[derive(Clone, Default)]
pub(super) struct Controller(Arc<Mutex<State>>);

#[derive(Default)]
struct State {
    spec: Option<Spec>,
    claimed: bool,
    activated: bool,
    stopped_at: Option<Instant>,
    status: TakeStatus,
    last_video: Option<PathBuf>,
}

impl Controller {
    fn start(&self, spec: Spec) -> Result<(), String> {
        let mut state = self.0.lock().unwrap();
        if state.spec.is_some() {
            return Err("A take is already in progress".into());
        }
        let target_frames = spec.export.map(|export| export.frames);
        *state = State {
            spec: Some(spec),
            last_video: state.last_video.take(),
            status: TakeStatus {
                phase: RecorderPhase::Arming,
                target_frames,
                ..Default::default()
            },
            ..Default::default()
        };
        Ok(())
    }

    fn stop(&self) {
        let mut state = self.0.lock().unwrap();
        if state.spec.is_some() && state.stopped_at.is_none() {
            state.stopped_at = Some(Instant::now());
        }
    }
}

#[derive(Serialize, TS)]
pub struct RecorderTrackRow {
    #[ts(type = "string")]
    id: NodeUuid,
    label: String,
    enabled: bool,
}

#[derive(Serialize, TS)]
pub struct RecorderSnapshot {
    #[ts(type = "string")]
    recorder: NodeUuid,
    tracks: Vec<RecorderTrackRow>,
    status: TakeStatus,
    supported: bool,
    #[serde(rename = "hasLastVideo")]
    has_last_video: bool,
}

#[derive(Deserialize, Serialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum RecorderEdit {
    AddTrack {
        #[ts(type = "string")]
        recorder: NodeUuid,
        #[ts(type = "string | null")]
        source: Option<NodeUuid>,
    },
    Start {
        #[ts(type = "string")]
        recorder: NodeUuid,
    },
    Export {
        #[ts(type = "string")]
        recorder: NodeUuid,
        request: MediaExportRequest,
    },
    Stop {
        #[ts(type = "string")]
        recorder: NodeUuid,
    },
}

#[derive(Clone, Copy, Deserialize, Serialize, TS)]
#[serde(tag = "mode", rename_all = "camelCase", deny_unknown_fields)]
pub enum ExportRange {
    Automatic,
    Manual { seconds: f64 },
}

#[derive(Deserialize, Serialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MediaExportRequest {
    #[ts(type = "string")]
    source: NodeUuid,
    range: ExportRange,
    #[ts(optional = nullable)]
    extent: Option<[u32; 2]>,
    #[ts(optional = nullable)]
    fps: Option<u32>,
    #[ts(optional = nullable)]
    directory: Option<String>,
    #[ts(optional = nullable)]
    codec: Option<Codec>,
}

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
struct MediaExportSettings {
    duration_seconds: Option<f64>,
    extent: [u32; 2],
    source_extent: Option<[u32; 2]>,
    fps: u32,
    directory: String,
    codec: Codec,
}

fn children(engine: &AppEngine, parent: NodeId) -> impl Iterator<Item = &AppNode> {
    std::iter::successors(
        engine.nodes.get(parent).and_then(|node| node.node_data().first_child),
        |&id| engine.nodes.get(id).and_then(|node| node.node_data().next_sibling),
    )
    .filter_map(|id| engine.nodes.get(id))
}

fn recorder(engine: &AppEngine) -> Option<&RecorderNode> {
    children(engine, engine.root).find_map(|node| match node {
        AppNode::Recorder(node) => Some(node.as_ref()),
        _ => None,
    })
}

pub(crate) fn initialize(engine: &mut AppEngine) {
    engine.add_node(RecorderNode::new().into(), None);
}

pub(crate) fn ensure(engine: &mut AppEngine) -> Result<(), String> {
    if recorder(engine).is_none() {
        initialize(engine);
        engine.apply_edits().map_err(|error| error.to_string())?;
    }
    Ok(())
}

pub(crate) fn validate(engine: &AppEngine) -> Result<(), String> {
    let mut managers = 0;
    for (_, node) in engine.nodes.iter() {
        match node {
            AppNode::Recorder(_) => {
                managers += 1;
                if managers > 1 || node.node_data().parent != Some(engine.root) {
                    return Err("A project can only have one root Recorder".into());
                }
            }
            AppNode::RecorderTrack(_)
                if !node
                    .node_data()
                    .parent
                    .is_some_and(|parent| matches!(engine.nodes.get(parent), Some(AppNode::Recorder(_)))) =>
            {
                return Err("Video Tracks must be direct children of the Recorder".into());
            }
            _ => {}
        }
    }
    Ok(())
}

fn selected(engine: &AppEngine, uuid: NodeUuid) -> Result<&RecorderNode, String> {
    recorder(engine)
        .filter(|node| node.node_data().meta.uuid == uuid)
        .ok_or("Recorder belongs to another project".into())
}

pub(crate) fn inspect(engine: &AppEngine) -> Result<Value, String> {
    let node = recorder(engine).ok_or("Project Recorder is missing")?;
    let (status, has_last_video) = {
        let state = node.controller.0.lock().unwrap();
        (state.status.clone(), state.last_video.is_some())
    };
    let snapshot = RecorderSnapshot {
        recorder: node.node_data().meta.uuid,
        tracks: children(engine, node.id())
            .filter_map(|child| {
                if !matches!(child, AppNode::RecorderTrack(_)) {
                    return None;
                }
                let data = child.node_data();
                Some(RecorderTrackRow {
                    id: data.meta.uuid,
                    label: data.meta.label.clone(),
                    enabled: data.effective_enabled,
                })
            })
            .collect(),
        status,
        supported: cfg!(browser_preview),
        has_last_video,
    };
    serde_json::to_value(snapshot).map_err(|error| error.to_string())
}

pub(crate) fn inspect_export(engine: &AppEngine, payload: &Value) -> Result<Value, String> {
    let source = serde_json::from_value(payload.clone()).map_err(|error| error.to_string())?;
    let (track, duration) = export_source(engine, source)?;
    let node = recorder(engine).ok_or("Project Recorder is missing")?;
    let codec = codec(node);
    let source_extent = export_source_extent(engine, track.source);
    serde_json::to_value(MediaExportSettings {
        duration_seconds: duration.map(|duration| duration.as_secs_f64()),
        extent: default_export_extent(node, source_extent, codec),
        source_extent,
        fps: *node.fps.get_ref() as u32,
        directory: node.directory.get_ref().clone(),
        codec,
    })
    .map_err(|error| error.to_string())
}

pub(crate) fn apply(engine: &mut AppEngine, operation: &str, payload: Value) -> Result<Value, String> {
    if operation == "begin-take" {
        let id = serde_json::from_value(payload).map_err(|error| error.to_string())?;
        return activate(engine, id);
    }
    let edit = match operation {
        "edit" => serde_json::from_value(payload).map_err(|error| error.to_string())?,
        "start" | "stop" => {
            #[derive(Deserialize)]
            struct Request {
                recorder: NodeUuid,
            }
            let Request { recorder } = serde_json::from_value(payload).map_err(|error| error.to_string())?;
            if operation == "start" {
                RecorderEdit::Start { recorder }
            } else {
                RecorderEdit::Stop { recorder }
            }
        }
        _ => return Err("Unsupported recorder operation".into()),
    };
    match edit {
        RecorderEdit::AddTrack { recorder, source } => {
            let parent = selected(engine, recorder)?.id();
            if children(engine, parent)
                .filter(|node| matches!(node, AppNode::RecorderTrack(_)))
                .count()
                >= MAX_TRACKS
            {
                return Err(format!("The Recorder supports {MAX_TRACKS} video tracks per take"));
            }
            let label = if let Some(source) = source {
                resolve_source(engine, source)?;
                &engine
                    .nodes
                    .get(engine.node_id_by_uuid(source).ok_or("Source is missing")?)
                    .ok_or("Source is missing")?
                    .node_data()
                    .meta
                    .label
            } else {
                "Video Track"
            };
            let mut track = TrackNode::new();
            track.node_data_mut().meta.label = crate::app::labels::unique(engine, parent, None, label, &[])?;
            if let Some(source) = source {
                track.source = golden_core::node::ParameterHandle::new(NodeReference::new(source));
            }
            let id = track.node_data().meta.uuid;
            engine.edits.push(Edit::AddUserItemTree {
                parent,
                prev_sibling: engine.nodes.get(parent).and_then(|node| node.node_data().last_child),
                tree: NodeTree::new(track),
            });
            Ok(json!(id))
        }
        RecorderEdit::Start { recorder } => {
            let result = request_start(engine, recorder, None);
            if let Err(error) = &result {
                log_message(
                    LogLevel::Error,
                    NAMESPACE.into(),
                    None,
                    format!("Could not start recording: {error}"),
                );
            }
            result
        }
        RecorderEdit::Export { recorder, request } => request_start(engine, recorder, Some(request)),
        RecorderEdit::Stop { recorder } => {
            selected(engine, recorder)?.controller.stop();
            Ok(Value::Null)
        }
    }
}

fn request_start(engine: &AppEngine, recorder: NodeUuid, export: Option<MediaExportRequest>) -> Result<Value, String> {
    let node = selected(engine, recorder)?;
    if !cfg!(browser_preview) {
        return Err("Recording is unavailable in this build".into());
    }
    let spec = capture(engine, node, export)?;
    let id = spec.id;
    node.controller.start(spec)?;
    log_message(
        LogLevel::Info,
        NAMESPACE.into(),
        Some(node.id()),
        format!("Preparing take {id}"),
    );
    Ok(json!(id))
}

fn export_source(engine: &AppEngine, source: NodeUuid) -> Result<(Track, Option<Duration>), String> {
    let reference = crate::media::resolve_source_node(engine, source)?;
    let duration = crate::media::sequence::export_duration(engine, reference)?;
    let label = engine
        .node_id_by_uuid(source)
        .and_then(|id| engine.nodes.get(id))
        .ok_or("Media source is missing")?
        .node_data()
        .meta
        .label
        .clone();
    Ok((
        Track {
            label,
            source: PreviewSource::Channel { reference },
        },
        duration,
    ))
}

fn export_source_extent(engine: &AppEngine, source: PreviewSource) -> Option<[u32; 2]> {
    let extent = crate::media::resolution::channel_extent_with_file_metadata(engine, source.reference()?).ok()?;
    Some([extent.width(), extent.height()])
}

fn default_export_extent(node: &RecorderNode, source_extent: Option<[u32; 2]>, codec: Codec) -> [u32; 2] {
    let recorder = node.extent.get_ref();
    let size = source_extent.map_or([recorder.x, recorder.y], |extent| extent.map(f64::from));
    let [width, height] = size;
    let scale = 1.0_f64
        .max(f64::from(MIN_EXPORT_SIDE) / width.min(height))
        .min(f64::from(MAX_EXPORT_SIDE) / width.max(height))
        .min((MAX_RECORDING_PIXELS as f64 / (width * height)).sqrt());
    let alignment = codec.extent_alignment();
    size.map(|side| {
        let aligned = (side * scale / f64::from(alignment)).floor() as u32 * alignment;
        aligned.clamp(MIN_EXPORT_SIDE, MAX_EXPORT_SIDE)
    })
}

fn codec(node: &RecorderNode) -> Codec {
    match node.codec.get_ref().as_str() {
        "H.265" => Codec::H265,
        "ProRes" => Codec::ProRes,
        "HAP" => Codec::Hap,
        _ => Codec::H264,
    }
}

fn resolve_source(engine: &AppEngine, source: NodeUuid) -> Result<PreviewSource, String> {
    let node = engine
        .node_id_by_uuid(source)
        .and_then(|id| engine.nodes.get(id))
        .ok_or("Track source is missing")?;
    if matches!(node, AppNode::Screen(_)) {
        Ok(PreviewSource::Screen {
            screen: crate::screens::protocol::ScreenId(source),
        })
    } else {
        Ok(PreviewSource::Channel {
            reference: crate::media::resolve_source_node(engine, source)?,
        })
    }
}

fn reference(value: &NodeReference) -> Option<NodeUuid> {
    let uuid = value.uuid();
    (!uuid.0.is_nil()).then_some(uuid)
}

fn capture(engine: &AppEngine, node: &RecorderNode, export: Option<MediaExportRequest>) -> Result<Spec, String> {
    if !node.node_data().effective_enabled {
        return Err("Enable the Recorder first".into());
    }
    let mut tracks = Vec::new();
    let export_length = if let Some(request) = &export {
        let (track, duration) = export_source(engine, request.source)?;
        tracks.push(track);
        Some(match request.range {
            ExportRange::Automatic => duration.ok_or("This media has no known duration. Enter a manual duration.")?,
            ExportRange::Manual { seconds } => Duration::try_from_secs_f64(seconds)
                .ok()
                .filter(|duration| !duration.is_zero())
                .ok_or("Enter a positive export duration in seconds")?,
        })
    } else {
        for child in children(engine, node.id()) {
            if let AppNode::RecorderTrack(track) = child
                && child.node_data().effective_enabled
            {
                let label = &track.node_data().meta.label;
                let source = reference(track.source.get_ref())
                    .ok_or_else(|| format!("{label} has no source"))
                    .and_then(|source| resolve_source(engine, source).map_err(|error| format!("{label}: {error}")))?;
                tracks.push(Track {
                    label: label.clone(),
                    source,
                });
            }
        }
        None
    };
    if tracks.len() > MAX_TRACKS {
        return Err(format!("At most {MAX_TRACKS} video tracks can be recorded"));
    }
    let audio: Vec<_> = [*node.audio_left.get_ref(), *node.audio_right.get_ref()]
        .into_iter()
        .filter(|&lane| export.is_none() && lane > 0)
        .map(|lane| (lane - 1) as usize)
        .collect();
    if !audio.is_empty() && !cfg!(feature = "video-files") {
        return Err("Virtual audio capture is unavailable in this build".into());
    }
    if tracks.is_empty() && audio.is_empty() {
        return Err("Add a video track or assign a virtual audio output first".into());
    }
    let codec = export
        .as_ref()
        .and_then(|request| request.codec)
        .unwrap_or_else(|| codec(node));
    let size = if let Some(request) = &export {
        request
            .extent
            .unwrap_or_else(|| default_export_extent(node, export_source_extent(engine, tracks[0].source), codec))
            .map(f64::from)
    } else {
        [node.extent.get_ref().x, node.extent.get_ref().y]
    };
    let [width, height] = size.map(|dimension| dimension as u32);
    if !tracks.is_empty() {
        let alignment = codec.extent_alignment();
        if size != [f64::from(width), f64::from(height)] || width % alignment != 0 || height % alignment != 0 {
            return Err(format!(
                "The selected format needs whole-pixel width and height divisible by {alignment}"
            ));
        }
        if u64::from(width) * u64::from(height) * tracks.len() as u64 > MAX_RECORDING_PIXELS {
            return Err("The combined recording resolution exceeds the two-UHD-frame pixel budget".into());
        }
    }
    if export.is_some()
        && [width, height]
            .iter()
            .any(|side| !(MIN_EXPORT_SIDE..=MAX_EXPORT_SIDE).contains(side))
    {
        return Err("Use a resolution between 16 and 4096 pixels per side".into());
    }
    let extent = Extent2D::new(width, height).map_err(|error| error.to_string())?;
    let directory = export
        .as_ref()
        .and_then(|request| request.directory.as_deref())
        .unwrap_or_else(|| node.directory.get_ref())
        .trim();
    if directory.is_empty() || directory.len() > 4096 || directory.contains('\0') {
        return Err("Choose a valid output folder".into());
    }
    let fps = export
        .as_ref()
        .and_then(|request| request.fps)
        .unwrap_or(*node.fps.get_ref() as u32);
    if !(1..=120).contains(&fps) {
        return Err("Choose a frame rate from 1 to 120 fps".into());
    }
    let export_limit = export_length
        .map(|length| {
            let rate = golden_time::RationalRate::new(fps, 1).map_err(|error| error.to_string())?;
            let frames = rate
                .ticks_for(length, golden_time::Rounding::Ceil)
                .ok()
                .and_then(|frames| u32::try_from(frames).ok())
                .filter(|&frames| frames > 0)
                .ok_or("Export duration is out of range")?;
            Ok::<_, String>(ExportLimit { length, frames })
        })
        .transpose()?;
    let spec = Spec {
        id: Uuid::new_v4(),
        requested_at: SystemTime::now(),
        directory: directory.into(),
        folder_layout: match node.folder_layout.get_ref().as_str() {
            "By hour" => FolderLayout::Hour,
            "By day" => FolderLayout::Day,
            "Directly in output folder" => FolderLayout::Direct,
            _ => FolderLayout::PerRecording,
        },
        video_collision: match node.video_collision.get_ref().as_str() {
            "Overwrite" => VideoCollision::Overwrite,
            _ => VideoCollision::AddSuffix,
        },
        codec,
        extent,
        fps,
        realtime: export.is_none() && *node.realtime.get_ref(),
        tracks,
        audio,
        embed_audio: *node.embed_audio.get_ref(),
        reset_time: *node.reset_time.get_ref(),
        sequence: reference(node.sequence.get_ref())
            .filter(|_| export.is_none())
            .map(|uuid| {
                (
                    uuid,
                    match node.sequence_action.get_ref().as_str() {
                        "Play" => SequenceAction::Play,
                        "Stop" => SequenceAction::Stop,
                        _ => SequenceAction::Restart,
                    },
                )
            }),
        column: reference(node.matrix_column.get_ref()).filter(|_| export.is_none()),
        export: export_limit,
    };
    if !spec.realtime && (!spec.audio.is_empty() || spec.sequence.is_some() || spec.column.is_some()) {
        return Err("Turn on Realtime to record virtual audio or run Sequence and Matrix start actions".into());
    }
    actions(engine, &spec)?;
    Ok(spec)
}

fn actions(engine: &AppEngine, spec: &Spec) -> Result<Vec<Edit>, String> {
    let pulse = |node| Edit::SetParam {
        node,
        value: ParamValue::Trigger(),
        behaviour: ParameterEventBehaviour::Append,
    };
    let mut edits = Vec::new();
    if let Some((uuid, action)) = spec.sequence {
        let id = engine.node_id_by_uuid(uuid).ok_or("Sequence start target is missing")?;
        if !matches!(engine.nodes.get(id), Some(AppNode::Sequence(node)) if node.node_data().effective_enabled) {
            return Err("Sequence start target must be an enabled Sequence".into());
        }
        let child = |name| {
            children(engine, id)
                .find(|node| node.node_data().meta.decl_id.0 == name)
                .map(Node::id)
                .ok_or("Sequence transport parameter is missing")
        };
        if matches!(action, SequenceAction::Restart) {
            edits.push(Edit::SetParam {
                node: child("position_ms")?,
                value: ParamValue::Float(0.0),
                behaviour: ParameterEventBehaviour::Append,
            });
        }
        edits.push(pulse(child(if matches!(action, SequenceAction::Stop) {
            "stop"
        } else {
            "play"
        })?));
    }
    if let Some(uuid) = spec.column {
        let id = engine
            .node_id_by_uuid(uuid)
            .ok_or("Matrix column start target is missing")?;
        let Some(AppNode::MatrixColumn(node)) = engine.nodes.get(id).filter(|node| node.node_data().effective_enabled)
        else {
            return Err("Matrix launch target must be an enabled column".into());
        };
        edits.push(pulse(
            node.control_parameter(crate::matrix::controls::Action::Play)
                .ok_or("Matrix column play parameter is missing")?,
        ));
    }
    Ok(edits)
}

fn activate(engine: &mut AppEngine, id: Uuid) -> Result<Value, String> {
    let controller = recorder(engine).ok_or("Recorder is missing")?.controller.clone();
    let spec = {
        let mut state = controller.0.lock().unwrap();
        if state.activated || !state.claimed || state.stopped_at.is_some() {
            return Err("Take is not awaiting activation".into());
        }
        let spec = state
            .spec
            .as_ref()
            .filter(|spec| spec.id == id)
            .ok_or("Take was replaced")?
            .clone();
        state.activated = true;
        spec
    };
    for edit in actions(engine, &spec)? {
        engine.edits.push(edit);
    }
    Ok(Value::Null)
}

pub fn export_typescript(directory: impl AsRef<std::path::Path>) -> Result<(), Box<dyn std::error::Error>> {
    let config = ts_rs::Config::new().with_out_dir(directory.as_ref());
    RecorderSnapshot::export_all(&config)?;
    RecorderEdit::export_all(&config)?;
    MediaExportSettings::export_all(&config)?;
    Ok(())
}
