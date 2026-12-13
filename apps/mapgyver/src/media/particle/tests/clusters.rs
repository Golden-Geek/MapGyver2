use super::super::{LIGHT_REGISTERS, STUDIO_KEY};
use super::*;

fn candidates(grid: &LightGrid, point: [f32; 3]) -> u32 {
    let mut mask = u32::MAX;
    for axis in 0..3 {
        let bin = ((point[axis] - grid.origin[axis]).mul_add(grid.scale[axis], 1.0)).clamp(0.0, 15.0) as usize;
        let pair = grid.masks[3 * (bin / 2) + axis];
        let i = (bin % 2) * 2;
        mask &= pair[i] as u32 | ((pair[i + 1] as u32) << 16);
    }
    mask
}

fn rig(scene: usize) -> [Light; 32] {
    std::array::from_fn(|i| {
        let x = (i % 8) as f32 - 3.5;
        let y = (i / 8) as f32 - 1.5;
        let phase = (i as f32 * 0.7).sin();
        let kind = match scene {
            0 if i == 12 => Shape::Directional,
            1 => Shape::Spot,
            _ => Shape::Omni,
        };
        let direction = if scene == 1 {
            let angle = phase * 0.52;
            [angle.sin(), 0.0, angle.cos()]
        } else {
            [0., 0., 1.]
        };
        Light {
            shape: kind,
            position: [1.1 * x, 1.2 * y, 4.0 + 0.25 * phase],
            direction,
            cone: (17.0f32.to_radians()).cos(),
            range: [1.45, 3.0, 24.0][scene],
            color: [0.18 + 0.1 * phase, 0.12, 0.21 - 0.09 * phase],
            ..STUDIO_KEY
        }
    })
}

#[test]
fn particle_cluster_mask_preserves_global_and_high_bits_and_prunes_local_lights() {
    let lights = rig(0);
    assert!(LightGrid::build(&lights[..3]).is_none());
    assert!(LightGrid::build(&[STUDIO_KEY; 32]).is_none());
    let grid = LightGrid::build(&lights).unwrap();
    let far = candidates(&grid, [-1000., 0., 0.]);
    assert_eq!(far, 1 << 12);
    for (i, light) in lights.iter().enumerate() {
        let at_light = candidates(&grid, light.position);
        assert_ne!(at_light & (1 << i), 0);
        assert_ne!(at_light & (1 << 12), 0);
        assert!(at_light.count_ones() < 20);
    }
    let dense = LightGrid::build(&rig(2)).unwrap();
    assert_eq!(candidates(&dense, [0., 0., 5.]), u32::MAX);
}

#[test]
fn particle_cluster_bounds_cover_beams_and_spheres_at_range_and_cell_boundaries() {
    // Deterministic orientations spanning narrow and wide beams. The last
    // ring lies exactly on the cone, and all outer points are at full range.
    for scale in [0.1, 1., 10_000.] {
        let lights: [Light; 32] = std::array::from_fn(|i| {
            let a = 0.37 * i as f32;
            let b = 0.89 * i as f32;
            let theta = [0.5_f32, 4., 25., 45., 85.][i % 5].to_radians();
            Light {
                shape: if i % 7 == 0 { Shape::Omni } else { Shape::Spot },
                position: [scale * a.sin(), scale * b.cos(), scale * a.cos()],
                direction: [a.sin() * b.cos(), b.sin(), a.cos() * b.cos()],
                cone: theta.cos(),
                range: scale,
                ..STUDIO_KEY
            }
        });
        let grid = LightGrid::build(&lights).unwrap();
        for (i, light) in lights.iter().enumerate() {
            let [right, up, axis] = super::super::shadow_basis(light.direction);
            let half = if matches!(light.shape, Shape::Omni) {
                std::f32::consts::PI
            } else {
                light.cone.acos()
            };
            for ring in 0..=8 {
                let (s, c) = (half * ring as f32 / 8.).sin_cos();
                for j in 0..32 {
                    let (u, v) = (j as f32 * std::f32::consts::TAU / 32.).sin_cos();
                    for t in [0., 0.53, 1.] {
                        let p = std::array::from_fn(|k| {
                            light.position[k] + t * light.range * (c * axis[k] + s * (u * right[k] + v * up[k]))
                        });
                        assert_ne!(candidates(&grid, p) & (1 << i), 0, "missing light {i} at {p:?}");
                    }
                }
            }
        }
    }
}

fn registers(scene: usize) -> [[f32; 4]; 256] {
    let lights = rig(scene);
    let mut registers = [[0.; 4]; 256];
    registers[gpu::SOLID + 2][3] = lights.len() as f32;
    for (light, dst) in lights.iter().zip(registers[LIGHT_REGISTERS..].chunks_exact_mut(3)) {
        light.write(dst);
    }
    LightGrid::build(&lights).unwrap().write(&mut registers);
    registers
}

#[test]
fn particle_cluster_registers_are_finite_and_isolated_from_camera_and_material() {
    let regs = registers(0);
    assert_eq!(regs[158 - 2][3], -32.);
    assert_eq!(regs[162 - 2][3], 1.45);
    assert_eq!(regs[255][3], rig(0)[31].cone);
    assert!(regs.iter().flatten().all(|v| v.is_finite()));
    for (i, row) in regs.iter().enumerate() {
        let slot = i + 2;
        if !matches!(slot,57..=80|138..=139|158|162..=257) {
            assert_eq!(*row, [0.; 4], "unexpected change to register {slot}");
        }
    }
}

// Use the application's own packing code in the D3D11 comparison. The raw
// file contains three consecutive blocks of 256 little-endian float4s.
#[test]
#[ignore = "exports the native light fixture to MAPGYVER_TEST_LIGHTS"]
fn particle_export_light_registers() {
    let path = std::env::var_os("MAPGYVER_TEST_LIGHTS").unwrap();
    let bytes: Vec<u8> = (0..3)
        .flat_map(registers)
        .flatten()
        .flat_map(f32::to_le_bytes)
        .collect();
    std::fs::write(path, bytes).unwrap();
}
