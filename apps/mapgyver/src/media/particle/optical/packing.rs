use super::{EmitterNode, ForceNode, analysis::Inputs};
use crate::media::particle::gpu::{axis, basis, group, rgba, seed, vector};
use golden_core::node::{Node, NodeUuid};

pub(in crate::media::particle) const FORCE_KIND: f32 = 10.0;

pub(in crate::media::particle) struct Packed<const N: usize, const EXTRA: usize> {
    pub data: [[f32; 4]; N],
    pub extra: [[f32; 4]; EXTRA],
}

impl EmitterNode {
    pub(in crate::media::particle) fn pack(&self, slot: impl FnOnce(Inputs<NodeUuid>) -> f32) -> Packed<6, 1> {
        let active = self.node_data().effective_enabled && self.active.get() && self.rate.get() > 0.0;
        let (source, depth) = self
            .source()
            .filter(|_| active)
            .map_or((0.0, 0.0), |(inputs, depth)| (slot(inputs), depth));
        let [_, up, forward] = basis(self.rotation.get());
        let size = self.plane_size.get();
        Packed {
            data: [
                vector(
                    self.position.get(),
                    if source > 0.0 { self.rate.get() as f32 } else { 0.0 },
                ),
                axis(up, self.lifetime.get() as f32),
                axis(forward, 0.0),
                [
                    size.x as f32,
                    size.y as f32,
                    0.0,
                    group(self.group.get_ref().as_str()) + 32.0,
                ],
                rgba(self.birth_color.get()),
                [seed(self.node_data().meta.uuid), 1.0, 0.0, 0.0],
            ],
            extra: [[
                source,
                self.sensitivity.get() as f32,
                self.motion_strength.get() as f32,
                depth,
            ]],
        }
    }
}

impl ForceNode {
    pub(in crate::media::particle) fn pack(&self, slot: impl FnOnce(Inputs<NodeUuid>) -> f32) -> Option<Packed<3, 2>> {
        if !self.node_data().effective_enabled || self.motion_strength.get() == 0.0 {
            return None;
        }
        let (inputs, depth) = self.source()?;
        let source = slot(inputs);
        let [right, up, forward] = basis(self.rotation.get());
        let size = self.plane_size.get();
        let packed =
            group(self.target.get_ref().as_str()) as u32 | ((1023.0 * self.sensitivity.get()).round() as u32) << 4;
        let falloff = if self.local_force.get() {
            self.falloff.get() as f32
        } else {
            0.0
        };
        Some(Packed {
            data: [
                vector(self.position.get(), falloff),
                axis(right, self.motion_strength.get() as f32),
                [packed as f32, FORCE_KIND, source, depth],
            ],
            extra: [axis(up, size.x as f32), axis(forward, size.y as f32)],
        })
    }
}
