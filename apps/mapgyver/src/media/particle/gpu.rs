//! Captures typed scene settings into the common particle shader ABI.
use super::super::MediaNode;
use super::behavior::{
    MAX_INPUTS, MAX_INSTANCES,
    compiler::{BehaviorScene, Linked},
};
use super::{
    EmitterNode, camera,
    groups::{PatternNode, animation::Clock as PatternClock},
    optical::{FORCE_KIND as OPTICAL_FORCE_KIND, analysis::Inputs},
    projection::{self, Projection},
    trajectory::Trajectory,
};
use super::{MAX_EMITTERS, MAX_FORCES, MAX_POOLS, TARGETS};
use crate::app::{AppEngine, AppNode};
use crate::media::protocol::ChannelReference;
use golden_core::node::{
    Gradient, GradientInterpolation, Node, NodeUuid, curve::curve_from_snapshot, gradient_from_snapshot,
};
use golden_core::parameter::{Color, Vec3};
use golden_core::process_ctx::ProcessTreeSnapshot;
use golden_video::{
    LinearColor, TextureId,
    plan::BlendMode,
    procedure::{
        MAX_PROCEDURE_PARAMETERS, MAX_PROCEDURE_TEXTURES, Procedure, ProcedureBlend, ProcedureLayout, ProcedureProgram,
    },
};
use std::cell::OnceCell;
use std::sync::{Arc, OnceLock};

const HEADER: usize = 7;
const EMITTER_BLOCK: usize = 6;
const FORCE_BLOCK: usize = 3;
const FORCE_OFFSET: usize = HEADER + MAX_EMITTERS * EMITTER_BLOCK;
const HOOK_OFFSET: usize = FORCE_OFFSET + MAX_FORCES * FORCE_BLOCK;
const SOFT_EDGE: usize = HOOK_OFFSET + (1 + MAX_INPUTS);
const FOCUS_DISTANCE: usize = HOOK_OFFSET + 2 * (1 + MAX_INPUTS);
const MAX_BLUR: usize = HOOK_OFFSET + 3 * (1 + MAX_INPUTS);
const COLOR_BOOST: usize = HOOK_OFFSET + 4 * (1 + MAX_INPUTS);
const PAN_SPEED: usize = HOOK_OFFSET + 5 * (1 + MAX_INPUTS);
const TILT_SPEED: usize = HOOK_OFFSET + 6 * (1 + MAX_INPUTS);
const ORBIT_DISTANCE: usize = HOOK_OFFSET + 7 * (1 + MAX_INPUTS);
const ROUTES: usize = HOOK_OFFSET + (1 + MAX_INPUTS) * MAX_INSTANCES;
const ORBIT_ANCHOR: usize = 2; // The two spare lanes of the ROUTES register.
const ORBIT_FADE: usize = 3;
const GRADIENTS: usize = ROUTES + 1;
const GRADIENT_REGISTERS: usize = 8;
const SIZE_SAMPLES: usize = 30;
const LOOK: usize = 6;
const SQUARE_FLAG: u32 = 1 << 12;
const BLUR_STYLE_SHIFT: u32 = 13;
const SOFT_ADDITIVE_FLAG: u32 = 1 << 15;
const HOOK_COUNT_SHIFT: u32 = 16;
const NEGATIVE_INITIAL_PAN: u32 = 1 << 20;
const OPTICAL_EMITTERS: usize = GRADIENTS + GRADIENT_REGISTERS;
const OPTICAL_FORCES: usize = OPTICAL_EMITTERS + MAX_EMITTERS;
const PARAMETERS: usize = OPTICAL_FORCES + 2 * MAX_FORCES;
pub(in crate::media) const PROGRAM_SOURCE: &str = if cfg!(native_d3d11) {
    include_str!("particles.hlsl")
} else {
    include_str!("particles.wgsl")
};
const POOL_HEADER: u32 = 1 + MAX_EMITTERS as u32;
const PARTICLE_BYTES: u32 = 64;
// Keep each shard within Golden's published GPU procedure layout bound.
const SLOTS_PER_POOL: u32 = 262_144 - POOL_HEADER;
const _: () = assert!(PARAMETERS <= MAX_PROCEDURE_PARAMETERS);
const _: () = assert!(MAX_EMITTERS == 8 && MAX_FORCES == 8);
const _: () = assert!(MAX_EMITTERS + MAX_FORCES <= MAX_PROCEDURE_TEXTURES);
const _: () = assert!(1 + SIZE_SAMPLES.div_ceil(2) <= MAX_EMITTERS * 2);
const _: () = assert!(super::MAX_CAPACITY as u32 <= SLOTS_PER_POOL * MAX_POOLS);
const _: () = assert!(MAX_INSTANCES < 16);

#[derive(Clone, Debug)]
pub(in crate::media) struct Scene {
    capacity: u32,
    blend: ProcedureBlend,
    pub background: Option<LinearColor>,
    paused: bool,
    reset_revision: u64,
    parameters: Arc<[[f32; 4]]>,
    rig: camera::Rig,
    motion: Trajectory<2>,
    raster: Option<projection::Immersive>,
    distance_limits: [f32; 4],
    pub behaviors: BehaviorScene,
    pattern_clock: PatternClock,
    patterns: Vec<(usize, Trajectory<1>)>,
    authored_flows: Vec<Inputs<NodeUuid>>,
    pub flows: Vec<Option<Inputs<ChannelReference>>>,
}

fn flow_slot(flows: &mut Vec<Inputs<NodeUuid>>, inputs: Inputs<NodeUuid>) -> f32 {
    let index = flows.iter().position(|&entry| entry == inputs).unwrap_or_else(|| {
        flows.push(inputs);
        flows.len() - 1
    });
    (index + 1) as f32
}

pub(super) fn vector(Vec3 { x, y, z }: Vec3, w: f32) -> [f32; 4] {
    [x as f32, y as f32, z as f32, w]
}

pub(super) fn axis([x, y, z]: [f32; 3], w: f32) -> [f32; 4] {
    [x, y, z, w]
}

pub(super) fn force_sphere(local: bool, center: Vec3, radius: f64) -> [f32; 4] {
    if local { vector(center, radius as f32) } else { [0.0; 4] }
}

pub(super) fn seed(id: NodeUuid) -> f32 {
    let id = id.0.as_u128();
    (((id ^ (id >> 32) ^ (id >> 64) ^ (id >> 96)) & 0x007f_ffff) + 1) as f32
}

pub(super) fn group(value: &str) -> f32 {
    TARGETS.iter().position(|name| *name == value).unwrap_or(0) as f32
}

/// +X right, +Y up, +Z forward. Keep authored Euler directions under the Z reflection.
pub(super) fn basis(rotation: Vec3) -> [[f32; 3]; 3] {
    let (sx, cx) = (-rotation.x).to_radians().sin_cos();
    let (sy, cy) = (-rotation.y).to_radians().sin_cos();
    let (sz, cz) = rotation.z.to_radians().sin_cos();
    [
        [cy * cz, cy * sz, -sy],
        [sx * sy * cz - cx * sz, sx * sy * sz + cx * cz, sx * cy],
        [cx * sy * cz + sx * sz, cx * sy * sz - sx * cz, cx * cy],
    ]
    .map(|v| v.map(|value| value as f32))
}

fn emitter_data(emitter: &EmitterNode, enabled: bool) -> [[f32; 4]; EMITTER_BLOCK] {
    let shape = emitter.shape.get_ref().as_str();
    let [_, up, forward] = if matches!(shape, "Point" | "Omni") {
        basis(Vec3::new(90.0, 0.0, 0.0))
    } else {
        basis(emitter.rotation.get())
    };
    let rate = if enabled && emitter.active.get() {
        emitter.rate.get() as f32
    } else {
        0.0
    };
    // The local extent lanes also carry the two dimensions of the new surfaces.
    // A plane is a box with zero depth. Only a torus needs a separate GPU shape.
    let (extent, surface) = match shape {
        "Box" => {
            let Vec3 { x, y, z } = emitter.extent.get();
            (Vec3::new(x * 0.5, y * 0.5, z * 0.5), 0)
        }
        "Plane" => {
            let size = emitter.plane_size.get();
            (Vec3::new(size.x * 0.5, size.y * 0.5, 0.0), 0)
        }
        "Torus" => (
            Vec3::new(emitter.torus_inner_radius.get(), emitter.torus_tube_radius.get(), 0.0),
            1,
        ),
        _ => (Vec3::default(), 0),
    };
    let tint = emitter.birth_color.get();
    [
        vector(emitter.position.get(), rate),
        axis(up, emitter.lifetime.get() as f32),
        axis(forward, emitter.speed.get() as f32),
        vector(
            extent,
            (group(emitter.group.get_ref().as_str()) as u32 | (surface << 4)) as f32,
        ),
        rgba(tint),
        [
            seed(emitter.node_data().meta.uuid),
            if shape == "Omni" {
                -1.0 // Sampling cosine uniformly from -1 to 1 covers the whole sphere.
            } else {
                emitter.spread.get().to_radians().cos() as f32
            },
            0.0,
            0.0,
        ],
    ]
}

/// Store group and force kind in their low nibbles. The global flag and three
/// normalized 10-bit weights fit without growing the shared GPU block.
pub(super) fn force_configuration(target: &str, kind: u32, weighting: Option<[f64; 3]>, noise: [f32; 2]) -> [f32; 4] {
    let target = group(target) as u32;
    let Some([fade_percent, inside, outside]) = weighting else {
        return [(target | (1 << 14)) as f32, kind as f32, noise[0], noise[1]];
    };
    let quantize = |value: f64| (value.clamp(0.0, 1.0) * 1023.0).round() as u32;
    [
        (target | (quantize(fade_percent / 100.0) << 4)) as f32,
        (kind | (quantize(inside) << 4) | (quantize(outside) << 14)) as f32,
        noise[0],
        noise[1],
    ]
}

pub(super) fn rgba(color: Color) -> [f32; 4] {
    [color.r() as f32, color.g() as f32, color.b() as f32, color.a() as f32]
}

// RGB8 + alpha7 fit in 31 bits. Bias the 7-bit high field into the normal finite
// float exponent range so Golden can forward the bits without NaNs or denormals.
fn packed_color(color: Color) -> f32 {
    let [r, g, b, a] = rgba(color).map(|v| v.clamp(0.0, 1.0));
    let rgb = |v: f32| (v * 255.0).round() as u32;
    let value = rgb(r) | (rgb(g) << 8) | (rgb(b) << 16) | (((a * 127.0).round() as u32) << 24);
    f32::from_bits(value.wrapping_add(1 << 24) >> 1 | (value & 1) << 31)
}

/// Keep authored stop positions and easing for ordinary ramps. Larger ramps are
/// sampled into the bounded shared D3D11/portable constant block, not truncated.
fn write_gradient(gradient: &Gradient, registers: &mut [[f32; 4]]) -> u32 {
    let stops = gradient.stops();
    let count = stops.len().min(registers.len() * 2);
    for i in 0..count {
        let (position, color, interpolation) = if stops.len() == count {
            let stop = stops[i];
            (stop.position, stop.color, stop.interpolation)
        } else {
            let position = i as f64 / (count - 1) as f64;
            (
                position,
                gradient.sample_or_black(position),
                GradientInterpolation::Linear,
            )
        };
        let mode = match interpolation {
            GradientInterpolation::Linear => 0.0,
            GradientInterpolation::None => 2.0,
            GradientInterpolation::Smooth => 4.0,
        };
        let register = &mut registers[i / 2][i % 2 * 2..][..2];
        register.copy_from_slice(&[mode + position as f32, packed_color(color)]);
    }
    count as u32
}

/// Each route is a nibble containing the template's slot and a group flag.
/// Slot zero's template is always zero, so its group flag and the remaining seven
/// nibbles fit in 29 bits. A fixed high bit makes the float normal and finite.
fn pack_route(packed: f32, index: usize, route: u32) -> f32 {
    let bits = if index == 0 {
        route >> 3
    } else {
        route << (4 * index - 3)
    };
    f32::from_bits(packed.to_bits() | 0x20000000 | bits)
}

/// A group occupies at least two slots, so its second block can hold its pattern.
fn write_object<const BLOCK: usize>(
    parameters: &mut [[f32; 4]; PARAMETERS],
    slots: &mut usize,
    category: usize,
    data: [[f32; 4]; BLOCK],
    pattern: Option<&PatternNode>,
) -> Option<usize> {
    let pattern = pattern.map(PatternNode::gpu_pattern);
    let count = pattern.map_or(1, |(count, _)| count);
    if count > MAX_EMITTERS - *slots || pattern.is_some() && count < 2 {
        return None;
    }
    let offset = if category == 0 { HEADER } else { FORCE_OFFSET };
    let start = offset + *slots * BLOCK;
    parameters[start..start + BLOCK].copy_from_slice(&data);
    if let Some((_, layout)) = pattern {
        parameters[start + BLOCK..start + BLOCK + layout.len()].copy_from_slice(&layout);
    }
    let route = *slots as u32 | if pattern.is_some() { 8 } else { 0 };
    for slot in *slots..*slots + count {
        let packed = &mut parameters[ROUTES][category];
        *packed = pack_route(*packed, slot, route);
    }
    *slots += count;
    Some(start + BLOCK)
}

impl Scene {
    pub(in crate::media) fn capture(
        engine: &AppEngine,
        media: &MediaNode,
        tree: &OnceCell<Arc<ProcessTreeSnapshot>>,
    ) -> Option<Self> {
        let scene_id = media.particle_scene_node()?;
        let AppNode::ParticleScene(scene) = engine.nodes.get(scene_id)? else {
            return None;
        };
        let AppNode::ParticleCamera(camera) = engine.nodes.get(scene.camera.current_id()?)? else {
            return None;
        };
        let AppNode::Particles(settings) = engine.nodes.get(scene.particles.current_id()?)? else {
            return None;
        };
        let projection = Projection::read(camera);
        let standard = projection == Projection::Standard;
        let distance_limits = projection::distance_limits(engine, camera);
        let mut parameters = [[0.0; 4]; PARAMETERS];
        parameters[0][3] = (0.5 * camera.field_of_view.get().to_radians()).tan() as f32;
        let half_height = if camera.lens_type.get_ref().as_str() == "Orthographic" {
            (0.5 * camera.view_height.get()) as f32
        } else {
            0.0
        };
        parameters[1][3] = half_height;
        let capacity = super::checked_capacity(settings.capacity.get()).ok()?;
        parameters[4] = rgba(settings.color_override.get());
        let appearance = settings.appearance.get_ref().as_str();
        parameters[5] = [
            settings.point_size.get() as f32,
            settings.fade.get() as f32,
            1.0, // Blur brightness. Only used on defocused output particles.
            seed(media.node_data().meta.uuid),
        ];
        // The first hook configuration's spare lane holds the raster stretch.
        // Zero selects the unchanged camera-facing path, even if a stretch was authored.
        if settings.orient_particle.get_ref().as_str() == "Along Velocity" {
            parameters[HOOK_OFFSET][3] = settings.particle_stretch.get().clamp(1.0, f64::from(f32::MAX)) as f32;
        }
        // Hook configuration W lanes are preserved when behavior instances are linked.
        parameters[COLOR_BOOST][3] = settings.color_boost.get() as f32;
        let mut raster_flags = if appearance == "Square" { SQUARE_FLAG } else { 0 };
        let blend = match settings.blend_mode.get_ref().as_str() {
            "Soft Additive" => {
                raster_flags |= SOFT_ADDITIVE_FLAG;
                ProcedureBlend::Screen
            }
            "Alpha" => ProcedureBlend::Alpha,
            _ => ProcedureBlend::AdditiveLight,
        };
        let mut focus_half_range = 0.0;
        let depth_of_field_enabled = engine
            .nodes
            .get(camera.focus_distance.id())
            .and_then(|focus| focus.node_data().parent)
            .and_then(|folder| engine.nodes.get(folder))
            .is_some_and(|folder| folder.node_data().effective_enabled);
        if depth_of_field_enabled {
            parameters[FOCUS_DISTANCE][3] = camera.focus_distance.get().min(f64::from(f32::MAX)) as f32;
            focus_half_range = (camera.focus_range.get() * 0.5).clamp(0.0, f64::from(f32::MAX)) as f32;
            parameters[MAX_BLUR][3] = camera.max_blur.get() as f32;
            parameters[5][2] = camera.blur_brightness.get().min(f64::from(f32::MAX)) as f32;
            raster_flags |= match camera.blur_style.get_ref().as_str() {
                "Fast" => 1,
                "Gaussian" => 2,
                "Bokeh" => 3,
                _ => 0,
            } << BLUR_STYLE_SHIFT;
        }

        let mut emitters = 0;
        let mut forces = 0;
        let mut patterns = Vec::new();
        let mut authored_flows = Vec::new();
        for id in super::scene_contents(engine, scene_id).ok()? {
            match engine.nodes.get(id)? {
                AppNode::ParticleEmitter(emitter) => {
                    write_object(
                        &mut parameters,
                        &mut emitters,
                        0,
                        emitter_data(emitter, emitter.node_data().effective_enabled),
                        None,
                    )?;
                }
                AppNode::ParticleOpticalEmitter(emitter) => {
                    let packed = emitter.pack(|input| flow_slot(&mut authored_flows, input));
                    parameters[OPTICAL_EMITTERS + emitters] = packed.extra[0];
                    write_object(&mut parameters, &mut emitters, 0, packed.data, None)?;
                }
                AppNode::ParticleEmitterGroup(group) => {
                    let (pattern, template) = group.slots();
                    let AppNode::ParticleGroupPattern(pattern) = engine.nodes.get(pattern?)? else {
                        return None;
                    };
                    let AppNode::ParticleEmitter(template) = engine.nodes.get(template?)? else {
                        return None;
                    };
                    let register = write_object(
                        &mut parameters,
                        &mut emitters,
                        0,
                        emitter_data(template, group.node_data().effective_enabled),
                        Some(pattern),
                    )?;
                    patterns.push((register, scene.pattern_animation.motion(pattern.node_data().meta.uuid)));
                }
                AppNode::ParticleDirectionalForce(force) if force.node_data().effective_enabled => {
                    write_object(
                        &mut parameters,
                        &mut forces,
                        1,
                        [
                            force_sphere(force.local_force.get(), force.position.get(), force.radius.get()),
                            axis(basis(force.rotation.get())[2], force.strength.get() as f32),
                            force_configuration(
                                force.target.get_ref().as_str(),
                                0,
                                force.local_force.get().then(|| {
                                    [
                                        force.weight_fade.get(),
                                        force.inside_factor.get(),
                                        force.outside_factor.get(),
                                    ]
                                }),
                                [0.0; 2],
                            ),
                        ],
                        None,
                    )?;
                }
                AppNode::ParticleVortex(force) if force.node_data().effective_enabled => {
                    write_object(
                        &mut parameters,
                        &mut forces,
                        1,
                        [
                            force_sphere(force.local_force.get(), force.position.get(), force.radius.get()),
                            axis(basis(force.rotation.get())[2], force.strength.get() as f32),
                            force_configuration(
                                force.target.get_ref().as_str(),
                                1,
                                force.local_force.get().then(|| {
                                    [
                                        force.weight_fade.get(),
                                        force.inside_factor.get(),
                                        force.outside_factor.get(),
                                    ]
                                }),
                                [0.0; 2],
                            ),
                        ],
                        None,
                    )?;
                }
                AppNode::ParticleFieldForce(force) if force.node_data().effective_enabled => {
                    write_object(&mut parameters, &mut forces, 1, force.gpu_parameters(), None)?;
                }
                AppNode::ParticleOpticalForce(force) => {
                    if let Some(packed) = force.pack(|input| flow_slot(&mut authored_flows, input)) {
                        parameters[OPTICAL_FORCES + 2 * forces..][..2].copy_from_slice(&packed.extra);
                        write_object(&mut parameters, &mut forces, 1, packed.data, None)?;
                    }
                }
                AppNode::ParticleForceGroup(group) if group.node_data().effective_enabled => {
                    let (pattern, template) = group.slots();
                    let AppNode::ParticleGroupPattern(pattern) = engine.nodes.get(pattern?)? else {
                        return None;
                    };
                    let AppNode::ParticleFieldForce(template) = engine.nodes.get(template?)? else {
                        return None;
                    };
                    let register = write_object(
                        &mut parameters,
                        &mut forces,
                        1,
                        template.gpu_parameters(),
                        Some(pattern),
                    )?;
                    patterns.push((register, scene.pattern_animation.motion(pattern.node_data().meta.uuid)));
                }
                _ => {}
            }
        }
        let enabled = |id| {
            engine
                .nodes
                .get(id)
                .is_some_and(|node| node.node_data().effective_enabled)
        };
        // The second hook configuration's W is also raster-only.
        parameters[SOFT_EDGE][3] = if enabled(settings.soft_edge.id()) {
            settings.soft_edge.get() as f32
        } else if appearance == "Soft Disc" {
            0.5
        } else {
            0.0
        };
        // Override and size enable bits, then two five-bit stop counts, then raster flags.
        let mut flags = raster_flags | u32::from(enabled(settings.color_override.id()));
        if let Some(id) = settings.size_over_life.current_id().filter(|id| enabled(*id))
            && let Some(curve) = curve_from_snapshot(tree.get_or_init(|| engine.process_tree_snapshot()), id)
        {
            flags |= 2;
            // Emitter identity Z/W are free, even in the block reserved for a
            // group pattern. Slot zero is the speed limit, then two 12-bit size
            // samples per float. Numeric integers are exact through 24 bits.
            for i in 0..SIZE_SAMPLES {
                let age = i as f64 / (SIZE_SAMPLES - 1) as f64;
                let value = curve.sample(age).filter(|value| value.is_finite()).unwrap_or(1.0);
                let packed = ((value.clamp(0.0, 1.0) * 4095.0).round() as u32) << (12 * (i % 2));
                let slot = 1 + i / 2;
                parameters[HEADER + 5 + EMITTER_BLOCK * (slot / 2)][2 + slot % 2] += packed as f32;
            }
        }
        parameters[HEADER + 5][2] = settings.gradient_max_speed.get().min(f32::MAX as f64) as f32;
        let gradients = [
            settings.color_over_life.current_id(),
            settings.color_over_speed.current_id(),
        ]
        .map(|id| {
            id.filter(|id| enabled(*id))
                .and_then(|id| gradient_from_snapshot(tree.get_or_init(|| engine.process_tree_snapshot()), id))
        });
        let [life_need, speed_need] = gradients.each_ref().map(|gradient| {
            gradient
                .as_ref()
                .map_or(0, |gradient| gradient.stops().len().div_ceil(2))
        });
        // Share unused space, keeping half the block available for each ramp
        // when they are both larger than their half.
        let half = GRADIENT_REGISTERS / 2;
        let life_registers = life_need.min(GRADIENT_REGISTERS - speed_need.min(half));
        let (life, speed) = parameters[GRADIENTS..OPTICAL_EMITTERS].split_at_mut(life_registers);
        for (index, (gradient, registers)) in gradients.into_iter().zip([life, speed]).enumerate() {
            if let Some(gradient) = gradient {
                flags |= write_gradient(&gradient, registers) << (2 + index * 5);
            }
        }
        let counts = emitters | (forces << 4) | ((capacity.div_ceil(SLOTS_PER_POOL) as usize) << 11);
        parameters[LOOK] = [counts as f32, capacity as f32, focus_half_range, flags as f32];
        let [red, green, blue, alpha] = rgba(camera.background_color.get());
        let background = LinearColor::from_straight(red, green, blue, alpha).ok()?;
        Some(Self {
            capacity,
            blend,
            background: (background != LinearColor::TRANSPARENT).then_some(background),
            paused: settings.paused.get(),
            reset_revision: settings.reset_revision,
            parameters: Arc::from(parameters),
            rig: camera::Rig::read(camera),
            motion: camera.orbit.motion(),
            raster: (!standard).then(|| projection::immersive(camera, projection, distance_limits)),
            distance_limits,
            behaviors: BehaviorScene::capture(engine, scene_id)?,
            pattern_clock: scene.pattern_animation.clock,
            patterns,
            authored_flows,
            flows: Vec::new(),
        })
    }

    pub(in crate::media) fn resolve_flows(
        &mut self,
        mut resolve: impl FnMut(NodeUuid) -> Result<Option<ChannelReference>, String>,
    ) -> Result<(), String> {
        self.flows.clear();
        for inputs in &self.authored_flows {
            self.flows.push(match resolve(inputs.motion)? {
                Some(motion) => Some(Inputs {
                    motion,
                    depth: inputs.depth.map(&mut resolve).transpose()?.flatten(),
                }),
                None => None,
            });
        }
        Ok(())
    }

    pub(in crate::media) fn pool_count(&self) -> usize {
        self.capacity.div_ceil(SLOTS_PER_POOL) as usize
    }

    pub(in crate::media) fn pool_blend(&self) -> BlendMode {
        match self.blend {
            ProcedureBlend::Alpha => BlendMode::Normal,
            ProcedureBlend::AdditiveLight => BlendMode::AdditiveLight,
            ProcedureBlend::Screen => BlendMode::Screen,
        }
    }

    #[cfg(browser_preview)]
    pub(in crate::media) fn held_operations(
        &self,
        linked: Option<&Linked>,
        clock: (f64, f64),
    ) -> Result<Vec<golden_video::plan::RenderOperation>, String> {
        let mut held = self.clone();
        held.paused = true;
        held.operations(linked, clock, [None; MAX_PROCEDURE_TEXTURES])
    }

    pub(in crate::media) fn operations(
        &self,
        linked: Option<&Linked>,
        (now, show): (f64, f64),
        textures: [Option<TextureId>; MAX_PROCEDURE_TEXTURES],
    ) -> Result<Vec<golden_video::plan::RenderOperation>, String> {
        static PROGRAM: OnceLock<Result<ProcedureProgram, String>> = OnceLock::new();
        let mut parameters = self.parameters.to_vec();
        for index in 0..MAX_EMITTERS {
            let slot = &mut parameters[OPTICAL_EMITTERS + index][0];
            if *slot > 0.0 && textures[*slot as usize - 1].is_none() {
                *slot = 0.0;
                parameters[HEADER + EMITTER_BLOCK * index][3] = 0.0;
            }
        }
        for index in 0..MAX_FORCES {
            let entry = &mut parameters[FORCE_OFFSET + FORCE_BLOCK * index + 2];
            if entry[1] == OPTICAL_FORCE_KIND && textures[entry[2] as usize - 1].is_none() {
                entry[2] = 0.0;
            }
        }
        for &(register, motion) in &self.patterns {
            let sample = self.pattern_clock.raster(motion, now, show);
            parameters[register + 1][3] = sample.fade as f32;
            let [count, _, start, _] = parameters[register + 2];
            // During the return, use the authored phase plus a decaying relative offset.
            let (base, rate) = if sample.fade < 0.0 {
                (start, sample.phase[0] as f32)
            } else {
                ((start + sample.phase[0] as f32).rem_euclid(1.0), sample.speed[0] as f32)
            };
            // Integer part is the member count, fractional part is half a turn of base phase.
            // Keep the shape sign and leave headroom so rounding never changes the count.
            let layout = count + (0.5 * base).copysign(count);
            parameters[register + 2] = [layout, rate, sample.initial_speed[0] as f32, sample.anchor as f32];
        }
        let motion = self.motion.rebased(now);
        let (phase, [pan, tilt]) = if motion.fade < 0.0 {
            ([0.0; 2], motion.phase)
        } else {
            (motion.phase, motion.speed)
        };
        let (eye, basis, distance) = self.rig.pose(phase);
        for (register, vector) in parameters.iter_mut().zip([eye, basis[0], basis[1], basis[2]]) {
            register[..3].copy_from_slice(&vector.map(|value| value as f32));
        }
        let motion_values = if let Some(raster) = self.raster {
            parameters[..4].copy_from_slice(&raster.view);
            raster.cylinder_eye
        } else {
            // The authored rig has no roll. Reconstruct its up vector from right and forward
            // and reuse those four lanes for Standard's optional depth bounds.
            parameters[1][1] = self.distance_limits[3];
            parameters[2][..3].copy_from_slice(&self.distance_limits[..3]);
            // The editor's negative width remains its raster override marker. In Standard
            // output, cameraUp.w holds the speed magnitude and a spare flag carries its sign.
            let [initial_pan, initial_tilt] = motion.initial_speed;
            parameters[2][3] = initial_pan.abs() as f32;
            parameters[3][3] = initial_tilt as f32;
            if initial_pan < 0.0 {
                parameters[LOOK][3] = (parameters[LOOK][3] as u32 | NEGATIVE_INITIAL_PAN) as f32;
            }
            [pan as f32, tilt as f32, distance as f32]
        };
        for (index, value) in [PAN_SPEED, TILT_SPEED, ORBIT_DISTANCE].into_iter().zip(motion_values) {
            parameters[index][3] = value;
        }
        parameters[ROUTES][ORBIT_ANCHOR] = (show + (motion.anchor - now)) as f32;
        parameters[ROUTES][ORBIT_FADE] = motion.fade as f32;
        let program = if let Some(linked) = linked {
            let hooks = self.behaviors.write(linked, &mut parameters[HOOK_OFFSET..ROUTES]);
            parameters[LOOK][3] = (parameters[LOOK][3] as u32 | (hooks << HOOK_COUNT_SHIFT)) as f32;
            &linked.program
        } else {
            PROGRAM
                .get_or_init(super::behavior::compiler::default_program)
                .as_ref()
                .map_err(Clone::clone)?
        };
        let parameters: Arc<[[f32; 4]]> = Arc::from(parameters);
        // Golden keys particle storage by the element layout, not the vertex count.
        // Draw the seam copy only on closed panoramas without disturbing that storage.
        let wrapping = self.raster.is_some_and(|raster| {
            let [eye, geometry, ..] = raster.view;
            eye[3] == -5.0 || (eye[3] == -2.0 && geometry[3] == std::f32::consts::PI)
        });
        let pools = self.pool_count() as u32;
        (0..pools)
            .map(|pool| {
                // Interleave scene-wide indices across pools, including the uneven final row.
                let slots = self.capacity / pools + u32::from(pool < self.capacity % pools);
                let layout = ProcedureLayout::new(slots + POOL_HEADER, PARTICLE_BYTES, if wrapping { 12 } else { 6 })
                    .ok_or("invalid particle GPU layout")?;
                let mut parameters = parameters.clone();
                if pools > 1 {
                    Arc::make_mut(&mut parameters)[LOOK][0] += (pool << 8) as f32;
                }
                let pass = Procedure::with_parameter_block(program.clone(), layout, parameters)
                    .ok_or("non-finite particle parameter or unsupported parameter block")?
                    .with_blend(self.blend)
                    .with_compute_textures(textures)
                    .with_transport(self.paused, self.reset_revision);
                Ok(golden_video::plan::RenderOperation::Procedure(pass))
            })
            .collect()
    }
}

#[cfg(test)]
#[path = "tests/gpu.rs"]
mod tests;
