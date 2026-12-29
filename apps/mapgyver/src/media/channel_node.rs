//! Variant settings are real Parameters; media-owned settings join them only in runtime projections.
use super::kinect::{KinectGradient, KinectMask, KinectMode, KinectSettings};
use super::{
    protocol::{ChannelDefinition, ChannelSource, MediaKind, SenderSelectionMode, ShaderInput, SizePolicy, WebSource},
    video::protocol::VideoSubtitleTrackInfo,
};
use crate::matrix::protocol::{GroupId, LayerId, MatrixDefinition, MatrixOutput};
use golden_core::{
    edit::Edit,
    node,
    node::{
        Node, NodeId, NodeReference, NodeUuid, ParameterHandle, ParameterValidationContext, UserContainerRules,
        UserCreatableItem,
    },
    parameter::{Color, Enum, File, ParamValue, ParameterEventBehaviour, ReferenceTargetKind, Vec2},
    process_ctx::ProcessCtx,
};
use golden_io::{RevisionGuard, RevisionSource};
use golden_video::shader::{FragmentFormat, TEXTURE_INPUTS};

use std::sync::{Arc, OnceLock};

mod audio;
mod subtitles;
mod webcam;

pub(super) fn texture_targets() -> Vec<String> {
    [
        "mapgyver.media",
        "mapgyver.media.channel",
        "mapgyver.media.reference",
        super::reference::OUTPUT_TYPE,
    ]
    .into_iter()
    .map(str::to_owned)
    .collect()
}

fn texture_reference(target: Option<NodeUuid>) -> NodeReference {
    target.map_or_else(NodeReference::empty, NodeReference::new)
}

#[cfg(native_d3d11)]
type ShaderStatus = Arc<super::shader::service::Inbox>;
#[cfg(not(native_d3d11))]
type ShaderStatus = ();

#[node("mapgyver.media.channel", label = "Channel", collapsed = false)]
#[children(
    folder(parameters, label = "Channel Parameters", short_name = "parameters", color = crate::parameters::folder_colors::MEDIA) {
        source_kind: Enum = "SolidColor" (label = "Source kind", read_only = true, persist_read_only_value = true,
            enum_options = crate::parameters::enum_options(&["Picture", "Video", "Shader", "Web", "Webcam", "KinectV2", "SolidColor", "Text", "SharedTexture", "Ndi", "Omt", "Composition", "Matrix", "Sequence", "ParticleSystem", "Extension"]));
        webcam_device: Enum = "" (label = "Camera", dependency = |node: &Self| node.kind() == MediaKind::Webcam,
            enum_domain = golden_core::parameter::ParameterEnumDomainPolicy::Open, enum_options = self.webcam_device_options());
        webcam_capture_mode: Enum = "" (label = "Capture Resolution", dependency = |node: &Self| node.kind() == MediaKind::Webcam,
            enum_domain = golden_core::parameter::ParameterEnumDomainPolicy::Open, enum_options = self.webcam_capture_mode_options());
        webcam_flip: bool = true (label = "Flip", description = "Flip the webcam image horizontally.",
            dependency = |node: &Self| node.kind() == MediaKind::Webcam);
        webcam_brightness: i32 = 0 (label = "Brightness", description = "Enable to override the device setting manually.",
            enabled = self.webcam_initial_controls.contains(&super::webcam::WebcamControl::Brightness), can_be_disabled = true,
            dependency = |node: &Self| node.kind() == MediaKind::Webcam);
        webcam_contrast: i32 = 0 (label = "Contrast", description = "Enable to override the device setting manually.",
            enabled = self.webcam_initial_controls.contains(&super::webcam::WebcamControl::Contrast), can_be_disabled = true,
            dependency = |node: &Self| node.kind() == MediaKind::Webcam);
        webcam_hue: i32 = 0 (label = "Hue", description = "Enable to override the device setting manually.",
            enabled = self.webcam_initial_controls.contains(&super::webcam::WebcamControl::Hue), can_be_disabled = true,
            dependency = |node: &Self| node.kind() == MediaKind::Webcam);
        webcam_saturation: i32 = 0 (label = "Saturation", description = "Enable to override the device setting manually.",
            enabled = self.webcam_initial_controls.contains(&super::webcam::WebcamControl::Saturation), can_be_disabled = true,
            dependency = |node: &Self| node.kind() == MediaKind::Webcam);
        webcam_sharpness: i32 = 0 (label = "Sharpness", description = "Enable to override the device setting manually.",
            enabled = self.webcam_initial_controls.contains(&super::webcam::WebcamControl::Sharpness), can_be_disabled = true,
            dependency = |node: &Self| node.kind() == MediaKind::Webcam);
        webcam_gamma: i32 = 0 (label = "Gamma", description = "Enable to override the device setting manually.",
            enabled = self.webcam_initial_controls.contains(&super::webcam::WebcamControl::Gamma), can_be_disabled = true,
            dependency = |node: &Self| node.kind() == MediaKind::Webcam);
        webcam_white_balance: i32 = 0 (label = "White Balance", description = "Enable to override the device setting manually.",
            enabled = self.webcam_initial_controls.contains(&super::webcam::WebcamControl::WhiteBalance), can_be_disabled = true,
            dependency = |node: &Self| node.kind() == MediaKind::Webcam);
        webcam_backlight_compensation: i32 = 0 (label = "Backlight Compensation", description = "Enable to override the device setting manually.",
            enabled = self.webcam_initial_controls.contains(&super::webcam::WebcamControl::BacklightCompensation), can_be_disabled = true,
            dependency = |node: &Self| node.kind() == MediaKind::Webcam);
        webcam_gain: i32 = 0 (label = "Gain", description = "Enable to override the device setting manually.",
            enabled = self.webcam_initial_controls.contains(&super::webcam::WebcamControl::Gain), can_be_disabled = true,
            dependency = |node: &Self| node.kind() == MediaKind::Webcam);
        webcam_exposure: i32 = 0 (label = "Exposure", description = "Enable to override the device setting manually.",
            enabled = self.webcam_initial_controls.contains(&super::webcam::WebcamControl::Exposure), can_be_disabled = true,
            dependency = |node: &Self| node.kind() == MediaKind::Webcam);
        webcam_focus: i32 = 0 (label = "Focus", description = "Enable to override the device setting manually.",
            enabled = self.webcam_initial_controls.contains(&super::webcam::WebcamControl::Focus), can_be_disabled = true,
            dependency = |node: &Self| node.kind() == MediaKind::Webcam);
        webcam_zoom: i32 = 0 (label = "Zoom", description = "Enable to override the device setting manually.",
            enabled = self.webcam_initial_controls.contains(&super::webcam::WebcamControl::Zoom), can_be_disabled = true,
            dependency = |node: &Self| node.kind() == MediaKind::Webcam);
        webcam_pan: i32 = 0 (label = "Pan", description = "Enable to override the device setting manually.",
            enabled = self.webcam_initial_controls.contains(&super::webcam::WebcamControl::Pan), can_be_disabled = true,
            dependency = |node: &Self| node.kind() == MediaKind::Webcam);
        webcam_tilt: i32 = 0 (label = "Tilt", description = "Enable to override the device setting manually.",
            enabled = self.webcam_initial_controls.contains(&super::webcam::WebcamControl::Tilt), can_be_disabled = true,
            dependency = |node: &Self| node.kind() == MediaKind::Webcam);
        webcam_roll: i32 = 0 (label = "Roll", description = "Enable to override the device setting manually.",
            enabled = self.webcam_initial_controls.contains(&super::webcam::WebcamControl::Roll), can_be_disabled = true,
            dependency = |node: &Self| node.kind() == MediaKind::Webcam);
        webcam_iris: i32 = 0 (label = "Iris", description = "Enable to override the device setting manually.",
            enabled = self.webcam_initial_controls.contains(&super::webcam::WebcamControl::Iris), can_be_disabled = true,
            dependency = |node: &Self| node.kind() == MediaKind::Webcam);
        kinect_mode: Enum = "RGB" (label = "Stream", enum_options = crate::parameters::enum_options(KinectMode::LABELS),
            dependency = |node: &Self| node.kind() == MediaKind::KinectV2);
        kinect_brightness: i32 = 0 [-100..100] (label = "Brightness", unit = "%", constraint_policy = "reject",
            dependency = |node: &Self| node.kind() == MediaKind::KinectV2);
        kinect_contrast: i32 = 100 [0..200] (label = "Contrast", unit = "%", constraint_policy = "reject",
            dependency = |node: &Self| node.kind() == MediaKind::KinectV2);
        kinect_saturation: i32 = 100 [0..200] (label = "Saturation", unit = "%", constraint_policy = "reject",
            dependency = |node: &Self| node.kind() == MediaKind::KinectV2);
        kinect_min_depth_mm: i32 = 500 [0..7999] (label = "Min Depth", unit = "mm", constraint_policy = "reject",
            dependency = |node: &Self| node.kind() == MediaKind::KinectV2);
        kinect_max_depth_mm: i32 = 4500 [1..8000] (label = "Max Depth", unit = "mm", constraint_policy = "reject",
            dependency = |node: &Self| node.kind() == MediaKind::KinectV2);
        kinect_gradient: Enum = "Black to White" (label = "Depth Gradient", enum_options = crate::parameters::enum_options(KinectGradient::LABELS),
            dependency = |node: &Self| node.kind() == MediaKind::KinectV2);
        kinect_mask: Enum = "Colored" (label = "User Mask", enum_options = crate::parameters::enum_options(KinectMask::LABELS),
            dependency = |node: &Self| node.kind() == MediaKind::KinectV2);
        text_content: String = String::from(super::text::DEFAULT_CONTENT) (label = "Text", widget = "multiline",
            description = "Up to 16 lines of 64 printable ASCII characters each.",
            dependency = |node: &Self| node.kind() == MediaKind::Text);
        text_size: f64 = super::text::DEFAULT_SIZE [1.0..100.0] (label = "Size", unit = "%", step = 1.0,
            description = "Line height as a percentage of the canvas height. Text shrinks to fit the canvas.",
            constraint_policy = "reject", dependency = |node: &Self| node.kind() == MediaKind::Text);
        text_h_anchor: Enum = "Center" (label = "Horizontal Anchor",
            enum_options = crate::parameters::enum_options(&["Left", "Center", "Right"]),
            constraint_policy = "reject", dependency = |node: &Self| node.kind() == MediaKind::Text);
        text_v_anchor: Enum = "Middle" (label = "Vertical Anchor",
            enum_options = crate::parameters::enum_options(&["Top", "Middle", "Bottom"]),
            constraint_policy = "reject", dependency = |node: &Self| node.kind() == MediaKind::Text);
        text_position_offset: Vec2 = Vec2::new(0.0, 0.0) [(-16384.0, -16384.0)..(16384.0, 16384.0)] (
            label = "Text Position Offset", unit = "px", description = "Move the entire text from its anchor in canvas pixels. Positive Y moves down.",
            constraint_policy = "reject", dependency = |node: &Self| node.kind() == MediaKind::Text);
        rgba: Color = Color::new(1.0, 1.0, 1.0, 1.0) [0.0..1.0] (label = "Color", description = "Straight linear-light RGBA.", constraint_policy = "reject");
        shader_format: Enum = "GLSL" (label = "Legacy Shader Format", read_only = true, persist_read_only_value = true,
            enum_options = crate::parameters::enum_options(&FragmentFormat::ALL.map(FragmentFormat::name)),
            dependency = |node: &Self| node.kind() == MediaKind::Shader);
        shader_detected_format: String = String::new() (label = "Detected Shader Format", read_only = true, transient_value = true,
            dependency = |node: &Self| node.kind() == MediaKind::Shader);
        shader_input: Enum = "Embedded" (label = "Source", enum_options = crate::parameters::enum_options(&["Embedded", "File"]),
            dependency = |node: &Self| node.kind() == MediaKind::Shader);
        // Both source values belong to the channel even while the other source is active.
        shader_code: String = String::new() (label = "Shader Code", widget = "code:shader",
            description = "Fragment source. The shader format is detected automatically.",
            dependency = |node: &Self| node.kind() == MediaKind::Shader);
        shader_file: File = File::default() (label = "Shader File", file_allowed_extensions = vec!["glsl".into(), "frag".into(), "fs".into(), "isf".into(), "json".into()],
            description = "Project-relative or absolute fragment source. Changes reload automatically.",
            dependency = |node: &Self| node.kind() == MediaKind::Shader);
        shader_pointer_smoothing: f64 = 0.0 [0.0..1000.0] (label = "Pointer Smoothing", unit = "ms", step = 10.0,
            description = "Time for the shader editor pointer position to ease to its target. Zero moves instantly.",
            dependency = |node: &Self| node.kind() == MediaKind::Shader);
        folder(shader_textures, label = "Textures", color = crate::parameters::folder_colors::SHADER_TEXTURES, collapsed = true, show_in_inspector_content = false) {
            shader_texture_0: NodeReference = NodeReference::empty() (label = "Texture 0",
                description = "iChannel0 in GLSL and ShaderToy, or the first ISF image input.",
                show_in_inspector_content = false,
                reference_target_kind = ReferenceTargetKind::AnyNode, reference_allowed_node_types = texture_targets(),
                dependency = |node: &Self| node.kind() == MediaKind::Shader);
            shader_texture_1: NodeReference = NodeReference::empty() (label = "Texture 1",
                description = "iChannel1 in GLSL and ShaderToy, or the second ISF image input.",
                show_in_inspector_content = false,
                reference_target_kind = ReferenceTargetKind::AnyNode, reference_allowed_node_types = texture_targets(),
                dependency = |node: &Self| node.kind() == MediaKind::Shader);
            shader_texture_2: NodeReference = NodeReference::empty() (label = "Texture 2",
                description = "iChannel2 in GLSL and ShaderToy, or the third ISF image input.",
                show_in_inspector_content = false,
                reference_target_kind = ReferenceTargetKind::AnyNode, reference_allowed_node_types = texture_targets(),
                dependency = |node: &Self| node.kind() == MediaKind::Shader);
            shader_texture_3: NodeReference = NodeReference::empty() (label = "Texture 3",
                description = "iChannel3 in GLSL and ShaderToy, or the fourth ISF image input.",
                show_in_inspector_content = false,
                reference_target_kind = ReferenceTargetKind::AnyNode, reference_allowed_node_types = texture_targets(),
                dependency = |node: &Self| node.kind() == MediaKind::Shader);
        }
        web_input: Enum = "URL" (label = "Source", enum_options = crate::parameters::enum_options(&["URL", "Local HTML"]),
            dependency = |node: &Self| node.kind() == MediaKind::Web);
        web_url: String = String::new() (label = "URL",
            dependency = |node: &Self| node.kind() == MediaKind::Web);
        web_file: File = File::default() (label = "HTML File", file_allowed_extensions = vec!["html".into(), "htm".into()],
            description = "Project-relative or absolute HTML entry file.",
            dependency = |node: &Self| node.kind() == MediaKind::Web);
        web_texture: NodeReference = NodeReference::empty() (label = "Texture Input",
            description = "Live Media or Channel frames for this Web page.",
            reference_target_kind = ReferenceTargetKind::AnyNode, reference_allowed_node_types = texture_targets(),
            dependency = |node: &Self| node.kind() == MediaKind::Web);
        web_reload: ParamValue = ParamValue::Trigger() (label = "Reload",
            dependency = |node: &Self| node.kind() == MediaKind::Web);
        web_mouse_position: Vec2 = Vec2::new(0.0, 0.0) [(0.0, 0.0)..(1.0, 1.0)] (
            label = "Mouse Position", description = "Normalized position measured from the top-left corner.",
            transient_value = true, dependency = |node: &Self| node.kind() == MediaKind::Web);
        web_left: bool = false (label = "Left Button", transient_value = true,
            dependency = |node: &Self| node.kind() == MediaKind::Web);
        web_middle: bool = false (label = "Middle Button", transient_value = true,
            dependency = |node: &Self| node.kind() == MediaKind::Web);
        web_right: bool = false (label = "Right Button", transient_value = true,
            dependency = |node: &Self| node.kind() == MediaKind::Web);
        web_click: ParamValue = ParamValue::Trigger() (label = "Click",
            dependency = |node: &Self| node.kind() == MediaKind::Web);
        file: File = File::default() (label = "File", description = "This channel's project-relative or native absolute source path.", dependency = |node: &Self| matches!(node.kind(), super::protocol::MediaKind::Picture | super::protocol::MediaKind::Video));
        video_loop_file: File = File::default() (label = "Loop File", description = "Optional video played after this channel's intro when Loop is enabled.", dependency = |node: &Self| node.kind() == MediaKind::Video);
        sender: String = String::new() (label = "Spout sender");
        ndi_sender: String = String::new() (label = "NDI sender",
            dependency = |node: &Self| node.kind() == MediaKind::Ndi);
        omt_sender: String = String::new() (label = "OMT sender", description = "Exact source name or omt://host:port.",
            dependency = |node: &Self| node.kind() == MediaKind::Omt);
        sender_choice: Enum = "" (label = "Sender", dependency = |node: &Self| node.kind().has_sender_selection(),
            enum_domain = golden_core::parameter::ParameterEnumDomainPolicy::Open,
            enum_options = self.sender_options.clone());
        sender_external_only: bool = false (label = "External sender default", read_only = true,
            persist_read_only_value = true, show_in_nested_inspector = false, show_in_inspector_content = false,
            dependency = |node: &Self| node.kind().has_sender_selection());
        output_kind: Enum = "Final" (label = "Matrix output", read_only = true, persist_read_only_value = true, enum_options = crate::parameters::enum_options(&["Final", "Layer", "Group"]));
        output_item: NodeReference = NodeReference::empty() (label = "Output item", read_only = true, persist_read_only_value = true, reference_target_kind = ReferenceTargetKind::AnyNode, reference_allowed_node_types = vec!["mapgyver.matrix.layer".into(), "mapgyver.matrix.group".into()]);
        folder(video_audio, label = "Audio", color = crate::parameters::folder_colors::AUDIO, enabled = true, can_be_disabled = true) {
            video_audio_track: Enum = super::video::audio_tracks::AUTOMATIC (
                label = "Track", description = "Embedded audio from this channel's Video File. Automatic follows the file's default. A missing selected track is silent. Separate loop files use Automatic.",
                enum_domain = golden_core::parameter::ParameterEnumDomainPolicy::Open,
                enum_options = super::video::audio_tracks::default_options(), dependency = |node: &Self| node.kind() == MediaKind::Video);
            audio_left: Enum = crate::audio::voice::LEFT (label = "Left output", enum_domain = golden_core::parameter::ParameterEnumDomainPolicy::Open,
                enum_options = crate::audio::voice::default_options(), dependency = |node: &Self| matches!(node.kind(), MediaKind::Video | MediaKind::Ndi));
            audio_right: Enum = crate::audio::voice::RIGHT (label = "Right output", enum_domain = golden_core::parameter::ParameterEnumDomainPolicy::Open,
                enum_options = crate::audio::voice::default_options(), dependency = |node: &Self| matches!(node.kind(), MediaKind::Video | MediaKind::Ndi));
            audio_gain: f64 = 0.0 [-120.0..24.0] (label = "Volume", unit = "dB", description = "Audio gain for this channel.",
                dependency = |node: &Self| matches!(node.kind(), MediaKind::Video | MediaKind::Ndi));
            video_loop_audio: File = File::default() (label = "Loop Audio File", description = "Optional audio played from the start of the repeat section through this channel's outputs.", dependency = |node: &Self| node.kind() == MediaKind::Video);
        }
        folder(video_subtitles, label = "Subtitles", color = crate::parameters::folder_colors::ORGANIZATION, description = "Subtitle settings for this Video channel.", enabled = false, can_be_disabled = true) {
            video_subtitle_track: Enum = "None" (
                label = "Track", description = "Choose None, a separate subtitle File, or a track embedded in this channel's Video File.",
                enum_domain = golden_core::parameter::ParameterEnumDomainPolicy::Open,
                enum_options = super::video::protocol::subtitle_track_options(&[]),
                dependency = |node: &Self| node.kind() == MediaKind::Video);
            video_subtitle_file: File = File::default() (
                label = "File", description = "UTF-8 SubRip (.srt) or WebVTT (.vtt), relative to the project or an absolute path.",
                file_allowed_extensions = vec!["srt".into(), "vtt".into()],
                dependency = |node: &Self| node.kind() == MediaKind::Video);
            video_subtitle_size: f64 = 5.0 [1.0..25.0] (
                label = "Size", description = "Font size as a percentage of source height.", unit = "%",
                constraint_policy = "reject", dependency = |node: &Self| node.kind() == MediaKind::Video);
            video_subtitle_font: String = "sans-serif".to_string() (
                label = "Font", description = "Font family. An available system font is used if this family is missing.",
                dependency = |node: &Self| node.kind() == MediaKind::Video);
            video_subtitle_position: Vec2 = Vec2::new(0.5, 0.9) [(0.0, 0.0)..(1.0, 1.0)] (
                label = "Positioning", description = "Normalized horizontal center and bottom edge, from the top left.",
                constraint_policy = "reject", dependency = |node: &Self| node.kind() == MediaKind::Video);
        }
    }
)]
pub struct ChannelNode {
    #[potential_node(decl_id = "text_effects")]
    text_effects: golden_core::node::PotentialNodeHandle,
    #[state(default = Default::default())]
    webcam_initial_controls: std::collections::BTreeSet<super::webcam::WebcamControl>,
    #[state(default = Default::default())]
    #[cfg_attr(not(webcam_runtime), allow(dead_code))]
    webcam_discovery: webcam::Discovery,
    #[state(default = super::sender_catalog::Snapshot::default().options)]
    sender_options: golden_core::parameter::ParameterEnumOptions,
    #[state(default = RevisionSource::default())]
    revision: RevisionSource,
    #[state(default = RevisionSource::default())]
    source_lifecycle: RevisionSource,
    #[state(default = Default::default())]
    shader_schema: super::shader::SchemaState,
    #[state(default = Default::default())]
    #[cfg_attr(not(native_d3d11), allow(dead_code))]
    shader_status: ShaderStatus,
    #[state(default = Default::default())]
    #[cfg_attr(not(web_runtime), allow(dead_code))]
    web_schema: Option<super::web::ControlSchema>,
    #[state(default = Default::default())]
    #[cfg_attr(not(web_runtime), allow(dead_code))]
    web_schema_pending: bool,
    #[state(default = Default::default())]
    #[cfg_attr(not(web_runtime), allow(dead_code))]
    web_controls: super::web::ChannelInput,
    #[state(default = Default::default())]
    kinect_live: Arc<super::kinect::LiveSettings>,
    #[state(default = 0)]
    picture_reload: u64,
    #[state(default = OnceLock::new())]
    matrix_playback: OnceLock<crate::matrix::playback::PlaybackControl>,
    #[state(default = None)]
    video_binding: Option<Arc<super::video::bindings::Registration>>,
    #[state(default = OnceLock::new())]
    ndi_audio: OnceLock<Arc<crate::audio::voice::Binding>>,
    #[state(default = Default::default())]
    video_audio_option_ids: [Option<NodeUuid>; 3],
    #[state(default = None)]
    video_subtitle_binding: Option<(NodeId, NodeUuid)>,
    #[state(default = Default::default())]
    video_subtitle_tracks: Arc<[VideoSubtitleTrackInfo]>,
}
impl ChannelNode {
    pub(super) fn text_effects(&self) -> Option<NodeId> {
        self.text_effects.current_id()
    }

    pub(super) fn text_placement(&self, values: &super::sequence::animation::Samples) -> super::text::Placement {
        use super::sequence::animation::read;
        let x = match read(values, &self.text_h_anchor).as_str() {
            "Left" => 0.0,
            "Right" => 1.0,
            _ => 0.5,
        };
        let y = match read(values, &self.text_v_anchor).as_str() {
            "Top" => 0.0,
            "Bottom" => 1.0,
            _ => 0.5,
        };
        let offset = read(values, &self.text_position_offset);
        super::text::Placement {
            anchor: [x, y],
            offset: [offset.x as f32, offset.y as f32],
        }
    }

    fn register_video(&mut self, ctx: &mut ProcessCtx) {
        if let Some(binding) = self.video_binding.take() {
            binding.release();
        }
        if self.kind() == super::protocol::MediaKind::Video {
            let binding = super::video::bindings::Registration::new(
                super::protocol::ChannelId(self.node_data().meta.uuid),
                super::assets::parse_file(self.file.get_ref().as_str()).expect("validated Video File"),
                self.video_loop_files().expect("validated Video loop files"),
            );
            let watch = ctx
                .node_waker()
                .map_err(|error| error.to_string())
                .and_then(|waker| binding.watch_subtitle_tracks(waker));
            match watch {
                Ok(()) => ctx.clear_node_warning(self.id(), Some("video-subtitle-tracks")),
                Err(error) => ctx.set_node_warning_with(self.id(), Some("video-subtitle-tracks"), error, None),
            }
            if let Some(parent) = self.node_data().parent {
                binding.announce(ctx, self.id(), parent);
            }
            self.video_binding = Some(binding);
            self.attach_video_audio(ctx);
            self.publish_video_subtitles(ctx);
            self.refresh_subtitle_tracks(ctx);
            self.refresh_audio_options(ctx);
        }
    }

    fn video_loop_files(&self) -> Result<super::video::bindings::LoopFiles, String> {
        Ok(super::video::bindings::LoopFiles {
            picture: super::assets::parse_file(self.video_loop_file.get_ref().as_str())?,
            audio: super::assets::parse_file(self.video_loop_audio.get_ref().as_str())?,
        })
    }
    pub(super) fn initialize_sender_defaults(
        &mut self,
        options: golden_core::parameter::ParameterEnumOptions,
        external_only: bool,
    ) {
        assert!(
            !self.sender_choice.is_bound(),
            "sender defaults require a detached channel"
        );
        self.sender_options = options;
        self.sender_external_only = ParameterHandle::new(external_only);
    }
    pub(super) fn sender_external_only(&self) -> bool {
        self.sender_external_only.get()
    }
    pub(crate) fn sender_parameter(&self, mode: super::protocol::SenderSelectionMode) -> NodeId {
        match mode {
            super::protocol::SenderSelectionMode::Manual if self.kind() == MediaKind::Ndi => self.ndi_sender.id(),
            super::protocol::SenderSelectionMode::Manual if self.kind() == MediaKind::Omt => self.omt_sender.id(),
            super::protocol::SenderSelectionMode::Manual => self.sender.id(),
            super::protocol::SenderSelectionMode::Auto => self.sender_choice.id(),
        }
    }
    pub(crate) fn sender_name(&self, mode: super::protocol::SenderSelectionMode) -> String {
        match mode {
            super::protocol::SenderSelectionMode::Manual if self.kind() == MediaKind::Ndi => {
                self.ndi_sender.get_ref().clone()
            }
            super::protocol::SenderSelectionMode::Manual if self.kind() == MediaKind::Omt => {
                self.omt_sender.get_ref().clone()
            }
            super::protocol::SenderSelectionMode::Manual => self.sender.get_ref().clone(),
            super::protocol::SenderSelectionMode::Auto => self.sender_choice.get_ref().as_str().to_owned(),
        }
    }
    pub(crate) fn from_definition(label: String, definition: ChannelDefinition) -> Self {
        let mut node = Self::new();
        let presentation = node.node_data().meta.presentation.clone();
        node.node_data_mut().meta = golden_core::node::NodeMeta::new(label).with_presentation(presentation);
        if definition.media_kind().has_authored_channel_variants() {
            let permissions = &mut node.node_data_mut().meta.user_permissions;
            permissions.can_edit_name = true;
            permissions.can_remove_and_duplicate = true;
        }
        macro_rules! seed {
            ($field:ident, $value:expr) => {
                node.$field = ParameterHandle::new($value);
            };
        }
        seed!(
            source_kind,
            Enum::new(super::media_node::kind_name(definition.media_kind()))
        );
        match definition.source {
            ChannelSource::Reference { .. } => {
                unreachable!("Reference outputs use an identity-only node")
            }
            ChannelSource::SolidColor { rgba } => {
                seed!(
                    rgba,
                    Color::new(rgba[0].into(), rgba[1].into(), rgba[2].into(), rgba[3].into())
                );
            }
            ChannelSource::Text { text, size, rgba } => {
                seed!(text_content, text);
                seed!(text_size, size);
                seed!(
                    rgba,
                    Color::new(rgba[0].into(), rgba[1].into(), rgba[2].into(), rgba[3].into())
                );
            }
            ChannelSource::Webcam { settings } => {
                node.seed_webcam(settings);
            }
            ChannelSource::KinectV2 { settings } => {
                seed!(kinect_mode, Enum::new(settings.mode.label()));
                seed!(kinect_brightness, settings.brightness);
                seed!(kinect_contrast, settings.contrast);
                seed!(kinect_saturation, settings.saturation);
                seed!(kinect_min_depth_mm, settings.min_depth_mm);
                seed!(kinect_max_depth_mm, settings.max_depth_mm);
                seed!(kinect_gradient, Enum::new(settings.gradient.label()));
                seed!(kinect_mask, Enum::new(settings.mask.label()));
            }
            ChannelSource::Web { input, texture } => {
                seed!(web_texture, texture_reference(texture));
                match input {
                    WebSource::Url { url } => {
                        seed!(web_url, url);
                    }
                    WebSource::LocalHtml { file } => {
                        seed!(web_input, Enum::new("Local HTML"));
                        seed!(
                            web_file,
                            File::new(file.as_ref().map(super::assets::locator_path).unwrap_or_default())
                        );
                    }
                }
            }
            ChannelSource::Shader {
                format,
                input,
                textures,
            } => {
                seed!(shader_format, Enum::new(format.name()));
                let [first, second, third, fourth] = textures.map(texture_reference);
                seed!(shader_texture_0, first);
                seed!(shader_texture_1, second);
                seed!(shader_texture_2, third);
                seed!(shader_texture_3, fourth);
                match input {
                    ShaderInput::Embedded { code } => {
                        seed!(shader_code, code.to_string());
                    }
                    ShaderInput::File { file } => {
                        seed!(shader_input, Enum::new("File"));
                        seed!(
                            shader_file,
                            File::new(file.as_ref().map(super::assets::locator_path).unwrap_or_default())
                        );
                    }
                }
            }
            ChannelSource::Picture { file } | ChannelSource::Video { file } => {
                seed!(
                    file,
                    File::new(file.as_ref().map(super::assets::locator_path).unwrap_or_default())
                );
            }
            ChannelSource::Composition { .. }
            | ChannelSource::Sequence { .. }
            | ChannelSource::ParticleSystem
            | ChannelSource::Extension => {}
            ChannelSource::Spout { sender } => {
                let name = sender.unwrap_or_default();
                seed!(sender, name.clone());
                seed!(sender_choice, Enum::new(name));
            }
            ChannelSource::Omt { sender } => {
                let name = sender.clone().unwrap_or_default();
                seed!(omt_sender, name.clone());
                seed!(sender_choice, Enum::new(name));
            }
            ChannelSource::Ndi { sender } => {
                let name = sender.unwrap_or_default();
                seed!(ndi_sender, name.clone());
                seed!(sender_choice, Enum::new(name));
            }
            ChannelSource::Matrix { output } => match output {
                MatrixOutput::Final { .. } => {
                    let _ = node.matrix_playback.set(Default::default());
                }
                MatrixOutput::Layer { layer } => {
                    seed!(output_kind, Enum::new("Layer"));
                    seed!(output_item, NodeReference::new(layer.0));
                }
                MatrixOutput::Group { group } => {
                    seed!(output_kind, Enum::new("Group"));
                    seed!(output_item, NodeReference::new(group.0));
                }
            },
        }
        node
    }
    fn kinect_settings(&self) -> Result<KinectSettings, String> {
        Ok(KinectSettings {
            mode: KinectMode::parse(self.kinect_mode.get_ref().as_str())?,
            brightness: self.kinect_brightness.get(),
            contrast: self.kinect_contrast.get(),
            saturation: self.kinect_saturation.get(),
            min_depth_mm: self.kinect_min_depth_mm.get(),
            max_depth_mm: self.kinect_max_depth_mm.get(),
            gradient: KinectGradient::parse(self.kinect_gradient.get_ref().as_str())?,
            mask: KinectMask::parse(self.kinect_mask.get_ref().as_str())?,
        })
    }
    #[cfg(kinect_runtime)]
    pub(super) fn kinect_control(&self) -> Arc<super::kinect::LiveSettings> {
        self.kinect_live.clone()
    }

    pub(crate) fn kind(&self) -> super::protocol::MediaKind {
        super::media_node::parse_kind(self.source_kind.get_ref().as_str())
    }
    pub(crate) fn is_matrix_final(&self) -> bool {
        self.kind() == super::protocol::MediaKind::Matrix && self.output_kind.get_ref().as_str() == "Final"
    }
    pub(crate) fn matrix_item(&self) -> Option<crate::matrix::protocol::MatrixItemId> {
        if self.kind() != super::protocol::MediaKind::Matrix {
            return None;
        }
        match self.output_kind.get_ref().as_str() {
            "Layer" => Some(crate::matrix::protocol::MatrixItemId::Layer {
                id: LayerId(self.output_item.get_ref().uuid),
            }),
            "Group" => Some(crate::matrix::protocol::MatrixItemId::Group {
                id: GroupId(self.output_item.get_ref().uuid),
            }),
            _ => None,
        }
    }
    pub(crate) fn definition(&self, media: &super::MediaNode, engine: &crate::app::AppEngine) -> ChannelDefinition {
        self.definition_with_samples(media, engine, &Default::default())
    }
    pub(super) fn definition_with_samples(
        &self,
        media: &super::MediaNode,
        engine: &crate::app::AppEngine,
        sampled: &super::sequence::preset_track::SampledSettings,
    ) -> ChannelDefinition {
        let values = &sampled.values;
        let size = media.size_policy_with_samples(engine, sampled);
        let canvas = match size {
            SizePolicy::Automatic => super::resolution::default_canvas(),
            SizePolicy::Fixed { extent } => extent,
        };
        let settings = media.matrix_settings();
        let source = match self.source_kind.get_ref().as_str() {
            "Webcam" => ChannelSource::Webcam {
                settings: self.webcam_settings(engine),
            },
            "KinectV2" => ChannelSource::KinectV2 {
                settings: self.kinect_settings().expect("validated Kinect settings"),
            },
            "Web" => ChannelSource::Web {
                texture: (!self.web_texture.get_ref().is_empty()).then(|| self.web_texture.get_ref().uuid),
                input: if self.web_input.get_ref().as_str() == "Local HTML" {
                    WebSource::LocalHtml {
                        file: super::web::parse_file(self.web_file.get_ref().as_str()).expect("validated Web file"),
                    }
                } else {
                    WebSource::Url {
                        url: self.web_url.get_ref().clone(),
                    }
                },
            },
            "Shader" => {
                let (hint, input) = self.shader_source();
                let format = match &input {
                    ShaderInput::Embedded { code } => self
                        .shader_schema
                        .source
                        .as_ref()
                        .filter(|(_, cached, _)| cached == &input)
                        .map_or_else(|| super::shader::detect(code, None, hint), |(format, _, _)| *format),
                    ShaderInput::File { .. } => hint,
                };
                ChannelSource::Shader {
                    format,
                    input,
                    textures: self.shader_textures().map(|parameter| {
                        let target = parameter.get_ref();
                        (!target.is_empty()).then_some(target.uuid)
                    }),
                }
            }
            "Video" => ChannelSource::Video {
                file: super::assets::parse_file(self.file.get_ref().as_str()).expect("validated Video File"),
            },
            "Picture" => ChannelSource::Picture {
                file: super::assets::parse_file(self.file.get_ref().as_str()).expect("validated Picture File"),
            },
            "Composition" => ChannelSource::Composition { canvas },
            "Sequence" => ChannelSource::Sequence { canvas },
            "ParticleSystem" => ChannelSource::ParticleSystem,
            "Text" => {
                let c = super::sequence::animation::read(values, &self.rgba);
                ChannelSource::Text {
                    text: super::sequence::animation::read(values, &self.text_content),
                    size: super::sequence::animation::read(values, &self.text_size),
                    rgba: [c.red as f32, c.green as f32, c.blue as f32, c.alpha as f32],
                }
            }
            kind @ ("SharedTexture" | "Ndi" | "Omt") => {
                let name = self.sender_name(media.sender_selection().unwrap());
                let sender = (!name.is_empty()).then_some(name);
                match kind {
                    "Ndi" => ChannelSource::Ndi { sender },
                    "Omt" => ChannelSource::Omt { sender },
                    _ => ChannelSource::Spout { sender },
                }
            }
            "Matrix" => ChannelSource::Matrix {
                output: match self.output_kind.get_ref().as_str() {
                    "Layer" => MatrixOutput::Layer {
                        layer: LayerId(self.output_item.get_ref().uuid),
                    },
                    "Group" => MatrixOutput::Group {
                        group: GroupId(self.output_item.get_ref().uuid),
                    },
                    _ => MatrixOutput::Final {
                        definition: MatrixDefinition {
                            canvas,
                            empty_cell: settings.empty_cell,
                        },
                    },
                },
            },
            "Extension" => ChannelSource::Extension,
            _ => {
                let c = super::sequence::animation::read(values, &self.rgba);
                ChannelSource::SolidColor {
                    rgba: [c.red as f32, c.green as f32, c.blue as f32, c.alpha as f32],
                }
            }
        };
        ChannelDefinition {
            source,
            size,
            fit_mode: media.fit_mode_with_samples(values),
        }
    }
    pub(crate) fn parameter_edits(
        &self,
        engine: &crate::app::AppEngine,
        source: ChannelSource,
        mode: super::protocol::SenderSelectionMode,
    ) -> Result<Vec<Edit>, String> {
        let mut values = Vec::new();
        match source {
            ChannelSource::Webcam { settings } => {
                return self.webcam_edits(engine, settings);
            }
            ChannelSource::KinectV2 { settings } => {
                return Ok(vec![Edit::SetParamsAtomic {
                    values: vec![
                        (self.kinect_mode.id(), ParamValue::Enum(settings.mode.label().into())),
                        (self.kinect_brightness.id(), ParamValue::Int(settings.brightness)),
                        (self.kinect_contrast.id(), ParamValue::Int(settings.contrast)),
                        (self.kinect_saturation.id(), ParamValue::Int(settings.saturation)),
                        (self.kinect_min_depth_mm.id(), ParamValue::Int(settings.min_depth_mm)),
                        (self.kinect_max_depth_mm.id(), ParamValue::Int(settings.max_depth_mm)),
                        (
                            self.kinect_gradient.id(),
                            ParamValue::Enum(settings.gradient.label().into()),
                        ),
                        (self.kinect_mask.id(), ParamValue::Enum(settings.mask.label().into())),
                    ],
                    behaviour: ParameterEventBehaviour::Append,
                }]);
            }
            ChannelSource::Shader {
                format,
                input,
                textures,
            } => {
                values.push((self.shader_format.id(), ParamValue::Enum(format.name().into())));
                values.extend(
                    self.shader_textures()
                        .into_iter()
                        .zip(textures)
                        .map(|(parameter, target)| (parameter.id(), ParamValue::Reference(texture_reference(target)))),
                );
                match input {
                    ShaderInput::Embedded { code } => values.extend([
                        (self.shader_input.id(), ParamValue::Enum("Embedded".into())),
                        (self.shader_code.id(), ParamValue::Str(code.to_string())),
                    ]),
                    ShaderInput::File { file } => values.extend([
                        (self.shader_input.id(), ParamValue::Enum("File".into())),
                        (
                            self.shader_file.id(),
                            ParamValue::File(
                                file.as_ref()
                                    .map(super::assets::locator_path)
                                    .unwrap_or_default()
                                    .to_owned(),
                            ),
                        ),
                    ]),
                }
            }
            ChannelSource::SolidColor { rgba } => values.push((
                self.rgba.id(),
                ParamValue::Color(rgba[0].into(), rgba[1].into(), rgba[2].into(), rgba[3].into()),
            )),
            ChannelSource::Text { text, size, rgba } => values.extend([
                (self.text_content.id(), ParamValue::Str(text)),
                (self.text_size.id(), ParamValue::Float(size)),
                (
                    self.rgba.id(),
                    ParamValue::Color(rgba[0].into(), rgba[1].into(), rgba[2].into(), rgba[3].into()),
                ),
            ]),
            ChannelSource::Web { input, texture } => {
                values.push((self.web_texture.id(), ParamValue::Reference(texture_reference(texture))));
                match input {
                    WebSource::Url { url } => values.extend([
                        (self.web_input.id(), ParamValue::Enum("URL".into())),
                        (self.web_url.id(), ParamValue::Str(url)),
                    ]),
                    WebSource::LocalHtml { file } => values.extend([
                        (self.web_input.id(), ParamValue::Enum("Local HTML".into())),
                        (
                            self.web_file.id(),
                            ParamValue::File(
                                file.as_ref()
                                    .map(super::assets::locator_path)
                                    .unwrap_or_default()
                                    .to_owned(),
                            ),
                        ),
                    ]),
                }
            }
            ChannelSource::Picture { file } | ChannelSource::Video { file } => values.push((
                self.file.id(),
                ParamValue::File(
                    file.as_ref()
                        .map(super::assets::locator_path)
                        .unwrap_or_default()
                        .to_owned(),
                ),
            )),
            ChannelSource::Reference { .. }
            | ChannelSource::Composition { .. }
            | ChannelSource::Sequence { .. }
            | ChannelSource::ParticleSystem
            | ChannelSource::Extension
            | ChannelSource::Matrix { .. } => {
                return Err("derived outputs have no authored channel settings".into());
            }
            ChannelSource::Spout { sender } | ChannelSource::Ndi { sender } | ChannelSource::Omt { sender } => {
                let sender = sender.unwrap_or_default();
                values.push((
                    self.sender_parameter(mode),
                    match mode {
                        super::protocol::SenderSelectionMode::Manual => ParamValue::Str(sender),
                        super::protocol::SenderSelectionMode::Auto => ParamValue::Enum(sender),
                    },
                ))
            }
        }
        Ok(values
            .into_iter()
            .map(|(node, value)| Edit::SetParam {
                node,
                value,
                behaviour: ParameterEventBehaviour::Append,
            })
            .collect())
    }
    fn shader_textures(&self) -> [&ParameterHandle<NodeReference>; TEXTURE_INPUTS] {
        [
            &self.shader_texture_0,
            &self.shader_texture_1,
            &self.shader_texture_2,
            &self.shader_texture_3,
        ]
    }

    pub(crate) fn guard(&self) -> RevisionGuard {
        let reader = self.revision.reader();
        reader.guard_at(reader.current())
    }
    pub(super) fn preview_revision(&self) -> u64 {
        self.revision.reader().current()
    }
    pub(crate) fn route_guard(&self) -> RevisionGuard {
        let reader = self.source_lifecycle.reader();
        reader.guard_at(reader.current())
    }
    #[cfg(web_runtime)]
    pub(super) fn web_controls(&self) -> Arc<super::web::input::Controls> {
        self.web_controls.clone()
    }
    #[cfg(web_runtime)]
    fn publish_web_values(&self, ctx: &ProcessCtx) {
        if let Some(tree) = ctx.tree_snapshot() {
            self.web_controls
                .set_values(super::web::declarations::capture(tree, self.id()));
        }
    }
    #[cfg(web_runtime)]
    fn on_web_parameter(&self, ctx: &ProcessCtx, parameter: NodeId) {
        use golden_core::events::EventKind;
        use golden_video::web::Button;
        let Some(EventKind::ParamChanged { new_value, .. }) = ctx.current_event().map(|event| &event.kind) else {
            return;
        };
        match new_value {
            ParamValue::Vec2(x, y) if parameter == self.web_mouse_position.id() => self.web_controls.position([*x, *y]),
            ParamValue::Bool(down) if parameter == self.web_left.id() => self.web_controls.button(Button::Left, *down),
            ParamValue::Bool(down) if parameter == self.web_middle.id() => {
                self.web_controls.button(Button::Middle, *down)
            }
            ParamValue::Bool(down) if parameter == self.web_right.id() => {
                self.web_controls.button(Button::Right, *down)
            }
            ParamValue::Trigger() if parameter == self.web_click.id() => self.web_controls.click(),
            ParamValue::Trigger() if parameter == self.web_reload.id() => self.web_controls.reload(),
            _ if ctx
                .tree_snapshot()
                .and_then(|tree| tree.node(parameter))
                .is_some_and(|node| super::web::is_control(&node.decl_id)) =>
            {
                self.publish_web_values(ctx);
                self.web_controls.activate();
            }
            _ => {}
        }
    }
    pub(super) fn file_parameter(&self) -> NodeId {
        self.file.id()
    }
    pub(crate) fn picture_reload_generation(&self) -> u64 {
        self.picture_reload
    }
    pub(super) fn reload_picture(&mut self) {
        self.picture_reload = self
            .picture_reload
            .checked_add(1)
            .expect("Picture reload generation exhausted");
        self.revision.advance();
    }
    pub(crate) fn matrix_playback(&self) -> Option<&crate::matrix::playback::PlaybackControl> {
        self.is_matrix_final()
            .then(|| self.matrix_playback.get_or_init(Default::default))
    }
    pub(crate) fn observed_matrix_playback(&self) -> Option<&crate::matrix::playback::PlaybackControl> {
        self.matrix_playback.get().filter(|_| self.is_matrix_final())
    }
    fn invalidate(&self) {
        self.revision.advance();
        if let Some(control) = self.matrix_playback.get() {
            control.invalidate();
            control.binding().invalidate_videos();
            control.invalidate_applications();
        }
    }

    pub(super) fn shader_source(&self) -> (FragmentFormat, ShaderInput) {
        let legacy = FragmentFormat::from_name(self.shader_format.get_ref().as_str()).unwrap_or_default();
        if self.shader_input.get_ref().as_str() == "File" {
            let file = super::assets::parse_file(self.shader_file.get_ref().as_str()).unwrap_or_default();
            let hint = file.as_ref().and_then(super::shader::file_hint).unwrap_or_default();
            let hint = if legacy == FragmentFormat::FragCoord && hint == FragmentFormat::Glsl {
                legacy
            } else {
                hint
            };
            (hint, ShaderInput::File { file })
        } else {
            (
                legacy,
                ShaderInput::Embedded {
                    code: Arc::from(self.shader_code.get_ref().as_str()),
                },
            )
        }
    }

    #[cfg(all(windows, feature = "native-video"))]
    pub(super) fn shader_status(&self) -> Arc<super::shader::service::Inbox> {
        self.shader_status.clone()
    }

    #[cfg(all(windows, feature = "native-video"))]
    pub(super) fn shader_file_revision(&self) -> Option<uuid::Uuid> {
        let (hint, input) = self.shader_source();
        self.shader_status
            .get()
            .filter(|status| status.input == input && status.hint == hint)?
            .file_revision
    }

    fn sync_shader_source(&mut self, ctx: &mut ProcessCtx) {
        if self.kind() != MediaKind::Shader {
            return;
        }
        let (hint, input) = self.shader_source();
        #[cfg(all(windows, feature = "native-video"))]
        let status = self
            .shader_status
            .get()
            .filter(|status| status.input == input && status.hint == hint);
        let format = match &input {
            ShaderInput::Embedded { code } => super::shader::detect(code, None, hint),
            #[cfg(all(windows, feature = "native-video"))]
            ShaderInput::File { .. } => status.as_ref().map_or(hint, |status| status.format),
            #[cfg(not(all(windows, feature = "native-video")))]
            ShaderInput::File { .. } => hint,
        };
        let name = match &input {
            ShaderInput::File { file: None } => "",
            ShaderInput::Embedded { code } if code.trim().is_empty() => "",
            _ => format.name(),
        };
        if self.shader_detected_format.get_ref() != name {
            self.shader_detected_format.set(ctx, name.to_owned());
        }
        let revision = match &input {
            #[cfg(all(windows, feature = "native-video"))]
            ShaderInput::File { .. } => status.as_ref().and_then(|status| status.file_revision),
            _ => None,
        };
        let changed = self.shader_schema.source.as_ref() != Some(&(format, input.clone(), revision));
        if changed {
            self.shader_schema.declarations = match &input {
                ShaderInput::Embedded { code } => Some(super::shader::uniforms::declarations(format, code)),
                ShaderInput::File { file: None } => Some(Ok(Arc::default())),
                #[cfg(all(windows, feature = "native-video"))]
                ShaderInput::File { .. } => status.as_ref().and_then(|status| status.declarations.clone()),
                #[cfg(not(all(windows, feature = "native-video")))]
                ShaderInput::File { .. } => None,
            };
            self.shader_schema.source = Some((format, input, revision));
        }
        let id = self.id();
        if changed || self.shader_schema.pending || ctx.has_structure_changed() {
            let declarations = self
                .shader_schema
                .declarations
                .as_ref()
                .and_then(|result| result.as_ref().ok());
            let uniforms_pending = declarations.is_some_and(|declarations| {
                super::shader::uniforms::sync(ctx, id, declarations, changed || self.shader_schema.pending)
            });
            let textures_pending = super::shader::textures::sync(
                ctx,
                id,
                self.shader_textures().map(|slot| slot.id()),
                declarations.map(AsRef::as_ref),
            );
            self.shader_schema.pending = uniforms_pending || textures_pending;
        }
        let declaration_error = self
            .shader_schema
            .declarations
            .as_ref()
            .and_then(|declarations| declarations.as_ref().err());
        #[cfg(all(windows, feature = "native-video"))]
        let error = status
            .as_ref()
            .and_then(|status| status.error.as_ref())
            .or(declaration_error);
        #[cfg(not(all(windows, feature = "native-video")))]
        let error = declaration_error;
        if self.shader_schema.error.as_ref() != error {
            let error = error.cloned();
            if let Some(detail) = &error {
                ctx.set_node_warning_with(id, Some("shader-compile"), "Shader could not be compiled", Some(detail));
            } else {
                ctx.clear_node_warning(id, Some("shader-compile"));
            }
            self.shader_schema.error = error;
        }
    }

    #[cfg(web_runtime)]
    fn activate_web_source(&self) {
        if self.node_data().effective_enabled
            && if self.web_input.get_ref().as_str() == "Local HTML" {
                !self.web_file.get_ref().as_str().is_empty()
            } else {
                !self.web_url.get_ref().is_empty()
            }
        {
            self.web_controls.probe();
        }
    }

    #[cfg(web_runtime)]
    fn sync_web_source(&mut self, ctx: &mut ProcessCtx) {
        if self.kind() != MediaKind::Web {
            return;
        }
        let Some(declaration) = self.web_controls.declaration() else {
            return;
        };
        let changed = self
            .web_schema
            .as_ref()
            .is_none_or(|current| !Arc::ptr_eq(current, &declaration));
        if changed || self.web_schema_pending || ctx.has_structure_changed() {
            self.web_schema_pending =
                super::web::declarations::sync(ctx, self.id(), Some(&declaration), changed || self.web_schema_pending);
            self.web_schema = Some(declaration);
        }
    }

    #[cfg(web_runtime)]
    fn web_source_changed(&mut self, ctx: &mut ProcessCtx) {
        use golden_core::events::EventKind;
        if self.kind() != MediaKind::Web {
            return;
        }
        let active = if self.web_input.get_ref().as_str() == "Local HTML" {
            self.web_file.id()
        } else {
            self.web_url.id()
        };
        if ctx.events.iter().any(|event| {
            matches!(&event.kind, EventKind::ParamChanged { param, old_value, new_value, .. }
            if (*param == self.web_input.id() || *param == active) && old_value != new_value)
        }) {
            self.source_lifecycle.advance();
            self.web_controls.clear();
            self.web_schema = None;
            self.web_schema_pending = false;
            super::web::declarations::sync(ctx, self.id(), None, false);
            self.activate_web_source();
        }
    }
}
#[node("mapgyver.media.channel", from_struct)]
impl Node for ChannelNode {
    fn project_migrate_children<'a>(
        &self,
        children: &'a [golden_core::engine::ProjectNodeRecord],
    ) -> Result<std::borrow::Cow<'a, [golden_core::engine::ProjectNodeRecord]>, String> {
        if let std::borrow::Cow::Owned(migrated) = super::text::migrate_effects(children) {
            return Ok(std::borrow::Cow::Owned(migrated));
        }
        let children = super::shader::migrate_texture_folder(children)?;
        match children {
            std::borrow::Cow::Borrowed(children) => webcam::migrate(children),
            std::borrow::Cow::Owned(children) => {
                let migrated = match webcam::migrate(&children)? {
                    std::borrow::Cow::Owned(migrated) => migrated,
                    std::borrow::Cow::Borrowed(_) => children,
                };
                Ok(std::borrow::Cow::Owned(migrated))
            }
        }
    }

    fn project_preserve_identity(&self) -> bool {
        super::sequence::outputs::row(self).is_some()
            || (self.kind() == MediaKind::Extension && self.node_data().meta.decl_id.0.starts_with("view/"))
            || (self.kind() == MediaKind::ParticleSystem && self.node_data().meta.decl_id.0.starts_with("room/"))
    }

    fn init(&mut self, ctx: &mut ProcessCtx) {
        if matches!(
            self.kind(),
            MediaKind::Video | MediaKind::Ndi | MediaKind::Omt | MediaKind::Shader | MediaKind::Web | MediaKind::Webcam
        ) {
            let depth = if matches!(self.kind(), MediaKind::Shader | MediaKind::Web) {
                10
            } else {
                3
            };
            ctx.add_event_listener_subtree(self.id(), self.id(), depth);
        }
    }

    fn on_meta_changed(&mut self, ctx: &mut ProcessCtx, node: NodeId, patch: golden_core::node::NodeMetaPatch) {
        // Device overrides are part of the capture request, even when only their node metadata changes.
        if self.kind() == MediaKind::Webcam && patch.enabled.is_some() {
            self.revision.advance();
        }
        if patch.enabled.is_some() && self.video_subtitle_binding.is_some_and(|(folder, _)| node == folder) {
            self.publish_video_subtitles(ctx);
        }
        if patch.enabled.is_some() {
            self.publish_audio(ctx);
            #[cfg(web_runtime)]
            if self.kind() == MediaKind::Web
                && ctx
                    .tree_snapshot()
                    .and_then(|tree| tree.node(node))
                    .is_some_and(|node| node.decl_id == "parameters" || super::web::is_control(&node.decl_id))
            {
                self.publish_web_values(ctx);
            }
        }
    }

    fn on_node_ready(&mut self, ctx: &mut ProcessCtx, _: golden_core::node::NodeCreationContext) {
        if self.kind() == MediaKind::Text && self.text_effects.current_id().is_none() {
            self.text_effects.replace_with(ctx, super::text::EffectsNode::new());
        }
        if self.kind() == MediaKind::KinectV2
            && let Ok(settings) = self.kinect_settings()
        {
            self.kinect_live.set(settings);
        }
        if self.kind() == MediaKind::Shader {
            #[cfg(all(windows, feature = "native-video"))]
            if let Ok(waker) = ctx.node_waker() {
                self.shader_status.bind(waker);
            }
            self.shader_schema = Default::default();
            self.sync_shader_source(ctx);
        }
        #[cfg(web_runtime)]
        if self.kind() == MediaKind::Web {
            self.publish_web_values(ctx);
            let controls = self.web_controls();
            if let Ok(waker) = ctx.node_waker() {
                controls.bind_authoring(waker);
            }
            let enabled = self.node_data().effective_enabled;
            let configured = if self.web_input.get_ref().as_str() == "Local HTML" {
                !self.web_file.get_ref().as_str().is_empty()
            } else {
                !self.web_url.get_ref().is_empty()
            };
            let channel = super::protocol::ChannelId(self.node_data().meta.uuid);
            ctx.register_ancestor_runtime(self.id(), move |owner| {
                let Some(manager) = owner.as_any().downcast_ref::<super::MediaManagerNode>() else {
                    return Ok(false);
                };
                controls.bind_project(&manager.web, channel);
                if enabled && configured {
                    controls.probe();
                }
                Ok(true)
            });
        }
        #[cfg(not(all(windows, target_arch = "x86_64", feature = "native-video")))]
        if self.kind() == MediaKind::Ndi {
            ctx.set_node_warning_with(
                self.id(),
                Some("ndi-discovery"),
                "NDI requires the Windows x64 native video runtime",
                None,
            );
        }
        #[cfg(not(all(windows, target_arch = "x86_64", feature = "native-video")))]
        if self.kind() == MediaKind::Omt {
            ctx.set_node_warning_with(
                self.id(),
                Some("omt-discovery"),
                "OMT requires the Windows x64 native video runtime",
                None,
            );
        }
        #[cfg(not(kinect_runtime))]
        if self.kind() == MediaKind::KinectV2 {
            ctx.set_node_warning_with(
                self.id(),
                Some("kinect-runtime"),
                "Kinect v2 capture requires Windows x64 and the Kinect for Windows Runtime 2.0",
                None,
            );
        }
        #[cfg(webcam_runtime)]
        if self.kind() == MediaKind::Webcam {
            self.start_webcam_discovery(ctx);
        }
        self.bind_audio_options(ctx);
        self.bind_subtitles(ctx);
        self.register_video(ctx);
        if self.kind() == MediaKind::Ndi {
            self.register_ndi_audio(ctx);
        }
        if let Some(control) = self.matrix_playback() {
            #[cfg(feature = "video-files")]
            {
                let id = self.node_data().meta.uuid.0;
                let audio = control.audio_reader();
                ctx.register_ancestor_runtime(self.id(), move |owner| {
                    let Some(manager) = owner.as_any().downcast_ref::<crate::media::MediaManagerNode>() else {
                        return Ok(false);
                    };
                    manager.matrix_audio.register_matrix(id, audio.clone());
                    Ok(true)
                });
            }
            match ctx.node_waker() {
                Ok(waker) => {
                    if let Err(error) = control.bind_video_waker(waker, self.node_data().effective_enabled) {
                        ctx.set_node_warning(self.id(), error);
                    }
                }
                Err(error) => ctx.set_node_warning(self.id(), error.to_string()),
            }
        }
    }
    fn on_worker_wake(&mut self, ctx: &mut ProcessCtx) {
        #[cfg(webcam_runtime)]
        if self.kind() == MediaKind::Webcam {
            self.sync_webcam_options(ctx);
        }
        self.sync_shader_source(ctx);
        #[cfg(web_runtime)]
        self.sync_web_source(ctx);
        self.refresh_audio_options(ctx);
        self.refresh_subtitle_tracks(ctx);
        if let Some(control) = self.matrix_playback() {
            if let Some(error) = control.service_videos() {
                ctx.set_node_warning_with(self.id(), Some("video-policy"), error, None);
            } else {
                ctx.clear_node_warning(self.id(), Some("video-policy"));
            }
            control.request_video_refresh(ctx, self.id(), self.node_data().meta.uuid);
            control.request_scheduled_navigation(ctx, self.id(), self.node_data().meta.uuid);
        }
    }
    fn worker_wake_requires_tree_snapshot(&self) -> bool {
        matches!(self.kind(), MediaKind::Shader | MediaKind::Web | MediaKind::Webcam)
    }
    fn worker_wake_when_disabled(&self) -> bool {
        true
    }
    fn on_custom_event(&mut self, ctx: &mut ProcessCtx, event: golden_core::events::CustomEvent) {
        if let Some(control) = self.matrix_playback() {
            control.enqueue_preset_recall(ctx, self.id(), self.node_data().meta.uuid, &event);
            control.video_refresh_result(ctx, self.id(), &event);
            control.scheduled_navigation_result(ctx, self.id(), &event);
        }
    }
    fn on_child_moved(&mut self, ctx: &mut ProcessCtx, child: NodeId, old_parent: NodeId, new_parent: NodeId) {
        if child == self.id() && old_parent != new_parent {
            if self.kind() == MediaKind::Web {
                self.source_lifecycle.advance();
            }
            self.register_video(ctx);
        }
    }
    fn on_child_reordered(&mut self, _: &mut ProcessCtx, parent: NodeId, _: NodeId) {
        if parent == self.id()
            && let Some(control) = self.matrix_playback()
        {
            control.binding().invalidate_osc_topology();
        }
    }
    fn needs_update(&self) -> bool {
        false
    }
    fn execution_rule(&self) -> golden_core::engine::NodeExecutionRule {
        golden_core::engine::NodeExecutionRule::passive()
    }
    fn on_inbox(&mut self, ctx: &mut ProcessCtx) {
        use golden_core::events::EventKind;
        self.dispatch_inbox(ctx);
        #[cfg(webcam_runtime)]
        if self.kind() == MediaKind::Webcam
            && ctx.events.iter().any(|event| matches!(&event.kind,
                EventKind::ParamChanged { param, .. } if self.is_webcam_parameter(*param) && *param != self.webcam_flip.id()))
        {
            self.sync_webcam_options(ctx);
        }
        if self.kind() == MediaKind::Shader
            && (ctx.has_structure_changed() || ctx.events.iter().any(|event| matches!(&event.kind,
                EventKind::ParamChanged { param, .. } if [self.shader_input.id(), self.shader_code.id(), self.shader_file.id(), self.shader_format.id()].contains(param))))
        {
            self.sync_shader_source(ctx);
        }
        #[cfg(web_runtime)]
        {
            self.web_source_changed(ctx);
            self.sync_web_source(ctx);
        }
    }
    fn on_structure_changed(&mut self, ctx: &mut ProcessCtx) {
        use golden_core::events::EventKind;
        // Params DSL observes two child levels to bind its own folder. That must
        // not broaden logical application membership to descendant Matrix cells.
        let owner = self.id();
        let kind = self.kind();
        let parameters = matches!(kind, MediaKind::Web | MediaKind::Shader)
            .then(|| {
                ctx.tree_snapshot()
                    .and_then(|tree| tree.find_child_by_decl_id(owner, "parameters"))
            })
            .flatten();
        let structure_changed = |relevant: &dyn Fn(NodeId) -> bool| {
            ctx.events.iter().any(|event| match event.kind {
                EventKind::ChildAdded { parent, .. }
                | EventKind::ChildRemoved { parent, .. }
                | EventKind::ChildReplaced { parent, .. }
                | EventKind::ChildReordered { parent, .. } => relevant(parent),
                EventKind::ChildMoved {
                    old_parent, new_parent, ..
                } => relevant(old_parent) || relevant(new_parent),
                EventKind::NodeCreated { node } | EventKind::NodeDeleted { node } => node == owner,
                _ => false,
            })
        };
        let source_folder = |parent| {
            parameters == Some(parent)
                || ctx
                    .tree_snapshot()
                    .and_then(|tree| tree.node(parent))
                    .is_some_and(|node| match kind {
                        MediaKind::Web => super::web::is_control(&node.decl_id),
                        MediaKind::Shader => super::shader::uniforms::is_uniform(&node.decl_id),
                        _ => false,
                    })
        };
        #[cfg(web_runtime)]
        if kind == MediaKind::Web && structure_changed(&|parent| parent == owner || source_folder(parent)) {
            self.publish_web_values(ctx);
        }
        if structure_changed(&|parent| parent == owner || (kind == MediaKind::Shader && source_folder(parent))) {
            self.invalidate();
        }
    }

    fn on_param_change(&mut self, ctx: &mut ProcessCtx, parameter: NodeId, _: ParamValue) {
        let kinect_pixels = [
            self.kinect_brightness.id(),
            self.kinect_contrast.id(),
            self.kinect_saturation.id(),
            self.kinect_min_depth_mm.id(),
            self.kinect_max_depth_mm.id(),
            self.kinect_gradient.id(),
            self.kinect_mask.id(),
        ]
        .contains(&parameter);
        if self.kind() == MediaKind::KinectV2 && (kinect_pixels || parameter == self.kinect_mode.id()) {
            if let Ok(settings) = self.kinect_settings() {
                self.kinect_live.set(settings);
            }
            if kinect_pixels {
                return;
            }
        }
        #[cfg(web_runtime)]
        if self.kind() == MediaKind::Web && self.node_data().effective_enabled {
            self.on_web_parameter(ctx, parameter);
        }
        if self.is_audio_parameter(parameter) {
            self.publish_audio(ctx);
            if parameter != self.audio_gain.id() {
                self.refresh_audio_options(ctx);
            }
            return;
        }
        if self.is_subtitle_parameter(parameter) {
            if parameter == self.video_subtitle_track.id() {
                self.publish_subtitle_options(ctx);
            }
            self.publish_video_subtitles(ctx);
            return;
        }
        if parameter == self.file.id()
            && let Some(binding) = &self.video_binding
        {
            if let Err(error) =
                binding.set_file(super::assets::parse_file(self.file.get_ref().as_str()).expect("validated Video File"))
            {
                ctx.set_node_warning(self.id(), error);
            }
            self.refresh_subtitle_tracks(ctx);
        }
        if [self.video_loop_file.id(), self.video_loop_audio.id()].contains(&parameter)
            && let Some(binding) = &self.video_binding
            && let Err(error) = self.video_loop_files().and_then(|files| binding.set_loop_files(files))
        {
            ctx.set_node_warning(self.id(), error);
        }
        if [
            self.source_kind.id(),
            self.kinect_mode.id(),
            self.rgba.id(),
            self.text_content.id(),
            self.text_size.id(),
            self.text_h_anchor.id(),
            self.text_v_anchor.id(),
            self.text_position_offset.id(),
            self.shader_format.id(),
            self.shader_input.id(),
            self.shader_code.id(),
            self.shader_file.id(),
            self.web_input.id(),
            self.web_url.id(),
            self.web_file.id(),
            self.web_texture.id(),
            self.file.id(),
            self.video_loop_file.id(),
            self.video_loop_audio.id(),
            self.sender.id(),
            self.ndi_sender.id(),
            self.omt_sender.id(),
            self.output_kind.id(),
            self.output_item.id(),
        ]
        .contains(&parameter)
            || (self.kind() == MediaKind::Webcam && self.is_webcam_parameter(parameter))
            || (self.kind() == MediaKind::Shader
                && (self.shader_textures().iter().any(|texture| texture.id() == parameter)
                    || ctx
                        .tree_snapshot()
                        .and_then(|tree| tree.node(parameter))
                        .is_some_and(|node| super::shader::uniforms::is_uniform(&node.decl_id))))
            || (self.kind().has_sender_selection()
                && [self.sender_choice.id(), self.sender_external_only.id()].contains(&parameter))
        {
            self.revision.advance();
            if let Some(control) = self.matrix_playback.get() {
                control.invalidate();
            }
        }
    }
    fn on_effective_enabled_changed(&mut self, ctx: &mut ProcessCtx, enabled: bool) {
        #[cfg(web_runtime)]
        if self.kind() == MediaKind::Web {
            if enabled {
                self.publish_web_values(ctx);
                self.activate_web_source();
            } else {
                self.web_controls.deactivate();
            }
        }
        self.source_lifecycle.advance();
        self.invalidate();
        self.publish_audio(ctx);
        if enabled {
            self.publish_video_subtitles(ctx);
        }
        if let Some(control) = self.matrix_playback() {
            control.video_enabled(enabled);
            if !enabled {
                control.cancel_osc_playback();
            }
        }
    }
    fn destroy(&mut self, ctx: &mut ProcessCtx) {
        #[cfg(web_runtime)]
        self.web_controls.deactivate();
        self.source_lifecycle.advance();
        if let Some(binding) = self.ndi_audio.take() {
            binding.retire();
        }
        if let Some(binding) = self.video_binding.take() {
            if self.node_data().parent.is_some_and(|parent| ctx.is_destroying(parent)) {
                binding.retire_media();
            }
            // History may retain the node after destroy; release membership now.
            binding.release();
        }
        if let Some(control) = self.matrix_playback.get() {
            control.clear();
        }
        self.revision.advance();
    }
    fn user_container_rules(&self) -> Option<UserContainerRules> {
        // The sparse codec builds child schema baselines before replaying Source kind.
        Some(UserContainerRules::new(&[
            crate::matrix::node::LAYER_TYPE,
            crate::matrix::node::GROUP_TYPE,
            crate::matrix::node::COLUMN_TYPE,
            crate::matrix::column_group_node::COLUMN_GROUP_TYPE,
            crate::audio::ndi_route::TYPE,
        ]))
    }
    fn user_creatable_items(&self) -> Vec<UserCreatableItem> {
        if self.kind() == MediaKind::Ndi {
            let kind = crate::audio::ndi_route::TYPE;
            return vec![UserCreatableItem::new(kind, kind, "Audio Route").with_select_when_created(false)];
        }
        Vec::new()
    }
    fn create_user_item(&self, node_type: &str) -> Option<Box<dyn Node>> {
        if self.kind() == MediaKind::Ndi && node_type == crate::audio::ndi_route::TYPE {
            return Some(Box::new(crate::audio::NdiAudioRouteNode::new()));
        }
        if self.is_matrix_final() {
            if node_type == crate::matrix::column_node::COLUMN_TYPE {
                return Some(Box::new(crate::matrix::ColumnNode::new()));
            }
            if node_type == crate::matrix::column_group_node::COLUMN_GROUP_TYPE {
                return Some(Box::new(crate::matrix::ColumnGroupNode::new()));
            }
            crate::matrix::node::create(node_type).map(|node| Box::new(node) as Box<dyn Node>)
        } else {
            None
        }
    }

    fn project_decode_data(&mut self, data: &serde_json::Value) -> Result<(), String> {
        crate::parameters::reject_opaque(data)
    }
    fn parameter_companion_changes(
        &self,
        change: &ParameterValidationContext<'_>,
    ) -> Result<Vec<(NodeId, ParamValue)>, String> {
        if self.kind() == MediaKind::Webcam {
            return Ok(self.webcam_companion_changes(change));
        }
        if !self.sender_external_only()
            || ![
                self.sender_parameter(SenderSelectionMode::Manual),
                self.sender_choice.id(),
            ]
            .contains(&change.parameter)
        {
            return Ok(Vec::new());
        }
        let Some(media) = super::channels::output_owner(self, |id| change.node(id))
            .and_then(|id| change.node(id))
            .and_then(|node| node.as_any().downcast_ref::<super::MediaNode>())
        else {
            return Ok(Vec::new());
        };
        let mode = match media
            .sender_selection_parameter()
            .and_then(|id| change.proposed_value(id))
        {
            Some(ParamValue::Enum(value)) => SenderSelectionMode::parse(value)?,
            _ => media.sender_selection().ok_or("sender mode unavailable")?,
        };
        // Mode copies are derived, so only an explicit write to the active selector clears this intent.
        if change.parameter == self.sender_parameter(mode) {
            Ok(vec![(self.sender_external_only.id(), ParamValue::Bool(false))])
        } else {
            Ok(Vec::new())
        }
    }
    fn engine_validate_project_candidate(&self) -> Result<(), String> {
        super::assets::parse_file(self.file.get_ref().as_str())?;
        self.video_loop_files()?;
        if self.kind() == MediaKind::Video {
            self.subtitle_settings(false)?.validate()?;
        }
        for (value, allowed) in [
            (
                self.source_kind.get_ref().as_str(),
                &[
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
                ][..],
            ),
            (self.output_kind.get_ref().as_str(), &["Final", "Layer", "Group"][..]),
        ] {
            if !allowed.contains(&value) {
                return Err(format!("unknown channel setting '{value}'"));
            }
        }
        if self.kind() == super::protocol::MediaKind::SolidColor {
            let color = self.rgba.get();
            golden_video::LinearColor::from_straight(
                color.red as f32,
                color.green as f32,
                color.blue as f32,
                color.alpha as f32,
            )
            .map_err(|error| error.to_string())?;
        }
        if self.kind() == MediaKind::KinectV2 {
            self.kinect_settings()?.validate()?;
        }
        if self.kind() == MediaKind::Webcam {
            self.webcam_capture_settings(None)?;
        }
        super::shader::validate_code(self.shader_code.get_ref())?;
        super::assets::parse_file(self.shader_file.get_ref().as_str())?;
        if self.kind() == MediaKind::Web {
            super::web::validate_url(self.web_url.get_ref())?;
            super::web::parse_file(self.web_file.get_ref().as_str())?;
            if !matches!(self.web_input.get_ref().as_str(), "URL" | "Local HTML") {
                return Err("Unknown Web source mode".into());
            }
        }
        if FragmentFormat::from_name(self.shader_format.get_ref().as_str()).is_none() {
            return Err("Unknown Shader format".into());
        }
        if !matches!(self.shader_input.get_ref().as_str(), "Embedded" | "File") {
            return Err("Unknown Shader source".into());
        }
        if self.sender.get_ref().len() > 255 || self.sender.get_ref().contains('\0') {
            return Err("Spout selector must contain at most 255 UTF-8 bytes without NUL".into());
        }
        if self.kind() == super::protocol::MediaKind::SharedTexture {
            let name = self.sender_choice.get_ref().as_str();
            if name.len() > 255 || name.contains('\0') {
                return Err("Spout selector must contain at most 255 UTF-8 bytes without NUL".into());
            }
        }
        if self.kind() == MediaKind::Omt
            && [
                self.omt_sender.get_ref().as_str(),
                self.sender_choice.get_ref().as_str(),
            ]
            .into_iter()
            .any(|name| !name.is_empty() && !crate::omt::valid_address(name))
        {
            return Err("invalid OMT sender address".into());
        }
        if self.kind() == MediaKind::Ndi
            && (self.ndi_sender.get_ref().contains('\0') || self.sender_choice.get_ref().as_str().contains('\0'))
        {
            return Err("NDI selector must not contain NUL".into());
        }
        Ok(())
    }

    #[cfg(webcam_runtime)]
    fn normalize_parameter_change(
        &self,
        change: &ParameterValidationContext<'_>,
    ) -> Result<Option<ParamValue>, String> {
        Ok(self.normalize_webcam_value(change))
    }

    fn validate_parameter_change(&self, change: &ParameterValidationContext<'_>) -> Result<(), String> {
        if self.kind() == MediaKind::Webcam {
            self.validate_webcam_change(change)?;
        }
        if change.parameter == self.text_content.id()
            && let ParamValue::Str(text) = change.value
        {
            super::text::validate_content(text)?;
        }
        if self.kind() == MediaKind::KinectV2
            && [self.kinect_min_depth_mm.id(), self.kinect_max_depth_mm.id()].contains(&change.parameter)
        {
            let depth = |field: &ParameterHandle<i32>| match change.proposed_value(field.id()) {
                Some(ParamValue::Int(value)) => *value,
                _ => field.get(),
            };
            if depth(&self.kinect_min_depth_mm) >= depth(&self.kinect_max_depth_mm) {
                return Err("Kinect Min Depth must be less than Max Depth".into());
            }
        }
        #[cfg(web_runtime)]
        if self.kind() == MediaKind::Web
            && let Some(node) = change.node(change.parameter)
            && super::web::is_control(&node.node_data().meta.decl_id.0)
        {
            return super::web::declarations::validate(self, &node.node_data().meta.decl_id.0, change.value);
        }
        if change.parameter == self.web_url.id()
            && let ParamValue::Str(url) = change.value
        {
            super::web::validate_url(url)?;
        }
        if change.parameter == self.web_file.id()
            && let ParamValue::File(file) = change.value
        {
            super::web::parse_file(file)?;
        }
        if self.kind() == MediaKind::Shader
            && self
                .shader_textures()
                .iter()
                .any(|texture| texture.id() == change.parameter)
            && let ParamValue::Reference(reference) = change.value
            && let Some(target) = change.resolve(reference.uuid)
            && (target == self.id() || Some(target) == super::channels::output_owner(self, |id| change.node(id)))
        {
            return Err("Choose another Media or Channel as the shader texture".into());
        }
        if change.parameter == self.shader_code.id()
            && let ParamValue::Str(code) = change.value
        {
            super::shader::validate_code(code)?;
        }
        if self.is_audio_parameter(change.parameter) {
            return self.validate_audio_parameter(change);
        }
        if self.is_subtitle_parameter(change.parameter) {
            return self.validate_subtitle_parameter(change);
        }
        if [
            self.file.id(),
            self.shader_file.id(),
            self.video_loop_file.id(),
            self.video_loop_audio.id(),
        ]
        .contains(&change.parameter)
            && let ParamValue::File(path) = change.value
        {
            super::assets::parse_file(path)?;
        }
        for (id, current) in [
            (
                self.source_kind.id(),
                ParamValue::Enum(self.source_kind.get_ref().0.clone()),
            ),
            (
                self.output_kind.id(),
                ParamValue::Enum(self.output_kind.get_ref().0.clone()),
            ),
            (
                self.output_item.id(),
                ParamValue::Reference(self.output_item.get_ref().clone()),
            ),
        ] {
            if change.parameter == id && change.value != &current {
                return Err("Channel source/output identity is owned by structural operations".into());
            }
        }
        if [self.sender.id(), self.ndi_sender.id(), self.omt_sender.id()].contains(&change.parameter)
            || (self.kind().has_sender_selection() && change.parameter == self.sender_choice.id())
        {
            let value = match change.value {
                ParamValue::Str(value) | ParamValue::Enum(value) => value,
                _ => return Err("sender selector must be a String or Enum".into()),
            };
            if change.parameter == self.omt_sender.id()
                || (change.parameter == self.sender_choice.id() && self.kind() == MediaKind::Omt)
            {
                return if value.is_empty() || crate::omt::valid_address(value) {
                    Ok(())
                } else {
                    Err("invalid OMT sender address".into())
                };
            }
            let ndi = change.parameter != self.sender.id() && self.kind() == MediaKind::Ndi;
            if ndi && value.contains('\0') {
                return Err("NDI selector must not contain NUL".into());
            }
            if !ndi && (value.len() > 255 || value.contains('\0')) {
                return Err("Spout selector must contain at most 255 UTF-8 bytes without NUL".into());
            }
        }
        Ok(())
    }
}
