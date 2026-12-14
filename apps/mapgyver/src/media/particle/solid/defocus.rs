use super::*;
use golden_video::LinearColor;

pub(super) struct Defocus {
    pub(super) extent: Extent2D,
    pub(super) targets: [TextureId; 2],
}

#[derive(Debug)]
enum Frame {
    Depth,
    Resolve(LinearColor),
}

impl ProcedureFrameParameters for Frame {
    fn apply(&self, _: TimeSnapshot, registers: &mut [[f32; 4]]) {
        match *self {
            Self::Depth => gpu::set_defocus_pass(registers, gpu::DEFOCUS_DEPTH),
            Self::Resolve(background) => {
                gpu::set_defocus_pass(registers, gpu::DEFOCUS_RESOLVE);
                registers[gpu::FORCE_EXTRAS + 5] = background.components();
            }
        }
    }

    fn retained_bytes(&self) -> usize {
        size_of::<Self>()
    }
}

impl Defocus {
    pub(super) fn append(
        self,
        passes: &mut Vec<RenderPass>,
        sharp: ProcedureRaster,
        pools: &[TextureId],
        parameters: RasterParameters,
        (vertices, mode): (u32, ProcedureRasterMode),
        background: LinearColor,
    ) -> ProcedureRaster {
        let mut textures = [None; MAX_PROCEDURE_TEXTURES];
        let depth = ProcedureRaster::with_mode(pools, parameters.clone(), vertices, textures, mode)
            .expect("bounded solid depth draw")
            .with_frame_parameters(Arc::new(Frame::Depth));
        let descriptor = crate::app::render_quality::Precision::High.target(self.extent);
        for (output, draw) in self.targets.into_iter().zip([sharp, depth]) {
            passes.push(RenderPass {
                id: PassId::new(output.get()).unwrap(),
                output,
                descriptor,
                operation: RenderOperation::ProcedureRaster(draw),
            });
        }
        textures[1] = Some(self.targets[0]);
        textures[2] = Some(self.targets[1]);
        ProcedureRaster::fullscreen(pools[0], parameters, textures)
            .with_frame_parameters(Arc::new(Frame::Resolve(background)))
    }
}
