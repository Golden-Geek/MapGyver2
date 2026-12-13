use super::{MemberPose, PatternLayer, PatternNoise, axis, pack_route};

#[test]
fn perlin_members_follow_seeded_continuous_paths_inside_both_volumes() {
    let box_noise = PatternNoise {
        half_extent: [2.0, 1.0, 0.5],
        angles: [0.0; 3],
        seed: 1985,
        sphere: false,
    };
    let sphere_noise = PatternNoise {
        half_extent: [2.0; 3],
        sphere: true,
        ..box_noise
    };
    assert_ne!(box_noise.sample(0.0, 0), box_noise.sample(0.0, 1));
    assert_ne!(box_noise.sample(0.0, 0), box_noise.sample(0.1, 0));
    assert_eq!(box_noise.sample(0.125, 0), box_noise.sample(1.125, 0));
    for member in 0..8 {
        for sample in 0..100 {
            let time = f64::from(sample) / 100.0;
            let point = box_noise.sample(time, member);
            assert!(
                point
                    .into_iter()
                    .zip(box_noise.half_extent)
                    .all(|(p, edge)| p.abs() <= edge)
            );
            let point = sphere_noise.sample(time, member);
            assert!(point.iter().map(|value| value * value).sum::<f32>() < 4.000_01);
            let next = sphere_noise.sample(time + 0.00001, member);
            assert!(point.into_iter().zip(next).all(|(a, b)| (a - b).abs() < 0.002));
        }
    }
}

#[test]
fn packed_particle_routes_round_trip_through_finite_float_lanes() {
    for routes in [[0, 1, 2, 3, 4, 5, 6, 7], [8, 8, 2, 11, 11, 11, 14, 14]] {
        let packed = routes
            .into_iter()
            .enumerate()
            .fold(0.0, |packed, (index, route)| pack_route(packed, index, route));
        assert!(packed.is_normal());
        let bits = packed.to_bits();
        assert_eq!((bits & 1) << 3, routes[0]);
        for (index, route) in routes.into_iter().enumerate().skip(1) {
            assert_eq!((bits >> (4 * index - 3)) & 15, route);
        }
    }
}

#[test]
fn circle_members_follow_the_tangent_with_the_shared_rotation_applied_afterward() {
    let layer = PatternLayer {
        right: [1.0, 0.0, 0.0],
        up: [0.0, 1.0, 0.0],
        size: 2.0,
        noise: None,
        count: 2.0,
        phase: 0.0,
        weight: 1.0,
        orient: true,
        blend: 0,
    };
    let check = |actual: [f32; 4], expected: [f32; 4]| {
        for (actual, expected) in actual.into_iter().zip(expected) {
            assert!((actual - expected).abs() < 1e-6);
        }
    };
    let mut poses = [MemberPose::default(); 2];
    layer.add_poses(0.0, &mut poses);
    check(axis(poses[0].offset, 1.0), [2.0, 0.0, 0.0, 1.0]);
    let mut forward = [0.0, 0.0, 1.0, 9.0];
    poses[0].rotate(&mut forward);
    check(forward, [0.0, 1.0, 0.0, 9.0]);
    let mut offset_forward = [1.0, 0.0, 0.0, 9.0];
    poses[0].rotate(&mut offset_forward);
    check(offset_forward, [-1.0, 0.0, 0.0, 9.0]);
    let mut later = [MemberPose::default(); 2];
    layer.add_poses(0.25, &mut later);
    check(axis(later[0].offset, 1.0), [0.0, 2.0, 0.0, 1.0]);
    let mut forward = [0.0, 0.0, 1.0, 9.0];
    later[0].rotate(&mut forward);
    check(forward, [-1.0, 0.0, 0.0, 9.0]);
}
