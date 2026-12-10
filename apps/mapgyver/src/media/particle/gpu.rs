//! Native particle draw using the host's structured compute and instanced raster pass.
use super::super::MediaNode;
use crate::app::{AppEngine, AppNode};
use golden_core::node::Node;
use golden_core::parameter::Vec3;
use golden_video::native::{PROCEDURE_PARAMETERS, Procedure, ProcedureLayout, ProcedureProgram};
use std::sync::OnceLock;

#[derive(Clone, Debug)]
pub(in crate::media) struct Scene {
    capacity: u32,
    parameters: [[f32; 4]; PROCEDURE_PARAMETERS],
}

impl Scene {
    pub(in crate::media) fn capture(engine: &AppEngine, media: &MediaNode) -> Option<Self> {
        let AppNode::ParticleScene(scene) = engine.nodes.get(media.particle_scene_node()?)? else {
            return None;
        };
        let AppNode::ParticleEmitter(emitter) = engine.nodes.get(scene.emitter.current_id()?)? else {
            return None;
        };
        let AppNode::ParticleCamera(camera) = engine.nodes.get(scene.camera.current_id()?)? else {
            return None;
        };
        let vector = |Vec3 { x, y, z }, w| [x as f32, y as f32, z as f32, w];
        let mut parameters = [[0.0; 4]; PROCEDURE_PARAMETERS];
        parameters[0] = vector(
            emitter.position.get(),
            if emitter.node_data().effective_enabled {
                emitter.rate.get() as f32
            } else {
                0.0
            },
        );
        parameters[1] = [
            emitter.lifetime.get() as f32,
            emitter.speed.get() as f32,
            emitter.spread.get().to_radians() as f32,
            scene.point_size.get() as f32,
        ];
        parameters[2] = vector(
            camera.position.get(),
            (0.5 * camera.field_of_view.get().to_radians()).tan() as f32,
        );
        let color = scene.color.get();
        parameters[3] = [color.r() as f32, color.g() as f32, color.b() as f32, color.a() as f32];
        Some(Self {
            capacity: scene.capacity.get() as u32,
            parameters,
        })
    }

    pub(in crate::media) fn operation(&self) -> Result<golden_video::plan::RenderOperation, String> {
        static PROGRAM: OnceLock<Result<ProcedureProgram, String>> = OnceLock::new();
        let program = PROGRAM
            .get_or_init(|| ProcedureProgram::compile_hlsl(include_str!("particles.hlsl")))
            .as_ref()
            .map_err(Clone::clone)?;
        let layout = ProcedureLayout::new(self.capacity, 32, 6).ok_or("invalid particle GPU layout")?;
        let pass = Procedure::new(program.clone(), layout, self.parameters).ok_or("non-finite particle parameter")?;
        Ok(golden_video::plan::RenderOperation::Procedure(pass))
    }
}
