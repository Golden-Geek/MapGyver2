use super::{Shadows, atlas_grid};

#[test]
fn particle_atlas_admits_complete_omnis_and_reuses_space_for_later_spots() {
    let mut budget = Shadows {
        enabled: true,
        available: 4,
        side: 2048,
        faces: 0,
    };
    assert_eq!(budget.take(3, true), 1);
    assert_eq!(budget.faces, 6);
    assert_eq!(budget.take(2, true), 0);
    assert_eq!(budget.take(3, false), 2);
    assert_eq!(budget.faces, 8);
    assert_eq!(budget.available, 1);
    assert_eq!(atlas_grid(8, 2048), Some((4, 2)));
    assert_eq!(atlas_grid(9, 2048), None);
}

#[test]
fn particle_atlas_bounds_every_admitted_grid_and_group() {
    assert_eq!(atlas_grid(0, 1024), None);
    assert_eq!(atlas_grid(2, 4096), None);
    for side in [512, 1024] {
        let mut budget = Shadows {
            enabled: true,
            available: 4,
            side,
            faces: 0,
        };
        assert_eq!(budget.take(32, true), 4);
        assert_eq!(budget.take(1, false), 0);
        for count in 1..=budget.faces {
            let (cols, rows) = atlas_grid(count, side).unwrap();
            assert!(cols * rows >= count && cols * rows < count + cols);
            assert!(cols * side <= 8192 && rows * side <= 8192 && cols < 16);
            assert!(cols * rows * side * side * 12 <= 384 * 1024 * 1024);
        }
    }
}
