#[cfg(all(windows, feature = "native-video"))]
use super::shaders::passes::PreparationIssue;
use super::{
    ChannelRoute, Entry, PreparedChannel, ScreenEntry, ScreenRoute, SourceObservations,
    source_preparation::PreparedSource,
};
use crate::media::capture::CapturedChannels;
#[cfg(particle_gpu)]
use crate::media::particle::{
    gpu::{ResolvedTexture, TextureInput},
    optical::analysis as optical,
};
use crate::media::protocol::{ChannelReference, ChannelSource, MediaId};
use crate::media::resolution::{self, ChannelAvailability, ChannelResolution, SourceObservation};
use crate::preview::layout::{Handoff, PreviewImages, PreviewOutputs};
use crate::screens::protocol::ScreenId;
use golden_video::plan::{
    ExternalTexture, PlanLimits, PlanOutput, RenderOperation, RenderPass, RenderPlan, SampleFilter, SpoutSource,
};
use golden_video::runtime::PlanSubmission;
use golden_video::{
    AlphaMode, ColorEncoding, Extent2D, LinearColor, PassId, PixelFormat, TextureDescriptor, TextureId,
};
use std::collections::{HashMap, HashSet};
use std::time::Duration;

pub(super) struct Prepared {
    pub submission: PlanSubmission,
    pub entries: HashMap<ChannelReference, Entry>,
    pub channels: Vec<PreparedChannel>,
    pub live_media: Vec<MediaId>,
    pub screens: HashMap<ScreenId, ScreenEntry>,
    pub preview_images: PreviewImages,
}

pub(super) struct Previous<'a> {
    pub channels: &'a HashMap<ChannelReference, Entry>,
    pub screens: &'a HashMap<ScreenId, ScreenEntry>,
    pub preview_images: &'a PreviewImages,
}

pub(super) fn allocate(next: &mut u64) -> Result<TextureId, String> {
    *next = next
        .checked_add(1)
        .filter(|&value| value < super::PreviewLayout::CALIBRATION_TEXTURE_BASE)
        .ok_or("channel runtime texture identity exhausted")?;
    Ok(TextureId::new(*next).expect("checked nonzero texture identity"))
}

pub(super) struct Targets<'a> {
    pub routes: &'a [ChannelRoute],
    pub preview: Option<&'a PreviewOutputs>,
    pub screens: &'a [ScreenRoute],
}

pub(super) struct Sources<'a> {
    pub observations: &'a SourceObservations,
    pub paint: &'a HashMap<ChannelReference, PreparedSource>,
    pub pictures: Option<&'a crate::media::picture::Pictures>,
    #[cfg(particle_gpu)]
    pub particles: Option<&'a super::particles::Preparation>,
    #[cfg(all(windows, feature = "native-video"))]
    pub shaders: Option<&'a super::shaders::Shaders>,
    #[cfg(feature = "video-files")]
    pub videos: Option<&'a crate::media::video::files::Files>,
    pub calibration: &'a mut crate::screens::CalibrationAssets,
}

pub(super) fn build(
    capture: &CapturedChannels,
    targets: Targets<'_>,
    previous: Previous<'_>,
    next: &mut u64,
    limits: PlanLimits,
    sources: Sources<'_>,
) -> Result<Prepared, String> {
    let Sources {
        observations,
        paint,
        pictures,
        #[cfg(particle_gpu)]
        particles,
        #[cfg(all(windows, feature = "native-video"))]
        shaders,
        #[cfg(feature = "video-files")]
        videos,
        calibration,
    } = sources;
    let Targets {
        routes,
        preview,
        screens,
    } = targets;
    let screen_tiles = screens
        .iter()
        .map(|route| Ok((route.screen.id, route.screen.raster_tiles(route.extent, &limits)?)))
        .collect::<Result<HashMap<_, _>, String>>()?;
    let screen_count = screens
        .iter()
        .map(|route| {
            let tiles = screen_tiles[&route.screen.id].len();
            (
                route.screen.id,
                route.screen.surface_mask_pass_count() + tiles * route.screen.pass_count() + usize::from(tiles > 1),
            )
        })
        .collect::<HashMap<_, _>>()
        .values()
        .sum::<usize>();
    let captured = capture
        .channels
        .iter()
        .map(|channel| (channel.reference, channel))
        .collect::<HashMap<_, _>>();
    let hidden_route = routes.iter().any(|route| {
        captured
            .get(&route.channel)
            .is_some_and(|channel| !channel.public_output)
    });
    let channel_passes = super::derived::base_passes(capture) + usize::from(hidden_route);
    let preview_passes = preview.map(PreviewOutputs::pass_count).transpose()?.unwrap_or(0);
    #[cfg(particle_gpu)]
    let particle_scene = |reference| {
        captured
            .get(&reference)
            .filter(|channel| channel.enabled && observations.gpu_procedures)
            .map(|channel| {
                channel
                    .particle_owner()
                    .and_then(|owner| captured.get(&owner).copied())
                    .unwrap_or(channel)
            })
            .and_then(|channel| channel.particle.as_ref())
    };
    #[cfg(particle_gpu)]
    let (preview_passes, particle_preview_dependencies) = {
        let view_work = |reference| {
            if let Some(PreparedSource::Geometry(view)) = paint.get(&reference) {
                return (0, view.raster_inputs().len());
            }
            let Some(scene) = particle_scene(reference) else {
                return (0, 0);
            };
            let pools = scene.pool_count();
            (
                0,
                pools + scene.solid.as_ref().map_or(0, |mesh| mesh.shadow_texture_count()) - 1,
            )
        };
        let (passes, dependencies) = preview.map_or((0, 0), |preview| preview.particle_overhead(view_work));
        (preview_passes + passes, dependencies)
    };
    #[cfg(not(particle_gpu))]
    let particle_preview_dependencies = 0;
    if routes
        .len()
        .saturating_add(screens.iter().filter(|route| route.output.is_some()).count())
        .saturating_add(preview.map_or(0, PreviewOutputs::count))
        > limits.max_outputs
        || channel_passes
            .saturating_add(screen_count)
            .saturating_add(preview_passes)
            > limits.max_passes
    {
        return Err("channel scene exceeds admitted route/channel counts".into());
    }
    let mut seen_outputs = HashSet::new();
    let mut entries = HashMap::new();
    let mut channels = Vec::new();
    let mut submission = PlanSubmission::new(RenderPlan::default());
    let mut guards = capture.base_guards().cloned().collect::<Vec<_>>();
    let mut image_sources = HashMap::new();
    let mut prepared_channels = HashMap::<ChannelReference, PreparedChannel>::new();
    #[cfg(particle_gpu)]
    let mut particle_owners = HashMap::<ChannelReference, (Vec<TextureId>, Vec<TextureId>)>::new();
    #[cfg(particle_gpu)]
    let previous_flows = previous
        .channels
        .values()
        .flat_map(|entry| entry.optical_flows.iter().copied())
        .collect::<HashMap<_, _>>();
    #[cfg(particle_gpu)]
    let mut optical_flows = HashMap::<optical::Key, TextureId>::new();
    #[cfg(particle_gpu)]
    let previous_meshes = previous
        .channels
        .values()
        .flat_map(|entry| entry.mesh_textures.iter().copied())
        .collect::<HashMap<_, _>>();
    #[cfg(particle_gpu)]
    let mut mesh_textures = HashMap::<uuid::Uuid, TextureId>::new();
    for route in routes {
        if !seen_outputs.insert(route.output) {
            return Err("output routes must be unique".into());
        }
    }
    let mut references = routes.iter().map(|route| route.channel).collect::<Vec<_>>();
    if let Some(preview) = preview {
        references.extend(preview.references()?);
        // Source/view routing fences pending installation. Camera placement is sampled live
        // by the installed plan and must never supersede its resource preparation.
        guards.extend(preview.routing_guard());
    }
    for route in screens {
        if route.screen.project != capture.project || !route.screen.is_current() {
            return Err("Screen belongs to a stale/different project".into());
        }
        guards.extend(route.screen.guards.iter().cloned());
        references.extend(route.screen.references());
    }
    let roots = references;
    let mut screen_ids = HashSet::new();
    let reserved = capture
        .channels
        .iter()
        .filter(|channel| {
            channel.enabled
                && channel.definition.as_ref().is_some_and(|definition| {
                    matches!(
                        definition.source,
                        ChannelSource::Picture { file: Some(_) }
                            | ChannelSource::Video { file: Some(_) }
                            | ChannelSource::Ndi { sender: Some(_) }
                            | ChannelSource::Omt { sender: Some(_) }
                            | ChannelSource::Spout { sender: Some(_), .. }
                    )
                })
        })
        .count()
        + screens
            .iter()
            .filter(|route| screen_ids.insert(route.screen.id))
            .map(|route| {
                let tiles = screen_tiles[&route.screen.id].len();
                route.screen.surface_mask_pass_count() * 2
                    + tiles * route.screen.work_count(route.extent)
                    + if tiles > 1 { tiles } else { 0 }
            })
            .sum::<usize>()
        + preview
            .map(PreviewOutputs::maximum_dependencies)
            .transpose()?
            .unwrap_or(0)
        + particle_preview_dependencies;
    let mut images = HashSet::new();
    let image_guards = capture
        .assets
        .iter()
        .filter_map(|asset| pictures.and_then(|pictures| pictures.prepared(asset.record.id)))
        .filter(|image| images.insert(image.id()))
        .map(|image| image.guards().len())
        .sum::<usize>();
    let guard_budget = limits
        .max_dependencies
        .saturating_sub(guards.len())
        .saturating_sub(observations.sources.len())
        .saturating_sub(image_guards);
    #[cfg(all(windows, feature = "native-video"))]
    let shader_passes = super::shaders::passes::prepare(shaders, capture, limits.max_texture_dimension);
    let ordered = super::derived::ordered(
        capture,
        &roots,
        limits.max_dependencies.saturating_sub(reserved),
        guard_budget,
        limits
            .max_passes
            .saturating_sub(channel_passes)
            .saturating_sub(screen_count)
            .saturating_sub(preview_passes),
        |_channel| {
            #[cfg(particle_gpu)]
            if let Some(PreparedSource::Geometry(view)) = paint.get(&_channel.reference) {
                let resolve = usize::from(view.has_resolve());
                let images = view.raster_inputs();
                let blank = usize::from(!images.is_empty());
                return (
                    1 + resolve + blank,
                    1 + usize::from(view.has_input())
                        + 2 * resolve
                        + images.iter().filter(|input| input.is_none()).count()
                        + resolve * images.len(),
                );
            }
            #[cfg(particle_gpu)]
            if let Some(PreparedSource::Field(field)) = paint.get(&_channel.reference) {
                let passes = 1 + usize::from(field.texture_input_descriptor().is_some());
                return (passes, passes);
            }
            #[cfg(particle_gpu)]
            if let Some(scene) = particle_scene(_channel.reference) {
                let pools = scene.pool_count();
                let shadows = scene.solid.as_ref().map_or(0, |mesh| mesh.shadow_texture_count());
                let room_face = _channel.particle_owner().is_some();
                let (defocus_passes, defocus_dependencies) = if scene.has_defocus(room_face) {
                    (2, pools + 3)
                } else {
                    (0, 0)
                };
                if room_face {
                    // The Room face already has one edge to its simulation owner.
                    return (defocus_passes, pools + shadows - 1 + defocus_dependencies);
                }
                let mut flows = 0;
                let mut textures = usize::from(
                    _channel
                        .particle
                        .as_ref()
                        .is_some_and(|scene| scene.needs_data_texture()),
                );
                if let Some(scene) = &_channel.particle {
                    for input in scene.inputs.iter().flatten() {
                        textures += 1;
                        flows += usize::from(matches!(input, TextureInput::Flow(_)));
                    }
                }
                // One compute owner per pool. Each shadow and the output view
                // draw all pools directly into their own attachment.
                return (
                    pools + flows + shadows + defocus_passes,
                    pools * (2 + textures) + flows * 3 + shadows * (pools + 1) + defocus_dependencies,
                );
            }
            #[cfg(all(windows, feature = "native-video"))]
            if let Some(Ok(passes)) = shader_passes.get(&_channel.reference) {
                return passes.work(&_channel.shader_inputs);
            }
            if let Some(ChannelSource::Text { text, rgba, .. }) = _channel.definition.as_ref().map(|def| &def.source) {
                return (0, usize::from(rgba[3] > 0.0 && !text.trim().is_empty()));
            }
            (0, 0)
        },
    )?;
    let mut rejected = ordered.rejected;
    #[cfg(all(windows, feature = "native-video"))]
    let mut fx = super::shaders::passes::Chain {
        shaders,
        pictures,
        dimension_limit: limits.max_texture_dimension,
        external_limit: limits.max_external_textures,
        passes_left: ordered.passes_left,
        dependencies_left: ordered.dependencies_left,
        stages: HashMap::new(),
        luts: HashMap::new(),
        previous_luts: previous
            .channels
            .values()
            .flat_map(|entry| entry.effects.values().filter_map(|effect| effect.lut))
            .collect(),
    };
    #[cfg(particle_gpu)]
    let mut geometry = super::geometry::Owners::default();
    for reference in ordered.references {
        if let std::collections::hash_map::Entry::Vacant(slot) = entries.entry(reference) {
            let channel = captured
                .get(&reference)
                .ok_or("route was not captured from the backend")?;
            let mut entry = match previous.channels.get(&reference) {
                Some(entry) => entry.clone(),
                None => Entry {
                    target: allocate(next)?,
                    #[cfg(feature = "video-files")]
                    sequence_frame: None,
                    source: None,
                    text: None,
                    #[cfg(particle_gpu)]
                    field: None,
                    #[cfg(particle_gpu)]
                    geometry: None,
                    #[cfg(particle_gpu)]
                    geometry_surface: None,
                    #[cfg(particle_gpu)]
                    geometry_images: Vec::new(),
                    #[cfg(all(windows, feature = "native-video", feature = "video-files"))]
                    subtitles: None,
                    sender_external_only: false,
                    scratch: None,
                    shader_buffers: Vec::new(),
                    #[cfg(particle_gpu)]
                    particle_pools: Vec::new(),
                    #[cfg(particle_gpu)]
                    particle_shadows: Vec::new(),
                    #[cfg(particle_gpu)]
                    particle_volume: None,
                    #[cfg(particle_gpu)]
                    particle_defocus: None,
                    #[cfg(particle_gpu)]
                    particle_patterns: None,
                    #[cfg(particle_gpu)]
                    optical_flows: Vec::new(),
                    #[cfg(particle_gpu)]
                    mesh_textures: Vec::new(),
                    #[cfg(all(windows, feature = "native-video"))]
                    effects: HashMap::new(),
                },
            };
            #[cfg(particle_gpu)]
            let previous_geometry = entry.geometry.take();
            #[cfg(particle_gpu)]
            let previous_geometry_surface = entry.geometry_surface.take();
            #[cfg(particle_gpu)]
            entry.geometry_images.clear();
            #[cfg(particle_gpu)]
            entry.optical_flows.clear();
            #[cfg(particle_gpu)]
            entry.mesh_textures.clear();
            let mut resolution = ChannelResolution {
                extent: None,
                availability: ChannelAvailability::Missing,
                source_extent: None,
            };
            let mut operation = RenderOperation::Clear(LinearColor::TRANSPARENT);
            let mut picture_failure = None;
            let mut extension_failure = None;
            #[cfg(particle_gpu)]
            let mut particle_program_pending = false;
            #[cfg(feature = "video-files")]
            let mut retained_sequence = false;
            #[cfg(all(windows, feature = "native-video"))]
            let mut shader_pending = None;
            let mut alias = None;
            let source = channel
                .definition
                .as_ref()
                .filter(|_| channel.enabled)
                .map(|definition| &definition.source);
            #[cfg(feature = "video-files")]
            let mut block_video_waiting = channel.dependencies().any(|reference| {
                prepared_channels
                    .get(&reference)
                    .is_some_and(|input: &PreparedChannel| input.block_video_waiting)
            });
            match source {
                Some(configured @ ChannelSource::Web { input: _input, .. }) => {
                    entry.source = None;
                    let definition = channel.definition.as_ref().unwrap();
                    #[cfg(web_runtime)]
                    let stream = observations
                        .web
                        .get(&reference)
                        .filter(|source| source.matches(_input))
                        .map(|source| source.external_source());
                    #[cfg(not(web_runtime))]
                    let stream: Option<(TextureDescriptor, golden_video::plan::ExternalSource)> = None;
                    resolution = resolution::resolve(
                        definition,
                        stream
                            .as_ref()
                            .map_or(SourceObservation::Unavailable, |(descriptor, _)| {
                                SourceObservation::Available(*descriptor)
                            }),
                    )?;
                    if resolution.availability == ChannelAvailability::Ready
                        && let Some((descriptor, source)) = stream
                    {
                        let id = match previous
                            .channels
                            .get(&reference)
                            .and_then(|entry| entry.source.as_ref())
                        {
                            Some((id, old)) if old == configured => *id,
                            _ => allocate(next)?,
                        };
                        submission.plan.external_textures.push(ExternalTexture {
                            id,
                            descriptor,
                            source: Some(source),
                        });
                        entry.source = Some((id, configured.clone()));
                        operation =
                            super::fit::operation(id, descriptor.extent, descriptor.extent, definition.fit_mode, None)?;
                    }
                }
                Some(
                    configured @ (ChannelSource::Webcam { .. }
                    | ChannelSource::KinectV2 { .. }
                    | ChannelSource::Ndi { .. }
                    | ChannelSource::Omt { .. }),
                ) => {
                    entry.source = None;
                    let definition = channel.definition.as_ref().unwrap();
                    let stream: Option<&golden_video::image::ImageStream> = match configured {
                        #[cfg(all(windows, target_arch = "x86_64"))]
                        ChannelSource::Ndi { sender } | ChannelSource::Omt { sender } => observations
                            .ndi
                            .get(&reference)
                            .filter(|observed| {
                                definition.media_kind() == observed.kind
                                    && sender.as_deref() == Some(observed.sender.as_ref())
                            })
                            .map(|observed| &observed.stream),
                        #[cfg(webcam_runtime)]
                        ChannelSource::Webcam { settings } => observations
                            .webcam
                            .get(&reference)
                            .filter(|observed| observed.settings.same_capture(settings))
                            .map(|observed| &observed.stream),
                        #[cfg(kinect_runtime)]
                        ChannelSource::KinectV2 { settings } => observations
                            .kinect
                            .get(&reference)
                            .filter(|observed| settings.mode == observed.mode)
                            .map(|observed| &observed.stream),
                        _ => None,
                    };
                    let actual = stream.map(golden_video::image::ImageStream::descriptor);
                    resolution = resolution::resolve(
                        definition,
                        actual.map_or(SourceObservation::Unavailable, SourceObservation::Available),
                    )?;
                    if let Some(descriptor) = actual
                        && (descriptor.extent.width() > limits.max_texture_dimension
                            || descriptor.extent.height() > limits.max_texture_dimension)
                    {
                        resolution.availability = ChannelAvailability::Incompatible;
                    }
                    if resolution.availability == ChannelAvailability::Ready
                        && let Some(stream) = stream
                    {
                        let descriptor = stream.descriptor();
                        let id = match previous
                            .channels
                            .get(&reference)
                            .and_then(|entry| entry.source.as_ref())
                        {
                            Some((id, ChannelSource::KinectV2 { settings: previous })) if matches!(configured, ChannelSource::KinectV2 { settings } if settings.mode == previous.mode) => {
                                *id
                            }
                            #[cfg(webcam_runtime)]
                            Some((id, ChannelSource::Webcam { settings: previous })) if matches!(configured, ChannelSource::Webcam { settings } if settings.same_capture(previous)) => {
                                *id
                            }
                            Some((id, old)) if old == configured => *id,
                            _ => allocate(next)?,
                        };
                        submission.plan.external_textures.push(ExternalTexture {
                            id,
                            descriptor,
                            source: Some(golden_video::plan::ExternalSource::Frames(stream.clone())),
                        });
                        entry.source = Some((id, configured.clone()));
                        operation = super::fit::operation_with_flip(
                            id,
                            descriptor.extent,
                            resolution.extent.expect("ready frame stream extent"),
                            definition.fit_mode,
                            None,
                            matches!(configured, ChannelSource::Webcam { settings } if settings.flip),
                        )?;
                    }
                }
                Some(configured @ ChannelSource::Video { .. }) => {
                    entry.source = None;
                    #[cfg(feature = "video-files")]
                    if matches!(configured, ChannelSource::Video { file: Some(_) })
                        && channel.video.as_ref().is_some_and(|control| control.is_block())
                        && let Some(videos) = videos
                    {
                        block_video_waiting = videos.block_frame_pending(reference)?;
                    }
                    #[cfg(feature = "video-files")]
                    let stream = videos.and_then(|videos| videos.source(reference));
                    #[cfg(not(feature = "video-files"))]
                    let stream: Option<(TextureDescriptor, golden_video::plan::ExternalSource)> = None;
                    resolution = resolution::resolve(
                        channel.definition.as_ref().unwrap(),
                        stream
                            .as_ref()
                            .map_or(SourceObservation::Unavailable, |(descriptor, _)| {
                                SourceObservation::Available(*descriptor)
                            }),
                    )?;
                    if let Some((descriptor, source)) = stream {
                        let id = match previous
                            .channels
                            .get(&reference)
                            .and_then(|entry| entry.source.as_ref())
                        {
                            Some((id, old)) if old == configured => *id,
                            _ => allocate(next)?,
                        };
                        submission.plan.external_textures.push(ExternalTexture {
                            id,
                            descriptor,
                            source: Some(source),
                        });
                        entry.source = Some((id, configured.clone()));
                        #[cfg(all(windows, feature = "native-video", feature = "video-files"))]
                        let overlay = if let Some(stream) = videos.and_then(|videos| videos.subtitles(reference)) {
                            let texture = match entry.subtitles {
                                Some((texture, key)) if key == stream.id() => texture,
                                _ => allocate(next)?,
                            };
                            entry.subtitles = Some((texture, stream.id()));
                            submission.plan.external_textures.push(ExternalTexture {
                                id: texture,
                                descriptor: stream.descriptor(),
                                source: Some(golden_video::plan::ExternalSource::Frames(stream)),
                            });
                            Some(texture)
                        } else {
                            entry.subtitles = None;
                            None
                        };
                        #[cfg(not(all(windows, feature = "native-video", feature = "video-files")))]
                        let overlay = None;
                        let definition = channel.definition.as_ref().unwrap();
                        operation = super::fit::operation(
                            id,
                            descriptor.extent,
                            resolution.extent.expect("ready Video extent"),
                            definition.fit_mode,
                            overlay,
                        )?;
                    }
                }
                Some(ChannelSource::Reference { target }) => {
                    entry.source = None;
                    let definition = channel.definition.as_ref().unwrap();
                    resolution = resolution::resolve(definition, SourceObservation::Unavailable)?;
                    if !rejected.contains(&reference)
                        && let Some(target) = target.and_then(|target| prepared_channels.get(&target)).cloned()
                    {
                        resolution = target.resolution;
                        resolution.source_extent = None;
                        match definition.size {
                            crate::media::protocol::SizePolicy::Automatic => {
                                alias = Some(target.target);
                                #[cfg(all(windows, feature = "native-video"))]
                                if let Some(parent) = channel.fx_parent {
                                    alias = fx.stages.get(&(parent, reference)).copied();
                                    if alias.is_none() && resolution.availability == ChannelAvailability::Ready {
                                        resolution.availability = ChannelAvailability::Unavailable;
                                    }
                                }
                            }
                            crate::media::protocol::SizePolicy::Fixed { extent } => {
                                resolution.extent = Some(extent);
                                if resolution.availability == ChannelAvailability::Ready {
                                    operation = super::fit::operation(
                                        target.target,
                                        target.resolution.extent.expect("ready Reference target"),
                                        extent,
                                        definition.fit_mode,
                                        None,
                                    )?;
                                }
                            }
                        }
                    }
                }
                Some(source @ ChannelSource::Picture { file }) => {
                    let asset = file
                        .as_ref()
                        .map(|_| golden_assets::AssetId::from_uuid(reference.channel.0.0));
                    let value = asset.and_then(|id| pictures.and_then(|pictures| pictures.get(id)));
                    resolution = resolution::resolve(
                        channel.definition.as_ref().unwrap(),
                        value.map_or(SourceObservation::Unavailable, |value| {
                            SourceObservation::Available(value.value().descriptor())
                        }),
                    )?;
                    entry.source = None;
                    if let Some(value) = value {
                        let asset = value.id();
                        let id = if let Some(id) = image_sources.get(&asset) {
                            *id
                        } else {
                            let id = match previous
                                .channels
                                .get(&reference)
                                .and_then(|entry| entry.source.as_ref())
                            {
                                Some((id, configured)) if configured == source => *id,
                                _ => allocate(next)?,
                            };
                            submission.plan.external_textures.push(ExternalTexture {
                                id,
                                descriptor: value.value().descriptor(),
                                source: Some(golden_video::plan::ExternalSource::Image(value.clone())),
                            });
                            image_sources.insert(asset, id);
                            id
                        };
                        entry.source = Some((id, source.clone()));
                        let definition = channel.definition.as_ref().unwrap();
                        operation = super::fit::operation(
                            id,
                            value.value().descriptor().extent,
                            resolution.extent.expect("prepared Picture extent"),
                            definition.fit_mode,
                            None,
                        )?;
                    } else {
                        picture_failure = asset.and_then(|id| pictures.and_then(|pictures| pictures.failure(id)));
                        if matches!(
                            picture_failure,
                            Some(
                                golden_assets::PreparationFailure::Decode
                                    | golden_assets::PreparationFailure::SourceTooLarge
                            )
                        ) {
                            resolution.availability = ChannelAvailability::Incompatible;
                        }
                    }
                }
                Some(ChannelSource::SolidColor { rgba }) => {
                    entry.source = None;
                    resolution =
                        resolution::resolve(channel.definition.as_ref().unwrap(), SourceObservation::Unavailable)?;
                    let rgba = match paint.get(&reference) {
                        Some(PreparedSource::Color(color)) => color,
                        _ => rgba,
                    };
                    operation = RenderOperation::Clear(
                        LinearColor::from_straight(rgba[0], rgba[1], rgba[2], rgba[3])
                            .map_err(|error| error.to_string())?,
                    );
                }
                Some(ChannelSource::Extension) => {
                    entry.source = None;
                    let definition = channel.definition.as_ref().unwrap();
                    resolution = resolution::resolve(definition, SourceObservation::Unavailable)?;
                    if let Some(prepared) = paint.get(&reference).filter(|_| !rejected.contains(&reference)) {
                        match prepared {
                            PreparedSource::Failed(error) => extension_failure = Some(error.clone()),
                            PreparedSource::Color([r, g, b, a]) => {
                                resolution.availability = ChannelAvailability::Ready;
                                operation = RenderOperation::Clear(
                                    LinearColor::from_straight(*r, *g, *b, *a).map_err(|error| error.to_string())?,
                                );
                            }
                            #[cfg(native_d3d11)]
                            PreparedSource::Sprites(scene) => {
                                let texture = match entry.particle_patterns {
                                    Some(t) => t,
                                    None => allocate(next)?,
                                };
                                entry.particle_patterns = Some(texture);
                                match scene.bind(texture) {
                                    Ok((source, pass, draft)) => {
                                        if entry.particle_pools.is_empty() {
                                            entry.particle_pools.push(allocate(next)?);
                                        }
                                        let output = entry.particle_pools[0];
                                        submission.plan.passes.push(RenderPass {
                                            id: PassId::new(output.get()).unwrap(),
                                            output,
                                            descriptor: crate::app::render_quality::Precision::High
                                                .target(Extent2D::new(1, 1).unwrap()),
                                            operation: draft,
                                        });
                                        resolution.availability = ChannelAvailability::Ready;
                                        submission.plan.external_textures.push(source);
                                        operation = pass;
                                    }
                                    Err(e) => extension_failure = Some(e.into()),
                                }
                            }
                            PreparedSource::Canvas(layers) => {
                                resolution.availability = ChannelAvailability::Ready;
                                if !layers.is_empty() {
                                    operation = RenderOperation::Composite { layers: layers.clone() };
                                }
                            }
                            #[cfg(particle_gpu)]
                            PreparedSource::Geometry(view) => {
                                let extent = resolution.extent.expect("extension canvas");
                                if extent.width().max(extent.height()) > limits.max_texture_dimension {
                                    resolution.extent = None;
                                    resolution.availability = ChannelAvailability::Incompatible;
                                } else if view.empty() {
                                    resolution.availability = ChannelAvailability::Ready;
                                } else {
                                    let raster = (|| {
                                        let targets = geometry.append(
                                            reference.media,
                                            view,
                                            previous_geometry,
                                            &mut submission.plan,
                                            next,
                                            limits,
                                        )?;
                                        let images = geometry.images(
                                            view,
                                            |input| {
                                                prepared_channels
                                                    .get(&input)
                                                    .filter(|channel| {
                                                        channel.resolution.availability == ChannelAvailability::Ready
                                                    })
                                                    .map(|channel| channel.target)
                                            },
                                            &mut submission.plan,
                                            next,
                                        )?;
                                        let draw = view.view(targets.owner, &images)?;
                                        let (surface, draw) = super::geometry::resolve(
                                            view,
                                            targets.owner,
                                            draw,
                                            &images,
                                            previous_geometry_surface,
                                            &mut submission.plan,
                                            next,
                                            extent,
                                        )?;
                                        Ok::<_, String>((targets, images, surface, draw))
                                    })();
                                    match raster {
                                        Ok((targets, images, surface, draw)) => {
                                            entry.geometry = Some(targets);
                                            entry.geometry_images = images;
                                            entry.geometry_surface = surface;
                                            operation = draw;
                                            resolution.availability = ChannelAvailability::Ready;
                                        }
                                        Err(e) => extension_failure = Some(e.into()),
                                    }
                                }
                            }
                            #[cfg(particle_gpu)]
                            PreparedSource::Field(field) => {
                                match super::field::append(
                                    field,
                                    definition,
                                    field.input.and_then(|input| prepared_channels.get(&input)),
                                    &mut entry.field,
                                    next,
                                    &mut submission.plan.passes,
                                    limits.max_texture_dimension,
                                ) {
                                    Ok(prepared) => (resolution, operation) = prepared,
                                    Err(error) => extension_failure = Some(error.into()),
                                }
                            }
                        }
                    }
                    if resolution.availability == ChannelAvailability::Unavailable && extension_failure.is_none() {
                        extension_failure =
                            Some("The extension source could not be prepared for this render plan.".into());
                    }
                }
                Some(source @ ChannelSource::Text { .. }) => {
                    entry.source = None;
                    resolution =
                        resolution::resolve(channel.definition.as_ref().unwrap(), SourceObservation::Unavailable)?;
                    let extent = resolution.extent.expect("Text canvas extent");
                    if extent.width().max(extent.height()) > limits.max_texture_dimension {
                        entry.text = None;
                        resolution.extent = None;
                        resolution.availability = ChannelAvailability::Incompatible;
                    } else if rejected.contains(&reference) {
                        resolution.availability = ChannelAvailability::Incompatible;
                    } else {
                        if !entry
                            .text
                            .as_ref()
                            .is_some_and(|text| text.matches(source, &channel.text, extent))
                        {
                            entry.text = Some(crate::media::text::Prepared::new(
                                source,
                                channel.text.clone(),
                                extent,
                                entry.text.as_ref(),
                            )?);
                        }
                        if let Some(layer) = entry.text.as_ref().and_then(|text| text.layer.clone()) {
                            operation = RenderOperation::Composite { layers: vec![layer] };
                        }
                    }
                }
                Some(ChannelSource::ParticleSystem) => {
                    entry.source = None;
                    resolution =
                        resolution::resolve(channel.definition.as_ref().unwrap(), SourceObservation::Unavailable)?;
                    #[cfg(particle_gpu)]
                    if observations.gpu_procedures && !rejected.contains(&reference) {
                        let program = particles.and_then(|worker| worker.program(reference));
                        entry.particle_defocus = if program.is_some()
                            && particle_scene(reference)
                                .is_some_and(|scene| scene.has_defocus(channel.particle_owner().is_some()))
                        {
                            Some(match entry.particle_defocus {
                                Some(ids) => ids,
                                None => [allocate(next)?, allocate(next)?],
                            })
                        } else {
                            None
                        };
                        let defocus_targets = entry
                            .particle_defocus
                            .zip(resolution.extent)
                            .map(|(ids, extent)| (extent, ids));
                        let volume_targets = |scene: Option<&crate::media::particle::solid::Mesh>,
                                              previous: &mut Option<[TextureId; 3]>,
                                              next: &mut u64|
                         -> Result<_, String> {
                            if !scene.is_some_and(|mesh| mesh.has_volume()) {
                                return Ok(None);
                            }
                            let ids = match *previous {
                                Some(ids) => ids,
                                None => *previous.insert([allocate(next)?, allocate(next)?, allocate(next)?]),
                            };
                            Ok(Some((resolution.extent.unwrap_or(Extent2D::new(1, 1).unwrap()), ids)))
                        };
                        particle_program_pending = channel.particle.is_some() && program.is_none();
                        let draw = if let Some(scene) = &channel.particle
                            && let Some(program) = program
                        {
                            let mut textures = [None; golden_video::procedure::MAX_PROCEDURE_TEXTURES];
                            let ready = |source| {
                                let input = prepared_channels.get(&source)?;
                                (input.resolution.availability == ChannelAvailability::Ready)
                                    .then(|| Some((input.target, input.resolution.extent?)))
                                    .flatten()
                            };
                            for (slot, input) in textures.iter_mut().zip(&scene.inputs) {
                                let Some(input) = input else { continue };
                                let input = match input {
                                    TextureInput::Flow(flow) => flow,
                                    TextureInput::Mask(source) => {
                                        *slot = ready(*source).map(|(texture, _)| texture.into());
                                        continue;
                                    }
                                    TextureInput::Mesh(request) => {
                                        let Some(mesh) = particles.and_then(|worker| worker.mesh(request)) else {
                                            continue;
                                        };
                                        let stream = &mesh.stream;
                                        let id = stream.id();
                                        let texture = match mesh_textures.entry(id) {
                                            std::collections::hash_map::Entry::Occupied(texture) => *texture.get(),
                                            std::collections::hash_map::Entry::Vacant(texture) => {
                                                let target = match previous_meshes.get(&id) {
                                                    Some(&target) => target,
                                                    None => allocate(next)?,
                                                };
                                                submission.plan.external_textures.push(ExternalTexture {
                                                    id: target,
                                                    descriptor: stream.descriptor(),
                                                    source: Some(golden_video::plan::ExternalSource::Frames(
                                                        stream.clone(),
                                                    )),
                                                });
                                                *texture.insert(target)
                                            }
                                        };
                                        entry.mesh_textures.push((id, texture));
                                        *slot = Some(ResolvedTexture {
                                            id: texture,
                                            entries: mesh.entries,
                                            half_extent: mesh.half_extent,
                                        });
                                        continue;
                                    }
                                };
                                let Some((motion, extent)) = ready(input.motion) else {
                                    continue;
                                };
                                let depth = input.depth.and_then(ready);
                                let key = optical::Key {
                                    inputs: optical::Inputs {
                                        motion,
                                        depth: depth.map(|(texture, _)| texture),
                                    },
                                    extent,
                                    depth_extent: depth.map(|(_, extent)| extent),
                                };
                                let target = match optical_flows.entry(key) {
                                    std::collections::hash_map::Entry::Occupied(flow) => *flow.get(),
                                    std::collections::hash_map::Entry::Vacant(flow) => {
                                        let target = match previous_flows.get(&key) {
                                            Some(&target) => target,
                                            None => allocate(next)?,
                                        };
                                        submission.plan.passes.push(optical::pass(key, target)?);
                                        *flow.insert(target)
                                    }
                                };
                                *slot = Some(target.into());
                                entry.optical_flows.push((key, target));
                            }
                            entry.particle_patterns = if scene.needs_data_texture() {
                                Some(match entry.particle_patterns {
                                    Some(texture) => texture,
                                    None => allocate(next)?,
                                })
                            } else {
                                None
                            };
                            let (operations, pattern_source) = scene.operations(
                                program,
                                observations.particle_clock,
                                textures,
                                entry.particle_patterns,
                            )?;
                            submission.plan.external_textures.extend(pattern_source);
                            let pools = operations.len();
                            entry.particle_pools.truncate(pools);
                            while entry.particle_pools.len() < pools {
                                entry.particle_pools.push(allocate(next)?);
                            }
                            // The storage owner is a demand edge. Only camera and shadow
                            // views allocate full-sized attachments.
                            let descriptor =
                                crate::app::render_quality::Precision::High.target(Extent2D::new(1, 1).unwrap());
                            submission
                                .plan
                                .passes
                                .extend(entry.particle_pools.iter().zip(operations).map(|(&output, operation)| {
                                    RenderPass {
                                        id: PassId::new(output.get()).unwrap(),
                                        output,
                                        descriptor,
                                        operation,
                                    }
                                }));
                            let count = scene.solid.as_ref().map_or(0, |mesh| mesh.shadow_texture_count());
                            entry.particle_shadows.truncate(count);
                            while entry.particle_shadows.len() < count {
                                entry.particle_shadows.push(allocate(next)?);
                            }
                            if let Some(mesh) = &scene.solid {
                                submission.plan.passes.extend(mesh.shadow_pass(
                                    &entry.particle_pools,
                                    &entry.particle_shadows,
                                    observations.particle_clock,
                                ));
                            }
                            Some(crate::media::particle::raster_view(
                                entry.target,
                                &entry.particle_pools,
                                golden_video::plan::RasterParameters::new(&[]).unwrap(),
                                scene.wraps_panorama(),
                                scene.solid.as_ref(),
                                &entry.particle_shadows,
                                observations.particle_clock,
                                scene.background,
                                volume_targets(scene.solid.as_ref(), &mut entry.particle_volume, next)?,
                                defocus_targets,
                                &mut submission.plan.passes,
                            ))
                        } else if let Some((owner, parameters)) = &channel.particle_view
                            && let Some((sources, shadow_maps)) = particle_owners.get(owner)
                            && let Some(scene) = &captured[owner].particle
                        {
                            Some(crate::media::particle::raster_view(
                                entry.target,
                                sources,
                                parameters.clone(),
                                false,
                                scene.solid.as_ref(),
                                shadow_maps,
                                observations.particle_clock,
                                scene.background,
                                volume_targets(scene.solid.as_ref(), &mut entry.particle_volume, next)?,
                                defocus_targets,
                                &mut submission.plan.passes,
                            ))
                        } else {
                            None
                        };
                        if let Some(draw) = draw {
                            operation = draw;
                            resolution.availability = ChannelAvailability::Ready;
                        }
                    }
                }
                Some(ChannelSource::Shader { .. }) => {
                    entry.source = None;
                    resolution =
                        resolution::resolve(channel.definition.as_ref().unwrap(), SourceObservation::Unavailable)?;
                    #[cfg(all(windows, feature = "native-video"))]
                    if rejected.contains(&reference) {
                        resolution.availability = ChannelAvailability::Incompatible;
                    } else {
                        match shader_passes.get(&reference) {
                            Some(Ok(passes)) => {
                                let inputs = std::array::from_fn(|slot| {
                                    let input = channel.shader_inputs[slot]?;
                                    prepared_channels
                                        .get(&input)
                                        .filter(|input| input.resolution.availability == ChannelAvailability::Ready)
                                        .map(|input| input.target)
                                });
                                resolution.availability = ChannelAvailability::Ready;
                                operation = passes.append(
                                    &mut submission.plan.passes,
                                    entry.target,
                                    &mut entry.shader_buffers,
                                    inputs,
                                    channel.shader_position,
                                    next,
                                )?;
                            }
                            Some(Err(PreparationIssue::Pending(pending))) => shader_pending = Some(*pending),
                            Some(Err(PreparationIssue::Unavailable(availability))) => {
                                resolution.availability = *availability;
                            }
                            None => {}
                        }
                    }
                }
                Some(ChannelSource::Matrix { .. }) => {
                    entry.source = None;
                    let definition = channel.definition.as_ref().unwrap();
                    resolution = resolution::resolve(definition, SourceObservation::Unavailable)?;
                    if !rejected.contains(&reference)
                        && let Some(matrix) = &channel.matrix
                    {
                        let extent = match definition.size {
                            crate::media::protocol::SizePolicy::Automatic => matrix.canvas,
                            crate::media::protocol::SizePolicy::Fixed { extent } => extent,
                        };
                        let descriptor = capture.quality.target(extent);
                        if let Ok(mut layers) = super::derived::matrix_layers(channel, &prepared_channels) {
                            if matrix.opacity < 1.0 && layers.len() > 1 {
                                let scratch = match entry.scratch {
                                    Some(scratch) => scratch,
                                    None => allocate(next)?,
                                };
                                entry.scratch = Some(scratch);
                                submission.plan.passes.push(RenderPass {
                                    id: PassId::new(scratch.get()).unwrap(),
                                    output: scratch,
                                    descriptor,
                                    operation: RenderOperation::Composite { layers },
                                });
                                layers = vec![golden_video::plan::Layer {
                                    source: scratch.into(),
                                    opacity_envelope: None,
                                    opacity: golden_video::Opacity::new(matrix.opacity)
                                        .map_err(|error| error.to_string())?,
                                    blend: golden_video::plan::BlendMode::Normal,
                                    filter: SampleFilter::Linear,
                                    mapping: None,
                                }];
                            } else {
                                entry.scratch = None;
                                if let Some(layer) = layers.first_mut() {
                                    layer.opacity = golden_video::Opacity::new(matrix.opacity * layer.opacity.get())
                                        .map_err(|error| error.to_string())?;
                                }
                            }
                            operation = RenderOperation::Composite { layers };
                            resolution = resolution::resolve(definition, SourceObservation::Available(descriptor))?;
                        } else {
                            entry.scratch = None;
                            resolution.availability = ChannelAvailability::Incompatible;
                            rejected.insert(reference);
                        }
                    }
                }
                Some(ChannelSource::Composition { canvas } | ChannelSource::Sequence { canvas }) => {
                    entry.source = None;
                    let definition = channel.definition.as_ref().unwrap();
                    resolution = resolution::resolve(definition, SourceObservation::Unavailable)?;
                    if !rejected.contains(&reference) {
                        match super::derived::composition_layers(channel, *canvas, &prepared_channels) {
                            Ok(layers) => {
                                let descriptor = capture.quality.target(resolution.extent.unwrap());
                                resolution = resolution::resolve(definition, SourceObservation::Available(descriptor))?;
                                operation = RenderOperation::Composite { layers };
                                #[cfg(feature = "video-files")]
                                if matches!(source, Some(ChannelSource::Sequence { .. })) {
                                    if block_video_waiting {
                                        // Keep the last complete Sequence canvas, including for Screens
                                        // and nested consumers. An authored gap is not pending decode.
                                        retained_sequence = entry.sequence_frame == Some(descriptor.extent);
                                        operation = RenderOperation::Retain;
                                    } else {
                                        entry.sequence_frame = Some(descriptor.extent);
                                    }
                                }
                            }
                            Err(_) => {
                                resolution.availability = ChannelAvailability::Incompatible;
                                rejected.insert(reference);
                            }
                        }
                    }
                }
                Some(source @ ChannelSource::Spout { sender: Some(sender) }) => {
                    let id = match &entry.source {
                        Some((id, configured))
                            if configured == source && entry.sender_external_only == channel.sender_external_only =>
                        {
                            *id
                        }
                        _ => allocate(next)?,
                    };
                    entry.sender_external_only = channel.sender_external_only;
                    entry.source = Some((id, source.clone()));
                    let observed = observations.sources.iter().find(|source| source.texture == id);
                    if let Some(observed) = observed {
                        guards.push(observed.guard.clone());
                    }
                    let actual = observed.and_then(|source| source.descriptor);
                    let maximum = TextureDescriptor {
                        extent: Extent2D::new(
                            limits.max_texture_dimension.min(resolution::MAX_CHANNEL_DIMENSION),
                            limits.max_texture_dimension.min(resolution::MAX_CHANNEL_DIMENSION),
                        )
                        .map_err(|error| error.to_string())?,
                        format: PixelFormat::Bgra8Unorm,
                        color_encoding: ColorEncoding::Srgb,
                        alpha_mode: AlphaMode::Straight,
                    };
                    let placeholder = TextureDescriptor {
                        extent: Extent2D::new(1, 1).unwrap(),
                        ..maximum
                    };
                    let definition = channel.definition.as_ref().unwrap();
                    resolution = resolution::resolve(
                        definition,
                        actual.map_or(SourceObservation::Unavailable, SourceObservation::Available),
                    )?;
                    if observed.is_some_and(|source| source.incompatible) {
                        resolution.availability = ChannelAvailability::Incompatible;
                    }
                    submission.plan.external_textures.push(ExternalTexture {
                        id,
                        descriptor: actual
                            .filter(|_| resolution.availability == ChannelAvailability::Ready)
                            .unwrap_or(placeholder),
                        source: Some(
                            SpoutSource {
                                sender: sender.clone(),
                                external_only: channel.sender_external_only,
                                descriptor: maximum,
                                metadata: golden_video::plan::SpoutMetadata::Discover,
                                poll_interval: Duration::from_millis(16),
                                frame_count: golden_video::plan::SpoutFrameCount::Unversioned,
                            }
                            .into(),
                        ),
                    });
                    submission.source_demands.push(id);
                    if resolution.availability == ChannelAvailability::Ready {
                        operation = super::fit::operation(
                            id,
                            actual.expect("ready shared texture descriptor").extent,
                            resolution.extent.expect("ready shared texture extent"),
                            definition.fit_mode,
                            None,
                        )?;
                    }
                }
                Some(ChannelSource::Spout { sender: None, .. }) => {
                    entry.source = None;
                    resolution =
                        resolution::resolve(channel.definition.as_ref().unwrap(), SourceObservation::Unavailable)?;
                }
                None => {
                    entry.source = None;
                    if let Some(definition) = &channel.definition {
                        resolution = resolution::resolve(definition, SourceObservation::Unavailable)?;
                        resolution.availability = ChannelAvailability::Disabled;
                    }
                }
            }
            let extent = resolution
                .extent
                .filter(|_| extension_failure.is_none())
                .unwrap_or(Extent2D::new(1, 1).unwrap());
            #[cfg(feature = "video-files")]
            if resolution.availability != ChannelAvailability::Ready
                || !matches!(source, Some(ChannelSource::Sequence { .. }))
                || entry.sequence_frame != Some(extent)
            {
                entry.sequence_frame = None;
            }
            let descriptor = capture.quality.target(extent);
            #[cfg(particle_gpu)]
            let descriptor = if matches!(source, Some(ChannelSource::ParticleSystem))
                && resolution.availability == ChannelAvailability::Ready
            {
                TextureDescriptor {
                    format: PixelFormat::Rgba16Float,
                    ..descriptor
                }
            } else {
                descriptor
            };
            if alias.is_none() {
                submission.plan.passes.push(RenderPass {
                    id: PassId::new(entry.target.get()).expect("nonzero target identity"),
                    output: entry.target,
                    descriptor,
                    operation,
                });
            }
            if !rejected.contains(&reference) {
                guards.extend(channel.instance_guards.iter().cloned());
            }
            let target = alias.unwrap_or(entry.target);
            let raw_target = target;
            #[cfg(particle_gpu)]
            if channel.particle.is_some() && resolution.availability == ChannelAvailability::Ready {
                particle_owners.insert(
                    reference,
                    (entry.particle_pools.clone(), entry.particle_shadows.clone()),
                );
            }
            #[cfg(all(windows, feature = "native-video"))]
            let target = if resolution.availability == ChannelAvailability::Ready && !rejected.contains(&reference) {
                fx.append(
                    channel,
                    descriptor,
                    &prepared_channels,
                    &mut entry,
                    &mut submission.plan,
                    next,
                    target,
                )?
            } else {
                entry.effects.clear();
                target
            };
            let preview_waiting = resolution.availability == ChannelAvailability::Ready
                && channel.effects.is_empty()
                && super::derived::waiting_for_preview_inputs(channel, &prepared_channels);
            #[cfg(feature = "video-files")]
            let preview_waiting = preview_waiting && !retained_sequence;
            let prepared = PreparedChannel {
                reference,
                resolution,
                target,
                raw_target,
                source: entry.source.as_ref().map(|(id, _)| *id),
                preview_waiting,
                picture_failure,
                extension_failure,
                #[cfg(particle_gpu)]
                particle_program_pending,
                #[cfg(all(windows, feature = "native-video"))]
                shader_pending,
                #[cfg(feature = "video-files")]
                block_video_waiting: block_video_waiting && resolution.availability != ChannelAvailability::Disabled,
            };
            prepared_channels.insert(reference, prepared.clone());
            channels.push(prepared);
            slot.insert(entry);
        }
    }
    // A rejected derived channel never keeps otherwise-undemanded inputs or IO alive.
    let live = super::derived::reachable(capture, &roots, &rejected);
    entries.retain(|reference, _| live.contains(reference));
    channels.retain(|channel| live.contains(&channel.reference));
    let targets = entries
        .values()
        .flat_map(|entry| {
            #[cfg(particle_gpu)]
            let field = entry
                .field
                .into_iter()
                .flat_map(super::field::Targets::textures)
                .chain(entry.geometry.map(|t| t.owner))
                .chain(entry.geometry_surface)
                .chain(entry.geometry_images.iter().copied());
            #[cfg(not(particle_gpu))]
            let field = std::iter::empty();
            #[cfg(particle_gpu)]
            let pools = entry.particle_pools.as_slice();
            #[cfg(not(particle_gpu))]
            let pools: &[TextureId] = &[];
            #[cfg(particle_gpu)]
            let solids = entry
                .particle_shadows
                .iter()
                .copied()
                .chain(entry.particle_volume.into_iter().flatten())
                .chain(entry.particle_defocus.into_iter().flatten());
            #[cfg(not(particle_gpu))]
            let solids = std::iter::empty::<TextureId>();
            #[cfg(particle_gpu)]
            let flows = entry.optical_flows.iter().map(|(_, output)| *output);
            #[cfg(not(particle_gpu))]
            let flows = std::iter::empty();
            std::iter::once(entry.target)
                .chain(entry.scratch)
                .chain(field)
                .chain(entry.shader_buffers.iter().copied())
                .chain(pools.iter().copied())
                .chain(solids)
                .chain(flows)
        })
        .collect::<HashSet<_>>();
    #[cfg(all(windows, feature = "native-video"))]
    let targets = {
        let mut targets = targets;
        targets.extend(entries.values().flat_map(|entry| {
            entry.effects.values().flat_map(|effect| {
                std::iter::once(effect.target)
                    .chain(effect.buffers.iter().copied())
                    .chain(effect.lut_conversion)
            })
        }));
        targets
    };
    let sources = entries
        .values()
        .flat_map(|entry| {
            let input = entry.source.as_ref().map(|(source, _)| *source);
            #[cfg(all(windows, feature = "native-video", feature = "video-files"))]
            let captions = entry.subtitles.map(|(source, _)| source);
            #[cfg(not(all(windows, feature = "native-video", feature = "video-files")))]
            let captions = None;
            #[cfg(particle_gpu)]
            let meshes = entry.mesh_textures.iter().map(|(_, texture)| *texture);
            #[cfg(not(particle_gpu))]
            let meshes = std::iter::empty();
            #[cfg(particle_gpu)]
            let patterns = entry.particle_patterns.or_else(|| entry.geometry.and_then(|t| t.input));
            #[cfg(not(particle_gpu))]
            let patterns = None;
            input.into_iter().chain(captions).chain(meshes).chain(patterns)
        })
        .collect::<HashSet<_>>();
    #[cfg(native_d3d11)]
    let sources = {
        let mut sources = sources;
        sources.extend(entries.values().flat_map(|entry| {
            entry
                .effects
                .values()
                .filter_map(|effect| effect.lut.map(|(_, texture)| texture))
        }));
        sources
    };
    submission.plan.passes.retain(|pass| targets.contains(&pass.output));
    submission
        .plan
        .external_textures
        .retain(|source| sources.contains(&source.id));
    submission.source_demands.retain(|source| sources.contains(source));
    // Internal Layer/Group textures remain usable by Final, but cannot escape via an old route.
    let hidden_target = if hidden_route {
        let target = allocate(next)?;
        submission.plan.passes.push(RenderPass {
            id: PassId::new(target.get()).unwrap(),
            output: target,
            descriptor: TextureDescriptor {
                extent: Extent2D::new(1, 1).unwrap(),
                format: PixelFormat::Rgba8Unorm,
                color_encoding: ColorEncoding::Linear,
                alpha_mode: AlphaMode::Premultiplied,
            },
            operation: RenderOperation::Clear(LinearColor::TRANSPARENT),
        });
        Some(target)
    } else {
        None
    };
    for route in routes {
        let target = if captured[&route.channel].public_output {
            prepared_channels[&route.channel].target
        } else {
            hidden_target.unwrap()
        };
        submission.plan.outputs.push(PlanOutput {
            id: route.output,
            source: target,
        });
    }
    let mut screen_entries = HashMap::new();
    let mut screen_targets = HashMap::new();
    let mut raw_targets = super::screen_raster::RawTargets::default();
    let source_targets = channels
        .iter()
        .filter(|channel| captured[&channel.reference].public_output)
        .map(|channel| (channel.reference, channel.target))
        .collect();
    let source_extents = if screens.iter().any(|route| route.screen.surface_mask_pass_count() != 0) {
        submission
            .plan
            .passes
            .iter()
            .map(|pass| (pass.output, pass.descriptor.extent))
            .chain(
                submission
                    .plan
                    .external_textures
                    .iter()
                    .map(|source| (source.id, source.descriptor.extent)),
            )
            .collect()
    } else {
        HashMap::new()
    };
    for route in screens {
        if route.output.is_some_and(|output| !seen_outputs.insert(output)) {
            return Err("Screen output duplicates an output route".into());
        }
        if let std::collections::hash_map::Entry::Vacant(slot) = screen_entries.entry(route.screen.id) {
            let prior = previous.screens.get(&route.screen.id);
            let target = match prior {
                Some(entry) => entry.target,
                None => allocate(next)?,
            };
            let mut entry = ScreenEntry {
                target,
                supersample: prior.and_then(|entry| entry.supersample),
                smooth4: prior.map_or_else(Vec::new, |entry| entry.smooth4.clone()),
                #[cfg(all(windows, feature = "native-video"))]
                masks: prior.map_or_else(Vec::new, |entry| entry.masks.clone()),
                #[cfg(all(windows, feature = "native-video"))]
                surface_masks: prior.map_or_else(Vec::new, |entry| entry.surface_masks.clone()),
            };
            let groups = super::screen_raster::prepare_surfaces(
                &mut submission.plan,
                &mut entry,
                next,
                route.screen.layer_groups(&source_targets, route.extent, calibration)?,
                &source_extents,
                route.extent,
                capture.quality,
            )?;
            let resolved = if route.screen.anti_aliasing == crate::screens::protocol::ScreenAntiAliasing::Smooth4x {
                super::screen_raster::append(
                    &mut submission.plan,
                    &mut entry,
                    next,
                    super::screen_raster::Inputs {
                        screen: &route.screen,
                        extent: route.extent,
                        tiles: &screen_tiles[&route.screen.id],
                        groups,
                        precision: capture.quality,
                    },
                )?;
                target
            } else {
                let render_extent = route.screen.render_extent(route.extent)?;
                let smooth = render_extent != route.extent;
                let supersample = match (prior.and_then(|entry| entry.supersample), smooth) {
                    (Some(id), _) => Some(id),
                    (None, true) => Some(allocate(next)?),
                    (None, false) => None,
                };
                let composite = if smooth { supersample.unwrap() } else { target };
                entry.supersample = supersample;
                // Logical layout/readouts stay at final resolution; only raster density changes.
                let mut mask_slot = 0;
                let layers = super::screen_raster::raster_layers(
                    &mut submission.plan,
                    &mut entry,
                    next,
                    &mut mask_slot,
                    groups,
                    super::screen_raster::Raster {
                        screen: &route.screen,
                        extent: route.extent,
                        viewport: golden_video::plan::UnitRect::FULL,
                        raster_extent: render_extent,
                        precision: capture.quality,
                    },
                )?;
                #[cfg(all(windows, feature = "native-video"))]
                entry.masks.truncate(mask_slot);
                let resolved = if smooth {
                    target
                } else {
                    raw_targets.resolve(route.extent, &layers, target)
                };
                if resolved == target {
                    submission.plan.passes.push(RenderPass {
                        id: PassId::new(composite.get()).unwrap(),
                        output: composite,
                        descriptor: capture.quality.target(render_extent),
                        operation: RenderOperation::Composite { layers },
                    });
                }
                if smooth {
                    submission.plan.passes.push(RenderPass {
                        id: PassId::new(target.get()).unwrap(),
                        output: target,
                        descriptor: capture.quality.target(route.extent),
                        operation: RenderOperation::Sample {
                            source: composite,
                            filter: SampleFilter::Linear,
                        },
                    });
                }
                resolved
            };
            slot.insert(entry);
            screen_targets.insert(route.screen.id, (route.extent, resolved));
        } else if screen_targets[&route.screen.id].0 != route.extent {
            return Err("a Screen may have only one authored output extent per generation".into());
        }
        if let Some(output) = route.output {
            submission.plan.outputs.push(PlanOutput {
                id: output,
                source: screen_targets[&route.screen.id].1,
            });
        }
    }
    let preview_images = if let Some(preview) = preview {
        preview.register_outputs(&mut seen_outputs)?;
        #[cfg(particle_gpu)]
        let particles = channels
            .iter()
            .filter(|channel| channel.resolution.availability == ChannelAvailability::Ready)
            .filter_map(|channel| {
                let entry = &entries[&channel.reference];
                let scene = captured[&channel.reference].particle.as_ref();
                let (sources, triangles) = if let Some(targets) = &entry.geometry {
                    let PreparedSource::Geometry(view) = paint.get(&channel.reference)? else {
                        return None;
                    };
                    (std::slice::from_ref(&targets.owner), Some(view.editor_program()?))
                } else if !entry.particle_pools.is_empty() {
                    (entry.particle_pools.as_slice(), None)
                } else {
                    return None;
                };
                Some((
                    channel.reference,
                    crate::preview::layout::ParticleDraws {
                        sources,
                        triangles,
                        images: &entry.geometry_images,
                        solid: scene.and_then(|s| s.solid.as_ref()),
                        shadows: &entry.particle_shadows,
                        clock: observations.particle_clock,
                    },
                ))
            })
            .collect();
        #[cfg(not(particle_gpu))]
        let particles = HashMap::new();
        let screen_targets = screen_targets.iter().map(|(id, (_, target))| (*id, *target)).collect();
        let availability = channels
            .iter()
            .filter(|channel| captured[&channel.reference].public_output)
            .map(|channel| {
                let availability = if channel.preview_waiting {
                    ChannelAvailability::Unavailable
                } else {
                    channel.resolution.availability
                };
                (channel.reference, availability)
            })
            .collect();
        preview.append(
            &mut submission,
            &source_targets,
            &screen_targets,
            &particles,
            calibration,
            Handoff {
                previous: previous.preview_images,
                availability: &availability,
                max_passes: limits.max_passes,
            },
        )?
    } else {
        PreviewImages::new()
    };
    // Validate before publication and project activity from actual demanded passes, not
    // from every captured channel. Preview-only and internal passes can also do live work.
    let compiled = submission
        .plan
        .clone()
        .compile_with_source_demands(&limits, &submission.source_demands)
        .map_err(|error| error.to_string())?;
    let targets: HashSet<_> = compiled.passes().iter().map(|pass| pass.output).collect();
    let live_media: HashSet<_> = channels
        .iter()
        .filter(|channel| {
            #[cfg(particle_gpu)]
            let pool_live = {
                let entry = &entries[&channel.reference];
                entry.particle_pools.iter().any(|id| targets.contains(id))
                    || entry.geometry.is_some_and(|geometry| targets.contains(&geometry.owner))
            };
            #[cfg(not(particle_gpu))]
            let pool_live = false;
            channel.resolution.availability == ChannelAvailability::Ready
                && (targets.contains(&channel.target) || targets.contains(&channel.raw_target) || pool_live)
        })
        .map(|channel| channel.reference.media)
        .collect();
    for channel in &mut channels {
        if !captured[&channel.reference].public_output {
            channel.resolution = ChannelResolution {
                extent: None,
                availability: ChannelAvailability::Missing,
                source_extent: None,
            };
            channel.source = None;
        }
    }
    submission.guards = std::sync::Arc::from(guards);
    Ok(Prepared {
        submission,
        entries,
        channels,
        live_media: live_media.into_iter().collect(),
        screens: screen_entries,
        preview_images,
    })
}
