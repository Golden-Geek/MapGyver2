//! Select blocks by their own projected spacing. A guard band and a lower
//! release threshold keep the selection stable as the camera turns.
use super::*;

struct View<'a> {
    a: &'a [f32; 28],
    scale: V,
    max_scale: f32,
}
impl View<'_> {
    fn score(&self, n: &Cell, spacing: f32, resident: bool) -> Option<f32> {
        let a = self.a;
        let half = n.side * 0.5;
        let guard = if resident { 1.15 } else { 1.06 };
        let [x, y, z]: V =
            std::array::from_fn(|i| a[i + 12] + n.center[0] * a[i] + n.center[1] * a[i + 4] + n.center[2] * a[i + 8]);
        // Project the transformed cube onto each clipping plane. All three
        // basis vectors matter for rotated and non-uniformly scaled scenes.
        let support = |nx: f32, ny: f32, nz: f32| {
            let dot = |j: usize| (a[j] * nx + a[j + 1] * ny + a[j + 2] * nz).abs();
            half * (dot(0) + dot(4) + dot(8)) + a[27] * (nx * nx + ny * ny + nz * nz).sqrt()
        };
        let depth = -z;
        let rz = support(0., 0., 1.);
        let aspect = a[21] / a[22];
        let h = a[17] * guard;
        if a[16] < 2. {
            if depth + rz < a[19] || depth - rz > a[20] {
                return None;
            }
            if a[16] == 1. {
                let height = a[18] * 0.5 * guard;
                if x.abs() > height * aspect + support(1., 0., 0.) || y.abs() > height + support(0., 1., 0.) {
                    return None;
                }
            } else {
                for sign in [-1., 1.] {
                    if sign * x > depth * h * aspect + support(sign, 0., h * aspect)
                        || sign * y > depth * h + support(0., sign, h)
                    {
                        return None;
                    }
                }
            }
        }
        // Distance to the closest point of this box is independent of yaw.
        // Using just the Z offset caused resolution changes during a pan.
        let mut squared = 0.;
        for j in 0..3 {
            let k = j * 4;
            let distance = (a[k] * x + a[k + 1] * y + a[k + 2] * z).abs() / self.scale[j].max(1e-8);
            squared += (distance - half * self.scale[j]).max(0.).powi(2);
        }
        let closest = squared.sqrt();
        if a[16] >= 2. {
            let radius = half * 1.733 * self.max_scale + a[27];
            if closest - a[27] > a[20] || (x * x + y * y + z * z).sqrt() + radius < a[19] {
                return None;
            }
            if a[16] == 3. && depth + radius < 0. {
                return None;
            }
        }
        let span = if a[16] == 1. {
            a[18]
        } else {
            2. * a[17] * closest.max(a[19]).max(half * self.max_scale * 0.45).max(0.00001)
        };
        Some(spacing * self.max_scale * a[22] / span / 2f32.powi(n.depth as i32))
    }
}
impl Cloud {
    pub(super) fn select(&mut self, a: &[f32; 28]) -> Result<Vec<(usize, usize)>> {
        let budget = (a[24] as usize).min(a[23] as usize);
        let scale: V = std::array::from_fn(|i| (a[i * 4].powi(2) + a[i * 4 + 1].powi(2) + a[i * 4 + 2].powi(2)).sqrt());
        let view = View {
            a,
            scale,
            max_scale: scale.into_iter().fold(0., f32::max),
        };
        let resident = |id: usize, prev: &[(usize, usize)]| prev.binary_search_by_key(&id, |x| x.0).is_ok();
        let mut queue = BinaryHeap::new();
        if let Some(score) = view.score(&self.nodes[0], self.spacing, true) {
            queue.push((score.to_bits(), 0usize))
        }
        let mut candidates = Vec::new();
        let mut total = 0;
        let mut bytes = 0;
        // Keep extra candidates for a fair split at the last level. Bound the
        // worst-case reads independently of depth or the number of proxy records.
        while let Some((score, id)) = queue.pop() {
            self.expand(id)?;
            let n = &self.nodes[id];
            let error = f32::from_bits(score);
            if n.count > 0 {
                if bytes + n.count * self.stride > 156 << 20 {
                    break;
                }
                bytes += n.count * self.stride;
                total += n.count;
                candidates.push((id, n.count, error));
                if total >= budget * 2 || candidates.len() >= 1600 {
                    break;
                }
            }
            if n.count == 0 || error > a[25] * 0.8 {
                for &child in &n.children {
                    let keep = resident(child, &self.selection);
                    if n.count != 0 && error < a[25] * if keep { 0.8 } else { 1. } {
                        continue;
                    }
                    if let Some(score) = view.score(&self.nodes[child], self.spacing, keep) {
                        queue.push(((score * if keep { 1.12 } else { 1. }).to_bits(), child));
                    }
                }
            }
        }
        // Allocate a nonzero share across competing visible cells. Saturate
        // high-error nodes first, redistributing their excess to the others.
        let mut selected = Vec::with_capacity(candidates.len());
        let min_score = candidates.last().map_or(1., |v| v.2.max(1e-6));
        let weight = |s: f32| ((s / min_score).clamp(1., 16.) * 4.).round() as usize;
        let mut mass: usize = candidates.iter().map(|&(_, count, s)| count * weight(s)).sum();
        let mut remaining = budget;
        for (id, count, score) in candidates {
            let w = weight(score);
            let take = if total <= budget {
                count
            } else {
                (((remaining as u64) * (count * w) as u64 / mass.max(1) as u64) as usize)
                    .max(1)
                    .min(count)
                    .min(remaining)
            };
            mass -= count * w;
            remaining -= take;
            if take > 0 {
                selected.push((id, take))
            }
        }
        selected.sort_unstable();
        Ok(selected)
    }
}
