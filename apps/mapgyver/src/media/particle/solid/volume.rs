//! Per-view slice atlases. Only raster copies of force registers are borrowed.
use super::*;
use glam::Vec3;

const LOCAL_HAZE_RANGE: f32 = 12.0;

#[derive(Debug)]
pub(super) struct Volume {
    pub(super) only: bool,
    contribution: f32,
    radius: f32,
    tile: u32,
    slices: u32,
    medium: [f32; 3],
    distance_limit: Option<[f32; 2]>,
    tint: [f32; 4],
    height: [f32; 2],
    beams: [[f32; 4]; MAX_ACTIVE_LIGHTS / 4],
}

#[derive(Debug)]
struct VolumeFrame {
    volume: Arc<Volume>,
    lights: Option<Arc<dyn ProcedureFrameParameters>>,
    background: golden_video::LinearColor,
    extent: Extent2D,
    stage: Stage,
}

#[derive(Clone, Copy, Debug)]
enum Stage {
    Scatter = 0,
    Integrate = 1,
    Composite = 2,
}

impl ProcedureFrameParameters for VolumeFrame {
    fn apply(&self, time: TimeSnapshot, registers: &mut [[f32; 4]]) {
        if let Some(lights) = &self.lights {
            lights.apply(time, registers);
        }
        let v = &self.volume;
        let [distance, fade, log_span] = v.depth_range(registers, self.extent);
        // Bit 2 of the shape enables volume sampling. Shadow passes never set it.
        registers[gpu::SOLID][0] += 4.0;
        let extras = &mut registers[gpu::FORCE_EXTRAS..][..16];
        extras[2] = gpu::axis(v.medium, distance);
        extras[3] = v.tint;
        extras[4] = [v.height[0], v.height[1], v.slices as f32, self.stage as u32 as f32];
        extras[5] = self.background.components();
        extras[6] = [
            self.extent.width() as f32,
            self.extent.height() as f32,
            self.extent.width().div_ceil(v.tile) as f32,
            self.extent.height().div_ceil(v.tile) as f32,
        ];
        extras[7] = [v.contribution, v.radius, fade, log_span];
        extras[8..].copy_from_slice(&v.beams);
    }

    fn retained_bytes(&self) -> usize {
        size_of::<Self>() + size_of::<Volume>() + self.lights.as_ref().map_or(0, |f| f.retained_bytes())
    }
}

impl Volume {
    pub(super) fn capture(settings: &ParticlesNode, engine: &AppEngine, lights: &[Light]) -> Option<Self> {
        let density = settings.haze_density.get() as f32;
        let scattering = settings.haze_scattering.get() as f32;
        let extinction = scattering + settings.haze_absorption.get() as f32;
        let contribution = settings.particle_contribution.get() as f32;
        let only = settings.volume_only.get();
        if (!only && ((density == 0.0 && contribution == 0.0) || extinction == 0.0))
            || !engine
                .nodes
                .get(settings.haze_density.id())?
                .node_data()
                .effective_enabled
        {
            return None;
        }
        let mut beams = [[0.0; 4]; MAX_ACTIVE_LIGHTS / 4];
        for (i, light) in lights.iter().enumerate() {
            if matches!(light.shape, Shape::Directional) {
                continue;
            }
            // Fixed point controls use 13 and 11 bits, exactly representable in f32.
            let intensity = (light.volume[0] * 256.0).round() as u32;
            let softness = (light.volume[1] * 256.0).round() as u32;
            beams[i / 4][i % 4] = (intensity | (softness << 13)) as f32;
        }
        let [r, g, b, a] = gpu::rgba(settings.haze_color.get());
        Some(Self {
            only,
            contribution: extinction * contribution,
            radius: settings.cloud_radius.get() as f32,
            tile: match settings.volume_tile.get_ref().as_str() {
                "4" => 4,
                "12" => 12,
                _ => 8,
            },
            slices: match settings.volume_slices.get_ref().as_str() {
                "32" => 32,
                "96" => 96,
                _ => 64,
            },
            medium: [
                density * extinction,
                if extinction == 0.0 {
                    0.0
                } else {
                    scattering / extinction
                },
                settings.haze_anisotropy.get() as f32,
            ],
            distance_limit: settings.limit_haze_distance.get().then(|| {
                [
                    settings.haze_distance.get() as f32,
                    settings.haze_distance_fade.get() as f32,
                ]
            }),
            tint: [r * a, g * a, b * a, 0.0],
            height: [settings.haze_height.get() as f32, settings.haze_falloff.get() as f32],
            beams,
        })
    }

    fn depth_range(&self, registers: &[[f32; 4]], extent: Extent2D) -> [f32; 3] {
        if let Some([distance, fade]) = self.distance_limit {
            return [distance, fade.min(distance), 0.0];
        }

        // Bound all ray origins, including an animated Standard camera orbit.
        // Immersive rays start at the encoded camera eye.
        let orbit = gpu::raster_orbit_radius(registers);
        let center = Vec3::from_slice(&registers[0]) + Vec3::from_slice(&registers[3]) * orbit;
        let offset = if registers[0][3] >= 0.0 {
            let aspect = extent.width() as f32 / extent.height() as f32;
            registers[1][3].abs() * aspect.hypot(1.0)
        } else {
            0.0
        };
        let mut distance = LOCAL_HAZE_RANGE;
        for (light, &beam) in registers[LIGHT_REGISTERS..]
            .chunks_exact(3)
            .zip(self.beams.as_flattened())
        {
            if beam as u32 & 8191 != 0 {
                let position = Vec3::from_slice(&light[0]);
                distance = distance.max(center.distance(position) + light[0][3] + offset + orbit);
            }
        }
        // Keep nearby slices narrow when a light extends far beyond the camera.
        [distance, 0.0, (1.0 + distance / 4.0).log2()]
    }

    pub(super) fn append(
        self: &Arc<Self>,
        view: TextureId,
        passes: &mut Vec<RenderPass>,
        pools: &[TextureId],
        wrapping: bool,
        parameters: &RasterParameters,
        extent: Extent2D,
        targets: [TextureId; 3],
        shadow: Option<TextureId>,
        background: golden_video::LinearColor,
        lights: Option<Arc<dyn ProcedureFrameParameters>>,
    ) -> Arc<dyn ProcedureFrameParameters> {
        let atlas = Extent2D::new(
            extent.width().div_ceil(self.tile) * 8,
            extent.height().div_ceil(self.tile) * (self.slices / 8),
        )
        .expect("positive slice grid");
        let frame = |stage| {
            Arc::new(VolumeFrame {
                volume: self.clone(),
                lights: lights.clone(),
                background,
                extent,
                stage,
            })
        };
        let camera = frame(Stage::Scatter);
        let density = (self.contribution > 0.0).then(|| {
            let draw = ProcedureRaster::with_mode(
                pools,
                parameters.clone(),
                if wrapping { 10 } else { 4 },
                [None; MAX_PROCEDURE_TEXTURES],
                ProcedureRasterMode::AdditiveStrip,
            )
            .expect("bounded density strips")
            .with_purpose(RasterPurpose::Density(view))
            .with_frame_parameters(camera.clone());
            passes.push(RenderPass {
                id: PassId::new(targets[2].get()).unwrap(),
                output: targets[2],
                descriptor: crate::app::render_quality::Precision::High.target(atlas),
                operation: RenderOperation::ProcedureRaster(draw),
            });
            targets[2]
        });
        for (index, &output) in targets[..2].iter().enumerate() {
            let mut textures = [None; MAX_PROCEDURE_TEXTURES];
            let sampler = if index == 0 {
                textures[0] = shadow;
                textures[4] = density;
                camera.clone()
            } else {
                textures[3] = Some(targets[0]);
                frame(Stage::Integrate)
            };
            let draw = ProcedureRaster::fullscreen(pools[0], parameters.clone(), textures)
                .with_purpose(if index == 0 {
                    RasterPurpose::Scattering(view)
                } else {
                    RasterPurpose::Integration(view)
                })
                .with_frame_parameters(sampler);
            passes.push(RenderPass {
                id: PassId::new(output.get()).unwrap(),
                output,
                descriptor: crate::app::render_quality::Precision::High.target(atlas),
                operation: RenderOperation::ProcedureRaster(draw),
            });
        }
        if self.only { frame(Stage::Composite) } else { camera }
    }
}
