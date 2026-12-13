//! Conservative world-space clusters shared by every camera and particle pool.
//! A light box overlaps a cell exactly when its three axis intervals overlap.
//! This stores 48 masks instead of materializing all 4096 intersections.

use super::{Light, MAX_ACTIVE_LIGHTS, ProcedureFrameParameters, Shape, TimeSnapshot, gpu};

const BINS: usize = 16;
const _: () = assert!(MAX_ACTIVE_LIGHTS == u32::BITS as usize);

#[derive(Debug)]
pub(super) struct LightGrid {
    origin: [f32; 3],
    scale: [f32; 3],
    // Each register holds two consecutive masks, split into exact, finite
    // low/high 16-bit integers. Each group of three registers covers X, Y, Z.
    masks: [[f32; 4]; BINS / 2 * 3],
}

#[derive(Clone, Copy)]
struct Bounds {
    lo: [f32; 3],
    hi: [f32; 3],
}

impl Bounds {
    fn local(light: &Light) -> Self {
        let r = light.range;
        let mut lo = light.position.map(|p| p - r);
        let mut hi = light.position.map(|p| p + r);
        if matches!(light.shape, Shape::Spot) {
            // Maximize each signed coordinate over the unit spherical cap.
            // Include the tip for axes pointing entirely away from the beam.
            let length = light.direction.iter().map(|x| x * x).sum::<f32>().sqrt();
            if length > 0.0 && length.is_finite() {
                let cos = (light.cone / length - 1.0e-5).clamp(0.0, 1.0);
                let sin = (1.0 - cos * cos).sqrt();
                let extent = |axis: f32| {
                    if axis >= cos {
                        1.0
                    } else {
                        (axis * cos + (1.0 - axis * axis).max(0.0).sqrt() * sin).max(0.0)
                    }
                };
                for i in 0..3 {
                    let d = light.direction[i] / length;
                    lo[i] = light.position[i] - r * extent(-d);
                    hi[i] = light.position[i] + r * extent(d);
                }
            }
        }
        // Round outward even at large coordinates. Slightly enlarge the cap
        // to cover normalization and range-test rounding on different GPUs.
        let pad = r * 1.0e-4;
        Self {
            lo: lo.map(|v| (v - pad).next_down()),
            hi: hi.map(|v| (v + pad).next_up()),
        }
    }
}

impl LightGrid {
    pub(super) fn build(lights: &[Light]) -> Option<Self> {
        // Small rigs already have coherent, short loops. Directional lights
        // cover every cell and do not count toward the clustering threshold.
        if lights.iter().filter(|l| !matches!(l.shape, Shape::Directional)).count() < 4 {
            return None;
        }
        let mut bounds = [None; MAX_ACTIVE_LIGHTS];
        let mut origin = [f32::INFINITY; 3];
        let mut end = [f32::NEG_INFINITY; 3];
        let mut global = 0u32;
        for (index, light) in lights.iter().enumerate() {
            if matches!(light.shape, Shape::Directional) {
                global |= 1 << index;
            } else {
                let b = Bounds::local(light);
                for axis in 0..3 {
                    origin[axis] = origin[axis].min(b.lo[axis]);
                    end[axis] = end[axis].max(b.hi[axis]);
                }
                bounds[index] = Some(b);
            }
        }
        // Reserve the first and last cells for surfaces outside the lights.
        let scale = std::array::from_fn(|i| (BINS as f32 - 2.001) / (end[i] - origin[i]).max(1.0e-5));
        if !origin.iter().chain(scale.iter()).all(|v| v.is_finite()) {
            return None;
        }
        let mut axes = [[global; BINS]; 3];
        for (index, bound) in bounds[..lights.len()].iter().enumerate() {
            let Some(b) = bound else { continue };
            for axis in 0..3 {
                let bin = |v: f32| (1.0 + (v - origin[axis]) * scale[axis]).clamp(0.0, 15.0);
                // Keep both neighbors on a cell boundary, including the case
                // where a GPU fuses the multiply-add and the CPU does not.
                let first = (bin(b.lo[axis]) - 1.0e-4) as usize;
                let last = (bin(b.hi[axis]) + 1.0e-4) as usize;
                for mask in &mut axes[axis][first..=last] {
                    *mask |= 1 << index;
                }
            }
        }
        let masks = std::array::from_fn(|i| {
            let axis = &axes[i % 3];
            let j = 2 * (i / 3);
            let (a, b) = (axis[j], axis[j + 1]);
            [
                (a & 65535) as f32,
                (a >> 16) as f32,
                (b & 65535) as f32,
                (b >> 16) as f32,
            ]
        });
        Some(Self { origin, scale, masks })
    }

    pub(super) fn write(&self, registers: &mut [[f32; 4]]) {
        gpu::write_light_grid(registers, self.origin, self.scale, &self.masks);
    }
}

impl ProcedureFrameParameters for LightGrid {
    fn apply(&self, _: TimeSnapshot, registers: &mut [[f32; 4]]) {
        self.write(registers);
    }

    fn retained_bytes(&self) -> usize {
        size_of::<Self>()
    }
}

#[cfg(test)]
#[path = "../tests/clusters.rs"]
mod tests;
