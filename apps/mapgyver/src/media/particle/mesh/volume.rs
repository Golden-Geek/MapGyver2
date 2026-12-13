//! Project closed meshes onto XY and sample vertical interior intervals by length.
use super::{Geometry, Sample, vertices_at};
use glam::{DVec2, DVec3, Vec3};
use std::collections::HashMap;

const RAYS: u32 = 65_536;
const MAX_TREE_VISITS: usize = 32_000_000;

struct Triangle {
    a: DVec3,
    ab: DVec3,
    ac: DVec3,
    low: DVec2,
    high: DVec2,
    inv_area: f64,
}

impl Triangle {
    fn new([a, b, c]: [DVec3; 3]) -> Option<Self> {
        let ab = b - a;
        let ac = c - a;
        let area = ab.truncate().perp_dot(ac.truncate());
        (area != 0.0).then(|| Self {
            a,
            ab,
            ac,
            low: a.min(b).min(c).truncate(),
            high: a.max(b).max(c).truncate(),
            inv_area: area.recip(),
        })
    }

    fn intersect(&self, xy: DVec2) -> Option<f64> {
        let delta = xy - self.a.truncate();
        let u = delta.perp_dot(self.ac.truncate()) * self.inv_area;
        let v = self.ab.truncate().perp_dot(delta) * self.inv_area;
        (u >= 0.0 && v >= 0.0 && u + v <= 1.0).then(|| self.a.z + u * self.ab.z + v * self.ac.z)
    }
}

struct Bounds {
    low: DVec2,
    high: DVec2,
}

enum Branch {
    Leaf(std::ops::Range<usize>),
    Split(Box<Bvh>, Box<Bvh>),
}

struct Bvh {
    bounds: Bounds,
    branch: Branch,
}

impl Bvh {
    fn build(triangles: &mut [Triangle], offset: usize) -> Self {
        let bounds = triangles.iter().fold(
            Bounds {
                low: DVec2::splat(f64::INFINITY),
                high: DVec2::splat(f64::NEG_INFINITY),
            },
            |bounds, triangle| Bounds {
                low: bounds.low.min(triangle.low),
                high: bounds.high.max(triangle.high),
            },
        );
        let branch = if triangles.len() <= 8 {
            Branch::Leaf(offset..offset + triangles.len())
        } else {
            let extent = bounds.high - bounds.low;
            let axis = usize::from(extent.y > extent.x);
            let half = triangles.len() / 2;
            triangles.select_nth_unstable_by(half, |a, b| (a.low + a.high)[axis].total_cmp(&(b.low + b.high)[axis]));
            let (left, right) = triangles.split_at_mut(half);
            Branch::Split(
                Box::new(Self::build(left, offset)),
                Box::new(Self::build(right, offset + half)),
            )
        };
        Self { bounds, branch }
    }

    fn intersections(&self, triangles: &[Triangle], xy: DVec2, out: &mut Vec<f64>, remaining: &mut usize) {
        let Some(next) = remaining.checked_sub(1) else { return };
        *remaining = next;
        if xy.cmplt(self.bounds.low).any() || xy.cmpgt(self.bounds.high).any() {
            return;
        }
        match &self.branch {
            Branch::Leaf(range) => out.extend(
                triangles[range.clone()]
                    .iter()
                    .filter_map(|triangle| triangle.intersect(xy)),
            ),
            Branch::Split(left, right) => {
                left.intersections(triangles, xy, out, remaining);
                right.intersections(triangles, xy, out, remaining);
            }
        }
    }
}

fn closed(geometry: &Geometry) -> bool {
    let mut adjacency = HashMap::<_, u32>::new();
    for edge in geometry.edges() {
        *adjacency.entry(edge).or_default() += 1;
    }
    !adjacency.is_empty() && adjacency.into_values().all(|count| count == 2)
}

fn fraction(seed: u32) -> f64 {
    let mut seed = seed;
    seed ^= seed >> 16;
    seed = seed.wrapping_mul(0x7feb352d);
    seed ^= seed >> 15;
    seed = seed.wrapping_mul(0x846ca68b);
    seed ^= seed >> 16;
    (f64::from(seed) + 0.5) / 4_294_967_296.0
}

pub(super) fn spans(parts: &[Geometry]) -> Result<Vec<Sample<2>>, String> {
    if parts.iter().any(|part| !closed(part)) {
        return Err("Volume emission requires a closed, watertight mesh".into());
    }
    let parts = parts
        .iter()
        .map(|part| {
            let mut triangles = part
                .faces
                .iter()
                .filter_map(|&face| Triangle::new(face.map(|index| vertices_at(&part.vertices, index).as_dvec3())))
                .collect::<Vec<_>>();
            let tree = Bvh::build(&mut triangles, 0);
            (triangles, tree)
        })
        .collect::<Vec<_>>();
    let lower = parts
        .iter()
        .fold(DVec2::splat(f64::INFINITY), |low, (_, tree)| low.min(tree.bounds.low));
    let upper = parts.iter().fold(DVec2::splat(f64::NEG_INFINITY), |high, (_, tree)| {
        high.max(tree.bounds.high)
    });
    if !(lower.is_finite() && upper.is_finite()) || lower.cmpge(upper).any() {
        return Err("the mesh encloses no volume".into());
    }
    let mut hits = Vec::new();
    let mut intervals = Vec::<(f64, f64)>::new();
    let mut samples = Vec::new();
    let mut remaining = MAX_TREE_VISITS;
    for ray in 0..RAYS {
        // Jitter one ray per stratum. Length-weighted spans cover concave solids,
        // and sampling an interval at birth gives continuous depth.
        let uv = (DVec2::new(f64::from(ray % 256), f64::from(ray / 256))
            + DVec2::new(fraction(2 * ray), fraction(2 * ray + 1)))
            / 256.0;
        let xy = lower + uv * (upper - lower);
        intervals.clear();
        for (triangles, tree) in &parts {
            hits.clear();
            tree.intersections(triangles, xy, &mut hits, &mut remaining);
            if remaining == 0 {
                return Err("the mesh is too complex for Volume emission".into());
            }
            if hits.len() % 2 != 0 {
                continue;
            }
            hits.sort_unstable_by(f64::total_cmp);
            intervals.extend(
                hits.chunks_exact(2)
                    .filter_map(|pair| (pair[1] > pair[0]).then(|| (pair[0], pair[1]))),
            );
        }
        // Procedural teapot components overlap. Merge their spans so the joints
        // retain the same birth density as the rest of the solid.
        intervals.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let mut union: Option<(f64, f64)> = None;
        let sample = |low: f64, high: f64| {
            let [x, y] = xy.as_vec2().to_array();
            ([Vec3::new(x, y, low as f32), Vec3::new(x, y, high as f32)], high - low)
        };
        for &(low, high) in &intervals {
            union = Some(match union {
                Some((start, end)) if low <= end => (start, high.max(end)),
                Some((start, end)) => {
                    samples.push(sample(start, end));
                    (low, high)
                }
                None => (low, high),
            });
        }
        if let Some((low, high)) = union {
            samples.push(sample(low, high));
        }
        if samples.len() > super::MAX_TRIANGLES {
            return Err("the mesh is too complex for Volume emission".into());
        }
    }
    if samples.is_empty() {
        return Err("the mesh encloses no sampleable volume".into());
    }
    Ok(samples)
}
