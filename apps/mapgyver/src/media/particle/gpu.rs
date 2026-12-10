//! Captures typed scene settings into the common particle shader ABI.
use super::super::MediaNode;
use super::behavior::{
    MAX_INPUTS, MAX_INSTANCES,
    compiler::{BehaviorScene, Linked},
};
use super::{MAX_EMITTERS, MAX_FORCES, TARGETS};
use crate::app::{AppEngine, AppNode};
use golden_core::node::{Node, NodeUuid};
use golden_core::parameter::Vec3;
use golden_video::procedure::{MAX_PROCEDURE_PARAMETERS, Procedure, ProcedureLayout, ProcedureProgram};
use std::sync::{Arc, OnceLock};

const HEADER: usize = 7;
const EMITTER_BLOCK: usize = 7;
const FORCE_BLOCK: usize = 3;
const FORCE_OFFSET: usize = HEADER + MAX_EMITTERS * EMITTER_BLOCK;
const HOOK_OFFSET: usize = FORCE_OFFSET + MAX_FORCES * FORCE_BLOCK;
const PARAMETERS: usize = HOOK_OFFSET + (1 + MAX_INPUTS) * MAX_INSTANCES;
pub(in crate::media) const PROGRAM_SOURCE: &str = if cfg!(native_d3d11) {
    include_str!("particles.hlsl")
} else {
    include_str!("particles.wgsl")
};
const POOL_HEADER: u32 = 1 + MAX_EMITTERS as u32;
const PARTICLE_BYTES: u32 = 64;
const _: () = assert!(PARAMETERS <= MAX_PROCEDURE_PARAMETERS);

#[derive(Clone, Debug)]
pub(in crate::media) struct Scene {
    capacity: u32,
    paused: bool,
    reset_revision: u64,
    parameters: Arc<[[f32; 4]]>,
    pub behaviors: BehaviorScene,
}

fn vector(Vec3 { x, y, z }: Vec3, w: f32) -> [f32; 4] {
    [x as f32, y as f32, z as f32, w]
}

fn axis([x, y, z]: [f32; 3], w: f32) -> [f32; 4] {
    [x, y, z, w]
}

fn seed(id: NodeUuid) -> f32 {
    let id = id.0.as_u128();
    (((id ^ (id >> 32) ^ (id >> 64) ^ (id >> 96)) & 0x007f_ffff) + 1) as f32
}

fn group(value: &str) -> f32 {
    TARGETS.iter().position(|name| *name == value).unwrap_or(0) as f32
}

/// Right, up and forward for local Euler degrees applied X, then Y, then Z.
/// The world is right-handed and local forward is -Z.
pub(super) fn basis(rotation: Vec3) -> [[f32; 3]; 3] {
    let (sx, cx) = rotation.x.to_radians().sin_cos();
    let (sy, cy) = rotation.y.to_radians().sin_cos();
    let (sz, cz) = rotation.z.to_radians().sin_cos();
    [
        [cy * cz, cy * sz, -sy],
        [sx * sy * cz - cx * sz, sx * sy * sz + cx * cz, sx * cy],
        [-cx * sy * cz - sx * sz, -cx * sy * sz + sx * cz, -cx * cy],
    ]
    .map(|v| v.map(|value| value as f32))
}

impl Scene {
    pub(in crate::media) fn capture(engine: &AppEngine, media: &MediaNode) -> Option<Self> {
        let scene_id = media.particle_scene_node()?;
        let AppNode::ParticleScene(scene) = engine.nodes.get(scene_id)? else {
            return None;
        };
        let AppNode::ParticleCamera(camera) = engine.nodes.get(scene.camera.current_id()?)? else {
            return None;
        };
        let mut parameters = [[0.0; 4]; PARAMETERS];
        let [right, up, forward] = basis(camera.rotation.get());
        parameters[0] = vector(
            camera.position.get(),
            (0.5 * camera.field_of_view.get().to_radians()).tan() as f32,
        );
        let half_height = if camera.projection.get_ref().as_str() == "Orthographic" {
            (0.5 * camera.view_height.get()) as f32
        } else {
            0.0
        };
        parameters[1] = axis(right, half_height);
        parameters[2] = axis(up, 0.0);
        parameters[3] = axis(forward, 0.0);
        let color = scene.color.get();
        parameters[4] = [color.r() as f32, color.g() as f32, color.b() as f32, color.a() as f32];
        let appearance = match scene.appearance.get_ref().as_str() {
            "Disc" => 1.0,
            "Square" => 2.0,
            _ => 0.0,
        };
        parameters[5] = [
            scene.point_size.get() as f32,
            scene.fade.get() as f32,
            appearance,
            seed(media.node_data().meta.uuid),
        ];

        let mut emitters = 0;
        let mut forces = 0;
        for id in crate::parameters::domain_children(engine, scene_id).ok()? {
            match engine.nodes.get(id)? {
                AppNode::ParticleEmitter(emitter) => {
                    if emitters == MAX_EMITTERS {
                        return None;
                    }
                    let start = HEADER + emitters * EMITTER_BLOCK;
                    let shape = emitter.shape.get_ref().as_str();
                    let [right, up, forward] = if shape == "Point" {
                        basis(Vec3::new(90.0, 0.0, 0.0))
                    } else {
                        basis(emitter.rotation.get())
                    };
                    let rate = if emitter.active.get() && emitter.node_data().effective_enabled {
                        emitter.rate.get() as f32
                    } else {
                        0.0
                    };
                    parameters[start] = vector(emitter.position.get(), rate);
                    parameters[start + 1] = axis(right, emitter.lifetime.get() as f32);
                    parameters[start + 2] = axis(up, emitter.speed.get() as f32);
                    parameters[start + 3] = axis(forward, emitter.spread.get().to_radians().cos() as f32);
                    let extent = if shape == "Box" {
                        emitter.extent.get()
                    } else {
                        Vec3::default()
                    };
                    parameters[start + 4] = vector(
                        Vec3::new(extent.x * 0.5, extent.y * 0.5, extent.z * 0.5),
                        group(emitter.group.get_ref().as_str()),
                    );
                    let tint = emitter.tint.get();
                    parameters[start + 5] = [tint.r() as f32, tint.g() as f32, tint.b() as f32, tint.a() as f32];
                    parameters[start + 6][0] = seed(emitter.node_data().meta.uuid);
                    emitters += 1;
                }
                AppNode::ParticleDirectionalForce(force) if force.node_data().effective_enabled => {
                    if forces == MAX_FORCES {
                        return None;
                    }
                    let start = FORCE_OFFSET + forces * FORCE_BLOCK;
                    parameters[start + 1] = axis(basis(force.rotation.get())[2], force.strength.get() as f32);
                    parameters[start + 2][0] = group(force.target.get_ref().as_str());
                    forces += 1;
                }
                AppNode::ParticleVortex(force) if force.node_data().effective_enabled => {
                    if forces == MAX_FORCES {
                        return None;
                    }
                    let start = FORCE_OFFSET + forces * FORCE_BLOCK;
                    parameters[start] = vector(force.position.get(), force.radius.get() as f32);
                    parameters[start + 1] = axis(basis(force.rotation.get())[2], force.strength.get() as f32);
                    parameters[start + 2] = [group(force.target.get_ref().as_str()), 1.0, 0.0, 0.0];
                    forces += 1;
                }
                _ => {}
            }
        }
        parameters[6] = [emitters as f32, forces as f32, 0.0, 0.0];
        Some(Self {
            capacity: super::checked_capacity(scene.capacity.get()).ok()?,
            paused: scene.paused.get(),
            reset_revision: scene.reset_revision,
            parameters: Arc::from(parameters),
            behaviors: BehaviorScene::capture(engine, scene_id)?,
        })
    }

    pub(in crate::media) fn operation(
        &self,
        linked: Option<&Linked>,
    ) -> Result<golden_video::plan::RenderOperation, String> {
        static PROGRAM: OnceLock<Result<ProcedureProgram, String>> = OnceLock::new();
        let (program, parameters) = if let Some(linked) = linked {
            let mut parameters = self.parameters.to_vec();
            parameters[6][2] = self.behaviors.write(linked, &mut parameters[HOOK_OFFSET..]);
            (&linked.program, Arc::from(parameters))
        } else {
            (
                PROGRAM
                    .get_or_init(super::behavior::compiler::default_program)
                    .as_ref()
                    .map_err(Clone::clone)?,
                self.parameters.clone(),
            )
        };
        let layout = ProcedureLayout::new(self.capacity + POOL_HEADER, PARTICLE_BYTES, 6)
            .ok_or("invalid particle GPU layout")?;
        let pass = Procedure::with_parameter_block(program.clone(), layout, parameters)
            .ok_or("non-finite particle parameter or unsupported parameter block")?
            .with_transport(self.paused, self.reset_revision);
        Ok(golden_video::plan::RenderOperation::Procedure(pass))
    }
}
