//! Solid particle render parameters and view passes. The procedure owner retains simulation.

use super::{
    LightNode, MAX_ACTIVE_LIGHTS, ParticlesNode, camera, gpu,
    groups::{
        self,
        animation::{Animation, Clock},
    },
    light_slots,
    trajectory::Trajectory,
};
use crate::app::{AppEngine, AppNode};
use golden_core::{
    node::{Node, NodeId},
    process_ctx::ProcessTreeSnapshot,
};
use golden_time::TimeSnapshot;
use golden_video::{
    Extent2D, PassId, TextureId,
    plan::{
        ProcedureRaster, ProcedureRasterMode, ProcedureRasterTile, RasterParameters, RasterPurpose, RenderOperation,
        RenderPass,
    },
    procedure::{MAX_PROCEDURE_TEXTURES, ProcedureFrameParameters},
};
use std::sync::{Arc, Mutex};

mod clusters;
use clusters::LightGrid;
mod defocus;
use defocus::Defocus;
mod flare;
use flare::{Flare, FlareFrame, MAX_CAMERA_FLARES};
mod volume;
use volume::Volume;

pub(super) const REGISTERS: usize = 6 + 3 * MAX_ACTIVE_LIGHTS;
pub(super) const LIGHT_REGISTERS: usize = gpu::SOLID + 6;
const OMNI_FACE_COUNT: usize = 6;

#[derive(Clone, Debug)]
struct ShadowAtlas {
    columns: u32,
    extent: Extent2D,
    faces: Vec<(usize, usize, [[f32; 4]; 4])>,
}

impl ShadowAtlas {
    fn prepare(lights: &mut [Light], casters: &[usize], side: u32) -> Option<Self> {
        let mut faces = Vec::new();
        for &index in casters {
            let light = &mut lights[index];
            light.first_tile = faces.len() as u32 + 1;
            let count = if matches!(light.shape, Shape::Omni) {
                OMNI_FACE_COUNT
            } else {
                1
            };
            faces.extend((0..count).map(|face| (index, face, light.view(face))));
        }
        if faces.is_empty() {
            return None;
        }
        let (columns, rows) = light_slots::atlas_grid(faces.len() as u32, side).expect("admitted shadow views");
        Some(Self {
            columns,
            extent: Extent2D::new(columns * side, rows * side).unwrap(),
            faces,
        })
    }

    fn settings(&self, softness: f64, filter: &str) -> f32 {
        // The magnitude is an exact 24-bit integer carrying tile size, columns
        // and softness in 1/32 texels. The sign selects contact hardening.
        let side = self.extent.width() / self.columns;
        let width = if filter == "Basic" { 0.0 } else { softness };
        let settings = (side | self.columns << 12 | ((width * 32.0).round() as u32) << 16) as f32;
        if filter == "Contact Hardening" {
            -settings
        } else {
            settings
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Geometry {
    Triangles,
    Sphere,
    Cube,
}

#[derive(Clone, Debug)]
pub(crate) struct Mesh {
    pub(super) geometry: Geometry,
    weighted: bool,
    deferred: bool,
    defocus: bool,
    volume: Option<Arc<Volume>>,
    flares: Option<Arc<[[[f32; 4]; 5]]>>,
    vertices: u32,
    atlas: Option<ShadowAtlas>,
    grid: Option<Arc<LightGrid>>,
    animated: Option<Arc<LightRig>>,
}

#[derive(Debug)]
struct LightTrack {
    first: usize,
    count: usize,
    stack: Vec<(gpu::PatternLayer, Trajectory<1>)>,
}

impl LightTrack {
    fn apply(&self, lights: &mut [Light], clock: Clock, plan_clock: (f64, f64), show: f64) {
        let mut poses = [gpu::MemberPose::default(); groups::MAX_COUNT as usize];
        let poses = &mut poses[..self.count];
        gpu::sample_pattern_poses(&self.stack, clock, plan_clock, show, poses);
        for (light, &pose) in lights[self.first..][..self.count].iter_mut().zip(poses.iter()) {
            let mut position = gpu::axis(light.position, 0.0);
            let mut direction = gpu::axis(light.direction, 0.0);
            pose.translate(&mut position);
            pose.rotate(&mut direction);
            [light.position[0], light.position[1], light.position[2], _] = position;
            [light.direction[0], light.direction[1], light.direction[2], _] = direction;
        }
    }
}

#[derive(Debug)]
struct LightRig {
    lights: Vec<Light>,
    tracks: Vec<LightTrack>,
    clock: Clock,
    sampled: Mutex<Option<LightSample>>,
}

#[derive(Debug)]
struct LightSample {
    time: TimeSnapshot,
    plan_clock: (f64, f64),
    lights: [Light; MAX_ACTIVE_LIGHTS],
    grid: Option<LightGrid>,
}

#[derive(Debug)]
struct LightFrame {
    rig: Arc<LightRig>,
    clock: (f64, f64),
    shadow_face: Option<(usize, usize)>,
}

impl ProcedureFrameParameters for LightFrame {
    fn apply(&self, time: TimeSnapshot, registers: &mut [[f32; 4]]) {
        // All camera views, pools, and shadow faces sample the same light transforms.
        let mut cached = self.rig.sampled.lock().unwrap_or_else(|error| error.into_inner());
        let sample = cached.get_or_insert_with(|| self.sample(time));
        if sample.time != time || sample.plan_clock != self.clock {
            *sample = self.sample(time);
        }
        if let Some((index, face)) = self.shadow_face {
            let light = sample.lights[index];
            registers[..4].copy_from_slice(&light.view(face));
        } else {
            for (light, registers) in sample.lights[..self.rig.lights.len()]
                .iter()
                .zip(registers[LIGHT_REGISTERS..].chunks_exact_mut(3))
            {
                light.write(registers);
            }
            if let Some(grid) = &sample.grid {
                grid.write(registers);
            }
        }
    }

    fn retained_bytes(&self) -> usize {
        size_of::<Self>()
            + size_of::<LightRig>()
            + self.rig.lights.capacity() * size_of::<Light>()
            + self.rig.tracks.capacity() * size_of::<LightTrack>()
            + self
                .rig
                .tracks
                .iter()
                .map(|track| track.stack.capacity() * size_of::<(gpu::PatternLayer, Trajectory<1>)>())
                .sum::<usize>()
    }
}

impl LightFrame {
    fn sample(&self, time: TimeSnapshot) -> LightSample {
        let mut lights = [STUDIO_KEY; MAX_ACTIVE_LIGHTS];
        lights[..self.rig.lights.len()].copy_from_slice(&self.rig.lights);
        let show = time.show_position().as_nanos() as f64 * 1.0e-9;
        for track in &self.rig.tracks {
            track.apply(&mut lights, self.rig.clock, self.clock, show);
        }
        LightSample {
            time,
            plan_clock: self.clock,
            grid: LightGrid::build(&lights[..self.rig.lights.len()]),
            lights,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Light {
    first_tile: u32,
    position: [f32; 3],
    direction: [f32; 3],
    color: [f32; 3],
    range: f32,
    cone: f32,
    volume: [f32; 2],
    shape: Shape,
}

#[derive(Clone, Copy, Debug)]
enum Shape {
    Directional = 0,
    Omni = 1,
    Spot = 2,
}

const STUDIO_KEY: Light = Light {
    first_tile: 0,
    position: [0.0, 1.0, 0.0],
    direction: [0.48, 0.52, 0.706_257_34],
    color: [2.4, 2.2, 1.9],
    range: 12.0,
    cone: 0.0,
    volume: [1.0, 1.0],
    shape: Shape::Directional,
};
const STUDIO_RIM: Light = Light {
    direction: [-0.6, 0.0, -0.8],
    color: [0.42, 0.69, 1.2],
    ..STUDIO_KEY
};

impl Mesh {
    pub(super) fn capture(
        settings: &ParticlesNode,
        engine: &AppEngine,
        snapshot: &ProcessTreeSnapshot,
        scene: NodeId,
        animation: &Animation,
        opaque: bool,
        defocus: bool,
        registers: &mut [[f32; 4]],
    ) -> Self {
        let shape = settings.mesh_shape.get_ref();
        let sphere = matches!(shape.as_str(), "Sphere" | "Faceted Sphere");
        let lod = settings.sphere_lod.get() as u32;
        let roundness = engine
            .nodes
            .get(settings.cube_roundness.id())
            .filter(|node| node.node_data().effective_enabled)
            .map_or(0.0, |_| settings.cube_roundness.get() as f32);
        let roundness = if roundness > f32::EPSILON { roundness } else { 0.0 };
        let geometry = match shape.as_str() {
            "Sphere" => Geometry::Sphere,
            "Cube" if roundness == 1.0 => Geometry::Sphere,
            "Cube" => Geometry::Cube,
            _ => Geometry::Triangles,
        };
        let vertices = if geometry != Geometry::Triangles {
            4
        } else if sphere {
            24 * lod * lod
        } else if roundness > 0.0 {
            324
        } else {
            36
        };
        let mut rig = LightRig {
            lights: Vec::new(),
            tracks: Vec::new(),
            clock: animation.clock,
            sampled: Mutex::new(None),
        };
        let selected = light_slots::select(snapshot, scene, |_| {}, |_, _| {});
        let mut casters = Vec::new();
        let mut flare_registers = Vec::new();
        if !selected.authored {
            rig.lights.extend([STUDIO_KEY, STUDIO_RIM]);
            if settings.cast_shadows.get() {
                casters.push(0);
            }
        }
        let now = camera::now();
        for (id, shadow_count) in selected.ids {
            let first = rig.lights.len();
            let (node, track) = match engine.nodes.get(id) {
                Some(AppNode::ParticleLight(light)) => (light.as_ref(), None),
                Some(AppNode::ParticleLightGroup(group)) => {
                    let (pattern, template) = group.slots();
                    let (Some(AppNode::ParticleGroupPattern(pattern)), Some(AppNode::ParticleLight(light))) = (
                        pattern.and_then(|id| engine.nodes.get(id)),
                        template.and_then(|id| engine.nodes.get(id)),
                    ) else {
                        continue;
                    };
                    let count = pattern.members();
                    let orientation = groups::orientation_pattern(snapshot, id, |_| {});
                    let stack = gpu::pattern_stack(engine, snapshot, id, count, orientation, animation);
                    (light.as_ref(), Some(LightTrack { first, count, stack }))
                }
                _ => continue,
            };
            casters.extend(first..first + shadow_count);
            let light = Light::read(node);
            if let Some(track) = track {
                rig.lights.resize(first + track.count, light);
                track.apply(&mut rig.lights, rig.clock, (now, 0.0), 0.0);
                if track.stack.iter().any(|&(_, motion)| {
                    let current = rig.clock.raster(motion, now, 0.0);
                    current.speed[0] != 0.0 || current.initial_speed[0] != 0.0 || current.fade < 0.0
                }) {
                    // Store the authored transforms. Sampling reapplies the entire stack.
                    rig.lights[first..].fill(light);
                    rig.tracks.push(track);
                }
            } else {
                rig.lights.push(light);
            }
            if flare_registers.len() < MAX_CAMERA_FLARES
                && let Some(flare) = Flare::read(node, engine)
            {
                flare_registers.extend(
                    (first..rig.lights.len())
                        .take(MAX_CAMERA_FLARES - flare_registers.len())
                        .map(|index| flare.registers(index)),
                );
            }
        }
        let flares = (!flare_registers.is_empty()).then(|| Arc::from(flare_registers));
        let volume = Volume::capture(settings, engine, &rig.lights).map(Arc::new);
        if volume.as_ref().is_some_and(|volume| volume.only) {
            casters.clear();
        }
        let atlas = ShadowAtlas::prepare(
            &mut rig.lights,
            &casters,
            light_slots::resolution(settings.shadow_resolution.get_ref().as_str()),
        );
        for (light, registers) in rig.lights.iter().zip(registers[6..].chunks_exact_mut(3)) {
            light.write(registers);
        }
        registers[0] = [
            if sphere { 1.0 } else { 2.0 },
            lod as f32,
            roundness,
            atlas.as_ref().map_or(0.0, |atlas| {
                atlas.settings(
                    settings.shadow_softness.get(),
                    settings.shadow_filter.get_ref().as_str(),
                )
            }),
        ];
        let [red, green, blue, alpha] = gpu::rgba(settings.material_color.get());
        registers[1] = [red, green, blue, settings.roughness.get() as f32];
        registers[2] = [
            settings.metallic.get() as f32,
            settings.emissive.get() as f32,
            settings.ambient.get() as f32,
            rig.lights.len() as f32,
        ];
        let rotation = settings.mesh_rotation.get();
        for (dst, axis) in registers[3..6].iter_mut().zip(gpu::basis(rotation)) {
            *dst = gpu::axis(axis, 0.0);
        }
        registers[3][3] = alpha;
        // The extra full-frame draw starts to pay for itself around 128k
        // small lit spheres at 1080p. Transparent-only materials skip it.
        let deferred = volume.is_some()
            || flares.is_some()
            || (settings.capacity.get() >= 131_072 && alpha == 1.0 && !rig.lights.is_empty());
        let (grid, animated) = if rig.tracks.is_empty() {
            (LightGrid::build(&rig.lights).map(Arc::new), None)
        } else {
            (None, Some(Arc::new(rig)))
        };
        Self {
            geometry,
            weighted: !opaque || alpha < 1.0,
            deferred,
            defocus,
            volume,
            flares,
            vertices,
            atlas,
            grid,
            animated,
        }
    }

    pub(in crate::media) fn shadow_texture_count(&self) -> usize {
        usize::from(self.atlas.is_some())
    }

    pub(in crate::media) fn shadow_pass(
        &self,
        pools: &[TextureId],
        targets: &[TextureId],
        clock: (f64, f64),
    ) -> Option<RenderPass> {
        let atlas = self.atlas.as_ref()?;
        let output = targets[0];
        let tiles = atlas
            .faces
            .iter()
            .map(|&(index, face, view)| {
                let tile = ProcedureRasterTile::new(RasterParameters::new(&view).expect("finite shadow camera"));
                if let Some(rig) = &self.animated {
                    tile.with_frame_parameters(Arc::new(LightFrame {
                        rig: rig.clone(),
                        clock,
                        shadow_face: Some((index, face)),
                    }))
                } else {
                    tile
                }
            })
            .collect::<Vec<_>>();
        let mode = if self.geometry != Geometry::Triangles {
            ProcedureRasterMode::DepthStrip
        } else {
            ProcedureRasterMode::DepthTriangles
        };
        let draw = ProcedureRaster::tiled(
            pools,
            &tiles,
            atlas.columns,
            self.vertices,
            [None; MAX_PROCEDURE_TEXTURES],
            mode,
        )
        .expect("bounded shadow atlas")
        .with_purpose(RasterPurpose::Shadows);
        Some(RenderPass {
            id: PassId::new(output.get()).unwrap(),
            output,
            descriptor: crate::app::render_quality::Precision::High.target(atlas.extent),
            operation: RenderOperation::ProcedureRaster(draw),
        })
    }

    pub(crate) fn has_volume(&self) -> bool {
        self.volume.is_some()
    }

    pub(crate) fn has_defocus(&self) -> bool {
        self.defocus && !self.volume.as_ref().is_some_and(|volume| volume.only)
    }

    pub(crate) fn draw(
        &self,
        view: TextureId,
        pools: &[TextureId],
        parameters: RasterParameters,
        wrapping: bool,
        shadows: &[TextureId],
        clock: (f64, f64),
        background: golden_video::LinearColor,
        volume_targets: Option<(Extent2D, [TextureId; 3])>,
        defocus_targets: Option<(Extent2D, [TextureId; 2])>,
        passes: &mut Vec<RenderPass>,
    ) -> ProcedureRaster {
        let sharp_background = if defocus_targets.is_some() {
            golden_video::LinearColor::TRANSPARENT
        } else {
            background
        };
        let (vertices, mode) = self.topology(wrapping, self.weighted);
        let mut textures = [None; MAX_PROCEDURE_TEXTURES];
        textures[0] = shadows.first().copied();
        let mut frame: Option<Arc<dyn ProcedureFrameParameters>> = if let Some(rig) = &self.animated {
            Some(Arc::new(LightFrame {
                rig: rig.clone(),
                clock,
                shadow_face: None,
            }))
        } else {
            self.grid.clone().map(|grid| grid as Arc<dyn ProcedureFrameParameters>)
        };
        if let Some(flares) = &self.flares {
            frame = Some(Arc::new(FlareFrame {
                flares: flares.clone(),
                lights: frame,
                background: sharp_background,
            }));
        }
        if let Some(volume) = &self.volume {
            let (extent, targets) = volume_targets.expect("each volume camera reserves its own grids");
            let camera = volume.append(
                view,
                passes,
                pools,
                wrapping,
                &parameters,
                extent,
                targets,
                textures[0],
                sharp_background,
                frame,
            );
            textures[3] = Some(targets[1]);
            if volume.only {
                return ProcedureRaster::fullscreen(pools[0], parameters, textures)
                    .with_purpose(RasterPurpose::VolumeComposite)
                    .with_frame_parameters(camera)
                    .with_clear(background);
            }
            frame = Some(camera);
        }
        let raster = ProcedureRaster::with_mode(pools, parameters.clone(), vertices, textures, mode)
            .expect("bounded solid particle draw")
            .with_clear(sharp_background);
        let raster = if self.deferred {
            raster
                .with_deferred_shading()
                .expect("single camera with free surface slots")
        } else {
            raster
        };
        let raster = if let Some(frame) = frame {
            raster.with_frame_parameters(frame)
        } else {
            raster
        };
        if let Some((extent, targets)) = defocus_targets {
            Defocus { extent, targets }.append(
                passes,
                raster,
                pools,
                parameters,
                self.topology(wrapping, false),
                background,
            )
        } else {
            raster
        }
    }

    fn topology(&self, wrapping: bool, weighted: bool) -> (u32, ProcedureRasterMode) {
        if self.geometry != Geometry::Triangles {
            (
                if wrapping { 10 } else { self.vertices },
                if weighted {
                    ProcedureRasterMode::WeightedStrip
                } else {
                    ProcedureRasterMode::DepthStrip
                },
            )
        } else {
            (
                self.vertices * if wrapping { 2 } else { 1 },
                if weighted {
                    ProcedureRasterMode::WeightedTriangles
                } else {
                    ProcedureRasterMode::DepthTriangles
                },
            )
        }
    }
}

impl Light {
    fn read(node: &LightNode) -> Self {
        let color = gpu::rgba(node.color.get());
        let intensity = node.intensity.get() as f32 * color[3];
        let position = gpu::vector(node.position.get(), 0.0);
        Self {
            first_tile: 0,
            position: std::array::from_fn(|i| position[i].clamp(-1.0e12, 1.0e12)),
            direction: gpu::basis(node.rotation.get())[2],
            color: std::array::from_fn(|i| color[i] * intensity),
            range: node.range.get() as f32,
            cone: (0.5 * node.cone_angle.get().to_radians()).cos() as f32,
            volume: [
                node.volumetric_intensity.get() as f32,
                node.volumetric_softness.get() as f32,
            ],
            shape: match node.shape.get_ref().as_str() {
                "Omni" => Shape::Omni,
                "Spot" => Shape::Spot,
                _ => Shape::Directional,
            },
        }
    }

    fn write(self, registers: &mut [[f32; 4]]) {
        registers[0] = gpu::axis(self.position, self.range);
        registers[1] = gpu::axis(self.direction, (self.shape as u32 | self.first_tile << 2) as f32);
        registers[2] = gpu::axis(self.color, self.cone);
    }

    fn view(self, face: usize) -> [[f32; 4]; 4] {
        let (position, [right, up, forward], mode, scale) = match self.shape {
            Shape::Directional => {
                let position = std::array::from_fn(|i| self.position[i] - 0.5 * self.range * self.direction[i]);
                (position, shadow_basis(self.direction), -7.0, self.range * 0.5)
            }
            Shape::Spot => (
                self.position,
                shadow_basis(self.direction),
                -8.0,
                (1.0 - self.cone * self.cone).sqrt() / self.cone,
            ),
            Shape::Omni => (self.position, OMNI_FACES[face], -8.0, 1.0),
        };
        [
            gpu::axis(position, mode),
            gpu::axis(right, scale),
            gpu::axis(up, self.range),
            gpu::axis(forward, 0.0),
        ]
    }
}

fn shadow_basis(forward: [f32; 3]) -> [[f32; 3]; 3] {
    let up = if forward[1].abs() < 0.99 {
        [0.0, 1.0, 0.0]
    } else {
        [0.0, 0.0, 1.0]
    };
    let cross = |[x, y, z]: [f32; 3], [a, b, c]: [f32; 3]| [y * c - z * b, z * a - x * c, x * b - y * a];
    let right = cross(up, forward);
    let length = right.iter().map(|value| value * value).sum::<f32>().sqrt();
    let right = right.map(|value| value / length);
    [right, cross(forward, right), forward]
}

// Keep in step with the cube face projection in both particle shaders.
const OMNI_FACES: [[[f32; 3]; 3]; OMNI_FACE_COUNT] = [
    [[0.0, 0.0, -1.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]],
    [[0.0, 0.0, 1.0], [0.0, 1.0, 0.0], [-1.0, 0.0, 0.0]],
    [[1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]],
    [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]],
    [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
    [[-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, -1.0]],
];
