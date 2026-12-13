use super::*;

fn rig() -> Rig {
    Rig {
        eye: [0.0, 0.5, -6.0],
        target: [0.0, 0.5, 0.0],
        ..Rig::default()
    }
}

fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-10, "{a} ≠ {b}");
}

#[test]
fn speed_edits_preserve_angles_during_and_after_fade_in() {
    let mut orbit = Orbit::default();
    orbit.configure(10.0, rig(), true, [90.0, -180.0, 360.0], 2.0);
    let angle = |orbit: &Orbit, time| orbit.motion.phase_at(time);
    near(angle(&orbit, 10.0)[0], 0.0);
    near(angle(&orbit, 11.0)[0], 0.25 * 0.1875);
    near(angle(&orbit, 11.0)[1], -0.5 * 0.1875);
    near(angle(&orbit, 11.0)[2], 0.1875);
    let before = angle(&orbit, 11.0);
    orbit.configure(11.0, rig(), true, [-90.0, 0.0, -180.0], 9.0);
    near(angle(&orbit, 11.0)[0], before[0]);
    near(angle(&orbit, 11.0)[1], before[1]);
    near(angle(&orbit, 11.0)[2], before[2]);
    near(angle(&orbit, 12.0)[0], before[0] - 0.25 * 0.8125);
    near(angle(&orbit, 12.0)[2], before[2] - 0.5 * 0.8125);
    let before = angle(&orbit, 12.25);
    orbit.configure(12.25, rig(), true, [0.0; 3], 5.0);
    assert_eq!(angle(&orbit, 100000.0), before);
}

#[test]
fn disable_and_reenable_preserve_world_position_and_velocity() {
    let mut orbit = Orbit::default();
    let rig = Rig { tilt: 23.0, ..rig() };
    orbit.configure(1.0, rig, true, [90.0, -180.0, 360.0], 2.0);
    let before = orbit.motion;
    orbit.configure(2.0, rig, false, [0.0; 3], 2.0);
    let returning = orbit.motion;
    assert_eq!(returning.phase_at(2.0), before.phase_at(2.0));
    assert_eq!(returning.velocity_at(2.0), [0.125, -0.25, 0.5]);
    // Both axes were moving away from home. They still are immediately after disabling.
    let later = returning.phase_at(2.001);
    assert!(later[0] > returning.phase[0] && later[1] < returning.phase[1]);
    let eye = |motion: Trajectory<3>, t| {
        let [pan, tilt, _] = motion.phase_at(t);
        rig.pose([pan, tilt]).0
    };
    let continuous = |before, after, at| {
        let left = eye(before, at);
        let right = eye(after, at);
        let h = 1e-6;
        for i in 0..3 {
            near(left[i], right[i]);
            let incoming = (left[i] - eye(before, at - h)[i]) / h;
            let outgoing = (eye(after, at + h)[i] - right[i]) / h;
            assert!(
                (incoming - outgoing).abs() < 0.001,
                "axis {i}: {incoming} vs {outgoing}"
            );
        }
    };
    continuous(before, returning, 2.0);
    assert_eq!(returning.phase_at(4.0), [0.0; 3]);
    assert_eq!(returning.velocity_at(4.0), [0.0; 3]);
    for speed in returning.velocity_at(3.999) {
        assert!(speed.abs() < 0.001);
    }

    orbit.configure(2.1, rig, true, [-90.0, 90.0, -90.0], 1.0);
    continuous(returning, orbit.motion, 2.1);
    assert_eq!(orbit.motion.velocity_at(3.1), [-0.25, 0.25, -0.25]);
    orbit.configure(3.25, rig, false, [0.0; 3], 0.0);
    assert_eq!(orbit.motion.phase_at(3.25), [0.0; 3], "zero fade still cuts");
}

#[test]
fn return_uses_the_nearest_home_and_keeps_momentum_even_at_home() {
    let mut orbit = Orbit::default();
    orbit.configure(0.0, rig(), true, [270.0, -360.0, 0.0], 0.0);
    orbit.configure(1.0, rig(), false, [0.0; 3], 2.0);
    let returning = orbit.motion;
    assert_eq!(returning.phase, [-0.25, 0.0, 0.0]);
    assert_eq!(returning.velocity_at(1.0), [0.75, -1.0, 0.0]);
    assert!(returning.phase_at(1.1)[0] > -0.25);
    assert!(returning.phase_at(1.1)[1] < 0.0);
    assert_eq!(returning.phase_at(3.0), [0.0; 3]);

    let half_turn = Trajectory {
        speed: [0.5, -0.5],
        ..Trajectory::default()
    };
    let returning = half_turn.retarget(1.0, true, false, [0.0; 2], 1.0);
    assert_eq!(returning.phase, [-0.5, 0.5]);
    assert!(returning.phase_at(1.01)[0] > -0.5 && returning.phase_at(1.01)[1] < 0.5);
}

#[test]
fn history_keeps_sampled_world_positions_across_rig_and_speed_edits() {
    let mut orbit = Orbit::default();
    let authored = rig();
    orbit.configure(0.0, authored, true, [90.0, 0.0, 90.0], 0.0);
    orbit.record(1.0);
    let mut moved = authored;
    moved.eye[1] += 3.0;
    moved.target[1] += 3.0;
    orbit.configure(1.1, moved, true, [-90.0, 0.0, 90.0], 0.0);
    let preview = orbit.preview(1.5).unwrap();
    assert_eq!(preview.history.len(), 3);
    assert_eq!(preview.history[1].position, authored.pose([0.25, 0.0]).0);
    near(preview.history[1].age, 0.5);
    assert_eq!(preview.history[2].position[1], 3.5);
    assert_eq!(orbit.preview(8.0).unwrap().history.len(), 0);
}

#[test]
fn return_history_remains_after_reaching_home_and_expires() {
    let mut orbit = Orbit::default();
    orbit.configure(0.0, rig(), true, [75.0, -32.0, 0.0], 0.0);
    orbit.record(0.5);
    orbit.configure(1.0, rig(), false, [0.0; 3], 0.75);
    assert!(orbit.preview(1.1).unwrap().active);
    orbit.record(1.5);
    let preview = orbit.preview(1.75).unwrap();
    assert!(!preview.active);
    assert_eq!(preview.history.len(), 4);
    orbit.record(1.76);
    assert!(!orbit.is_moving());
    let preview = orbit.preview(2.0).unwrap();
    assert_eq!(preview.history.last().unwrap().position, rig().pose([0.0; 2]).0);
    assert!(orbit.preview(8.0).is_none());
}

#[test]
fn legacy_animation_folder_becomes_disableable_without_replacing_its_parameters() {
    use golden_core::{
        engine::{ProjectNodeMeta, ProjectNodeRecord},
        node::DeclId,
    };
    let node = |decl: &str, kind: &str| ProjectNodeRecord {
        uuid: NodeUuid(uuid::Uuid::new_v4()),
        node_type: kind.into(),
        user_role: Default::default(),
        meta: ProjectNodeMeta {
            decl_id: Some(DeclId(decl.into())),
            ..Default::default()
        },
        data: None,
        children: Vec::new(),
    };
    let mut folder = node("animation", "folder");
    folder.meta.can_be_disabled = Some(false);
    folder.children.push(node("animation/pan_speed", "parameter"));
    let camera = node("camera", "mapgyver.particle.camera");
    let previous = [folder];
    let migrated = super::super::project::group_camera(camera.uuid, &previous);
    assert_eq!(migrated[0].uuid, previous[0].uuid);
    assert_eq!(migrated[0].meta.can_be_disabled, None);
    assert_eq!(migrated[0].children[0].uuid, previous[0].children[0].uuid);
}
