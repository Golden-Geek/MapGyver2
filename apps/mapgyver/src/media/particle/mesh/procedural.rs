use super::{Geometry, Source};
use glam::{Vec2, Vec3};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

pub(super) fn generate(source: &Source, segments: usize, height: f32) -> Result<Vec<Geometry>, String> {
    let mesh = match *source {
        Source::Torus { inner, tube } => {
            let inner = f64::from_bits(inner) as f32;
            let tube = f64::from_bits(tube) as f32;
            let major = inner + tube;
            if !(major + tube).is_finite() {
                return Err("the torus dimensions exceed the supported coordinate range".into());
            }
            let rings = (0..segments).map(|row| {
                let angle = TAU * row as f32 / segments as f32;
                let (sin, cos) = angle.sin_cos();
                let direction = Vec3::new(cos, sin, 0.0);
                (direction * major, direction * tube, Vec3::Z * tube)
            });
            rings_to_mesh(rings, segments, true, 0.0)
        }
        Source::Pyramid | Source::Cone => lathe(&[(0.0, -0.5), (1.0, -0.5), (0.0, 0.5)], segments, PI / 4.0),
        Source::Egg => {
            let steps = segments / 2;
            let mut profile = Vec::with_capacity(steps + 1);
            profile.push((0.0, -1.0));
            for row in 1..steps {
                let angle = PI * row as f32 / steps as f32;
                let z = -angle.cos();
                profile.push((angle.sin() * (0.78 - 0.22 * z), z));
            }
            profile.push((0.0, 1.0));
            lathe(&profile, segments, 0.0)
        }
        Source::Teapot => {
            let mut parts = teapot(segments);
            for part in &mut parts {
                stretch(part, height);
            }
            return Ok(parts);
        }
        Source::Custom(_) => unreachable!("custom mesh uses the file importer"),
    };
    let mut mesh = mesh;
    stretch(&mut mesh, height);
    Ok(vec![mesh])
}

fn stretch(mesh: &mut Geometry, height: f32) {
    for point in &mut mesh.vertices {
        point.z *= height;
    }
}

fn rings_to_mesh(
    rings: impl Iterator<Item = (Vec3, Vec3, Vec3)>,
    segments: usize,
    closed: bool,
    phase: f32,
) -> Geometry {
    let mut mesh = Geometry::default();
    for (center, horizontal, vertical) in rings {
        for column in 0..segments {
            let angle = phase + TAU * column as f32 / segments as f32;
            let (sin, cos) = angle.sin_cos();
            mesh.vertices.push(center + horizontal * cos + vertical * sin);
        }
    }
    let rows = mesh.vertices.len() / segments;
    for row in 0..rows - usize::from(!closed) {
        for column in 0..segments {
            let next_row = (row + 1) % rows;
            let next_column = (column + 1) % segments;
            let a = (row * segments + column) as u32;
            let b = (row * segments + next_column) as u32;
            let c = (next_row * segments + column) as u32;
            let d = (next_row * segments + next_column) as u32;
            mesh.faces.extend([[a, b, c], [c, b, d]]);
        }
    }
    mesh
}

fn lathe(profile: &[(f32, f32)], segments: usize, phase: f32) -> Geometry {
    rings_to_mesh(
        profile
            .iter()
            .map(|&(radius, z)| (Vec3::Z * z, Vec3::X * radius, Vec3::Y * radius)),
        segments,
        false,
        phase,
    )
}

fn teapot(segments: usize) -> Vec<Geometry> {
    // Closed body and lid, with capped curved sweeps for the spout and handle.
    let body = lathe(
        &[
            (0.0, -0.53),
            (0.47, -0.53),
            (0.63, -0.47),
            (0.77, -0.31),
            (0.83, -0.10),
            (0.81, 0.10),
            (0.71, 0.31),
            (0.54, 0.42),
            (0.59, 0.44),
            (0.55, 0.50),
            (0.38, 0.58),
            (0.13, 0.61),
            (0.12, 0.67),
            (0.16, 0.70),
            (0.14, 0.77),
            (0.0, 0.80),
        ],
        segments,
        0.0,
    );
    let steps = segments / 2;
    let spout = sweep(steps, segments / 2, |t| {
        let x = 0.59 + 0.90 * t;
        let z = -0.25 + 0.27 * t + 0.45 * t * t;
        let tangent = Vec2::new(0.90, 0.27 + 0.90 * t);
        (Vec2::new(x, z), tangent, 0.22 - 0.13 * t)
    });
    let handle = sweep(steps, segments / 2, |t| {
        let angle = -1.25 + 2.50 * t;
        let x = -0.49 - 0.74 * angle.cos();
        let z = 0.04 + 0.43 * angle.sin();
        (
            Vec2::new(x, z),
            Vec2::new(0.74 * angle.sin(), 0.43 * angle.cos()),
            0.095,
        )
    });
    vec![body, spout, handle]
}

fn sweep(steps: usize, segments: usize, section: impl Fn(f32) -> (Vec2, Vec2, f32)) -> Geometry {
    let rings = (0..=steps + 2).map(|row| {
        let t = (row.saturating_sub(1).min(steps)) as f32 / steps as f32;
        let (center, tangent, radius) = section(t);
        let normal = Vec2::from_angle(FRAC_PI_2).rotate(tangent.normalize());
        let radius = if row == 0 || row == steps + 2 { 0.0 } else { radius };
        (
            Vec3::new(center.x, 0.0, center.y),
            Vec3::Y * radius,
            Vec3::new(normal.x, 0.0, normal.y) * radius,
        )
    });
    rings_to_mesh(rings, segments, false, 0.0)
}
