//! Capture bounded demanded authored dependencies after backend transaction settlement. No plan
//! construction, whole-tree snapshot, device access or wait occurs on the engine owner.

use super::composition::protocol::InstanceDefinition;
use super::fx::CapturedEffect;
use super::protocol::{AssetId, AssetRecord, ChannelDefinition, ChannelReference, ChannelSource};
use crate::app::{AppEngine, AppNode};
use golden_core::node::Node;
use golden_io::RevisionGuard;
use golden_video::shader::TEXTURE_INPUTS;
use std::collections::HashSet;
use std::sync::Arc;

#[derive(Clone)]
pub struct CapturedChannels {
    pub(crate) project: uuid::Uuid,
    pub(crate) quality: crate::app::render_quality::Precision,
    pub(crate) guards: Arc<[RevisionGuard]>,
    // Transport feedback requests another capture without revoking a frame in flight.
    pub(crate) playheads: Arc<[RevisionGuard]>,
    pub(crate) particle_samples: Arc<[RevisionGuard]>,
    pub(super) color_provider: Option<golden_core::extensions::QualifiedId>,
    pub(super) extension_epoch: Option<golden_core::extensions::WireCounter>,
    pub(super) channels: Vec<CapturedChannel>,
    pub(super) assets: Vec<CapturedAsset>,
    pub(crate) export_timed: bool,
    #[cfg(feature = "video-files")]
    pub(super) video_warmups: Vec<(ChannelReference, super::sequence::instances::VideoWarmup)>,
    sources: Arc<super::retention::RuntimeSources>,
    pub(super) resolutions: Arc<super::resolution::RuntimeResolutions>,
    pub(super) activity: Arc<super::rendering::RuntimeActivity>,
    #[cfg(web_runtime)]
    pub(super) web: Arc<super::web::runtime::Project>,
    #[cfg(web_runtime)]
    pub(super) document: uuid::Uuid,
    #[cfg(all(windows, target_arch = "x86_64"))]
    pub(super) ndi_inputs: Arc<super::rendering::ndi::Inputs>,
    source_guard: RevisionGuard,
}

impl CapturedChannels {
    pub(crate) fn extension_sources_are_current(&self, epoch: golden_core::extensions::WireCounter) -> bool {
        self.extension_epoch.is_none_or(|captured| captured == epoch)
    }

    #[cfg(browser_preview)]
    pub(crate) fn has_live_extension_field(&self) -> bool {
        #[cfg(particle_gpu)]
        return self.channels.iter().any(|channel| {
            channel.enabled
                && matches!(
                    channel.extension_source,
                    Some(super::extensions::CapturedSource::Field(_))
                )
        });
        #[cfg(not(particle_gpu))]
        false
    }

    #[cfg(browser_preview)]
    pub(crate) fn recording_uses_live_inputs(&self, export: bool) -> bool {
        self.has_live_extension_field()
            || self.channels.iter().any(|channel| {
                channel.enabled
                    && channel
                        .definition
                        .as_ref()
                        .is_some_and(|definition| match &definition.source {
                            ChannelSource::Matrix { .. }
                            | ChannelSource::KinectV2 { .. }
                            | ChannelSource::Webcam { .. }
                            | ChannelSource::Web { .. }
                            | ChannelSource::Spout { .. }
                            | ChannelSource::Ndi { .. }
                            | ChannelSource::Omt { .. } => true,
                            ChannelSource::Sequence { .. } => !export,
                            ChannelSource::Video { file } => !export || file.is_none(),
                            ChannelSource::ParticleSystem
                            | ChannelSource::Extension
                            | ChannelSource::Reference { .. }
                            | ChannelSource::Composition { .. }
                            | ChannelSource::Picture { .. }
                            | ChannelSource::Shader { .. }
                            | ChannelSource::SolidColor { .. }
                            | ChannelSource::Text { .. } => false,
                        })
            })
    }

    #[cfg(browser_preview)]
    pub(crate) fn needs_recording_sample(&self) -> bool {
        self.needs_live_sample()
            || self.needs_particle_sample()
            || self.channels.iter().any(|channel| {
                channel
                    .matrix
                    .as_ref()
                    .is_some_and(|matrix| matrix.observation.transitioning)
            })
    }
}

#[derive(Clone, Copy)]
pub(crate) struct ExportSample {
    pub take: uuid::Uuid,
    pub position: u64,
}

#[derive(Clone)]
pub(super) struct CapturedAsset {
    pub record: AssetRecord,
    pub reload: u64,
}

#[derive(Clone)]
pub(super) struct CapturedChannel {
    pub video: Option<Arc<super::video::VideoControl>>,
    pub picture_reload: u64,
    pub sender_external_only: bool,
    pub public_output: bool,
    pub reference: ChannelReference,
    pub definition: Option<ChannelDefinition>,
    pub extension_source: Option<super::extensions::CapturedSource>,
    pub extension_warning: Option<(Arc<super::extensions::warning::Inbox>, RevisionGuard)>,
    pub enabled: bool,
    /// Only actual Cell-owned media may outlive removal; external target deletion stays missing.
    pub owned: bool,
    /// Admitted active Composition instances; None for leaves or rejected instance admission.
    pub instances: Option<Vec<InstanceDefinition>>,
    pub sequence_placements: Option<Vec<super::sequence::positioning::Placement>>,
    pub instance_guards: Vec<RevisionGuard>,
    pub matrix: Option<crate::matrix::capture::CapturedMatrix>,
    pub shader_inputs: [Option<ChannelReference>; TEXTURE_INPUTS],
    pub effects: Vec<CapturedEffect>,
    pub fx_parent: Option<ChannelReference>,
    pub text: super::text::Settings,
    #[cfg(particle_gpu)]
    pub particle: Option<super::particle::gpu::Scene>,
    #[cfg(particle_gpu)]
    pub particle_view: Option<(ChannelReference, golden_video::plan::RasterParameters)>,
    #[cfg(web_runtime)]
    pub web_texture: Option<ChannelReference>,
    #[cfg(all(windows, feature = "native-video"))]
    pub shader_uniforms: super::shader::uniforms::Values,
    pub shader_file_revision: Option<uuid::Uuid>,
    #[cfg(all(windows, feature = "native-video"))]
    pub shader_position: Option<golden_time::ShowPosition>,
    #[cfg(web_runtime)]
    pub web_control: Option<super::web::runtime::Binding>,
    #[cfg(kinect_runtime)]
    pub kinect_control: Option<Arc<super::kinect::LiveSettings>>,
}

impl CapturedChannel {
    fn sequence_layer(
        reference: ChannelReference,
        canvas: golden_video::Extent2D,
        content: super::sequence::VisualInstances,
    ) -> Self {
        Self {
            definition: Some(ChannelDefinition {
                source: ChannelSource::Composition { canvas },
                size: super::protocol::SizePolicy::Fixed { extent: canvas },
                fit_mode: super::protocol::MediaFitMode::Fit,
            }),
            enabled: true,
            instances: Some(content.instances),
            sequence_placements: Some(content.placements),
            ..Self::empty(reference)
        }
    }

    fn empty(reference: ChannelReference) -> Self {
        Self {
            video: None,
            picture_reload: 0,
            sender_external_only: false,
            public_output: false,
            reference,
            definition: None,
            extension_source: None,
            extension_warning: None,
            enabled: false,
            owned: false,
            instances: None,
            sequence_placements: None,
            instance_guards: Vec::new(),
            matrix: None,
            shader_inputs: Default::default(),
            effects: Vec::new(),
            fx_parent: None,
            text: Default::default(),
            #[cfg(particle_gpu)]
            particle: None,
            #[cfg(particle_gpu)]
            particle_view: None,
            #[cfg(web_runtime)]
            web_texture: None,
            #[cfg(all(windows, feature = "native-video"))]
            shader_uniforms: Default::default(),
            shader_file_revision: None,
            #[cfg(all(windows, feature = "native-video"))]
            shader_position: None,
            #[cfg(web_runtime)]
            web_control: None,
            #[cfg(kinect_runtime)]
            kinect_control: None,
        }
    }

    pub fn dependencies(&self) -> impl Iterator<Item = ChannelReference> + '_ {
        self.instances
            .iter()
            .flatten()
            .filter_map(|instance| instance.source)
            .chain(self.definition.iter().filter_map(|definition| match definition.source {
                ChannelSource::Reference { target } => target,
                _ => None,
            }))
            .chain(
                self.matrix
                    .iter()
                    .flat_map(|matrix| matrix.inputs.iter().map(|input| input.source)),
            )
            .chain(self.shader_inputs.iter().flatten().copied())
            .chain(
                self.effects
                    .iter()
                    .flat_map(|effect| effect.inputs.iter().flatten().copied()),
            )
            .chain(self.particle_owner())
            .chain(self.particle_inputs())
            .chain(
                self.extension_source
                    .iter()
                    .flat_map(super::extensions::CapturedSource::textures),
            )
    }
    fn particle_inputs(&self) -> impl Iterator<Item = ChannelReference> + '_ {
        #[cfg(particle_gpu)]
        return self.particle.iter().flat_map(|scene| {
            scene.inputs.iter().flatten().flat_map(|input| {
                use super::particle::gpu::TextureInput;
                match input {
                    TextureInput::Flow(flow) => [Some(flow.motion), flow.depth],
                    TextureInput::Mask(source) => [Some(*source), None],
                    TextureInput::Mesh(_) => [None, None],
                }
                .into_iter()
                .flatten()
            })
        });
        #[cfg(not(particle_gpu))]
        std::iter::empty()
    }
    pub fn particle_owner(&self) -> Option<ChannelReference> {
        #[cfg(particle_gpu)]
        return self.particle_view.as_ref().map(|(owner, _)| *owner);
        #[cfg(not(particle_gpu))]
        None
    }
    pub fn derived(&self) -> bool {
        self.particle_owner().is_some()
            || self.particle_inputs().next().is_some()
            || self
                .extension_source
                .iter()
                .flat_map(super::extensions::CapturedSource::textures)
                .next()
                .is_some()
            || !self.effects.is_empty()
            || self.definition.as_ref().is_some_and(|definition| {
                matches!(
                    definition.source,
                    ChannelSource::Composition { .. }
                        | ChannelSource::Sequence { .. }
                        | ChannelSource::Matrix { .. }
                        | ChannelSource::Reference { .. }
                        | ChannelSource::Shader { .. }
                )
            })
    }
}

impl CapturedChannels {
    #[cfg(all(windows, feature = "native-video"))]
    pub(crate) fn set_thumbnail_shader_position(&mut self, reference: ChannelReference, nanos: u64) {
        if let Some(channel) = self.channels.iter_mut().find(|channel| channel.reference == reference)
            && matches!(
                channel.definition.as_ref().map(|definition| &definition.source),
                Some(ChannelSource::Shader { .. })
            )
        {
            channel.shader_position = Some(golden_time::ShowPosition::from_nanos(nanos.min(i64::MAX as u64) as i64));
        }
    }

    #[cfg(all(browser_preview, feature = "video-files"))]
    pub(crate) fn isolate_thumbnail_videos(&mut self, position: Option<std::time::Duration>) -> Result<(), String> {
        let mut guards = self.guards.to_vec();
        for channel in self.channels.iter_mut().filter(|channel| channel.enabled) {
            if let Some(ChannelSource::Video { file: Some(file) }) = channel.definition.as_ref().map(|d| &d.source) {
                let live = channel.video.as_ref().ok_or("Video capture has no transport owner")?;
                let (still, contents) = live.thumbnail_control(channel.reference.channel, file)?;
                if let Some(position) = position {
                    still.set_block_time(position, None)?;
                }
                channel.video = Some(still);
                guards.push(contents);
            }
        }
        self.guards = guards.into();
        Ok(())
    }

    pub(crate) fn shader_file_revision(&self, reference: ChannelReference) -> Option<uuid::Uuid> {
        self.channels
            .iter()
            .find(|channel| channel.reference == reference)?
            .shader_file_revision
    }

    /// Bounded source diagnostics follow canonical References and editor dependencies.
    pub(crate) fn diagnostic_source(
        &self,
        mut reference: ChannelReference,
    ) -> Option<(ChannelReference, &ChannelSource)> {
        for _ in 0..self.channels.len() {
            let channel = self.channels.iter().find(|channel| channel.reference == reference)?;
            let source = &channel.definition.as_ref()?.source;
            if channel.enabled
                && let ChannelSource::Reference { target: Some(target) } = source
            {
                reference = *target;
            } else {
                return Some((reference, source));
            }
        }
        None
    }

    #[cfg(web_runtime)]
    pub(crate) fn web_preview_state(
        &self,
        reference: ChannelReference,
        input: &super::protocol::WebSource,
    ) -> Option<super::WebPreviewState> {
        self.web.preview_state(reference, input)
    }

    pub(crate) fn video_source_status(
        &self,
        mut reference: ChannelReference,
    ) -> Option<super::video::protocol::VideoSourceStatus> {
        for _ in 0..self.channels.len() {
            let channel = self.channels.iter().find(|channel| channel.reference == reference)?;
            if !channel.enabled {
                return None;
            }
            match &channel.definition.as_ref()?.source {
                ChannelSource::Reference { target: Some(target) } => reference = *target,
                ChannelSource::Video { file } => return channel.video.as_ref()?.source_status(reference, file).ok(),
                _ => return None,
            }
        }
        None
    }
    /// Whole captured Matrix preparation/active/outgoing demand, including clamped neighbors.
    /// This reads immutable metadata only; reconcile it on a live application runtime explicitly.
    pub fn application_demand(&self) -> Vec<crate::applications::demand::ApplicationDemand> {
        let mut result = std::collections::HashMap::<_, crate::applications::demand::ApplicationDemand>::new();
        for entry in self
            .channels
            .iter()
            .filter_map(|channel| channel.matrix.as_ref())
            .flat_map(|matrix| matrix.applications.demand.iter())
        {
            result
                .entry(entry.application)
                .and_modify(|value| value.reasons.extend(&entry.reasons))
                .or_insert_with(|| entry.clone());
        }
        let mut result = result.into_values().collect::<Vec<_>>();
        result.sort_by_key(|entry| entry.application.0.0);
        result
    }
    pub(crate) fn plan_applications(&self) -> Vec<crate::applications::protocol::ApplicationId> {
        let mut references = self
            .channels
            .iter()
            .filter_map(|channel| channel.matrix.as_ref())
            .flat_map(|matrix| matrix.applications.references.iter())
            .copied()
            .collect::<Vec<_>>();
        references.sort_by_key(|id| id.0.0);
        references.dedup();
        references
    }
    pub(crate) fn transitions_finished(&self, time: golden_time::TimeSnapshot) -> bool {
        self.channels
            .iter()
            .filter_map(|channel| channel.matrix.as_ref())
            .any(|matrix| matrix.until.as_ref().is_some_and(|until| until.finished(time)))
    }
    pub(crate) fn settle_transitions(&mut self, time: golden_time::TimeSnapshot) -> Result<(), String> {
        for matrix in self.channels.iter_mut().filter_map(|channel| channel.matrix.as_mut()) {
            matrix.settle(time)?;
        }
        self.sources.prune();
        self.source_guard = self.sources.guard();
        Ok(())
    }
    pub fn is_current(&self) -> bool {
        self.revision_guards().all(RevisionGuard::is_current)
    }

    pub(crate) fn needs_live_sample(&self) -> bool {
        self.playheads.iter().any(|guard| !guard.is_current())
    }

    pub(crate) fn needs_particle_sample(&self) -> bool {
        self.particle_samples.iter().any(|guard| !guard.is_current())
    }

    pub(crate) fn base_guards(&self) -> impl Iterator<Item = &RevisionGuard> {
        std::iter::once(&self.source_guard).chain(self.guards.iter())
    }
    pub(crate) fn revision_guards(&self) -> impl Iterator<Item = &RevisionGuard> {
        self.base_guards()
            .chain(self.channels.iter().flat_map(|channel| &channel.instance_guards))
    }
}

pub fn capture_channels(
    engine: &AppEngine,
    references: &[ChannelReference],
    limit: usize,
) -> Result<CapturedChannels, String> {
    capture_channels_with_time(engine, references, limit, None, &[])
}

/// Captures timed Matrix demand using the same authority observed by the owning video runtime.
pub fn capture_channels_at(
    engine: &AppEngine,
    references: &[ChannelReference],
    limit: usize,
    time: golden_time::TimeSnapshot,
) -> Result<CapturedChannels, String> {
    capture_channels_with_time(engine, references, limit, Some(time), &[])
}

/// Live inputs follow their source clocks. Frame-paced renders advance
/// their own clock independently of the editor playhead.
#[derive(Clone, Copy)]
pub(crate) enum CaptureTime {
    Live(Option<golden_time::TimeSnapshot>),
    #[cfg(browser_preview)]
    Recording(golden_time::TimeSnapshot),
    #[cfg(browser_preview)]
    Export,
}

impl From<Option<golden_time::TimeSnapshot>> for CaptureTime {
    fn from(time: Option<golden_time::TimeSnapshot>) -> Self {
        Self::Live(time)
    }
}

impl CaptureTime {
    pub(crate) fn snapshot(self) -> Option<golden_time::TimeSnapshot> {
        match self {
            Self::Live(time) => time,
            #[cfg(browser_preview)]
            Self::Recording(time) => Some(time),
            #[cfg(browser_preview)]
            Self::Export => None,
        }
    }

    fn matrix_time(self) -> crate::matrix::capture::FrameTime {
        match self {
            Self::Live(time) => time.into(),
            #[cfg(browser_preview)]
            Self::Recording(_) | Self::Export => crate::matrix::capture::FrameTime::Recording,
        }
    }
}

pub(crate) fn capture_channels_with_time(
    engine: &AppEngine,
    references: &[ChannelReference],
    limit: usize,
    clock: impl Into<CaptureTime>,
    _editors: &[crate::preview::protocol::PreviewSource],
) -> Result<CapturedChannels, String> {
    capture_channels_at_sample(engine, references, limit, clock, _editors, None)
}

#[cfg(browser_preview)]
pub(crate) fn capture_export_channels(
    engine: &AppEngine,
    reference: ChannelReference,
    limit: usize,
    sample: ExportSample,
) -> Result<CapturedChannels, String> {
    capture_channels_at_sample(engine, &[reference], limit, CaptureTime::Export, &[], Some(sample))
}

/// Capture the producers at the review position and append one private geometry output.
#[cfg(browser_preview)]
pub(in crate::media) fn capture_review_channel(
    engine: &AppEngine,
    source: super::extensions::geometry::Source,
    mut guards: Vec<RevisionGuard>,
    position: u64,
    extent: golden_video::Extent2D,
) -> Result<(CapturedChannels, ChannelReference), String> {
    use super::protocol::{ChannelId, MediaId, MediaKind, SizePolicy};
    use golden_core::node::NodeUuid;
    let take = uuid::Uuid::new_v4();
    let inputs = source.raster_inputs.iter().flatten().copied().collect::<Vec<_>>();
    let mut capture = capture_channels_at_sample(
        engine,
        &inputs,
        crate::preview::config::MAX_CAPTURE_CHANNELS - 1,
        None,
        &[],
        Some(ExportSample { take, position }),
    )?;
    let reference = ChannelReference {
        media: MediaId(NodeUuid(take)),
        channel: ChannelId(NodeUuid(take)),
    };
    let mut definition = ChannelDefinition::for_media(MediaKind::Extension);
    definition.size = SizePolicy::Fixed { extent };
    guards.extend([engine.project_directory_guard(), capture.source_guard.clone()]);
    capture.sources = Arc::default();
    capture.source_guard = capture.sources.guard();
    capture.resolutions = Arc::default();
    capture.channels.push(CapturedChannel {
        definition: Some(definition),
        extension_source: Some(super::extensions::CapturedSource::Geometry(source)),
        instance_guards: guards,
        enabled: true,
        public_output: true,
        ..CapturedChannel::empty(reference)
    });
    Ok((capture, reference))
}

fn capture_channels_at_sample(
    engine: &AppEngine,
    references: &[ChannelReference],
    limit: usize,
    clock: impl Into<CaptureTime>,
    _editors: &[crate::preview::protocol::PreviewSource],
    export: Option<ExportSample>,
) -> Result<CapturedChannels, String> {
    let clock = clock.into();
    let time = clock.snapshot();
    if references.len() > limit {
        return Err("channel capture exceeds admitted demand count".into());
    }
    let manager_id = super::authoring::manager(engine)?;
    let Some(AppNode::MediaManager(manager)) = engine.nodes.get(manager_id) else {
        unreachable!()
    };
    let mut guards = vec![manager.project_guard()];
    let (quality, quality_guard) = crate::app::render_quality::capture(engine);
    guards.extend(quality_guard);
    let color_provider = engine
        .requested_project_provider(super::prepared_color::key())
        .ok()
        .flatten();
    let sources = &manager.sources;
    let retired = sources.snapshot();
    let publicly_exposed = |reference: ChannelReference| {
        if engine.node_id_by_uuid(reference.channel.0).is_some() {
            super::visibility::exposed(engine, reference)
        } else {
            retired.get(&reference).is_none_or(|channel| channel.public_output)
        }
    };
    let mut seen = HashSet::new();
    let mut channels = Vec::new();
    let mut assets = Vec::new();
    #[cfg(feature = "video-files")]
    let mut video_warmups = Vec::new();
    let mut seen_assets = HashSet::<AssetId>::new();
    let mut guarded_matrices = HashSet::new();
    let mut retained_matrices = HashSet::new();
    let mut guarded_media = HashSet::new();
    let mut particle_samples = Vec::new();
    #[cfg(particle_gpu)]
    let frame_clock = Arc::new(match clock {
        #[cfg(browser_preview)]
        CaptureTime::Recording(_) => super::extensions::geometry::FrameClock::Recording,
        _ => super::extensions::geometry::FrameClock::Live(std::sync::OnceLock::new()),
    });
    #[cfg(particle_gpu)]
    let graphs = std::cell::RefCell::default();
    let mut pending = std::collections::VecDeque::new();
    let mut hidden_roots = HashSet::new();
    for &reference in references {
        if let Some(guard) = super::visibility::guard(engine, reference) {
            guards.push(guard);
        }
        #[cfg(particle_gpu)]
        let internal = _editors.iter().any(|source| match source {
            crate::preview::protocol::PreviewSource::ParticleView { reference: requested }
            | crate::preview::protocol::PreviewSource::BrowserParticleView {
                reference: requested, ..
            } => {
                *requested == reference
                    && engine
                        .node_id_by_uuid(reference.media.0)
                        .and_then(|id| engine.nodes.get(id))
                        .is_some_and(|node| {
                            matches!(node, AppNode::Media(media)
                            if super::particle::projection::main_channel(engine, media) == Some(reference))
                        })
            }
            _ => false,
        });
        #[cfg(not(particle_gpu))]
        let internal = false;
        if !internal && !publicly_exposed(reference) {
            hidden_roots.insert(reference);
            continue;
        }
        if seen.insert(reference) {
            pending.push_back(reference);
        }
    }
    // Authored graphs may be much larger than one active renderer scene.
    let mut instance_budget = 4096usize;
    let mut playback = super::sequence::instances::PlaybackChannels::new(engine);
    let mut playheads = HashSet::new();
    playback.export = export;
    #[cfg(particle_gpu)]
    {
        playback.live = matches!(clock, CaptureTime::Live(_)) && export.is_none();
    }
    let mut export_timed = false;
    let curve_tree = std::cell::OnceCell::new();
    while let Some(output) = pending.pop_front() {
        if let Some((canvas, content)) = playback.take_layer(output) {
            let mut channel = CapturedChannel::sequence_layer(output, canvas, content);
            let additions = channel
                .dependencies()
                .filter(|source| !seen.contains(source))
                .collect::<HashSet<_>>();
            if seen.len().saturating_add(additions.len()) > limit {
                channel.instances = None;
                channel.sequence_placements = None;
            } else {
                for source in additions {
                    seen.insert(source);
                    pending.push_back(source);
                }
            }
            channels.push(channel);
            continue;
        }
        let (reference, block_time) = playback.resolve(output);
        let media = engine
            .node_id_by_uuid(reference.media.0)
            .and_then(|id| engine.nodes.get(id));
        let frozen = media
            .is_none()
            .then(|| retired.get(&reference).filter(|channel| channel.owned))
            .flatten();
        let picture_reload = engine
            .node_id_by_uuid(reference.channel.0)
            .and_then(|id| engine.nodes.get(id))
            .and_then(|node| match node {
                AppNode::MediaChannel(channel) => Some(channel.picture_reload_generation()),
                _ => None,
            })
            .unwrap_or_else(|| frozen.map_or(0, |channel| channel.picture_reload));
        let mut sender_external_only = frozen.is_some_and(|channel| channel.sender_external_only);
        let mut text = frozen.map_or_else(super::text::Settings::default, |channel| channel.text.clone());
        #[cfg(particle_gpu)]
        let mut particle = frozen.and_then(|channel| channel.particle.clone());
        #[cfg(particle_gpu)]
        let mut particle_view = frozen.and_then(|channel| channel.particle_view.clone());
        #[cfg(all(windows, feature = "native-video"))]
        let mut shader_uniforms = frozen.map_or_else(Default::default, |channel| channel.shader_uniforms.clone());
        let mut shader_file_revision = frozen.and_then(|channel| channel.shader_file_revision);
        #[cfg(web_runtime)]
        let mut web_control = None;
        #[cfg(kinect_runtime)]
        let mut kinect_control = frozen.and_then(|channel| channel.kinect_control.clone());
        let definition = match media {
            Some(AppNode::ReferenceMedia(node))
                if super::folders::contains_parent(engine, node.node_data().parent, manager_id)
                    && node.output_reference(engine) == reference =>
            {
                guards.push(node.guard());
                guards.push(manager.membership_guard());
                Some((
                    node.definition_with_samples(engine, playback.values(block_time)),
                    super::source_node::sampled_routing_enabled(engine, node.as_ref(), playback.settings(block_time)),
                ))
            }
            Some(AppNode::Media(media))
                if super::folders::contains_parent(engine, media.node_data().parent, manager_id) =>
            {
                let mut parent = media.node_data().parent;
                while let Some(AppNode::MediaFolder(folder)) = parent.and_then(|id| engine.nodes.get(id)) {
                    guards.push(folder.guard());
                    parent = folder.node_data().parent;
                }
                if guarded_media.insert(reference.media) {
                    guards.push(media.guard());
                    if media.kind() == super::protocol::MediaKind::ParticleSystem {
                        let sample = media.particle_sample_guard();
                        if export.is_some() {
                            guards.push(sample);
                        } else {
                            particle_samples.push(sample);
                        }
                    }
                }
                let channel = engine
                    .node_id_by_uuid(reference.channel.0)
                    .and_then(|id| engine.nodes.get(id));
                match channel {
                    Some(AppNode::MediaChannel(channel))
                        if super::channels::owner(engine, channel.as_ref()) == Some(media.id()) =>
                    {
                        if channel.kind() != media.kind() {
                            return Err("channel kind differs from owner".into());
                        }
                        sender_external_only = channel.sender_external_only();
                        let mut signal_enabled = true;
                        if channel.kind() == super::protocol::MediaKind::ParticleSystem {
                            use super::particle::projection::{self, Face};
                            if let Some(camera) = projection::camera(engine, media)
                                && let Some(face) = Face::find(camera, channel.id())
                            {
                                signal_enabled = face.enabled(camera);
                                #[cfg(particle_gpu)]
                                if signal_enabled && let Some(owner) = projection::main_channel(engine, media) {
                                    particle_view = Some((owner, projection::room(engine, camera, face)));
                                }
                            } else {
                                #[cfg(particle_gpu)]
                                {
                                    particle = super::particle::gpu::Scene::capture(
                                        engine,
                                        media,
                                        &curve_tree,
                                        playback.settings(block_time),
                                    );
                                }
                            }
                        }
                        #[cfg(kinect_runtime)]
                        if channel.kind() == super::protocol::MediaKind::KinectV2 {
                            kinect_control = Some(channel.kinect_control());
                        }
                        #[cfg(all(windows, feature = "native-video"))]
                        if channel.kind() == super::protocol::MediaKind::Shader {
                            shader_uniforms = super::shader::uniforms::capture_with_samples(
                                engine,
                                channel.id(),
                                playback.values(block_time),
                            );
                            shader_file_revision = channel.shader_file_revision();
                        }
                        #[cfg(web_runtime)]
                        if channel.kind() == super::protocol::MediaKind::Web {
                            web_control = Some(super::web::runtime::Binding {
                                lifecycle: channel.route_guard(),
                                source: channel.guard(),
                                media: media.guard(),
                                controls: channel.web_controls(),
                            });
                        }
                        guards.push(channel.guard());
                        let sampled = playback.settings(block_time);
                        let definition =
                            super::authoring::effective_definition_with_samples(engine, channel.as_ref(), sampled)?;
                        let enabled = signal_enabled
                            && super::source_node::sampled_routing_enabled(engine, channel.as_ref(), sampled);
                        if matches!(definition.source, ChannelSource::Text { .. }) {
                            text.placement = channel.text_placement(&sampled.values);
                            if let Some(container) = channel.text_effects() {
                                text.effects =
                                    super::text::capture(engine, container, &sampled.values, &mut guards, &curve_tree);
                            }
                        }
                        Some((definition, enabled))
                    }
                    _ => None,
                }
            }
            _ => {
                guards.push(manager.membership_guard());
                frozen.and_then(|channel| {
                    channel
                        .definition
                        .clone()
                        .map(|definition| (definition, channel.enabled))
                })
            }
        };
        let (mut definition, enabled) = match definition {
            Some((definition, enabled)) => (Some(definition), enabled),
            None => (None, false),
        };
        #[cfg(particle_gpu)]
        if enabled && let Some(scene) = &mut particle {
            let mut resolved = std::collections::HashMap::new();
            scene.resolve_inputs(|source| {
                if let Some(&known) = resolved.get(&source) {
                    return Ok(known);
                }
                guards.push(manager.membership_guard());
                let selection = super::source_selection(engine, source).ok();
                let input = selection
                    .map(|selection| selection.capture(engine, &mut guards))
                    .transpose()?
                    .flatten()
                    .filter(|input| input.media != reference.media)
                    .filter(|input| {
                        if seen.contains(input) || seen.len() < limit {
                            if seen.insert(*input) {
                                pending.push_back(*input);
                            }
                            true
                        } else {
                            false
                        }
                    });
                resolved.insert(source, input);
                Ok(input)
            })?;
        }
        #[cfg(particle_gpu)]
        if enabled && let Some((owner, _)) = &particle_view {
            if seen.contains(owner) || seen.len() < limit {
                if seen.insert(*owner) {
                    pending.push_back(*owner);
                }
            }
        }
        let fx_parent = frozen
            .and_then(|channel| channel.fx_parent)
            .or_else(|| media.and_then(|media| super::fx::parent_output(engine, media)));
        if let Some(parent) = fx_parent {
            definition = Some(ChannelDefinition {
                source: ChannelSource::Reference { target: Some(parent) },
                ..ChannelDefinition::for_media(super::protocol::MediaKind::Reference)
            });
        }
        if let Some(ChannelDefinition {
            source: ChannelSource::Reference { target },
            ..
        }) = &mut definition
            && target.is_some_and(|target| !publicly_exposed(target))
        {
            if let Some(guard) = target.and_then(|target| super::visibility::guard(engine, target)) {
                guards.push(guard);
            }
            *target = None;
        }
        if let Some(time) = block_time
            && let Some(ChannelDefinition {
                source: ChannelSource::Reference { target: Some(target) },
                ..
            }) = &mut definition
        {
            *target = playback.source(*target, time)?;
        }
        let mut instances = frozen.and_then(|channel| channel.instances.clone());
        let mut sequence_placements = frozen.and_then(|channel| channel.sequence_placements.clone());
        let mut instance_guards = Vec::new();
        if frozen.is_none()
            && enabled
            && let Some(ChannelSource::Sequence { canvas }) = definition.as_ref().map(|channel| &channel.source)
            && let Some(owner) = engine.node_id_by_uuid(reference.media.0)
        {
            if export.is_none() {
                playheads.insert(owner);
            }
            let row = engine
                .node_id_by_uuid(reference.channel.0)
                .and_then(|id| engine.nodes.get(id))
                .and_then(|node| super::sequence::outputs::row(node));
            let sequence = super::sequence::capture(
                engine,
                owner,
                row,
                *canvas,
                block_time,
                &mut playback,
                &mut instance_budget,
                &mut instance_guards,
            )?;
            if let Some(sequence) = sequence {
                instances = Some(sequence.instances);
                sequence_placements = Some(sequence.placements);
                #[cfg(feature = "video-files")]
                if let Some(warmup) = sequence.video_warmup {
                    video_warmups.push((output, warmup));
                }
            }
            let additions = instances
                .iter()
                .flatten()
                .filter_map(|instance| instance.source)
                .filter(|source| !seen.contains(source))
                .collect::<HashSet<_>>();
            if seen.len().saturating_add(additions.len()) > limit {
                instances = None;
                sequence_placements = None;
            } else {
                for source in additions {
                    seen.insert(source);
                    pending.push_back(source);
                }
            }
        }
        let public_output = publicly_exposed(reference);
        #[cfg(not(all(windows, feature = "native-video")))]
        let effects = Vec::new();
        #[cfg(all(windows, feature = "native-video"))]
        let effects = {
            let mut effects = frozen.map_or_else(Vec::new, |channel| channel.effects.clone());
            if frozen.is_none()
                && enabled
                && fx_parent.is_none()
                && public_output
                && let Some(media) = media
            {
                effects = super::fx::capture(
                    engine,
                    media,
                    &curve_tree,
                    &mut instance_guards,
                    &mut instance_budget,
                    playback.values(block_time),
                )?;
            }
            for effect in &mut effects {
                for slot in &mut effect.inputs {
                    if let Some(input) = *slot {
                        if seen.contains(&input) || seen.len() < limit {
                            if seen.insert(input) {
                                pending.push_back(input);
                            }
                        } else {
                            *slot = None;
                        }
                    }
                }
            }
            effects
        };
        let mut matrix = frozen.and_then(|channel| channel.matrix.clone());
        if let (Some(matrix), Some(time)) = (&mut matrix, time) {
            matrix.settle(time)?;
        }
        if frozen.is_none()
            && enabled
            && definition
                .as_ref()
                .is_some_and(|definition| matches!(definition.source, ChannelSource::Composition { .. }))
        {
            let channel = engine
                .node_id_by_uuid(reference.channel.0)
                .and_then(|id| engine.nodes.get(id))
                .unwrap();
            let owner = super::channels::owner(engine, channel).ok_or("Composition has no media")?;
            let mut next = engine
                .nodes
                .get(owner)
                .ok_or("Composition media is missing")?
                .node_data()
                .first_child;
            let mut active = Vec::new();
            let mut admitted = true;
            while let Some(id) = next {
                if let Some(node) = engine.nodes.get(id)
                    && (crate::parameters::is_parameter_folder(node)
                        || matches!(
                            node,
                            AppNode::MediaChannels(_) | AppNode::CompositionPlacement(_) | AppNode::MediaFx(_)
                        ))
                {
                    next = node.node_data().next_sibling;
                    continue;
                }
                if instance_budget == 0 {
                    admitted = false;
                    break;
                }
                instance_budget -= 1;
                let node = engine.nodes.get(id).ok_or("Composition media child is missing")?;
                if !matches!(node, AppNode::Media(_) | AppNode::ReferenceMedia(_)) {
                    admitted = false;
                    break;
                }
                next = node.node_data().next_sibling;
                let placement = super::composition::children::placement(engine, id)?;
                instance_guards.push(placement.guard());
                let sampled = playback.settings(block_time);
                let enabled = sampled.effective_enabled(engine, node);
                let mut definition = placement.definition_with_samples(
                    super::protocol::MediaId(node.node_data().meta.uuid),
                    sampled.node_enabled(engine, node),
                    &sampled.values,
                );
                if enabled && definition.opacity > 0.0 {
                    definition.source = super::MediaSource {
                        media: super::protocol::MediaId(node.node_data().meta.uuid),
                        channel: placement.output(),
                    }
                    .capture(engine, &mut instance_guards)?;
                }
                if enabled && definition.opacity > 0.0 && definition.source.is_some() {
                    if let (Some(time), Some(source)) = (block_time, definition.source) {
                        definition.source = Some(playback.source(source, time)?);
                    }
                    active.push(definition);
                }
            }
            let additions = active
                .iter()
                .filter_map(|instance| instance.source)
                .filter(|source| !seen.contains(source))
                .collect::<HashSet<_>>();
            if seen.len().saturating_add(additions.len()) > limit {
                admitted = false;
            }
            if admitted {
                for source in active.iter().filter_map(|instance| instance.source) {
                    if seen.insert(source) {
                        pending.push_back(source);
                    }
                }
                instances = Some(active);
            }
        }
        if frozen.is_none()
            && enabled
            && let Some(ChannelDefinition {
                source: ChannelSource::Matrix { output },
                ..
            }) = &definition
        {
            matrix = crate::matrix::capture::capture(
                engine,
                reference,
                output,
                &mut instance_budget,
                &mut guarded_matrices,
                &mut guards,
                clock.matrix_time(),
            )?;
            let additions = matrix
                .iter()
                .flat_map(|matrix| matrix.inputs.iter().map(|input| input.source))
                .filter(|source| !seen.contains(source))
                .collect::<HashSet<_>>();
            if seen.len().saturating_add(additions.len()) > limit {
                matrix = None;
            }
            if let Some(matrix) = &matrix {
                if retained_matrices.insert(reference.media)
                    && let Some(control) = &matrix.control
                {
                    control.bind_sources(sources, reference.media)?;
                }
                for source in matrix.inputs.iter().map(|input| input.source) {
                    if seen.insert(source) {
                        pending.push_back(source);
                    }
                }
            }
        }
        if frozen.is_some() {
            let elements = instances
                .as_ref()
                .map_or(0, Vec::len)
                .saturating_add(matrix.as_ref().map_or(0, |matrix| matrix.inputs.len()));
            if elements > instance_budget {
                instances = None;
                matrix = None;
            } else {
                instance_budget -= elements;
            }
            let dependencies = instances
                .iter()
                .flatten()
                .filter_map(|instance| instance.source)
                .chain(
                    matrix
                        .iter()
                        .flat_map(|matrix| matrix.inputs.iter().map(|input| input.source)),
                )
                .collect::<Vec<_>>();
            let additions = dependencies
                .iter()
                .filter(|source| !seen.contains(source))
                .copied()
                .collect::<HashSet<_>>();
            if seen.len().saturating_add(additions.len()) > limit {
                instances = None;
                matrix = None;
            } else {
                for dependency in dependencies {
                    if seen.insert(dependency) {
                        pending.push_back(dependency);
                    }
                }
            }
        }
        if enabled
            && let Some(ChannelDefinition {
                source: ChannelSource::Reference { target: Some(target) },
                ..
            }) = &definition
            && (seen.contains(target) || seen.len() < limit)
            && seen.insert(*target)
        {
            pending.push_back(*target);
        }
        let mut shader_inputs = [None; TEXTURE_INPUTS];
        if enabled
            && let Some(ChannelDefinition {
                source: ChannelSource::Shader { textures, .. },
                ..
            }) = &definition
            && textures.iter().any(Option::is_some)
        {
            guards.push(manager.membership_guard());
            for (slot, target) in shader_inputs.iter_mut().zip(textures) {
                let Some(selection) = target.and_then(|target| super::source_selection(engine, target).ok()) else {
                    continue;
                };
                let Some(input) = selection.capture(engine, &mut guards)? else {
                    continue;
                };
                if seen.contains(&input) || seen.len() < limit {
                    if seen.insert(input) {
                        pending.push_back(input);
                    }
                    *slot = Some(input);
                }
            }
        }
        #[cfg(web_runtime)]
        let web_texture = if enabled
            && let Some(ChannelSource::Web {
                texture: Some(target), ..
            }) = definition.as_ref().map(|definition| &definition.source)
        {
            guards.push(manager.membership_guard());
            let source = super::source_selection(engine, *target)
                .ok()
                .map(|selection| selection.capture(engine, &mut guards))
                .transpose()?
                .flatten();
            source.filter(|source| {
                if seen.contains(source) || seen.len() < limit {
                    if seen.insert(*source) {
                        pending.push_back(*source);
                    }
                    true
                } else {
                    false
                }
            })
        } else {
            None
        };
        #[cfg(native_d3d11)]
        for effect in &effects {
            if let Some(id) = effect.lut_id()
                && let Some(file) = effect.lut_file()
                && seen_assets.insert(id)
            {
                assets.push(CapturedAsset {
                    reload: 0,
                    record: AssetRecord {
                        id,
                        locator: file.clone(),
                    },
                });
            }
        }
        if enabled
            && let Some(ChannelDefinition {
                source: ChannelSource::Picture { file: Some(file) },
                ..
            }) = &definition
            && seen_assets.insert(AssetId::from_uuid(reference.channel.0.0))
        {
            // The File is already captured in the channel definition. Its resource address is
            // runtime metadata, including when a playing owned source outlives authored removal.
            assets.push(CapturedAsset {
                reload: picture_reload,
                record: AssetRecord {
                    id: AssetId::from_uuid(reference.channel.0.0),
                    locator: file.clone(),
                },
            });
        }
        let mut ancestor = media.and_then(|node| node.node_data().parent);
        let mut owned = frozen.is_some();
        while let Some(node) = ancestor.and_then(|id| engine.nodes.get(id)) {
            if matches!(node, AppNode::MatrixCell(_)) {
                owned = true;
                break;
            }
            ancestor = node.node_data().parent;
        }
        let mut video = match media {
            Some(AppNode::Media(node)) => node.video_control(),
            _ => frozen.and_then(|channel| channel.video.clone()),
        };
        if let (Some(position), Some(live), Some(ChannelSource::Video { file: Some(file) })) = (
            playback.position(block_time),
            video.as_ref(),
            definition.as_ref().map(|d| &d.source),
        ) {
            let (control, guard) = live.block_control(playback.video_key(output), file, position)?;
            instance_guards.push(guard);
            video = Some(control);
        }
        let mut extension_source = match (&definition, media) {
            (Some(definition), Some(AppNode::Media(media))) if definition.source == ChannelSource::Extension => {
                super::extensions::capture(
                    engine,
                    media,
                    reference.channel,
                    definition,
                    playback.values(block_time),
                    #[cfg(particle_gpu)]
                    super::extensions::geometry::Playback {
                        graphs: &graphs,
                        clock: Some(frame_clock.clone()),
                        owner: media.id(),
                        parent: playback.position(block_time),
                        live_block: block_time.and_then(|time| playback.live_block(time)),
                        export: export.is_some(),
                        observed: playback.observed,
                        curves: &curve_tree,
                    },
                    &mut instance_guards,
                )?
            }
            _ => frozen.and_then(|channel| channel.extension_source.clone()),
        };
        if export.is_some() && enabled {
            export_timed |= definition.as_ref().is_some_and(|definition| match definition.source {
                ChannelSource::Video { .. } | ChannelSource::Sequence { .. } => true,
                ChannelSource::Extension => {
                    media.is_some_and(|node| super::sequence::sequence_node(engine, node.id()).is_ok())
                }
                _ => false,
            });
        }
        let extension_warning = match (&definition, media) {
            (Some(definition), Some(AppNode::Media(media)))
                if definition.source == ChannelSource::Extension && block_time.is_none() =>
            {
                Some((media.extension_warning.clone(), media.guard()))
            }
            _ => None,
        };
        #[cfg(particle_gpu)]
        if let Some(time) = block_time
            && frozen.is_none()
            && let Some(super::extensions::CapturedSource::Geometry(source)) = extension_source.as_mut()
        {
            for input in source.raster_inputs.iter_mut().flatten() {
                *input = playback.source(*input, time)?;
            }
        }
        if enabled && let Some(source) = extension_source.as_ref() {
            let inputs = source
                .textures()
                .filter(|input| !seen.contains(input))
                .collect::<HashSet<_>>();
            if inputs.len() > limit.saturating_sub(seen.len()) {
                extension_source = None;
            } else {
                // Preserve declaration order when walking the source graph.
                for input in source.textures() {
                    if seen.insert(input) {
                        pending.push_back(input);
                    }
                }
            }
        }
        channels.push(CapturedChannel {
            video,
            picture_reload,
            sender_external_only,
            public_output: public_output && block_time.is_none(),
            owned,
            reference: output,
            extension_source,
            extension_warning,
            definition,
            enabled,
            instances,
            sequence_placements,
            instance_guards,
            matrix,
            shader_inputs,
            effects,
            fx_parent,
            text,
            #[cfg(particle_gpu)]
            particle,
            #[cfg(particle_gpu)]
            particle_view,
            #[cfg(web_runtime)]
            web_texture,
            #[cfg(all(windows, feature = "native-video"))]
            shader_uniforms,
            shader_file_revision,
            #[cfg(all(windows, feature = "native-video"))]
            shader_position: block_time
                .map(|time| golden_time::ShowPosition::from_nanos(time.elapsed.min(i64::MAX as u64) as i64)),
            #[cfg(web_runtime)]
            web_control,
            #[cfg(kinect_runtime)]
            kinect_control,
        });
    }
    for reference in hidden_roots.difference(&seen) {
        channels.push(CapturedChannel::empty(*reference));
    }
    if export.is_none() {
        sources.update(&channels)?;
    }
    let extension_epoch = engine
        .extension_registry()
        .filter(|_| {
            channels.iter().any(|channel| {
                channel
                    .definition
                    .as_ref()
                    .is_some_and(|definition| definition.source == ChannelSource::Extension)
            })
        })
        .map(|registry| registry.epoch());
    let mut captured = CapturedChannels {
        source_guard: sources.guard(),
        sources: sources.clone(),
        resolutions: manager.resolutions.clone(),
        activity: manager.activity.clone(),
        #[cfg(web_runtime)]
        web: manager.web.clone(),
        #[cfg(web_runtime)]
        document: engine
            .nodes
            .get(engine.root)
            .ok_or("project root is missing")?
            .node_data()
            .meta
            .uuid
            .0,
        #[cfg(all(windows, target_arch = "x86_64"))]
        ndi_inputs: manager.ndi_inputs.clone(),
        project: manager.instance,
        quality,
        color_provider,
        extension_epoch,
        guards: Arc::from(guards),
        particle_samples: particle_samples.into(),
        playheads: playheads
            .into_iter()
            .filter_map(|id| match engine.nodes.get(id) {
                Some(AppNode::Media(media)) => Some(media.playhead_guard()),
                _ => None,
            })
            .collect(),
        channels,
        assets,
        export_timed,
        #[cfg(feature = "video-files")]
        video_warmups,
    };
    let demand = captured.application_demand();
    if !demand.is_empty() {
        let mut guards = captured.guards.to_vec();
        let mut availability = std::collections::HashMap::new();
        guards.push(manager.membership_guard());
        for entry in demand {
            if let Some(node) = crate::applications::control_node(engine, entry.application) {
                guards.push(node.guard());
                availability.insert(entry.application, node.availability(engine));
            }
        }
        captured.guards = guards.into();
        for entry in captured
            .channels
            .iter_mut()
            .filter_map(|channel| channel.matrix.as_mut())
            .flat_map(|matrix| Arc::make_mut(&mut matrix.applications.demand).iter_mut())
        {
            if let Some(available) = availability.get(&entry.application) {
                entry.availability = *available;
            }
        }
    }
    Ok(captured)
}
