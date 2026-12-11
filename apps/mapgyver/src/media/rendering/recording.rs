use super::ChannelRenderer;
use crate::{app::render_quality::Precision, media::particle};
use golden_video::{
    Extent2D, OutputId, PassId, TextureId,
    plan::{BlendMode, PlanOutput, RenderPass, RenderPlan},
    runtime::{LatePolicy, PlanActivation, RequestId},
};

impl ChannelRenderer {
    /// Keep the simulation allocations alive while retiring the rejected take's full-size
    /// predecessor. No recording frame is delivered from this temporary 1×1 output.
    pub(crate) fn hold_recording_particles(
        &mut self,
        output: OutputId,
        extent: Extent2D,
    ) -> Result<Option<RequestId>, String> {
        let Some(desired) = &self.desired else { return Ok(None) };
        let time = self.read_time().map_err(|error| error.to_string())?;
        let clock = (particle::camera::now(), time.show_position().as_nanos() as f64 * 1.0e-9);
        let descriptor = Precision::High.target(extent);
        let mut plan = RenderPlan::default();
        for channel in &desired.capture.channels {
            let Some(scene) = &channel.particle else { continue };
            let Some(entry) = self.entries.get(&channel.reference) else {
                continue;
            };
            if entry.particle_pools.is_empty() {
                continue;
            }
            let linked = self
                .particles
                .as_ref()
                .and_then(|worker| worker.active(channel.reference));
            let operations = scene.held_operations(linked, clock)?;
            plan.passes.extend(
                entry
                    .particle_pools
                    .iter()
                    .zip(operations)
                    .map(|(&output, operation)| RenderPass {
                        id: PassId::new(output.get()).unwrap(),
                        output,
                        descriptor,
                        operation,
                    }),
            );
        }
        if plan.passes.is_empty() {
            return Ok(None);
        }
        let target = TextureId::new(1).unwrap(); // Reserved preview-pass namespace.
        let operation = particle::composite_pools(plan.passes.iter().map(|pass| pass.output), BlendMode::Normal, None);
        plan.passes.push(RenderPass {
            id: PassId::new(target.get()).unwrap(),
            output: target,
            descriptor,
            operation,
        });
        plan.outputs.push(PlanOutput {
            id: output,
            source: target,
        });
        self.runtime
            .submit_plan(
                self.snapshot().project,
                plan,
                PlanActivation::NextFrame(time.epoch()),
                LatePolicy::Activate,
            )
            .map(Some)
            .map_err(|error| error.to_string())
    }
}
