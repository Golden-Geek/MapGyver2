//! Reference poses for the spatial binding. Distances are metres, angles are
//! right-handed degrees with Y up, and times are seconds. Matrices act on columns.
use glam::{DMat4, DVec3};

const TOLERANCE: f64 = 1e-5;

#[test]
fn rotating_parent_carries_child_on_an_arc() {
    let child = DVec3::new(2., 0., 0.);
    let root = DMat4::from_translation(DVec3::new(10., 0., 0.));
    let at = |seconds: f64| {
        let parent = root * DMat4::from_rotation_y((180. * seconds).to_radians());
        (parent * DMat4::from_translation(child)).transform_point3(DVec3::ZERO)
    };
    for (time, expected) in [(0., [12., 0., 0.]), (0.5, [10., 0., -2.]), (1., [8., 0., 0.])] {
        assert!(at(time).abs_diff_eq(expected.into(), TOLERANCE));
    }
    let chord = at(0.).lerp(at(1.), 0.5);
    assert!(chord.abs_diff_eq(DVec3::new(10., 0., 0.), TOLERANCE));
    assert!((at(0.5).distance(chord) - 2.).abs() < TOLERANCE);
}

#[test]
fn hinged_panel_keeps_its_pin_in_the_parent_frame() {
    // Two-metre panel centred on its local origin. Its left edge is the hinge.
    let pivot = DVec3::NEG_X;
    let pin = DVec3::new(3., 1., 4.);
    let parent = DMat4::from_translation(DVec3::new(8., 0., 1.)) * DMat4::from_rotation_y(-90_f64.to_radians());
    for (degrees, tip) in [
        (0_f64, [5., 1., 4.]),
        (90., [3., 1., 2.]),
        (180., [1., 1., 4.]),
        (-90., [3., 1., 6.]),
    ] {
        let local = DMat4::from_translation(pin)
            * DMat4::from_rotation_y(degrees.to_radians())
            * DMat4::from_translation(-pivot);
        assert!(local.transform_point3(pivot).abs_diff_eq(pin, TOLERANCE));
        assert!(local.transform_point3(DVec3::X).abs_diff_eq(tip.into(), TOLERANCE));
        let world_pin = (parent * local).transform_point3(pivot);
        assert!(world_pin.abs_diff_eq(DVec3::new(4., 1., 4.), TOLERANCE));
    }
}
