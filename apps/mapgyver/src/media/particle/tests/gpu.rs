use super::pack_route;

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
