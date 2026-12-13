//! Bounded GPU history and matching, shared by every consumer of the same prepared inputs.
use golden_video::plan::{RenderOperation, RenderPass};
use golden_video::procedure::{MAX_PROCEDURE_TEXTURES, Procedure, ProcedureLayout, ProcedureProgram};
use golden_video::{Extent2D, PassId, TextureId};
use std::sync::{Arc, OnceLock};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(in crate::media) struct Inputs<T> {
    pub motion: T,
    pub depth: Option<T>,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(in crate::media) struct Key {
    pub inputs: Inputs<TextureId>,
    pub extent: Extent2D,
    pub depth_extent: Option<Extent2D>,
}

pub(in crate::media) fn pass(key: Key, output: TextureId) -> Result<RenderPass, String> {
    static PROGRAM: OnceLock<Result<ProcedureProgram, String>> = OnceLock::new();
    let program = PROGRAM
        .get_or_init(|| {
            #[cfg(native_d3d11)]
            return ProcedureProgram::from_d3d11_bytecode(
                include_bytes!(concat!(env!("OUT_DIR"), "/particle-optical-advance.dxbc")),
                include_bytes!(concat!(env!("OUT_DIR"), "/particle-optical-vertex.dxbc")),
                include_bytes!(concat!(env!("OUT_DIR"), "/particle-optical-pixel.dxbc")),
                None,
            );
            #[cfg(not(native_d3d11))]
            return ProcedureProgram::compile_wgsl(include_str!("analysis.wgsl"));
        })
        .as_ref()
        .map_err(Clone::clone)?;
    // Keep an approximately square search footprint in source pixels, including portrait inputs.
    let (w, h) = (key.extent.width(), key.extent.height());
    let longest = w.max(h);
    let width = ((u64::from(w) * 128 / u64::from(longest)) as u32).max(4);
    let height = ((u64::from(h) * 128 / u64::from(longest)) as u32).max(4);
    let analysis = Extent2D::new(width, height).expect("bounded optical-flow grid");
    let mut textures = [None; MAX_PROCEDURE_TEXTURES];
    textures[0] = Some(key.inputs.motion);
    textures[1] = key.inputs.depth;
    let layout = ProcedureLayout::new(width * height, 160, 6).expect("bounded optical-flow pool");
    let procedure = Procedure::with_parameter_block(
        program.clone(),
        layout,
        Arc::from([[u32::from(key.inputs.depth.is_some()) as f32, 0.0, 0.0, 0.0]]),
    )
    .ok_or("invalid optical-flow GPU procedure ABI")?
    .with_compute_textures(textures);
    Ok(RenderPass {
        id: PassId::new(output.get()).unwrap(),
        output,
        descriptor: crate::app::render_quality::Precision::High.target(analysis),
        operation: RenderOperation::Procedure(procedure),
    })
}
