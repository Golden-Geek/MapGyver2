//! Captures typed scene settings into the common particle shader ABI.
use super::super::MediaNode;
use super::behavior::{
    MAX_INPUTS, MAX_INSTANCES,
    compiler::{BehaviorScene, Linked},
};
use super::{
    EmitterNode, camera,
    groups::animation::Clock as PatternClock,
    mesh,
    optical::{FORCE_KIND as OPTICAL_FORCE_KIND, analysis::Inputs},
    projection::{self, Projection},
    trajectory::Trajectory,
};
use super::{MAX_ACTIVE_FORCES, MAX_EMITTERS, TARGETS, force_slots};
use crate::app::{AppEngine, AppNode};
use crate::media::protocol::ChannelReference;
use crate::media::sequence::{
    animation::{Samples, read},
    preset_track::SampledSettings,
};
use golden_core::node::{
    Gradient, GradientInterpolation, Node, NodeId, NodeUuid, curve::curve_from_snapshot, gradient_from_snapshot,
};
use golden_core::parameter::{Color, ParamValue, Vec3};
use golden_core::process_ctx::ProcessTreeSnapshot;
use golden_time::TimeSnapshot;
use golden_video::{
    AlphaMode, ColorEncoding, Extent2D, LinearColor, PixelFormat, TextureDescriptor, TextureId,
    image::{ImageData, ImageStream},
    plan::{ExternalSource, ExternalTexture, RenderOperation},
    procedure::{
        MAX_PROCEDURE_PARAMETERS, MAX_PROCEDURE_TEXTURES, Procedure, ProcedureBlend, ProcedureFrameParameters,
        ProcedureLayout,
    },
};
use std::cell::OnceCell;
use std::sync::Arc;

const HEADER: usize = 7;
const EMITTER_BLOCK: usize = 6;
const INLINE_FORCES: usize = 8;
const FORCE_BLOCK: usize = 3;
const FORCE_OFFSET: usize = HEADER + MAX_EMITTERS * EMITTER_BLOCK;
const HOOK_OFFSET: usize = FORCE_OFFSET + INLINE_FORCES * FORCE_BLOCK;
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
const EXTENDED_FORCE_SHIFT: u32 = 8;
const SQUARE_FLAG: u32 = 1 << 12;
const BLUR_STYLE_SHIFT: u32 = 13;
const SOFT_ADDITIVE_FLAG: u32 = 1 << 15;
const HOOK_COUNT_SHIFT: u32 = 16;
const NEGATIVE_INITIAL_PAN: u32 = 1 << 20;
const CAMERA_FLARES: u32 = 1 << 21;
pub(super) const DEFOCUS_DEPTH: u32 = 1 << 22;
pub(super) const DEFOCUS_RESOLVE: u32 = 1 << 23;
const EMITTER_INPUTS: usize = GRADIENTS + GRADIENT_REGISTERS;
pub(super) const FORCE_EXTRAS: usize = EMITTER_INPUTS + MAX_EMITTERS;
const CAMERA_ROLL: usize = FORCE_EXTRAS + 2 * INLINE_FORCES;
const FOCUS_ANCHOR: usize = CAMERA_ROLL + 1;
pub(super) const SOLID: usize = FOCUS_ANCHOR + 1;
const PARAMETERS: usize = SOLID + super::solid::REGISTERS;
const FORCE_FADE_CURVE_FLAG: u32 = 1 << 15;
const FORCE_FADE_SAMPLES: usize = 24;
pub(in crate::media) const PROGRAM_SOURCE: &str = if cfg!(native_d3d11) {
    concat!(
        include_str!("particles.hlsl"),
        "\n",
        include_str!("solid.hlsl"),
        "\n",
        include_str!("box.hlsl"),
        "\n",
        include_str!("sphere.hlsl"),
        "\n",
        include_str!("volume.hlsl"),
        "\n",
        include_str!("defocus.hlsl")
    )
} else {
    concat!(
        include_str!("particles.wgsl"),
        "\n",
        include_str!("solid.wgsl"),
        "\n",
        include_str!("box.wgsl"),
        "\n",
        include_str!("sphere.wgsl"),
        "\n",
        include_str!("volume.wgsl"),
        "\n",
        include_str!("defocus.wgsl")
    )
};
const POOL_HEADER: u32 = 1 + MAX_EMITTERS as u32;
const PARTICLE_BYTES: u32 = 64;
const SLOTS_PER_POOL: u32 = 1_000_000;
pub(super) const MAX_SCENE_STORAGE_BYTES: u64 = {
    let capacity = super::MAX_CAPACITY as u32;
    let controls = capacity.div_ceil(SLOTS_PER_POOL) * POOL_HEADER;
    (capacity + controls) as u64 * PARTICLE_BYTES as u64
};
// Store pool metadata in the two free W lanes of the mesh rotation basis.
const POOL_COUNT: usize = SOLID + 4;
const POOL_INDEX: usize = SOLID + 5;
const _: () = assert!(PARAMETERS <= MAX_PROCEDURE_PARAMETERS);

// Each raster view has a private copy of the owner's uniforms. The compute
// stage needs forces here, while the solid fragment stage needs light masks.
pub(super) fn write_light_grid(
    parameters: &mut [[f32; 4]],
    origin: [f32; 3],
    scale: [f32; 3],
    masks: &[[f32; 4]; INLINE_FORCES * FORCE_BLOCK],
) {
    parameters[FORCE_OFFSET..HOOK_OFFSET].copy_from_slice(masks);
    parameters[FORCE_EXTRAS] = axis(origin, 0.0);
    parameters[FORCE_EXTRAS + 1] = axis(scale, 0.0);
    // A negative count selects the grid. Positive counts traverse all lights.
    parameters[SOLID + 2][3] = -parameters[SOLID + 2][3].abs();
}

pub(super) fn set_defocus_pass(parameters: &mut [[f32; 4]], flag: u32) {
    parameters[LOOK][3] = (parameters[LOOK][3] as u32 | flag) as f32;
}

pub(super) fn raster_orbit_radius(parameters: &[[f32; 4]]) -> f32 {
    let standard_output = parameters[0][3] >= 0.0 && parameters[2][3] >= 0.0;
    let moving = parameters[2][3] != 0.0
        || parameters[3][3] != 0.0
        || parameters[PAN_SPEED][3] != 0.0
        || parameters[TILT_SPEED][3] != 0.0;
    if standard_output && moving {
        parameters[ORBIT_DISTANCE][3]
    } else {
        0.0
    }
}

pub(super) fn write_camera_flares(parameters: &mut [[f32; 4]], flares: &[[[f32; 4]; 5]]) {
    parameters[LOOK][3] = (parameters[LOOK][3] as u32 | CAMERA_FLARES) as f32;
    // The camera never reads the emitter spawn settings. Preserve the final
    // register in each block, which still holds the size curve and speed range.
    parameters[HEADER + 5][1] = flares.len() as f32;
    for (emitter, flare) in parameters[HEADER..].chunks_exact_mut(EMITTER_BLOCK).zip(flares) {
        emitter[..5].copy_from_slice(flare);
    }
}
const _: () = assert!(MAX_EMITTERS == 8 && INLINE_FORCES == 8);
const _: () = assert!(MAX_EMITTERS + INLINE_FORCES <= MAX_PROCEDURE_TEXTURES);
const _: () = assert!(MAX_ACTIVE_FORCES < 64);
const _: () = assert!(1 + SIZE_SAMPLES.div_ceil(2) <= MAX_EMITTERS * 2);
const _: () = assert!(SLOTS_PER_POOL + POOL_HEADER <= ProcedureLayout::MAX_ELEMENTS);
const _: () = assert!((SLOTS_PER_POOL + POOL_HEADER) * PARTICLE_BYTES <= ProcedureLayout::MAX_BYTES);
const _: () = assert!((super::MAX_CAPACITY as u32).div_ceil(SLOTS_PER_POOL) <= 16);
const _: () = assert!(MAX_INSTANCES < 16);

#[derive(Clone, Debug)]
pub(in crate::media) struct Scene {
    capacity: u32,
    blend: ProcedureBlend,
    pub solid: Option<super::solid::Mesh>,
    pub background: Option<LinearColor>,
    paused: bool,
    reset_revision: u64,
    parameters: Arc<[[f32; 4]]>,
    rig: camera::Rig,
    motion: Trajectory<3>,
    raster: Option<projection::Immersive>,
    distance_limits: [f32; 4],
    pub behaviors: BehaviorScene,
    pattern_clock: PatternClock,
    pattern_stacks: Arc<[Vec<(PatternLayer, Trajectory<1>)>]>,
    pattern_placements: Vec<(usize, usize)>,
    oriented_members: Arc<[OrientedMembers]>,
    extended_forces: Vec<ForceTemplate>,
    authored_inputs: Vec<TextureInput<NodeUuid>>,
    pub inputs: Vec<Option<TextureInput<ChannelReference>>>,
}

#[derive(Clone, Debug)]
struct ForceTemplate {
    data: [[f32; 4]; FORCE_BLOCK],
    extra: [[f32; 4]; 2],
    group: Option<ForceMembers>,
}

#[derive(Clone, Copy, Debug)]
struct ForceMembers {
    stack: usize,
    count: usize,
    local: bool,
    oriented: bool,
}

#[derive(Clone, Copy, Debug)]
enum OrientedMembers {
    Emitters {
        first: usize,
        stack: usize,
        count: usize,
    },
    Forces {
        first: usize,
        members: ForceMembers,
    },
    ExtendedForces {
        first: usize,
        members: ForceMembers,
        center: [f32; 4],
        axis: [f32; 4],
    },
}

#[derive(Debug)]
struct OrientedFrame {
    stacks: Arc<[Vec<(PatternLayer, Trajectory<1>)>]>,
    placements: Arc<[OrientedMembers]>,
    clock: PatternClock,
    plan_clock: (f64, f64),
}

impl OrientedFrame {
    fn write(&self, parameters: &mut [[f32; 4]], show: f64) {
        let mut poses = [MemberPose::default(); super::groups::MAX_COUNT as usize];
        for &placement in self.placements.iter() {
            let (stack, count) = match placement {
                OrientedMembers::Emitters { stack, count, .. } => (stack, count),
                OrientedMembers::Forces { members, .. } | OrientedMembers::ExtendedForces { members, .. } => {
                    (members.stack, members.count)
                }
            };
            poses.fill(MemberPose::default());
            sample_pattern_poses(
                &self.stacks[stack],
                self.clock,
                self.plan_clock,
                show,
                &mut poses[..count],
            );
            match placement {
                OrientedMembers::Emitters { first, .. } => {
                    for (member, &pose) in poses[..count].iter().enumerate() {
                        let base = HEADER + EMITTER_BLOCK * (first + member);
                        pose.translate(&mut parameters[base]);
                        pose.rotate(&mut parameters[base + 1]);
                        pose.rotate(&mut parameters[base + 2]);
                    }
                }
                OrientedMembers::Forces { first, members } => {
                    for (member, &pose) in poses[..count].iter().enumerate() {
                        let base = FORCE_OFFSET + FORCE_BLOCK * (first + member);
                        if members.local {
                            pose.translate(&mut parameters[base]);
                        }
                        pose.rotate(&mut parameters[base + 1]);
                    }
                }
                OrientedMembers::ExtendedForces {
                    first,
                    members,
                    center,
                    axis,
                } => {
                    // Simulation owners can reuse the light registers. Solid views
                    // sample their own raster uniforms from the unmodified plan block.
                    let start = super::solid::LIGHT_REGISTERS + first * 2;
                    for (&pose, output) in poses[..count].iter().zip(parameters[start..].chunks_exact_mut(2)) {
                        output.copy_from_slice(&[center, axis]);
                        if members.local {
                            pose.translate(&mut output[0]);
                        }
                        if members.oriented {
                            pose.rotate(&mut output[1]);
                        }
                    }
                }
            }
        }
    }

    fn is_moving(&self) -> bool {
        self.placements.iter().any(|placement| {
            let stack = match *placement {
                OrientedMembers::Emitters { stack, .. } => stack,
                OrientedMembers::Forces { members, .. } | OrientedMembers::ExtendedForces { members, .. } => {
                    members.stack
                }
            };
            self.stacks[stack]
                .iter()
                .any(|&(_, motion)| is_pattern_moving(self.clock.raster(motion, self.plan_clock.0, self.plan_clock.1)))
        })
    }
}

impl ProcedureFrameParameters for OrientedFrame {
    fn apply(&self, time: TimeSnapshot, registers: &mut [[f32; 4]]) {
        self.write(registers, time.show_position().as_nanos() as f64 * 1.0e-9);
    }

    fn retained_bytes(&self) -> usize {
        size_of::<Self>()
            + size_of_val(self.placements.as_ref())
            + size_of_val(self.stacks.as_ref())
            + self
                .stacks
                .iter()
                .map(|stack| stack.capacity() * size_of::<(PatternLayer, Trajectory<1>)>())
                .sum::<usize>()
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct MemberPose {
    offset: [f32; 3],
    orientation: Option<[[f32; 3]; 3]>,
}

impl MemberPose {
    pub(super) fn translate(self, register: &mut [f32; 4]) {
        for (center, offset) in register.iter_mut().zip(self.offset) {
            *center += offset;
        }
    }

    pub(super) fn rotate(self, register: &mut [f32; 4]) {
        if let Some([right, up, forward]) = self.orientation {
            let [x, y, z, _] = *register;
            for axis in 0..3 {
                register[axis] = right[axis] * x + up[axis] * y + forward[axis] * z;
            }
        }
    }
}

impl ForceTemplate {
    fn with_fade_curve(data: [[f32; 4]; FORCE_BLOCK], tree: &ProcessTreeSnapshot, curve_id: Option<NodeId>) -> Self {
        let mut force = Self {
            data,
            extra: [[0.0; 4]; 2],
            group: None,
        };
        let target_fade = data[2][0] as u32;
        // Global forces have no fade amount. Zero radius uses the uniform outside weight.
        if (target_fade >> 4) & 1023 == 0 || data[0][3] == 0.0 {
            return force;
        }
        let Some(curve) = curve_id
            .filter(|&id| tree.node(id).is_some_and(|node| node.enabled))
            .and_then(|id| curve_from_snapshot(tree, id))
            .filter(|curve| !curve.keys().is_empty())
        else {
            return force;
        };
        force.data[2][0] = (target_fade | FORCE_FADE_CURVE_FLAG) as f32;
        // Built-in fields can reuse the optical basis registers. Each float
        // holds three exact 8-bit samples, shared by every member of a group.
        for (i, packed) in force.extra.iter_mut().flatten().enumerate() {
            let mut bits = 0;
            for byte in 0..3 {
                let progress = (3 * i + byte) as f64 / (FORCE_FADE_SAMPLES - 1) as f64;
                let value = curve
                    .sample(progress)
                    .filter(|value| value.is_finite())
                    .unwrap_or(progress * progress * (3.0 - 2.0 * progress));
                bits |= ((value.clamp(0.0, 1.0) * 255.0).round() as u32) << (8 * byte);
            }
            *packed = bits as f32;
        }
        force
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct PatternLayer {
    pub right: [f32; 3],
    pub up: [f32; 3],
    pub size: f32,
    pub noise: Option<PatternNoise>,
    pub count: f32,
    pub phase: f32,
    pub weight: f32,
    pub orient: bool,
    pub blend: i8,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct PatternNoise {
    pub half_extent: [f32; 3],
    pub angles: [f32; 3],
    pub seed: u32,
    pub sphere: bool,
}

fn pattern_random(mut seed: u32) -> f32 {
    seed ^= seed >> 16;
    seed = seed.wrapping_mul(0x7feb352d);
    seed ^= seed >> 15;
    seed = seed.wrapping_mul(0x846ca68b);
    seed ^= seed >> 16;
    (seed & 0x00ff_ffff) as f32 / 16_777_216.0
}

impl PatternNoise {
    fn sample(self, time: f64, member: usize) -> [f32; 3] {
        let time = time.rem_euclid(1.0) as f32;
        let mut point: [f32; 3] = std::array::from_fn(|axis| {
            let salt = self.seed + member as u32 * 31337 + axis as u32 * 2719;
            let cycle = (time + pattern_random(salt)).fract() * 8.0;
            let cell = cycle as u32;
            let t = cycle.fract();
            let gradient = |cell: u32| {
                if pattern_random(salt + 1 + (cell % 8) * 137) >= 0.5 {
                    1.0
                } else {
                    -1.0
                }
            };
            let fade = t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
            let a = t * gradient(cell);
            let b = (t - 1.0) * gradient(cell + 1);
            (2.0 * (a + (b - a) * fade)).clamp(-1.0, 1.0)
        });
        if self.sphere {
            let length = point.iter().map(|value| value * value).sum::<f32>().sqrt().max(1.0);
            point.iter_mut().for_each(|value| *value /= length);
        }
        std::array::from_fn(|axis| point[axis] * self.half_extent[axis])
    }
}

impl PatternLayer {
    fn registers(self, sample: Trajectory<1>) -> [[f32; 4]; 3] {
        let (phase, rate) = if sample.fade < 0.0 {
            (self.phase, sample.phase[0] as f32)
        } else {
            (
                (self.phase + sample.phase[0] as f32).rem_euclid(1.0),
                sample.speed[0] as f32,
            )
        };
        if let Some(noise) = self.noise {
            let layout = 64.0 + f32::from(u8::from(noise.sphere)) + 0.5 * phase;
            return [
                axis(noise.half_extent.map(|size| size * self.size), noise.seed as f32),
                axis(noise.angles, sample.fade as f32),
                [layout, rate, sample.initial_speed[0] as f32, sample.anchor as f32],
            ];
        }
        // Shape is the sign, the integer part is the member count, and the fraction is half a turn.
        let layout = self.count + (0.5 * phase).copysign(self.count);
        [
            axis(self.right, self.size),
            axis(self.up, sample.fade as f32),
            [layout, rate, sample.initial_speed[0] as f32, sample.anchor as f32],
        ]
    }

    fn add_poses(self, phase: f64, poses: &mut [MemberPose]) {
        let count = self.count.abs() as f64;
        let time = f64::from(self.phase) + phase;
        let size = f64::from(self.size);
        for (member, pose) in poses.iter_mut().enumerate() {
            let (right, up, forward) = if let Some(noise) = self.noise {
                let [x, y, z] = noise.sample(time, member);
                (size * f64::from(x), size * f64::from(y), size * f64::from(z))
            } else if self.count < 0.0 {
                let phase = (time + 0.5 * member as f64 / (count - 1.0)).rem_euclid(1.0);
                (size * (0.5 - (2.0 * phase - 1.0).abs()), 0.0, 0.0)
            } else {
                let angle = std::f64::consts::TAU * (time + member as f64 / count).rem_euclid(1.0);
                let (sin, cos) = angle.sin_cos();
                if self.orient {
                    let sign = self.size.signum();
                    let forward =
                        std::array::from_fn(|i| sign * (self.up[i] * cos as f32 - self.right[i] * sin as f32));
                    let up = cross(self.right, self.up);
                    pose.orientation = Some([cross(up, forward), up, forward]);
                }
                (size * cos, size * sin, 0.0)
            };
            let normal = self.noise.map_or([0.0; 3], |_| cross(self.right, self.up));
            for (axis, component) in pose.offset.iter_mut().enumerate() {
                *component += (right * f64::from(self.right[axis])
                    + up * f64::from(self.up[axis])
                    + forward * f64::from(normal[axis])) as f32;
            }
        }
    }
}

fn cross([ax, ay, az]: [f32; 3], [bx, by, bz]: [f32; 3]) -> [f32; 3] {
    [ay * bz - az * by, az * bx - ax * bz, ax * by - ay * bx]
}

pub(super) fn pattern_stack(
    engine: &AppEngine,
    snapshot: &ProcessTreeSnapshot,
    group: NodeId,
    members: usize,
    orientation: Option<NodeId>,
    animation: &super::groups::animation::Animation,
) -> Vec<(PatternLayer, Trajectory<1>)> {
    let mut remaining = 1.0;
    let mut layers = snapshot
        .child_ids_slice(group)
        .iter()
        .rev()
        .filter_map(|&id| {
            let node = engine.nodes.get(id)?;
            if !node.node_data().effective_enabled {
                return None;
            }
            let mut layer = match node {
                AppNode::ParticleGroupPattern(pattern) => pattern.gpu_layer(members),
                AppNode::ParticleGroupPatternLayer(pattern) => pattern.gpu_layer(members),
                _ => return None,
            };
            // A Mix layer attenuates the contribution of every earlier layer.
            let gain = remaining * layer.weight * if layer.blend < 0 { -1.0 } else { 1.0 };
            if layer.blend > 0 {
                remaining *= 1.0 - layer.weight;
            }
            layer.size *= gain;
            layer.orient = orientation == Some(id);
            (layer.size != 0.0).then(|| (layer, animation.motion(node.node_data().meta.uuid)))
        })
        .collect::<Vec<_>>();
    layers.reverse();
    layers
}

pub(super) fn sample_pattern_poses(
    stack: &[(PatternLayer, Trajectory<1>)],
    clock: PatternClock,
    (now, show): (f64, f64),
    render_show: f64,
    poses: &mut [MemberPose],
) {
    for &(layer, motion) in stack {
        layer.add_poses(clock.raster(motion, now, show).phase_at(render_show)[0], poses);
    }
}

pub(super) fn is_pattern_moving(motion: Trajectory<1>) -> bool {
    motion.speed[0] != 0.0 || motion.initial_speed[0] != 0.0 || motion.fade < 0.0
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::media) enum TextureInput<T> {
    Flow(Inputs<T>),
    Mask(T),
    Mesh(Arc<mesh::Request>),
}

#[derive(Clone, Copy)]
pub(in crate::media) struct ResolvedTexture {
    pub id: TextureId,
    pub entries: u32,
    pub half_extent: [f32; 3],
}

impl From<TextureId> for ResolvedTexture {
    fn from(id: TextureId) -> Self {
        Self {
            id,
            entries: 0,
            half_extent: [0.0; 3],
        }
    }
}

struct AuthoredInputs {
    slots: Vec<TextureInput<NodeUuid>>,
    limit: usize,
}

impl AuthoredInputs {
    fn slot(&mut self, input: TextureInput<NodeUuid>) -> f32 {
        if let Some(index) = self.slots.iter().position(|entry| *entry == input) {
            return (index + 1) as f32;
        }
        if self.slots.len() == self.limit {
            return 0.0;
        }
        self.slots.push(input);
        self.slots.len() as f32
    }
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

fn emitter_data(
    emitter: &EmitterNode,
    enabled: bool,
    values: &Samples,
    directory: Option<&std::path::Path>,
    slots: &mut AuthoredInputs,
    input: &mut [f32; 4],
) -> [[f32; 4]; EMITTER_BLOCK] {
    let shape = emitter.shape.get_ref().as_str();
    let [_, up, forward] = if matches!(shape, "Point" | "Omni") {
        basis(Vec3::new(90.0, 0.0, 0.0))
    } else {
        basis(read(values, &emitter.rotation))
    };
    let mut rate = if enabled && read(values, &emitter.active) {
        read(values, &emitter.rate) as f32
    } else {
        0.0
    };
    let (extent, surface) = match shape {
        "Box" => {
            let Vec3 { x, y, z } = read(values, &emitter.extent);
            (Vec3::new(x * 0.5, y * 0.5, z * 0.5), 0)
        }
        "Plane" => {
            let size = read(values, &emitter.plane_size);
            let mask = emitter.media_mask.get_ref().uuid;
            let masked = !mask.0.is_nil();
            if masked && rate > 0.0 {
                let channel = match emitter.mask_source.get_ref().as_str() {
                    "Alpha" => 1,
                    "Saturation" => 2,
                    "Red" => 3,
                    "Green" => 4,
                    "Blue" => 5,
                    _ => 0,
                };
                *input = [slots.slot(TextureInput::Mask(mask)), channel as f32, 0.0, 0.0];
            }
            (Vec3::new(size.x * 0.5, size.y * 0.5, 0.0), if masked { 3 } else { 0 })
        }
        "Torus" => (
            Vec3::new(
                read(values, &emitter.torus_inner_radius),
                read(values, &emitter.torus_tube_radius),
                0.0,
            ),
            1,
        ),
        "Mesh" => {
            if rate > 0.0 {
                if let Some(request) = mesh::Request::read(emitter, directory) {
                    let mode = request.mode();
                    *input = [slots.slot(TextureInput::Mesh(Arc::new(request))), mode, 0.0, 0.0];
                } else {
                    rate = 0.0;
                }
            }
            (
                Vec3::new(read(values, &emitter.mesh_scale).min(f64::from(f32::MAX)), 0.0, 0.0),
                4,
            )
        }
        _ => (Vec3::default(), 0),
    };
    if matches!(surface, 3 | 4) && input[0] == 0.0 {
        rate = 0.0;
    }
    let tint = read(values, &emitter.birth_color);
    [
        vector(read(values, &emitter.position), rate),
        axis(up, read(values, &emitter.lifetime) as f32),
        axis(forward, read(values, &emitter.speed) as f32),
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
                read(values, &emitter.spread).to_radians().cos() as f32
            },
            0.0,
            0.0,
        ],
    ]
}

/// Store group and force kind in their low nibbles. The global flag and three
/// normalized 10-bit weights fit without growing the shared GPU block.
pub(super) fn force_configuration(
    target: &str,
    kind: u32,
    weighting: Option<[f64; 3]>,
    field_settings: [f32; 2],
) -> [f32; 4] {
    let target = group(target) as u32;
    let Some([fade_percent, inside, outside]) = weighting else {
        return [
            (target | (1 << 14)) as f32,
            kind as f32,
            field_settings[0],
            field_settings[1],
        ];
    };
    use super::forces::quantize_weight;
    [
        (target | (quantize_weight(fade_percent / 100.0) << 4)) as f32,
        (kind | (quantize_weight(inside) << 4) | (quantize_weight(outside) << 14)) as f32,
        field_settings[0],
        field_settings[1],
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

/// A group occupies at least two slots, so its second block can hold its pattern reference.
fn write_object<const BLOCK: usize>(
    parameters: &mut [[f32; 4]; PARAMETERS],
    slots: &mut usize,
    category: usize,
    data: [[f32; 4]; BLOCK],
    members: Option<usize>,
) -> Option<usize> {
    let count = members.unwrap_or(1);
    let (offset, limit) = if category == 0 {
        (HEADER, MAX_EMITTERS)
    } else {
        (FORCE_OFFSET, INLINE_FORCES)
    };
    if *slots + count > limit || members.is_some() && count < 2 {
        return None;
    }
    let start = offset + *slots * BLOCK;
    parameters[start..start + BLOCK].copy_from_slice(&data);
    let route = *slots as u32 | if members.is_some() { 8 } else { 0 };
    for slot in *slots..*slots + count {
        let packed = &mut parameters[ROUTES][category];
        *packed = pack_route(*packed, slot, route);
    }
    *slots += count;
    Some(start + BLOCK)
}

fn focus_anchor(tree: &ProcessTreeSnapshot, scene: NodeId, camera: &super::CameraNode) -> Option<Vec3> {
    match camera.focus_anchor.get_ref().as_str() {
        "Target" => Some(camera.target_position.get()),
        "Element" => {
            let id = tree.node_id_by_uuid(camera.focus_element.get_ref().uuid)?;
            let element = tree.node(id)?;
            let in_scene = std::iter::successors(element.parent, |&parent| tree.node(parent)?.parent)
                .any(|parent| parent == scene);
            if !in_scene || !super::FOCUS_ELEMENT_TYPES.contains(&element.node_type.as_str()) {
                return None;
            }
            let positioning = tree.find_child_by_decl_id(id, "positioning")?;
            let position = tree.find_child_by_decl_id(positioning, "positioning/position")?;
            let ParamValue::Vec3(x, y, z) = tree.node(position)?.param_value.as_ref()? else {
                return None;
            };
            Some(Vec3::new(*x, *y, *z))
        }
        _ => None,
    }
}

impl Scene {
    pub(in crate::media) fn capture(
        engine: &AppEngine,
        media: &MediaNode,
        tree: &OnceCell<Arc<ProcessTreeSnapshot>>,
        sampled: &SampledSettings,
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
        let snapshot = tree.get_or_init(|| engine.process_tree_snapshot());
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
        let solid_mode = settings.render_mode.get_ref().as_str() == "Solid Mesh";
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
        let blend = match if solid_mode {
            "Alpha"
        } else {
            settings.blend_mode.get_ref().as_str()
        } {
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
            let limit = f64::from(f32::MAX);
            parameters[FOCUS_DISTANCE][3] = camera.focus_distance.get().clamp(-limit, limit) as f32;
            if let Some(position) = focus_anchor(snapshot, scene_id, camera) {
                let [x, y, z] = [position.x, position.y, position.z].map(|v| v.clamp(-1.0e15, 1.0e15) as f32);
                parameters[FOCUS_ANCHOR] = [x, y, z, 1.0];
            }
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
        let mut force_templates = Vec::new();
        let mut pattern_stacks = Vec::new();
        let mut pattern_placements = Vec::new();
        let mut oriented_members = Vec::new();
        let directory = engine.project_directory();
        let selection = force_slots::select(snapshot, scene_id, |_| {}, |_, _| {});
        let extended = selection.count > INLINE_FORCES;
        let active_forces = selection.ids;
        let mut authored_inputs = AuthoredInputs {
            slots: Vec::new(),
            limit: MAX_PROCEDURE_TEXTURES - usize::from(extended),
        };
        for id in super::scene_contents(engine, scene_id).ok()? {
            match engine.nodes.get(id)? {
                AppNode::ParticleEmitter(emitter) => {
                    let data = emitter_data(
                        emitter,
                        sampled.effective_enabled(engine, emitter.as_ref()),
                        &sampled.values,
                        directory,
                        &mut authored_inputs,
                        &mut parameters[EMITTER_INPUTS + emitters],
                    );
                    write_object(&mut parameters, &mut emitters, 0, data, None)?;
                }
                AppNode::ParticleOpticalEmitter(emitter) => {
                    let packed = emitter.pack(|input| authored_inputs.slot(TextureInput::Flow(input)));
                    parameters[EMITTER_INPUTS + emitters] = packed.extra[0];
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
                    let mut input = [0.0; 4];
                    let mut data = emitter_data(
                        template,
                        sampled.effective_enabled(engine, group.as_ref()),
                        &sampled.values,
                        directory,
                        &mut authored_inputs,
                        &mut input,
                    );
                    let members = pattern.members();
                    let orientation = super::groups::orientation_pattern(snapshot, id, |_| {});
                    let stack = pattern_stacks.len();
                    pattern_stacks.push(pattern_stack(
                        engine,
                        snapshot,
                        id,
                        members,
                        orientation,
                        &scene.pattern_animation,
                    ));
                    if orientation.is_some() {
                        let [_, up, forward] = basis(read(&sampled.values, &template.rotation));
                        data[1][..3].copy_from_slice(&up);
                        data[2][..3].copy_from_slice(&forward);
                        let first = emitters;
                        for member in 0..members {
                            let mut data = data;
                            data[5][0] += (member * 104729) as f32;
                            parameters[EMITTER_INPUTS + emitters] = input;
                            write_object(&mut parameters, &mut emitters, 0, data, None)?;
                        }
                        oriented_members.push(OrientedMembers::Emitters {
                            first,
                            stack,
                            count: members,
                        });
                    } else {
                        parameters[EMITTER_INPUTS + emitters] = input;
                        let register = write_object(&mut parameters, &mut emitters, 0, data, Some(members))?;
                        pattern_placements.push((register, stack));
                    }
                }
                AppNode::ParticleDirectionalForce(force) if active_forces.contains(&id) => {
                    force_templates.push(ForceTemplate::with_fade_curve(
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
                        snapshot,
                        force.fade_curve.current_id(),
                    ));
                }
                AppNode::ParticleVortex(force) if active_forces.contains(&id) => {
                    force_templates.push(ForceTemplate::with_fade_curve(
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
                                [force.inward_pull.get() as f32 / 100.0, 0.0],
                            ),
                        ],
                        snapshot,
                        force.fade_curve.current_id(),
                    ));
                }
                AppNode::ParticleFieldForce(force) if active_forces.contains(&id) => {
                    force_templates.push(ForceTemplate::with_fade_curve(
                        force.gpu_parameters(),
                        snapshot,
                        force.fade_curve_id(),
                    ));
                }
                AppNode::ParticleOpticalForce(force) if active_forces.contains(&id) => {
                    if let Some(packed) = force.pack(|input| authored_inputs.slot(TextureInput::Flow(input))) {
                        force_templates.push(ForceTemplate {
                            data: packed.data,
                            extra: packed.extra,
                            group: None,
                        });
                    }
                }
                AppNode::ParticleForceGroup(group) if active_forces.contains(&id) => {
                    let AppNode::ParticleGroupPattern(pattern) = engine.nodes.get(group.pattern_id()?)? else {
                        return None;
                    };
                    let members = pattern.members();
                    let orientation = super::groups::orientation_pattern(snapshot, id, |_| {});
                    let mut stack = None;
                    for child in snapshot
                        .child_ids_slice(id)
                        .iter()
                        .filter(|id| active_forces.contains(id))
                    {
                        let AppNode::ParticleFieldForce(force) = engine.nodes.get(*child)? else {
                            return None;
                        };
                        let mut template =
                            ForceTemplate::with_fade_curve(force.gpu_parameters(), snapshot, force.fade_curve_id());
                        let local = force.is_local();
                        let oriented = orientation.is_some() && force.uses_rotation();
                        if local || oriented {
                            let stack = *stack.get_or_insert_with(|| {
                                let index = pattern_stacks.len();
                                pattern_stacks.push(pattern_stack(
                                    engine,
                                    snapshot,
                                    id,
                                    members,
                                    orientation,
                                    &scene.pattern_animation,
                                ));
                                index
                            });
                            template.group = Some(ForceMembers {
                                stack,
                                count: members,
                                local,
                                oriented,
                            });
                        } else {
                            // Global instances evaluate the same field at every member.
                            template.data[1][3] = (f64::from(template.data[1][3]) * members as f64)
                                .clamp(-f64::from(f32::MAX), f64::from(f32::MAX))
                                as f32;
                        }
                        force_templates.push(template);
                    }
                }
                _ => {}
            }
        }
        let enabled = |id| {
            engine
                .nodes
                .get(id)
                .is_some_and(|node| sampled.effective_enabled(engine, node))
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
        let (life, speed) = parameters[GRADIENTS..EMITTER_INPUTS].split_at_mut(life_registers);
        for (index, (gradient, registers)) in gradients.into_iter().zip([life, speed]).enumerate() {
            if let Some(gradient) = gradient {
                flags |= write_gradient(&gradient, registers) << (2 + index * 5);
            }
        }
        let mut inline_count = 0;
        if !extended {
            for force in force_templates.drain(..) {
                if let Some(members) = force.group.filter(|members| members.oriented) {
                    let first = inline_count;
                    for _ in 0..members.count {
                        let extra = FORCE_EXTRAS + 2 * inline_count;
                        write_object(&mut parameters, &mut inline_count, 1, force.data, None)?;
                        parameters[extra..][..2].copy_from_slice(&force.extra);
                    }
                    oriented_members.push(OrientedMembers::Forces { first, members });
                    continue;
                }
                let extra = FORCE_EXTRAS + 2 * inline_count;
                let register = write_object(
                    &mut parameters,
                    &mut inline_count,
                    1,
                    force.data,
                    force.group.map(|members| members.count),
                )?;
                if let Some(members) = force.group {
                    pattern_placements.push((register, members.stack));
                }
                parameters[extra..][..2].copy_from_slice(&force.extra);
            }
        }
        let counts = emitters | (inline_count << 4);
        parameters[LOOK] = [counts as f32, capacity as f32, focus_half_range, flags as f32];
        parameters[CAMERA_ROLL][0] = ((camera.roll.get() / 360.0) % 1.0) as f32;
        let [red, green, blue, alpha] = rgba(camera.background_color.get());
        let background = LinearColor::from_straight(red, green, blue, alpha).ok()?;
        let solid = solid_mode.then(|| {
            // Birth alpha lives in the pool and can predate an emitter or hook edit.
            // Only a live override can prove all stored colors opaque without readback.
            let opaque = enabled(settings.color_override.id())
                && parameters[4][3] >= 1.0
                && settings.fade.get() == 0.0
                && life_need == 0
                && speed_need == 0
                && distance_limits[1] == 0.0
                && distance_limits[3] == 0.0;
            super::solid::Mesh::capture(
                settings,
                engine,
                snapshot,
                scene_id,
                &scene.pattern_animation,
                opaque,
                parameters[MAX_BLUR][3] > 0.0,
                &mut parameters[SOLID..],
            )
        });
        Some(Self {
            capacity,
            blend,
            solid,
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
            pattern_stacks: pattern_stacks.into(),
            pattern_placements,
            oriented_members: oriented_members.into(),
            extended_forces: force_templates,
            authored_inputs: authored_inputs.slots,
            inputs: Vec::new(),
        })
    }

    pub(in crate::media) fn resolve_inputs(
        &mut self,
        mut resolve: impl FnMut(NodeUuid) -> Result<Option<ChannelReference>, String>,
    ) -> Result<(), String> {
        self.inputs.clear();
        for input in &self.authored_inputs {
            self.inputs.push(match input {
                TextureInput::Flow(inputs) => match resolve(inputs.motion)? {
                    Some(motion) => Some(TextureInput::Flow(Inputs {
                        motion,
                        depth: inputs.depth.map(&mut resolve).transpose()?.flatten(),
                    })),
                    None => None,
                },
                TextureInput::Mask(mask) => resolve(*mask)?.map(TextureInput::Mask),
                TextureInput::Mesh(request) => Some(TextureInput::Mesh(request.clone())),
            });
        }
        Ok(())
    }

    pub(in crate::media) fn pool_count(&self) -> usize {
        self.capacity.div_ceil(SLOTS_PER_POOL) as usize
    }

    pub(in crate::media) fn wraps_panorama(&self) -> bool {
        self.raster.is_some_and(|raster| {
            let [eye, geometry, ..] = raster.view;
            eye[3] == -5.0 || (eye[3] == -2.0 && geometry[3] == std::f32::consts::PI)
        })
    }

    pub(in crate::media) fn has_defocus(&self, room_face: bool) -> bool {
        let room_owner = self.raster.is_some_and(|raster| raster.view[0][3] == -6.0);
        (!room_owner || room_face) && self.solid.as_ref().is_some_and(|mesh| mesh.has_defocus())
    }

    pub(in crate::media) fn needs_data_texture(&self) -> bool {
        !self.extended_forces.is_empty()
            || self
                .pattern_placements
                .iter()
                .any(|&(_, stack)| self.pattern_stacks[stack].len() > 1)
    }

    fn member_poses(&self, stack: usize, count: usize, now: f64, show: f64) -> Vec<MemberPose> {
        let mut poses = vec![MemberPose::default(); count];
        sample_pattern_poses(
            &self.pattern_stacks[stack],
            self.pattern_clock,
            (now, show),
            show,
            &mut poses,
        );
        poses
    }

    /// Pack static centers directly. Moving members receive frame-local transforms
    /// in the owner's uniforms so particles can share one sample per force.
    fn append_extended_forces(
        &self,
        table: &mut Vec<[f32; 4]>,
        textures: &[Option<ResolvedTexture>; MAX_PROCEDURE_TEXTURES],
        now: f64,
        show: f64,
        placements: &mut Vec<OrientedMembers>,
    ) -> (usize, u32) {
        let start = table.len();
        let mut offsets = vec![None; self.pattern_stacks.len()];
        for force in &self.extended_forces {
            let mut data = force.data;
            disable_unresolved_flow(&mut data[2], textures);
            if let Some(members) = force.group {
                if self.pattern_stacks[members.stack]
                    .iter()
                    .any(|&(_, motion)| is_pattern_moving(self.pattern_clock.raster(motion, now, show)))
                {
                    let first = (table.len() - start) / 5;
                    placements.push(OrientedMembers::ExtendedForces {
                        first,
                        members,
                        center: data[0],
                        axis: data[1],
                    });
                    // Negative kind data selects the frame's position and axis overrides.
                    data[2][1] = -data[2][1] - 1.0;
                    for _ in 0..members.count {
                        table.extend(data);
                        table.extend(force.extra);
                    }
                    continue;
                }
                let poses = offsets[members.stack]
                    .get_or_insert_with(|| self.member_poses(members.stack, members.count, now, show));
                for &pose in poses.iter() {
                    let mut member = data;
                    if members.local {
                        pose.translate(&mut member[0]);
                    }
                    if members.oriented {
                        pose.rotate(&mut member[1]);
                    }
                    table.extend(member);
                    table.extend(force.extra);
                }
            } else {
                table.extend(data);
                table.extend(force.extra);
            }
        }
        (start, ((table.len() - start) / 5) as u32)
    }

    pub(in crate::media) fn operations(
        &self,
        linked: &Linked,
        (now, show): (f64, f64),
        mut textures: [Option<ResolvedTexture>; MAX_PROCEDURE_TEXTURES],
        pattern_texture: Option<TextureId>,
    ) -> Result<(Vec<RenderOperation>, Option<ExternalTexture>), String> {
        let mut parameters = self.parameters.to_vec();
        let mut placements = self.oriented_members.to_vec();
        for index in 0..MAX_EMITTERS {
            let base = HEADER + EMITTER_BLOCK * index;
            let config = &mut parameters[EMITTER_INPUTS + index];
            if config[0] > 0.0 {
                if let Some(texture) = textures[config[0] as usize - 1] {
                    if texture.entries > 0 {
                        config[2] = texture.entries as f32;
                        let scale = f64::from(parameters[base + 3][0]);
                        parameters[base + 3][..3].copy_from_slice(
                            &texture
                                .half_extent
                                .map(|extent| (f64::from(extent) * scale).min(f64::from(f32::MAX)) as f32),
                        );
                    }
                } else {
                    config[0] = 0.0;
                    parameters[base][3] = 0.0;
                }
            }
        }
        let inline_count = (parameters[LOOK][0] as usize >> 4) & 15;
        for index in 0..inline_count {
            let entry = &mut parameters[FORCE_OFFSET + FORCE_BLOCK * index + 2];
            disable_unresolved_flow(entry, &textures);
        }
        let mut table = Vec::new();
        let mut pattern_registers = vec![None; self.pattern_stacks.len()];
        for &(register, stack) in &self.pattern_placements {
            let pattern = pattern_registers[stack].get_or_insert_with(|| {
                let sample = |&(layer, motion): &(PatternLayer, Trajectory<1>)| {
                    layer.registers(self.pattern_clock.raster(motion, now, show))
                };
                match self.pattern_stacks[stack].as_slice() {
                    [] => [[0.0; 4]; 3],
                    [layer] => sample(layer),
                    layers => {
                        let first = table.len();
                        table.extend(layers.iter().flat_map(sample));
                        [[0.0; 4], [0.0; 4], [0.0, first as f32, layers.len() as f32, 0.0]]
                    }
                }
            });
            parameters[register..register + 3].copy_from_slice(pattern);
        }
        if !self.extended_forces.is_empty() {
            let (start, count) = self.append_extended_forces(&mut table, &textures, now, show, &mut placements);
            parameters[CAMERA_ROLL][3] = start as f32;
            parameters[LOOK][0] += (count << EXTENDED_FORCE_SHIFT) as f32;
        }
        let frame = OrientedFrame {
            stacks: self.pattern_stacks.clone(),
            placements: placements.into(),
            clock: self.pattern_clock,
            plan_clock: (now, show),
        };
        let frame = if frame.is_moving() {
            Some(Arc::new(frame))
        } else {
            frame.write(&mut parameters, show);
            None
        };
        let pattern_source = if table.is_empty() {
            None
        } else {
            let id = pattern_texture.ok_or("Missing particle data texture")?;
            let input = &mut textures[MAX_PROCEDURE_TEXTURES - 1];
            if input.is_some() {
                return Err("Particle data texture overlaps an authored input".into());
            }
            *input = Some(id.into());
            Some(pattern_image(id, table)?)
        };
        let motion = self.motion.rebased(now);
        let (phase, [pan, tilt, roll]) = if motion.fade < 0.0 {
            ([0.0; 3], motion.phase)
        } else {
            (motion.phase, motion.speed)
        };
        let [pan_phase, tilt_phase, roll_phase] = phase;
        let (eye, basis, distance) = self.rig.pose([pan_phase, tilt_phase]);
        for (register, vector) in parameters.iter_mut().zip([eye, basis[0], basis[1], basis[2]]) {
            register[..3].copy_from_slice(&vector.map(|value| value as f32));
        }
        let motion_values = if let Some(raster) = self.raster {
            parameters[..4].copy_from_slice(&raster.view);
            raster.cylinder_eye
        } else {
            // The shaders reconstruct the unrolled up vector from right and forward.
            // These four lanes hold Standard's optional depth bounds.
            parameters[1][1] = self.distance_limits[3];
            parameters[2][..3].copy_from_slice(&self.distance_limits[..3]);
            // The editor's negative width remains its raster override marker. In Standard
            // output, cameraUp.w holds the speed magnitude and a spare flag carries its sign.
            let [initial_pan, initial_tilt, initial_roll] = motion.initial_speed;
            parameters[CAMERA_ROLL][0] += roll_phase as f32;
            parameters[CAMERA_ROLL][1] = roll as f32;
            parameters[CAMERA_ROLL][2] = initial_roll as f32;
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
        let hooks = self.behaviors.write(linked, &mut parameters[HOOK_OFFSET..ROUTES]);
        parameters[LOOK][3] = (parameters[LOOK][3] as u32 | (hooks << HOOK_COUNT_SHIFT)) as f32;
        let pools = self.pool_count() as u32;
        parameters[POOL_COUNT][3] = pools as f32;
        let parameters: Arc<[[f32; 4]]> = Arc::from(parameters);
        let program = match self.solid.as_ref().map(|mesh| mesh.geometry) {
            Some(super::solid::Geometry::Sphere) => &linked.sphere,
            Some(super::solid::Geometry::Cube) => &linked.cube,
            Some(super::solid::Geometry::Triangles) => &linked.program,
            None => &linked.sprites,
        };
        let operations = (0..pools)
            .map(|pool| {
                // Interleave scene-wide indices across pools, including the uneven final row.
                let slots = self.capacity / pools + u32::from(pool < self.capacity % pools);
                let layout = ProcedureLayout::new(slots + POOL_HEADER, PARTICLE_BYTES, 3)
                    .ok_or("invalid particle GPU layout")?;
                let mut parameters = parameters.clone();
                if pool > 0 {
                    Arc::make_mut(&mut parameters)[POOL_INDEX][3] = pool as f32;
                }
                let pass = Procedure::with_parameter_block(program.clone(), layout, parameters)
                    .ok_or("non-finite particle parameter or unsupported parameter block")?
                    .with_blend(self.blend)
                    .with_compute_textures(textures.map(|texture| texture.map(|texture| texture.id)))
                    .with_transport(self.paused, self.reset_revision)
                    .without_raster();
                let pass = if let Some(frame) = &frame {
                    pass.with_frame_parameters(frame.clone())
                } else {
                    pass
                };
                Ok(golden_video::plan::RenderOperation::Procedure(pass))
            })
            .collect::<Result<Vec<_>, String>>()?;
        Ok((operations, pattern_source))
    }
}

fn disable_unresolved_flow(entry: &mut [f32; 4], textures: &[Option<ResolvedTexture>; MAX_PROCEDURE_TEXTURES]) {
    if entry[1] == OPTICAL_FORCE_KIND {
        let source = entry[2] as usize;
        if source == 0 || textures[source - 1].is_none() {
            entry[2] = 0.0;
        }
    }
}

fn pattern_image(id: TextureId, mut table: Vec<[f32; 4]>) -> Result<ExternalTexture, String> {
    const WIDTH: usize = 256; // The particle shaders use the same row stride.
    let rows = table.len().div_ceil(WIDTH);
    let extent = Extent2D::new(WIDTH as u32, rows as u32).map_err(|error| error.to_string())?;
    let descriptor = TextureDescriptor {
        extent,
        format: PixelFormat::Rgba32Float,
        color_encoding: ColorEncoding::Linear,
        alpha_mode: AlphaMode::Opaque,
    };
    table.resize(rows * WIDTH, [0.0; 4]);
    let pixels = table.into_iter().flatten().flat_map(f32::to_le_bytes).collect();
    let image = ImageData::new(descriptor, pixels).map_err(|error| error.to_string())?;
    let stream = ImageStream::new(descriptor);
    stream.publish(Some(image))?;
    Ok(ExternalTexture {
        id,
        descriptor,
        source: Some(ExternalSource::Frames(stream)),
    })
}
#[cfg(test)]
#[path = "tests/gpu.rs"]
mod tests;
