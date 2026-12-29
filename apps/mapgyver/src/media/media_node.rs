//! Media identity and kind use Golden metadata and a declared typed parameter.
use super::protocol::{ChannelDefinition, MediaFitMode, MediaKind};
use crate::matrix::protocol::{EmptyCellPolicy, MatrixSettings};
use crate::matrix::{controls::Action as MatrixControl, protocol::MatrixNavigationDirection as Direction};
use golden_core::{
    node,
    node::{Node, ParameterHandle, ParameterValidationContext, UserContainerRules},
    parameter::{Enum, ParamValue, Vec2},
    process_ctx::ProcessCtx,
};
use golden_io::{RevisionGuard, RevisionSource};
use std::sync::OnceLock;

#[node(
    "mapgyver.media",
    label = "Media",
    collapsed = true,
    user_permissions = golden_core::node::NodeUserPermissions {
        can_edit_name: true,
        can_edit_color: true,
        can_remove_and_duplicate: true,
        ..Default::default()
    }
)]
#[children(
    node channels: super::channels::ChannelsNode = (super::channels::ChannelsNode::new()) (label = "Channels");
    folder(parameters, label = "Media Parameters", short_name = "parameters", color = crate::parameters::folder_colors::MEDIA) {
        media_kind: Enum = "SolidColor" (label = "Kind", read_only = true, persist_read_only_value = true,
            enum_options = crate::parameters::enum_options(&["Picture", "Video", "Shader", "Web", "Webcam", "KinectV2", "SolidColor", "Text", "SharedTexture", "Ndi", "Omt", "Composition", "Matrix", "Sequence", "ParticleSystem", "Extension"]));
        extension_source: String = "" (label = "Extension source", read_only = true, persist_read_only_value = true,
            show_in_inspector_content = false, dependency = |node: &Self| node.kind() == MediaKind::Extension);
        resolution: Vec2 = Vec2::new(1920.0, 1080.0) [(1.0, 1.0)..(16384.0, 16384.0)] (
            label = "Resolution", description = "Output width and height in pixels. Disable to use each source's native size.",
            enabled = false, can_be_disabled = true, step = 1.0, constraint_policy = "reject");
        fit_mode: Enum = "Fit" (label = "Fit Mode", dependency = |node: &Self| node.supports_fit_mode(),
            enum_options = crate::parameters::enum_options(&["Fit", "Fill", "Stretch"]), constraint_policy = "reject");
        sender_selection: Enum = "Manual" (label = "Sender selection", dependency = |node: &Self| node.kind().has_sender_selection(),
            enum_options = crate::parameters::enum_options(&["Manual", "Auto"]), constraint_policy = "reject");
        empty_cell: Enum = "Transparent" (label = "Empty cell", enum_options = crate::parameters::enum_options(&["Transparent"]));
        stop_all: ParamValue = ParamValue::Trigger() (label = "Stop All", dependency = |node: &Self| node.kind() == super::protocol::MediaKind::Matrix);
        previous_column: ParamValue = ParamValue::Trigger() (
            label = "Previous Column", dependency = |node: &Self| node.kind() == MediaKind::Matrix);
        next_column: ParamValue = ParamValue::Trigger() (
            label = "Next Column", dependency = |node: &Self| node.kind() == MediaKind::Matrix);
        previous_column_group: ParamValue = ParamValue::Trigger() (
            label = "Previous Column Group", dependency = |node: &Self| node.kind() == MediaKind::Matrix);
        next_column_group: ParamValue = ParamValue::Trigger() (
            label = "Next Column Group", dependency = |node: &Self| node.kind() == MediaKind::Matrix);
        navigation_wait: Enum = "Direct" (label = "Previous/Next Wait",
            enum_options = crate::parameters::enum_options(crate::matrix::controls::WAIT_MODES), constraint_policy = "reject",
            dependency = |node: &Self| node.kind() == MediaKind::Matrix);
        matrix_transition_ms: f64 = 250.0 [0.0..4294967295.0] (label = "Transition Time", widget = "time",
            unit = "ms", step = 1.0, constraint_policy = "reject", dependency = |node: &Self| node.kind() == MediaKind::Matrix);
        matrix_play_at_load: bool = false (label = "Play at Load", description = "Launch the first enabled Column when this project opens.",
            dependency = |node: &Self| node.kind() == MediaKind::Matrix);
        video_play: ParamValue = ParamValue::Trigger() (label = "Play", dependency = |node: &Self| node.kind() == super::protocol::MediaKind::Video);
        video_pause: ParamValue = ParamValue::Trigger() (label = "Pause", dependency = |node: &Self| node.kind() == super::protocol::MediaKind::Video);
        video_stop: ParamValue = ParamValue::Trigger() (label = "Stop", dependency = |node: &Self| node.kind() == super::protocol::MediaKind::Video);
        video_play_at_load: bool = false (label = "Play at Load", dependency = |node: &Self| node.kind() == super::protocol::MediaKind::Video);
        video_on_activate: Enum = "PlayFromStart" (label = "On Activate", description = "Matrix activation: restart, resume, or leave transport unchanged.",
            dependency = |node: &Self| node.kind() == super::protocol::MediaKind::Video,
            enum_options = super::video::protocol::VideoOnActivate::options(), constraint_policy = "reject");
        video_on_deactivate: Enum = "Stop" (label = "On Deactivate", description = "Applied after the outgoing Matrix transition and final shared consumer release.",
            dependency = |node: &Self| node.kind() == super::protocol::MediaKind::Video,
            enum_options = crate::parameters::enum_options(&["Stop", "Pause", "Nothing"]), constraint_policy = "reject");
        video_current_position_ms: f64 = 0.0 [0.0..9000000000000.0] (label = "Current Position", widget = "time_slider", unit = "ms", transient_value = true,
            dependency = |node: &Self| node.kind() == super::protocol::MediaKind::Video, constraint_policy = "clamp_adapt");
        video_start_ms: f64 = 0.0 [0.0..9000000000000.0] (
            label = "Start", description = "Start of the cropped video in source time.",
            widget = "time", unit = "ms", constraint_policy = "reject",
            dependency = |node: &Self| node.kind() == super::protocol::MediaKind::Video);
        video_end_ms: f64 = 0.0 [0.0..9000000000000.0] (
            label = "End", description = "End of the cropped video in source time. Zero follows the source end. Playback ends at the available duration if it is shorter.",
            widget = "time", unit = "ms", constraint_policy = "reject",
            dependency = |node: &Self| node.kind() == super::protocol::MediaKind::Video);
        video_speed: f64 = 1.0 [-16.0..16.0] (label = "Speed", step = 0.01,
            dependency = |node: &Self| node.kind() == super::protocol::MediaKind::Video, constraint_policy = "reject");
        video_looping: bool = false (label = "Loop", dependency = |node: &Self| node.kind() == super::protocol::MediaKind::Video);
        video_loop_start_ms: f64 = 0.0 [0.0..9000000000000.0] (
            label = "Loop Start", description = "Play the intro once and repeat from this source time. Zero follows Start.",
            widget = "time", unit = "ms", constraint_policy = "reject", enabled = self.video_looping.get(), can_be_disabled = false,
            dependency = |node: &Self| node.kind() == super::protocol::MediaKind::Video);
        video_auto_smooth_loop_ms: f64 = 0.0 [0.0..9000000000000.0] (
            label = "Auto-Smooth Loop", description = "Overlap the end and the start of the repeat section while Loop is on. Zero plays a hard loop.",
            widget = "time", unit = "ms", constraint_policy = "reject", enabled = self.video_looping.get(), can_be_disabled = false,
            dependency = |node: &Self| node.kind() == super::protocol::MediaKind::Video);
        video_playing: bool = false (label = "Playing", read_only = true,
            dependency = |node: &Self| node.kind() == super::protocol::MediaKind::Video);
        video_length_ms: f64 = 0.0 [0.0..9000000000000.0] (label = "Length", read_only = true, widget = "time", unit = "ms",
            dependency = |node: &Self| node.kind() == super::protocol::MediaKind::Video);
        video_loop_progress: f64 = 0.0 [0.0..1.0] (label = "Loop Progress", read_only = true,
            show_in_inspector_content = false, dependency = |node: &Self| node.kind() == MediaKind::Video);
    }
    node fx: super::fx::FxManagerNode = (super::fx::FxManagerNode::new()) (label = "FX");
)]
pub struct MediaNode {
    #[potential_node(decl_id = "app_control")]
    app_control: golden_core::node::PotentialNodeHandle,
    #[potential_node(decl_id = "particle_scene")]
    particle_scene: golden_core::node::PotentialNodeHandle,
    #[state(default = crate::matrix::controls::Pulses::default())]
    pulses: crate::matrix::controls::Pulses,
    #[state(default = RevisionSource::default())]
    membership: RevisionSource,
    #[state(default = OnceLock::new())]
    sampled_transport: OnceLock<(golden_core::node::NodeId, golden_core::node::NodeId)>,
    #[state(default = RevisionSource::default())]
    playhead_feedback: RevisionSource,
    #[state(default = RevisionSource::default())]
    particle_samples: RevisionSource,
    #[state(default = RevisionSource::default())]
    source_lifecycle: RevisionSource,
    #[state(default = OnceLock::new())]
    matrix_root: OnceLock<golden_core::node::NodeUuid>,
    #[state(default = OnceLock::new())]
    matrix_runtime: OnceLock<crate::matrix::playback::RuntimeBinding>,
    #[state(default = OnceLock::new())]
    video_control: OnceLock<std::sync::Arc<super::video::VideoControl>>,
    #[state(default = OnceLock::new())]
    field_input: OnceLock<super::extensions::FieldInput>,
    #[state(default = Default::default())]
    pub(super) extension_warning: std::sync::Arc<super::extensions::warning::Inbox>,
    #[state(default = false)]
    pick_source_on_creation: bool,
    #[state(default = false)]
    video_ready: bool,
    #[state(default = super::video::feedback::Inbox::default())]
    video_feedback: super::video::feedback::Inbox,
    #[state(default = None)]
    video_range_guard: Option<RevisionGuard>,
}
impl MediaNode {
    pub(super) fn parameters_folder() -> golden_core::node::Folder {
        let mut folder = golden_core::node::Folder::new_schema_owned("Media Parameters");
        let meta = &mut folder.node_data_mut().meta;
        meta.decl_id = golden_core::node::DeclId("parameters".into());
        meta.short_name = "parameters".into();
        meta.presentation.default_color = Some(crate::parameters::folder_colors::MEDIA);
        folder
    }

    #[cfg(particle_gpu)]
    pub(super) fn field_input(&self) -> &super::extensions::FieldInput {
        self.field_input.get_or_init(Default::default)
    }

    pub(super) fn particle_scene_node(&self) -> Option<golden_core::node::NodeId> {
        self.particle_scene.current_id()
    }
    pub(super) fn pick_source_on_creation(&mut self) {
        self.pick_source_on_creation = true;
    }

    pub(super) fn matrix_app_control() -> crate::applications::AppControlNode {
        let mut node = crate::applications::AppControlNode::embedded();
        node.node_data_mut().meta.decl_id = golden_core::node::DeclId("app_control".into());
        node
    }
    pub(crate) fn application_node(&self) -> Option<golden_core::node::NodeId> {
        self.app_control.current_id()
    }
    pub(crate) fn channels_node(&self) -> Option<golden_core::node::NodeId> {
        self.channels.current_id()
    }
    pub(crate) fn matrix_play_at_load(&self) -> bool {
        self.kind() == MediaKind::Matrix && self.matrix_play_at_load.get()
    }
    pub(super) fn fx_manager(&self) -> Option<golden_core::node::NodeId> {
        self.fx.current_id()
    }
    pub(crate) fn video_control(&self) -> Option<std::sync::Arc<super::video::VideoControl>> {
        (self.kind() == MediaKind::Video).then(|| self.video_control.get_or_init(Default::default).clone())
    }
    pub(super) fn video_preset_observation(&self) -> Result<(f64, super::video::protocol::VideoPlaybackMode), String> {
        let Some(control) = self.video_control.get() else {
            return Ok((0.0, super::video::protocol::VideoPlaybackMode::Paused));
        };
        let observed = control.snapshot(super::protocol::MediaId(self.node_data().meta.uuid))?;
        let position = if observed.ready {
            observed.position_ms
        } else {
            observed.settings.position_ms
        };
        Ok((position, observed.settings.mode))
    }
    pub(crate) fn video_settings(&self) -> Result<super::video::protocol::VideoTransportSettings, String> {
        let mut settings = self.video_control().ok_or("media is not Video")?.settings()?;
        settings.start_ms = self.video_start_ms.get();
        settings.end_ms = super::video::protocol::crop_end_from_parameter(self.video_end_ms.get());
        settings.speed = self.video_speed.get();
        settings.looping = self.video_looping.get();
        settings.loop_start_ms = self.video_loop_start_ms.get();
        settings.auto_smooth_loop_ms = self.video_auto_smooth_loop_ms.get();
        settings.play_at_load = self.video_play_at_load.get();
        settings.on_activate =
            super::video::protocol::VideoOnActivate::parse(self.video_on_activate.get_ref().as_str())?;
        settings.on_deactivate =
            super::video::protocol::VideoOnDeactivate::parse(self.video_on_deactivate.get_ref().as_str())?;
        settings.validate()?;
        Ok(settings)
    }
    pub(crate) fn video_parameter_values(
        &self,
        edit: &super::video::protocol::VideoEdit,
    ) -> Vec<(golden_core::node::NodeId, ParamValue)> {
        use super::video::protocol::VideoEdit;
        match edit {
            VideoEdit::Play => vec![(self.video_play.id(), ParamValue::Trigger())],
            VideoEdit::Pause | VideoEdit::Step { .. } => vec![(self.video_pause.id(), ParamValue::Trigger())],
            VideoEdit::Stop => vec![(self.video_stop.id(), ParamValue::Trigger())],
            VideoEdit::Seek { position_ms } => {
                vec![(self.video_current_position_ms.id(), ParamValue::Float(*position_ms))]
            }
            VideoEdit::Crop { start_ms, end_ms } => vec![
                (self.video_start_ms.id(), ParamValue::Float(*start_ms)),
                (self.video_end_ms.id(), ParamValue::Float(end_ms.unwrap_or(0.0))),
            ],
            VideoEdit::Speed { speed } => vec![(self.video_speed.id(), ParamValue::Float(*speed))],
            VideoEdit::Loop { looping } => vec![(self.video_looping.id(), ParamValue::Bool(*looping))],
            VideoEdit::LoopStart { start_ms } => vec![(self.video_loop_start_ms.id(), ParamValue::Float(*start_ms))],
            VideoEdit::AutoSmoothLoop { duration_ms } => {
                vec![(self.video_auto_smooth_loop_ms.id(), ParamValue::Float(*duration_ms))]
            }
            VideoEdit::PlayAtLoad { enabled } => vec![(self.video_play_at_load.id(), ParamValue::Bool(*enabled))],
            VideoEdit::OnActivate { policy } => {
                vec![(self.video_on_activate.id(), ParamValue::Enum(policy.key().into()))]
            }
            VideoEdit::OnDeactivate { policy } => {
                vec![(self.video_on_deactivate.id(), ParamValue::Enum(policy.key().into()))]
            }
        }
    }
    fn video_parameter(&self, id: golden_core::node::NodeId) -> bool {
        [
            self.video_play.id(),
            self.video_pause.id(),
            self.video_stop.id(),
            self.video_play_at_load.id(),
            self.video_on_activate.id(),
            self.video_on_deactivate.id(),
            self.video_current_position_ms.id(),
            self.video_start_ms.id(),
            self.video_end_ms.id(),
            self.video_speed.id(),
            self.video_looping.id(),
            self.video_loop_start_ms.id(),
            self.video_auto_smooth_loop_ms.id(),
        ]
        .contains(&id)
    }
    fn sync_video_loop_parameter(&self, ctx: &mut ProcessCtx) {
        for parameter in [&self.video_loop_start_ms, &self.video_auto_smooth_loop_ms] {
            parameter.patch_meta(
                ctx,
                golden_core::node::NodeMetaPatch {
                    enabled: Some(self.video_looping.get()),
                    ..Default::default()
                },
            );
        }
    }
    fn publish_video(&self, ctx: &mut ProcessCtx, parameter: Option<(golden_core::node::NodeId, ParamValue)>) {
        if self.video_ready
            && let Some(control) = self.video_control()
        {
            match self.video_settings().and_then(|mut settings| {
                use super::video::protocol::VideoPlaybackMode;
                match parameter {
                    None => {
                        settings.position_ms = 0.0;
                        ctx.set_param_feedback_from(
                            self.id(),
                            self.video_current_position_ms.id(),
                            Some(ParamValue::Float(0.0)),
                        );
                        control.initialize(settings)
                    }
                    Some((id, _)) if id == self.video_play.id() => control.command(VideoPlaybackMode::Playing),
                    Some((id, _)) if id == self.video_pause.id() => control.command(VideoPlaybackMode::Paused),
                    Some((id, _)) if id == self.video_stop.id() => control.command(VideoPlaybackMode::Stopped),
                    Some((id, ParamValue::Float(position))) if id == self.video_current_position_ms.id() => {
                        settings.position_ms = position;
                        if settings.mode == VideoPlaybackMode::Stopped {
                            settings.mode = VideoPlaybackMode::Paused;
                        }
                        control.configure(settings, true, ctx.current_event().map(|event| event.time))
                    }
                    Some(_) => control.configure(settings, false, None),
                }
            }) {
                Ok(()) => ctx.clear_node_warning(self.id(), Some("video-transport")),
                Err(error) => ctx.set_node_warning_with(self.id(), Some("video-transport"), error, None),
            }
        }
    }
    pub(crate) fn navigation_wait(&self) -> crate::matrix::controls::WaitMode {
        crate::matrix::controls::WaitMode::from_parameter(self.navigation_wait.get_ref().as_str())
    }

    pub(crate) fn matrix_transition(&self) -> crate::matrix::protocol::TransitionDefinition {
        crate::matrix::protocol::TransitionDefinition {
            duration_ms: self.matrix_transition_ms.get() as u32,
            ..Default::default()
        }
    }

    pub(crate) fn bind_matrix_runtime(&self, binding: crate::matrix::playback::RuntimeBinding) {
        let _ = self.matrix_runtime.set(binding);
    }

    fn matrix_control_parameters(&self) -> [(MatrixControl, golden_core::node::NodeId); 5] {
        [
            (MatrixControl::StopAll, self.stop_all.id()),
            (
                MatrixControl::NavigateColumn(Direction::Previous),
                self.previous_column.id(),
            ),
            (MatrixControl::NavigateColumn(Direction::Next), self.next_column.id()),
            (
                MatrixControl::NavigateColumnGroup(Direction::Previous),
                self.previous_column_group.id(),
            ),
            (
                MatrixControl::NavigateColumnGroup(Direction::Next),
                self.next_column_group.id(),
            ),
        ]
    }
    pub(crate) fn matrix_control_parameter(&self, action: MatrixControl) -> Option<golden_core::node::NodeId> {
        if self.kind() != MediaKind::Matrix {
            return None;
        }
        self.matrix_control_parameters()
            .into_iter()
            .find_map(|(control, parameter)| (control == action).then_some(parameter))
    }
    pub(crate) fn claim_control(&mut self, action: crate::matrix::controls::Action, token: uuid::Uuid) -> bool {
        self.pulses.claim(action, token)
    }
    pub(super) fn initialize_auto_sender_selection(&mut self) {
        assert!(
            !self.sender_selection.is_bound(),
            "sender defaults require detached media"
        );
        // Keep the intrinsic Manual codec baseline so older sparse projects retain their mode.
        self.sender_selection = ParameterHandle::new(Enum::new("Auto"));
    }
    pub(crate) fn sender_selection(&self) -> Option<super::protocol::SenderSelectionMode> {
        self.kind().has_sender_selection().then(|| {
            super::protocol::SenderSelectionMode::parse(self.sender_selection.get_ref().as_str())
                .expect("validated sender selection")
        })
    }
    pub(crate) fn sender_selection_parameter(&self) -> Option<golden_core::node::NodeId> {
        self.kind().has_sender_selection().then(|| self.sender_selection.id())
    }
    pub(crate) fn from_kind(label: String, kind: MediaKind) -> Self {
        let mut node = Self::new();
        let permissions = node.node_data().meta.user_permissions.clone();
        let presentation = node.node_data().meta.presentation.clone();
        node.node_data_mut().meta = golden_core::node::NodeMeta::new(label)
            .with_user_permissions(permissions)
            .with_presentation(presentation);
        node.media_kind = ParameterHandle::new(Enum::new(kind_name(kind)));
        node
    }
    pub(crate) fn kind(&self) -> MediaKind {
        parse_kind(self.media_kind.get_ref().as_str())
    }
    pub(super) fn bind_extension_source(&mut self, source: &golden_core::extensions::QualifiedId) {
        self.extension_source = ParameterHandle::new(source.to_string());
    }

    pub(super) fn extension_source(&self) -> Option<golden_core::extensions::QualifiedId> {
        self.extension_source.get_ref().parse().ok()
    }
    pub(crate) fn resolution_parameter(&self) -> golden_core::node::NodeId {
        self.resolution.id()
    }
    pub(super) fn from_definition(label: String, definition: &ChannelDefinition) -> Self {
        let mut node = Self::from_kind(label, definition.media_kind());
        node.fit_mode = ParameterHandle::new(Enum::new(definition.fit_mode.name()));
        node
    }
    pub(crate) fn supports_fit_mode(&self) -> bool {
        matches!(
            self.kind(),
            MediaKind::Picture
                | MediaKind::Video
                | MediaKind::Webcam
                | MediaKind::KinectV2
                | MediaKind::SharedTexture
                | MediaKind::Ndi
                | MediaKind::Omt
        )
    }
    pub(crate) fn fit_mode_parameter(&self) -> Option<golden_core::node::NodeId> {
        self.supports_fit_mode().then(|| self.fit_mode.id())
    }
    pub(super) fn fit_mode_with_samples(&self, values: &super::sequence::animation::Samples) -> MediaFitMode {
        if self.supports_fit_mode() {
            MediaFitMode::parse(super::sequence::animation::read(values, &self.fit_mode).as_str())
                .expect("validated media Fit Mode")
        } else {
            MediaFitMode::Fit
        }
    }
    pub(crate) fn matrix_settings(&self) -> MatrixSettings {
        MatrixSettings {
            empty_cell: match self.empty_cell.get_ref().as_str() {
                "Transparent" => EmptyCellPolicy::Transparent,
                _ => EmptyCellPolicy::default(),
            },
        }
    }
    pub(crate) fn matrix_setting_edits(&self, settings: MatrixSettings) -> Vec<golden_core::edit::Edit> {
        [(
            self.empty_cell.id(),
            ParamValue::Enum(
                match settings.empty_cell {
                    EmptyCellPolicy::Transparent => "Transparent",
                }
                .into(),
            ),
        )]
        .into_iter()
        .map(|(node, value)| golden_core::edit::Edit::SetParam {
            node,
            value,
            behaviour: golden_core::parameter::ParameterEventBehaviour::Append,
        })
        .collect()
    }
    pub(crate) fn size_policy(&self, engine: &crate::app::AppEngine) -> super::protocol::SizePolicy {
        self.size_policy_with_samples(engine, &Default::default())
    }
    pub(super) fn size_policy_with_samples(
        &self,
        engine: &crate::app::AppEngine,
        sampled: &super::sequence::preset_track::SampledSettings,
    ) -> super::protocol::SizePolicy {
        if engine
            .nodes
            .get(self.resolution.id())
            .is_some_and(|node| sampled.node_enabled(engine, node))
        {
            let value = super::sequence::animation::read(&sampled.values, &self.resolution);
            let [width, height] = resolution_pixels(value);
            super::protocol::SizePolicy::Fixed {
                extent: golden_video::Extent2D::new(width, height)
                    .unwrap_or_else(|_| super::resolution::default_canvas()),
            }
        } else {
            super::protocol::SizePolicy::Automatic
        }
    }

    pub(super) fn mark_sampled_timeline(&self, engine: &crate::app::AppEngine, timeline: golden_core::node::NodeId) {
        if self.sampled_transport.get().is_none()
            && let Some(parameter) = super::source_parameters::children(engine, timeline)
                .find(|node| node.node_data().meta.decl_id.0 == "position_ms")
        {
            let _ = self.sampled_transport.set((timeline, parameter.id()));
        }
    }

    pub(super) fn playhead_guard(&self) -> RevisionGuard {
        let reader = self.playhead_feedback.reader();
        reader.guard_at(reader.current())
    }

    pub(super) fn particle_sample_guard(&self) -> RevisionGuard {
        let reader = self.particle_samples.reader();
        reader.guard_at(reader.current())
    }

    pub(crate) fn invalidate(&self) {
        self.membership.advance();
    }
    fn invalidate_extension(&self) {
        if self.kind() == MediaKind::Extension {
            self.invalidate();
        }
    }
    pub(crate) fn guard(&self) -> RevisionGuard {
        let reader = self.membership.reader();
        reader.guard_at(reader.current())
    }
    pub(super) fn preview_revision(&self) -> u64 {
        self.membership
            .reader()
            .current()
            .saturating_add(self.particle_samples.reader().current())
    }
    pub(crate) fn route_guard(&self) -> RevisionGuard {
        let reader = self.source_lifecycle.reader();
        reader.guard_at(reader.current())
    }
    pub(crate) fn matrix_root(&self) -> Option<golden_core::node::NodeUuid> {
        self.matrix_root.get().copied()
    }
    pub(crate) fn cache_matrix_root(&self, root: golden_core::node::NodeUuid) {
        let _ = self.matrix_root.set(root);
    }
}
#[node("mapgyver.media", from_struct)]
impl Node for MediaNode {
    fn preset_provider(&self) -> Option<&dyn golden_core::presets::PresetProvider> {
        match self.kind() {
            MediaKind::Matrix => Some(&crate::matrix::preset::MATRIX_PROVIDER),
            MediaKind::Video => Some(&super::video::preset::VIDEO_PROVIDER),
            _ => Some(&super::preset_provider::MEDIA_PROVIDER),
        }
    }
    fn project_migrate_children<'a>(
        &self,
        children: &'a [golden_core::engine::ProjectNodeRecord],
    ) -> Result<std::borrow::Cow<'a, [golden_core::engine::ProjectNodeRecord]>, String> {
        let mut children = super::sequence::audio_clip::migrate(children);
        super::persistence::remove_retired_matrix_collection(&mut children)?;
        super::particle::project::migrate_media_axes(&mut children);
        super::persistence::move_extension_settings(&mut children)?;
        Ok(children)
    }
    fn inbox_requires_tree_snapshot(&self, frame: &golden_core::events::EventFrame) -> bool {
        self.kind() == MediaKind::Sequence
            && frame
                .iter()
                .any(|event| matches!(event.kind, golden_core::events::EventKind::ChildAdded { .. }))
    }
    fn on_child_added(&mut self, ctx: &mut ProcessCtx, _: golden_core::node::NodeId, child: golden_core::node::NodeId) {
        if self.kind() == MediaKind::Sequence {
            super::sequence::outputs::group_added(ctx, self.id(), child);
        }
        self.invalidate_extension();
    }
    fn on_child_removed(&mut self, _: &mut ProcessCtx, _: golden_core::node::NodeId, _: golden_core::node::NodeId) {
        self.invalidate_extension();
    }
    fn on_child_reordered(&mut self, _: &mut ProcessCtx, _: golden_core::node::NodeId, _: golden_core::node::NodeId) {
        self.invalidate_extension();
    }
    fn on_child_moved(
        &mut self,
        _: &mut ProcessCtx,
        _: golden_core::node::NodeId,
        _: golden_core::node::NodeId,
        _: golden_core::node::NodeId,
    ) {
        self.invalidate_extension();
    }
    fn init(&mut self, ctx: &mut ProcessCtx) {
        let depth = if matches!(
            self.kind(),
            MediaKind::Sequence | MediaKind::ParticleSystem | MediaKind::Extension
        ) {
            u32::MAX
        } else {
            2
        };
        ctx.add_event_listener_subtree(self.id(), self.id(), depth);
    }
    fn on_meta_changed(
        &mut self,
        _: &mut ProcessCtx,
        node: golden_core::node::NodeId,
        patch: golden_core::node::NodeMetaPatch,
    ) {
        if (node == self.resolution.id()
            || matches!(
                self.kind(),
                MediaKind::Sequence | MediaKind::ParticleSystem | MediaKind::Extension
            ))
            && patch.enabled.is_some()
        {
            self.invalidate();
        }
    }
    fn needs_update(&self) -> bool {
        false
    }
    fn execution_rule(&self) -> golden_core::engine::NodeExecutionRule {
        golden_core::engine::NodeExecutionRule::passive()
    }
    fn user_container_rules(&self) -> Option<UserContainerRules> {
        // Container shape is stable while parameter values bind during project decode.
        // Catalog creation and app admission apply the source-specific policy.
        Some(UserContainerRules::new(&[
            "mapgyver.media",
            super::reference::NODE_TYPE,
            super::composition::PLACEMENT_TYPE,
            "golden.timeline.sequence",
        ]))
    }
    fn create_user_item(&self, kind: &str) -> Option<Box<dyn Node>> {
        (kind == "golden.timeline.sequence").then(|| Box::new(super::sequence::timeline()) as Box<dyn Node>)
    }
    fn destroy(&mut self, _: &mut ProcessCtx) {
        self.video_feedback.close();
        if let Some(control) = self.video_control.get() {
            control.retire_media();
        }
        self.pulses.destroy();
        self.membership.advance();
        self.source_lifecycle.advance();
    }
    fn on_structure_changed(&mut self, _: &mut ProcessCtx) {
        self.membership.advance();
        self.source_lifecycle.advance();
    }
    fn on_node_ready(&mut self, ctx: &mut ProcessCtx, creation: golden_core::node::NodeCreationContext) {
        if self.kind() == MediaKind::Extension {
            self.extension_warning.register(ctx);
        }
        if !creation.has_loaded_data() {
            super::creation::assign_first_media(ctx, self);
        }
        if std::mem::take(&mut self.pick_source_on_creation) && !creation.has_loaded_data() {
            let _ = ctx.emit_latest_custom_payload("mapgyver.media.choose-file", None, &self.node_data().meta.uuid);
        }
        self.pulses.ready();
        match self.kind() {
            MediaKind::Shader => self.set_child_warning_depth(ctx, 2),
            MediaKind::Ndi | MediaKind::Omt => self.set_child_warning_depth(ctx, 1),
            _ => {}
        }
        self.video_ready = true;
        self.sync_video_loop_parameter(ctx);
        if let Some(control) = self.video_control() {
            control.activate_media();
            let owner = self.id();
            match control.position_range().and_then(|range| {
                ctx.edits.push_from(
                    owner,
                    golden_core::edit::Edit::BindParamRuntimeRange {
                        node: self.video_current_position_ms.id(),
                        range,
                    },
                );
                self.video_feedback
                    .register(ctx)
                    .and_then(|publisher| control.set_feedback(publisher))
            }) {
                Ok(()) => ctx.clear_node_warning(self.id(), Some("video-feedback")),
                Err(error) => ctx.set_node_warning_with(self.id(), Some("video-feedback"), error, None),
            }
        }
        self.publish_video(ctx, None);
        #[cfg(feature = "video-files")]
        if self.kind() == MediaKind::Sequence
            || ctx.tree_snapshot().is_some_and(|tree| {
                tree.find_child_by_decl_id(self.id(), "timeline")
                    .and_then(|id| tree.node(id))
                    .is_some_and(|node| node.node_type == "golden.timeline.sequence")
            })
        {
            let media = super::protocol::MediaId(self.node_data().meta.uuid);
            let lifetime = self.source_lifecycle.reader();
            ctx.register_ancestor_runtime(self.id(), move |owner| {
                let Some(manager) = owner.as_any().downcast_ref::<super::MediaManagerNode>() else {
                    return Ok(false);
                };
                manager.videos.register_sequence(media, lifetime.clone());
                Ok(true)
            });
        }
        #[cfg(feature = "video-files")]
        if let Some(control) = self.video_control() {
            let control = std::sync::Arc::downgrade(&control);
            let media = super::protocol::MediaId(self.node_data().meta.uuid);
            ctx.register_ancestor_runtime(self.id(), move |owner| {
                if (owner.as_any().is::<crate::matrix::CellNode>()
                    || owner.as_any().is::<super::sequence::MediaBlockNode>())
                    && let Some(control) = control.upgrade()
                {
                    control.matrix_owned_audio(true);
                }
                let Some(manager) = owner.as_any().downcast_ref::<crate::media::MediaManagerNode>() else {
                    return Ok(false);
                };
                manager.videos.register(media, control.clone())?;
                Ok(true)
            });
        }
    }
    fn on_effective_enabled_changed(&mut self, ctx: &mut ProcessCtx, enabled: bool) {
        self.membership.advance();
        self.source_lifecycle.advance();
        if !enabled {
            self.pulses.revoke();
            self.extension_warning.clear(self, ctx);
        }
    }
    fn worker_wake_when_disabled(&self) -> bool {
        true
    }
    fn on_worker_wake(&mut self, ctx: &mut ProcessCtx) {
        self.extension_warning.apply(self, ctx);
        let Some(status) = self.video_feedback.take() else {
            return;
        };
        // Stable metadata does not become three redundant edits on every clock sample.
        if status.range_guard.is_current()
            && (self.video_length_ms.get() != status.length_ms
                || self.video_range_guard.as_ref().is_none_or(|guard| !guard.is_current()))
        {
            ctx.edits.push_from(
                self.id(),
                golden_core::edit::Edit::RefreshParamRuntimeRange {
                    node: self.video_current_position_ms.id(),
                    guard: Some(status.range_guard.clone()),
                },
            );
            ctx.set_param_feedback_guarded_from(
                self.id(),
                self.video_length_ms.id(),
                Some(ParamValue::Float(status.length_ms)),
                None,
                status.range_guard.clone(),
            );
            self.video_range_guard = Some(status.range_guard.clone());
        }
        if !status.guard.is_current() {
            return;
        }
        if self.video_playing.get() != status.playing {
            ctx.set_param_feedback_guarded_from(
                self.id(),
                self.video_playing.id(),
                Some(ParamValue::Bool(status.playing)),
                None,
                status.guard.clone(),
            );
        }
        if self.video_loop_progress.get() != status.loop_progress {
            ctx.set_param_feedback_guarded_from(
                self.id(),
                self.video_loop_progress.id(),
                Some(ParamValue::Float(status.loop_progress)),
                status.input_time,
                status.guard.clone(),
            );
        }
        if self.video_current_position_ms.get() != status.position_ms {
            ctx.set_param_feedback_guarded_from(
                self.id(),
                self.video_current_position_ms.id(),
                Some(ParamValue::Float(status.position_ms)),
                status.input_time,
                status.guard,
            );
        }
    }
    fn on_custom_event(&mut self, ctx: &mut ProcessCtx, event: golden_core::events::CustomEvent) {
        let id = self.id();
        self.pulses.result(ctx, id, &event);
    }
    fn on_param_change(&mut self, ctx: &mut ProcessCtx, parameter: golden_core::node::NodeId, old_value: ParamValue) {
        // Preset interpolation can introduce rounding noise into an unchanged pixel size.
        if parameter == self.resolution.id()
            && let ParamValue::Vec2(x, y) = old_value
            && resolution_pixels(Vec2::new(x, y)) == resolution_pixels(self.resolution.get())
        {
            return;
        }
        // Only suppress position feedback sent by the transport driving a
        // frame-sampled source. Seeks, play state, edits and routing still invalidate.
        if let Some(&(owner, position)) = self.sampled_transport.get()
            && parameter == position
            && matches!(ctx.current_event().map(|event| &event.kind),
                Some(golden_core::events::EventKind::ParamChanged {source: Some(source), ..}) if *source == owner)
        {
            if self.kind() == MediaKind::Sequence {
                self.playhead_feedback.advance();
            }
            return;
        }
        if parameter == self.video_current_position_ms.id()
            && ctx.current_event().is_some_and(|event| {
                matches!(&event.kind,
                golden_core::events::EventKind::ParamChanged { source: Some(owner), .. } if *owner == self.id())
            })
        {
            return;
        }
        if [
            self.video_playing.id(),
            self.video_length_ms.id(),
            self.video_loop_progress.id(),
        ]
        .contains(&parameter)
        {
            return;
        }
        if self.video_parameter(parameter) {
            if parameter == self.video_looping.id() {
                self.sync_video_loop_parameter(ctx);
            }
            let Some(golden_core::events::EventKind::ParamChanged { new_value: value, .. }) =
                ctx.current_event().map(|event| &event.kind)
            else {
                return;
            };
            let value = value.clone();
            self.publish_video(ctx, Some((parameter, value)));
            return;
        }
        if self.kind() == MediaKind::Matrix
            && let Some(action) = self
                .matrix_control_parameters()
                .into_iter()
                .find_map(|(action, id)| (id == parameter).then_some(action))
        {
            self.pulses.invoke(ctx, &self.node_data, action);
            return;
        }
        if parameter == self.matrix_transition_ms.id()
            && let Some(runtime) = self.matrix_runtime.get()
        {
            runtime.invalidate();
        }
        if self.kind() == MediaKind::ParticleSystem
            && parameter != self.resolution.id()
            && matches!(
                old_value,
                ParamValue::Float(_) | ParamValue::Vec2(..) | ParamValue::Vec3(..) | ParamValue::Color(..)
            )
        {
            // A newer continuous value requests a fresh sample. The renderer can still
            // deliver the preceding sample while preparing it.
            self.particle_samples.advance();
            return;
        }
        self.membership.advance();
    }
    fn project_decode_data(&mut self, data: &serde_json::Value) -> Result<(), String> {
        crate::parameters::reject_opaque(data)
    }
    fn project_prepare_declarations(
        &mut self,
        read: &mut dyn FnMut(&str) -> Result<Option<ParamValue>, String>,
    ) -> Result<(), String> {
        if let Some(value) = read("parameters/media_kind")?
            && !self.media_kind.apply_runtime_value(&value)
        {
            return Err("Media Kind declaration input must be an enum".into());
        }
        Ok(())
    }
    fn engine_validate_project_candidate(&self) -> Result<(), String> {
        if self.kind() == MediaKind::Video {
            self.video_settings()?.validate()?;
            if self.video_current_position_ms.get() != 0.0 {
                return Err("Current Position is runtime state and must start at zero".into());
            }
        }
        if self.kind().has_sender_selection() {
            super::protocol::SenderSelectionMode::parse(self.sender_selection.get_ref().as_str())?;
        }
        validate_resolution(self.resolution.get())?;
        if self.empty_cell.get_ref().as_str() != "Transparent" {
            return Err("invalid shared Matrix settings".into());
        }
        if self.supports_fit_mode() {
            MediaFitMode::parse(self.fit_mode.get_ref().as_str())?;
        }
        if ![
            "Picture",
            "Video",
            "Shader",
            "Web",
            "Webcam",
            "KinectV2",
            "SolidColor",
            "Text",
            "SharedTexture",
            "Ndi",
            "Omt",
            "Composition",
            "Matrix",
            "Sequence",
            "ParticleSystem",
            "Extension",
        ]
        .contains(&self.media_kind.get_ref().as_str())
        {
            return Err("unknown media kind".into());
        }
        if self.kind() == MediaKind::Extension && self.extension_source().is_none() {
            return Err("Extension Media requires a qualified source identity".into());
        }
        Ok(())
    }
    fn normalize_parameter_change(
        &self,
        change: &ParameterValidationContext<'_>,
    ) -> Result<Option<ParamValue>, String> {
        if change.parameter != self.video_current_position_ms.id() {
            return Ok(None);
        }
        let ParamValue::Float(value) = change.value else {
            return Err("Current Position requires a time value".into());
        };
        let control = self.video_control().ok_or("Current Position belongs to Video media")?;
        control
            .bounded_position(*value)
            .map(|value| Some(ParamValue::Float(value)))
    }
    fn validate_parameter_change(&self, change: &ParameterValidationContext<'_>) -> Result<(), String> {
        if change.parameter == self.matrix_transition_ms.id()
            && !matches!(change.value, ParamValue::Float(value) if value.fract() == 0.0)
        {
            return Err("Transition Time must be a whole number of milliseconds".into());
        }
        if self.video_parameter(change.parameter) {
            let mut settings = self.video_settings()?;
            match (change.parameter, change.value) {
                (id, ParamValue::Trigger())
                    if [self.video_play.id(), self.video_pause.id(), self.video_stop.id()].contains(&id) => {}
                (id, ParamValue::Float(value)) if id == self.video_current_position_ms.id() => {
                    settings.position_ms = *value
                }
                (id, ParamValue::Float(_)) if [self.video_start_ms.id(), self.video_end_ms.id()].contains(&id) => {
                    let Some(ParamValue::Float(start_ms)) = change.parameter_value(self.video_start_ms.id()) else {
                        return Err("Video Start requires a time value".into());
                    };
                    let Some(ParamValue::Float(end_ms)) = change.parameter_value(self.video_end_ms.id()) else {
                        return Err("Video End requires a time value".into());
                    };
                    let previous_start_ms = settings.start_ms;
                    settings.start_ms = start_ms;
                    settings.end_ms = super::video::protocol::crop_end_from_parameter(end_ms);
                    settings.validate_crop_start_change(
                        previous_start_ms,
                        self.video_control().unwrap().source_duration_ms()?,
                    )?;
                }
                (id, ParamValue::Float(value)) if id == self.video_speed.id() => settings.speed = *value,
                (id, ParamValue::Bool(value)) if id == self.video_looping.id() => settings.looping = *value,
                (id, ParamValue::Float(value)) if id == self.video_loop_start_ms.id() => {
                    let previous = settings.loop_start_ms;
                    settings.loop_start_ms = *value;
                    settings
                        .validate_loop_start_change(previous, self.video_control().unwrap().source_duration_ms()?)?;
                }
                (id, ParamValue::Float(value)) if id == self.video_auto_smooth_loop_ms.id() => {
                    settings.auto_smooth_loop_ms = *value
                }
                (id, ParamValue::Bool(value)) if id == self.video_play_at_load.id() => settings.play_at_load = *value,
                (id, ParamValue::Enum(value)) if id == self.video_on_activate.id() => {
                    settings.on_activate = super::video::protocol::VideoOnActivate::parse(value)?;
                }
                (id, ParamValue::Enum(value)) if id == self.video_on_deactivate.id() => {
                    settings.on_deactivate = super::video::protocol::VideoOnDeactivate::parse(value)?;
                }
                _ => return Err("invalid Video transport Parameter type".into()),
            }
            settings.validate()?;
        }
        if self.sender_selection_parameter() == Some(change.parameter) {
            let ParamValue::Enum(mode) = change.value else {
                return Err("sender selection must be an Enum".into());
            };
            super::protocol::SenderSelectionMode::parse(mode)?;
        }
        if change.parameter == self.resolution.id() {
            let ParamValue::Vec2(x, y) = change.value else {
                return Err("Resolution must be a Vec2 in pixels".into());
            };
            validate_resolution(Vec2::new(*x, *y))?;
        }
        if change.parameter == self.media_kind.id() && change.value != &ParamValue::Enum(kind_name(self.kind()).into())
        {
            return Err("Media kind is immutable; create another media node".into());
        }
        if change.parameter == self.extension_source.id()
            && change.value != &ParamValue::Str(self.extension_source.get_ref().clone())
        {
            return Err("Extension source identity is immutable".into());
        }
        Ok(())
    }
    fn parameter_companion_changes(
        &self,
        change: &ParameterValidationContext<'_>,
    ) -> Result<Vec<(golden_core::node::NodeId, ParamValue)>, String> {
        if self.sender_selection_parameter() != Some(change.parameter) {
            return Ok(Vec::new());
        }
        let ParamValue::Enum(value) = change.value else {
            return Err("sender selection must be an Enum".into());
        };
        let mode = super::protocol::SenderSelectionMode::parse(value)?;
        let previous = self.sender_selection().unwrap();
        if mode == previous {
            return Ok(Vec::new());
        }
        let mut values = Vec::new();
        let mut child = self
            .channels_node()
            .and_then(|id| change.node(id))
            .and_then(|node| node.node_data().first_child);
        while let Some(id) = child {
            let node = change.node(id).ok_or("media child missing")?;
            child = node.node_data().next_sibling;
            if let Some(channel) = node.as_any().downcast_ref::<super::ChannelNode>() {
                let destination = channel.sender_parameter(mode);
                if !change.is_proposed(destination) {
                    let name = channel.sender_name(previous);
                    values.push((
                        destination,
                        match mode {
                            super::protocol::SenderSelectionMode::Manual => ParamValue::Str(name),
                            super::protocol::SenderSelectionMode::Auto => ParamValue::Enum(name),
                        },
                    ));
                }
            }
        }
        Ok(values)
    }
}
fn resolution_pixels(value: Vec2) -> [u32; 2] {
    [value.x.round() as u32, value.y.round() as u32]
}

pub(super) fn validate_resolution(value: Vec2) -> Result<(), String> {
    if [value.x, value.y]
        .iter()
        .any(|axis| !axis.is_finite() || !(1.0..=16384.0).contains(axis) || axis.fract() != 0.0)
    {
        return Err("Resolution must contain whole pixels in 1..16384 per axis".into());
    }
    Ok(())
}
pub(super) fn kind_name(kind: MediaKind) -> &'static str {
    match kind {
        MediaKind::Reference => "Reference",
        MediaKind::Picture => "Picture",
        MediaKind::Video => "Video",
        MediaKind::Shader => "Shader",
        MediaKind::Web => "Web",
        MediaKind::Webcam => "Webcam",
        MediaKind::KinectV2 => "KinectV2",
        MediaKind::SolidColor => "SolidColor",
        MediaKind::Text => "Text",
        MediaKind::SharedTexture => "SharedTexture",
        MediaKind::Ndi => "Ndi",
        MediaKind::Omt => "Omt",
        MediaKind::Composition => "Composition",
        MediaKind::Matrix => "Matrix",
        MediaKind::Sequence => "Sequence",
        MediaKind::ParticleSystem => "ParticleSystem",
        MediaKind::Extension => "Extension",
    }
}
pub(super) fn parse_kind(kind: &str) -> MediaKind {
    match kind {
        "Picture" => MediaKind::Picture,
        "Video" => MediaKind::Video,
        "Shader" => MediaKind::Shader,
        "Web" => MediaKind::Web,
        "Webcam" => MediaKind::Webcam,
        "KinectV2" => MediaKind::KinectV2,
        "Text" => MediaKind::Text,
        "SharedTexture" => MediaKind::SharedTexture,
        "Ndi" => MediaKind::Ndi,
        "Omt" => MediaKind::Omt,
        "Composition" => MediaKind::Composition,
        "Matrix" => MediaKind::Matrix,
        "Sequence" => MediaKind::Sequence,
        "ParticleSystem" => MediaKind::ParticleSystem,
        "Extension" => MediaKind::Extension,
        _ => MediaKind::SolidColor,
    }
}
