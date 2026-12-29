//! The app resolves opaque preview source keys; Golden retains geometry and visibility fences.
use super::protocol::PreviewSource;
use crate::media::protocol::ChannelReference;
use crate::screens::protocol::{Calibration, ScreenId};
use golden_video::plan::{BlendMode, Layer, LayerSource, PlanOutput, RenderOperation, RenderPass, SampleFilter};
use golden_video::preview::PreviewSnapshot;
use golden_video::runtime::PlanSubmission;
use golden_video::{Extent2D, LinearColor, Opacity, OutputId, PassId, TextureDescriptor, TextureId};
use std::collections::HashMap;

mod handoff;
mod transparency;
pub(crate) use handoff::{Handoff, PreviewImages};
#[cfg(browser_preview)]
mod recording;
#[cfg(browser_preview)]
pub(crate) use recording::{RecordingAtlas, RecordingPixels};

#[derive(Clone, Copy)]
#[cfg_attr(not(particle_gpu), allow(dead_code))]
pub(crate) struct ParticleDraws<'a> {
    pub sources: &'a [TextureId],
    #[cfg(particle_gpu)]
    pub triangles: Option<&'a golden_video::extension::PreparedTriangleProgram>,
    #[cfg(particle_gpu)]
    pub images: &'a [TextureId],
    #[cfg(particle_gpu)]
    pub solid: Option<&'a crate::media::particle::solid::Mesh>,
    #[cfg(particle_gpu)]
    pub shadows: &'a [TextureId],
    #[cfg(particle_gpu)]
    pub clock: (f64, f64),
}

pub(super) fn particle_extent() -> Extent2D {
    Extent2D::new(1280, 720).unwrap()
}

pub(super) fn validate_calibration(mode: Calibration, extent: Extent2D) -> Result<(), String> {
    if mode == Calibration::Off {
        return Err("calibration preview requires an active pattern".into());
    }
    if extent.width() > 8192 || extent.height() > 8192 {
        return Err("calibration preview exceeds the 8192-pixel render limit".into());
    }
    Ok(())
}

#[derive(Clone)]
pub struct PreviewLayout {
    pub output: OutputId,
    pub descriptor: TextureDescriptor,
    pub layout: PreviewSnapshot,
    /// Optional override for the independent particle camera. Other views use their own clocks.
    pub particle_editor_rate: Option<golden_time::RationalRate>,
}

#[cfg(browser_preview)]
#[derive(Clone)]
pub(crate) struct PreviewFrameRoute {
    pub output: OutputId,
    pub source: PreviewSource,
    #[cfg(portable_preview)]
    pub particle_camera: Option<golden_video::plan::RasterParameters>,
}

/// The views and readbacks attached to one render plan. Every sink samples the
/// same captured channels and Screen textures.
#[derive(Clone, Default)]
pub(crate) struct PreviewOutputs {
    window: Option<Box<PreviewLayout>>,
    #[cfg(browser_preview)]
    frames: Option<FrameOutputs>,
    #[cfg(browser_preview)]
    recording: Option<RecordingOutput>,
}

#[cfg(browser_preview)]
#[derive(Clone)]
struct FrameOutputs {
    routes: Vec<PreviewFrameRoute>,
    descriptor: TextureDescriptor,
}

#[cfg(browser_preview)]
#[derive(Clone)]
pub(crate) struct RecordingOutput {
    pub(crate) atlas: RecordingAtlas,
    pub(crate) output: OutputId,
    pub(crate) descriptor: TextureDescriptor,
}

impl From<PreviewLayout> for PreviewOutputs {
    fn from(layout: PreviewLayout) -> Self {
        Self {
            window: Some(Box::new(layout)),
            ..Self::default()
        }
    }
}

impl PreviewOutputs {
    #[cfg(browser_preview)]
    pub(crate) fn with_frames(mut self, routes: Vec<PreviewFrameRoute>, descriptor: TextureDescriptor) -> Self {
        self.frames = Some(FrameOutputs { routes, descriptor });
        self
    }

    #[cfg(browser_preview)]
    pub(crate) fn with_recording(
        mut self,
        atlas: RecordingAtlas,
        output: OutputId,
        descriptor: TextureDescriptor,
    ) -> Self {
        self.recording = Some(RecordingOutput {
            atlas,
            output,
            descriptor,
        });
        self
    }

    #[cfg(feature = "video-files")]
    pub(crate) fn has_window(&self) -> bool {
        self.window.is_some()
    }

    pub(crate) fn routing_guard(&self) -> Option<golden_io::RevisionGuard> {
        self.window.as_ref().map(|window| window.layout.routing_guard.clone())
    }

    fn output_ids(&self) -> impl Iterator<Item = OutputId> + '_ {
        let ids = self.window.iter().map(|window| window.output);
        #[cfg(browser_preview)]
        let ids = ids
            .chain(
                self.frames
                    .iter()
                    .flat_map(|frames| frames.routes.iter().map(|route| route.output)),
            )
            .chain(self.recording.iter().map(|recording| recording.output));
        ids
    }

    pub(crate) fn register_outputs(&self, outputs: &mut std::collections::HashSet<OutputId>) -> Result<(), String> {
        self.output_ids()
            .all(|id| outputs.insert(id))
            .then_some(())
            .ok_or_else(|| "preview output duplicates an output route".into())
    }

    pub(crate) fn references(&self) -> Result<Vec<ChannelReference>, String> {
        let references = self
            .window
            .as_ref()
            .map(|window| window.references())
            .transpose()?
            .unwrap_or_default();
        #[cfg(browser_preview)]
        let references = references
            .into_iter()
            .chain(
                self.frames
                    .iter()
                    .flat_map(|frames| frames.routes.iter().filter_map(|route| route.source.reference())),
            )
            .chain(
                self.recording
                    .iter()
                    .flat_map(|recording| recording.atlas.sources.iter().filter_map(|source| source.reference())),
            )
            .collect();
        Ok(references)
    }

    pub(crate) fn count(&self) -> usize {
        self.output_ids().count()
    }

    pub(crate) fn pass_count(&self) -> Result<usize, String> {
        let window = self
            .window
            .as_ref()
            .map(|window| window.pass_count())
            .transpose()?
            .unwrap_or_default();
        #[cfg(browser_preview)]
        let window = window
            + self
                .frames
                .as_ref()
                .map(FrameOutputs::pass_count)
                .transpose()?
                .unwrap_or_default()
            + usize::from(self.recording.is_some());
        Ok(window)
    }

    pub(crate) fn maximum_dependencies(&self) -> Result<usize, String> {
        let window = self
            .window
            .as_ref()
            .map(|window| window.maximum_dependencies())
            .transpose()?
            .unwrap_or_default();
        #[cfg(browser_preview)]
        let window = window
            + self
                .frames
                .as_ref()
                .map(FrameOutputs::maximum_dependencies)
                .transpose()?
                .unwrap_or_default()
            + self
                .recording
                .as_ref()
                .map_or(0, |recording| recording.atlas.sources.len());
        Ok(window)
    }

    #[cfg(particle_gpu)]
    pub(crate) fn particle_overhead(&self, view_work: impl Fn(ChannelReference) -> (usize, usize)) -> (usize, usize) {
        let mut extra = (0, 0);
        let mut count = |reference| {
            let (passes, dependencies) = view_work(reference);
            extra.0 += passes;
            extra.1 += dependencies;
        };
        if let Some(window) = &self.window {
            for view in &window.layout.views {
                if view.tile_groups.is_none()
                    && let Ok(PreviewSource::ParticleView { reference }) = serde_json::from_str(&view.source)
                {
                    count(reference);
                }
            }
        }
        #[cfg(browser_preview)]
        if let Some(frames) = &self.frames {
            for route in &frames.routes {
                if let PreviewSource::BrowserParticleView { reference, .. } = route.source {
                    count(reference);
                }
            }
        }
        extra
    }

    pub(crate) fn append(
        &self,
        submission: &mut PlanSubmission,
        channels: &HashMap<ChannelReference, TextureId>,
        screens: &HashMap<ScreenId, TextureId>,
        particles: &HashMap<ChannelReference, ParticleDraws<'_>>,
        assets: &mut crate::screens::CalibrationAssets,
        handoff: Handoff<'_>,
    ) -> Result<PreviewImages, String> {
        // Reserve readback passes before the window can fill the remaining budget with
        // images from its outgoing generation.
        #[cfg(browser_preview)]
        if let Some(frames) = &self.frames {
            frames.append(submission, channels, screens, particles, assets)?;
        }
        #[cfg(browser_preview)]
        if let Some(recording) = &self.recording {
            recording.atlas.append(
                &mut submission.plan,
                recording.output,
                recording.descriptor,
                channels,
                screens,
            )?;
        }
        self.window
            .as_ref()
            .map(|window| window.append(submission, channels, screens, particles, assets, Some(handoff)))
            .transpose()
            .map(Option::unwrap_or_default)
    }
}

#[cfg(browser_preview)]
impl FrameOutputs {
    fn pass_count(&self) -> Result<usize, String> {
        Ok(calibrations(self.routes.iter().map(|route| route.source))?.len()
            + self
                .routes
                .iter()
                .filter(|route| {
                    matches!(
                        route.source,
                        PreviewSource::BrowserParticleView { .. } | PreviewSource::ChannelTransparency { .. }
                    )
                })
                .count())
    }

    fn maximum_dependencies(&self) -> Result<usize, String> {
        Ok(
            calibration_work(calibrations(self.routes.iter().map(|route| route.source))?)
                + self
                    .routes
                    .iter()
                    .map(|route| match route.source {
                        PreviewSource::BrowserParticleView { .. } => 1,
                        PreviewSource::ChannelTransparency { .. } => 2,
                        _ => 0,
                    })
                    .sum::<usize>(),
        )
    }

    fn append(
        &self,
        submission: &mut PlanSubmission,
        channels: &HashMap<ChannelReference, TextureId>,
        screens: &HashMap<ScreenId, TextureId>,
        _particles: &HashMap<ChannelReference, ParticleDraws<'_>>,
        assets: &mut crate::screens::CalibrationAssets,
    ) -> Result<(), String> {
        let patterns = append_patterns(
            submission,
            calibrations(self.routes.iter().map(|route| route.source))?,
            self.descriptor,
            assets,
            PreviewLayout::CALIBRATION_TEXTURE_BASE | (1 << 61),
        )?;
        for (slot, route) in self.routes.iter().enumerate() {
            #[cfg(portable_preview)]
            if let PreviewSource::BrowserParticleView { reference, .. } = route.source {
                if let Some((&draws, parameters)) = _particles.get(&reference).zip(route.particle_camera.clone()) {
                    let view = append_particle_view(
                        submission,
                        route.output.get(),
                        draws,
                        parameters,
                        TextureDescriptor {
                            extent: particle_extent(),
                            format: golden_video::PixelFormat::Rgba16Float,
                            ..self.descriptor
                        },
                        None,
                    );
                    submission.plan.outputs.push(PlanOutput {
                        id: route.output,
                        source: view,
                    });
                }
                continue;
            }
            if let Some(source) = resolve_texture(route.source, channels, screens, &patterns) {
                let source = if matches!(route.source, PreviewSource::ChannelTransparency { .. }) {
                    transparency::frame(&mut submission.plan, slot, self.descriptor, source)?
                } else {
                    source
                };
                submission.plan.outputs.push(PlanOutput {
                    id: route.output,
                    source,
                });
            }
        }
        Ok(())
    }
}

fn calibrations(sources: impl IntoIterator<Item = PreviewSource>) -> Result<Vec<(Calibration, Extent2D)>, String> {
    let mut patterns = std::collections::HashSet::new();
    for source in sources {
        if let PreviewSource::Calibration { mode, extent } = source {
            validate_calibration(mode, extent)?;
            patterns.insert((mode, extent));
        }
    }
    if patterns.len() > super::config::MAX_NATIVE_PRODUCERS {
        return Err("calibration previews exceed admitted source count".into());
    }
    let mut patterns = patterns.into_iter().collect::<Vec<_>>();
    patterns.sort_by_key(|(mode, extent)| (*mode as u8, extent.width(), extent.height()));
    Ok(patterns)
}

fn calibration_work(patterns: Vec<(Calibration, Extent2D)>) -> usize {
    patterns
        .into_iter()
        .map(|(mode, extent)| crate::screens::calibration::work_count(mode, extent))
        .sum()
}

fn append_patterns(
    submission: &mut PlanSubmission,
    calibrations: Vec<(Calibration, Extent2D)>,
    descriptor: TextureDescriptor,
    assets: &mut crate::screens::CalibrationAssets,
    texture_base: u64,
) -> Result<HashMap<PreviewSource, TextureId>, String> {
    let mut patterns = HashMap::new();
    for (mode, extent) in calibrations {
        let texture = TextureId::new(
            texture_base | ((mode as u64) << 32) | (u64::from(extent.width()) << 16) | u64::from(extent.height()),
        )
        .unwrap();
        let pattern = crate::screens::calibration::pattern(mode, extent, assets)?
            .ok_or("calibration preview requires an active pattern")?;
        submission.plan.passes.push(RenderPass {
            id: PassId::new(texture.get()).unwrap(),
            output: texture,
            descriptor: TextureDescriptor { extent, ..descriptor },
            operation: RenderOperation::Composite {
                layers: vec![Layer {
                    source: LayerSource::Pattern(pattern),
                    opacity: Opacity::OPAQUE,
                    opacity_envelope: None,
                    blend: BlendMode::Normal,
                    filter: SampleFilter::Linear,
                    mapping: None,
                }],
            },
        });
        patterns.insert(PreviewSource::Calibration { mode, extent }, texture);
    }
    Ok(patterns)
}

fn resolve_texture(
    source: PreviewSource,
    channels: &HashMap<ChannelReference, TextureId>,
    screens: &HashMap<ScreenId, TextureId>,
    patterns: &HashMap<PreviewSource, TextureId>,
) -> Option<TextureId> {
    match source {
        PreviewSource::Channel { .. }
        | PreviewSource::ChannelTransparency { .. }
        | PreviewSource::MatrixCell { .. } => channels.get(&source.reference()?).copied(),
        PreviewSource::Screen { screen } => screens.get(&screen).copied(),
        PreviewSource::Calibration { .. } => patterns.get(&source).copied(),
        PreviewSource::MatrixPlayback { .. }
        | PreviewSource::ParticleView { .. }
        | PreviewSource::BrowserParticleView { .. } => None,
    }
}

impl PreviewLayout {
    /// The fixed window-compositor passes precede ordinary channel allocations.
    #[cfg(browser_preview)]
    pub(crate) const RESERVED_TEXTURES: u64 = recording::TARGET;
    #[cfg(not(browser_preview))]
    pub(crate) const RESERVED_TEXTURES: u64 = transparency::LAST_RESERVED_TEXTURE;
    pub(crate) const PASS_COUNT: usize = 5;
    /// Calibration route identities encode mode and extent in a separate namespace.
    pub(crate) const CALIBRATION_TEXTURE_BASE: u64 = 1 << 63;

    pub(crate) fn maximum_dependencies(&self) -> Result<usize, String> {
        Ok(self.layout.maximum_dependencies()
            + calibration_work(calibrations(self.sources()?)?)
            + self.transparency_views().count()
            + self.particle_view_count())
    }

    pub(crate) fn pass_count(&self) -> Result<usize, String> {
        Ok(Self::PASS_COUNT
            + calibrations(self.sources()?)?.len()
            + self.transparency_views().count()
            + self.particle_view_count())
    }

    fn transparency_views(&self) -> impl Iterator<Item = (usize, ChannelReference)> + '_ {
        self.layout.views.iter().enumerate().filter_map(|(slot, view)| {
            if view.tile_groups.is_none()
                && let Ok(PreviewSource::ChannelTransparency { reference }) = serde_json::from_str(&view.source)
            {
                return Some((slot, reference));
            }
            None
        })
    }

    fn particle_view_count(&self) -> usize {
        self.layout
            .views
            .iter()
            .filter(|view| {
                view.tile_groups.is_none()
                    && matches!(
                        serde_json::from_str::<PreviewSource>(&view.source),
                        Ok(PreviewSource::ParticleView { .. })
                    )
            })
            .count()
    }

    pub fn sources(&self) -> Result<Vec<PreviewSource>, String> {
        let mut sources = self
            .layout
            .source_keys()
            .map(|source| serde_json::from_str(source).map_err(|error| format!("invalid app preview source: {error}")))
            .collect::<Result<Vec<_>, _>>()?;
        for view in &self.layout.views {
            if view.tile_groups.is_some()
                && let Ok(source @ PreviewSource::MatrixPlayback { .. }) = serde_json::from_str(&view.source)
            {
                sources.push(source);
            }
        }
        Ok(sources)
    }
    pub fn references(&self) -> Result<Vec<ChannelReference>, String> {
        Ok(self
            .sources()?
            .into_iter()
            .filter_map(PreviewSource::reference)
            .collect())
    }

    pub(crate) fn append(
        &self,
        submission: &mut PlanSubmission,
        channels: &HashMap<ChannelReference, TextureId>,
        screens: &HashMap<ScreenId, TextureId>,
        _particles: &HashMap<ChannelReference, ParticleDraws<'_>>,
        assets: &mut crate::screens::CalibrationAssets,
        handoff: Option<Handoff<'_>>,
    ) -> Result<PreviewImages, String> {
        let patterns = append_patterns(
            submission,
            calibrations(self.sources()?)?,
            self.descriptor,
            assets,
            Self::CALIBRATION_TEXTURE_BASE,
        )?;
        let particle_views = self.append_particle_views(submission, _particles);
        let images = handoff
            .map(|handoff| {
                Handoff {
                    max_passes: handoff.max_passes.saturating_sub(self.transparency_views().count()),
                    ..handoff
                }
                .images(&self.layout, &mut submission.plan, channels, &patterns)
            })
            .unwrap_or_default();
        let texture = TextureId::new(1).unwrap();
        submission.plan.passes.push(RenderPass {
            id: PassId::new(1).unwrap(),
            output: texture,
            descriptor: self.descriptor,
            operation: RenderOperation::Regions {
                visibility: None,
                regions: self.layout.regions_by_view(self.output, |view, source| {
                    if let Some(texture) = particle_views.get(&view.id) {
                        return Some(*texture);
                    }
                    if let Some(image) = images.get(&view.id) {
                        return Some(image.texture());
                    }
                    resolve_texture(serde_json::from_str(source).ok()?, channels, screens, &patterns)
                }),
            },
        });
        let background = TextureId::new(2).unwrap();
        let output = TextureId::new(3).unwrap();
        submission.plan.passes.push(RenderPass {
            id: PassId::new(2).unwrap(),
            output: background,
            descriptor: TextureDescriptor {
                extent: Extent2D::new(1, 1).unwrap(),
                ..self.descriptor
            },
            operation: RenderOperation::Clear(self.layout.background),
        });
        let black = TextureId::new(4).unwrap();
        let active_areas = TextureId::new(5).unwrap();
        submission.plan.passes.push(RenderPass {
            id: PassId::new(4).unwrap(),
            output: black,
            descriptor: TextureDescriptor {
                extent: Extent2D::new(1, 1).unwrap(),
                ..self.descriptor
            },
            operation: RenderOperation::Clear(LinearColor::from_straight(0., 0., 0., 1.).unwrap()),
        });
        let mut backdrops = self.layout.backdrops(black);
        for (slot, reference) in self.transparency_views() {
            let content = images
                .get(&self.layout.views[slot].id)
                .map(|image| image.extent())
                .or_else(|| {
                    channels
                        .get(&reference)
                        .and_then(|&source| transparency::source_extent(&submission.plan, source))
                })
                .unwrap_or_else(|| Extent2D::new(16, 9).unwrap());
            backdrops[slot].source = transparency::backdrop(&mut submission.plan, slot, self.descriptor, content);
        }
        submission.plan.passes.push(RenderPass {
            id: PassId::new(5).unwrap(),
            output: active_areas,
            descriptor: self.descriptor,
            // The content backing stays confined to each image aperture. The larger overlay
            // clip retains the themed canvas.
            operation: RenderOperation::Regions {
                visibility: None,
                regions: backdrops
                    .into_iter()
                    // Ordinary backdrops already cover their complete canvas. Reusing their
                    // decorated image regions here paints selection fills twice through alpha.
                    // Only passive tiled views need additional per-image black apertures;
                    // their protocol forbids decorations.
                    .chain(
                        self.layout
                            .regions(self.output, |_| Some(black))
                            .into_iter()
                            .filter(|region| {
                                region
                                    .placement
                                    .as_ref()
                                    .is_some_and(|placement| placement.tile_capacity() > 0)
                            }),
                    )
                    .collect(),
            },
        });
        submission.plan.passes.push(RenderPass {
            id: PassId::new(3).unwrap(),
            output,
            descriptor: self.descriptor,
            operation: RenderOperation::Composite {
                layers: [background, active_areas, texture]
                    .into_iter()
                    .map(|source| Layer {
                        source: source.into(),
                        opacity: Opacity::OPAQUE,
                        opacity_envelope: None,
                        blend: BlendMode::Normal,
                        filter: SampleFilter::Linear,
                        mapping: None,
                    })
                    .collect(),
            },
        });
        submission.plan.outputs.push(PlanOutput {
            id: self.output,
            source: output,
        });
        Ok(images)
    }

    fn append_particle_views(
        &self,
        _submission: &mut PlanSubmission,
        _owners: &HashMap<ChannelReference, ParticleDraws<'_>>,
    ) -> HashMap<uuid::Uuid, TextureId> {
        #[cfg(all(windows, feature = "native-video"))]
        return self
            .layout
            .views
            .iter()
            .enumerate()
            .filter_map(|(slot, view)| {
                if view.tile_groups.is_some() {
                    return None;
                }
                let PreviewSource::ParticleView { reference } = serde_json::from_str(&view.source).ok()? else {
                    return None;
                };
                let draws = *_owners.get(&reference)?;
                let parameters = self.layout.raster_parameters(view.id)?;
                if parameters.len() != 4 {
                    return None;
                }
                let texture = append_particle_view(
                    _submission,
                    slot as u64,
                    draws,
                    parameters,
                    TextureDescriptor {
                        extent: particle_extent(),
                        format: golden_video::PixelFormat::Rgba16Float,
                        color_encoding: golden_video::ColorEncoding::Linear,
                        alpha_mode: golden_video::AlphaMode::Premultiplied,
                    },
                    self.particle_editor_rate,
                );
                Some((view.id, texture))
            })
            .collect();
        #[cfg(not(all(windows, feature = "native-video")))]
        HashMap::new()
    }
}

#[cfg(particle_gpu)]
fn append_particle_view(
    submission: &mut PlanSubmission,
    slot: u64,
    pools: ParticleDraws<'_>,
    parameters: golden_video::plan::RasterParameters,
    descriptor: TextureDescriptor,
    rate: Option<golden_time::RationalRate>,
) -> TextureId {
    // Separate from ordinary channel IDs and calibration IDs (bit 63).
    let view = TextureId::new((1 << 62) + slot).unwrap();
    let volume_targets = pools.solid.filter(|mesh| mesh.has_volume()).map(|_| {
        let base = (1 << 62) + (1 << 61) + slot * 3;
        (
            descriptor.extent,
            std::array::from_fn(|i| TextureId::new(base + i as u64).unwrap()),
        )
    });
    let first = submission.plan.passes.len();
    let operation = if let Some(program) = pools.triangles {
        // The editor supplies four live projection registers. Remaining uniforms
        // (including the default view index) come from the shared compute owner.
        RenderOperation::ProcedureRaster(
            program
                .view_with_inputs(pools.sources[0], parameters, pools.images)
                .expect("validated four-register editor projection"),
        )
    } else {
        crate::media::particle::raster_view(
            view,
            pools.sources,
            parameters,
            false,
            pools.solid,
            pools.shadows,
            pools.clock,
            None,
            volume_targets,
            None,
            &mut submission.plan.passes,
        )
    };
    submission.plan.passes.push(RenderPass {
        id: PassId::new(view.get()).unwrap(),
        output: view,
        descriptor,
        operation,
    });
    // Keep density, scattering, integration and camera on the same editor
    // tick. Simulation owners and the shared shadow atlas precede this range.
    let rate = rate.unwrap_or_else(|| golden_time::RationalRate::new(30, 1).unwrap());
    for pass in &mut submission.plan.passes[first..] {
        if let RenderOperation::ProcedureRaster(draw) = &mut pass.operation {
            draw.set_update_rate(Some(rate));
        }
    }
    view
}
