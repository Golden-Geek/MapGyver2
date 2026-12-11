use super::{Trajectory, wrap};

#[test]
fn pattern_retains_phase_velocity_when_switched_off_and_on() {
    let fade = 1.5;
    let h = 1.0e-6;
    for speed in [0.35, -0.5] {
        let running = Trajectory::default().retarget(0.0, false, true, [speed], 0.5);
        let off = 0.75;
        let returning = running.retarget(off, true, false, [speed], fade);
        let start = running.phase_at(off)[0];
        assert_eq!(returning.phase_at(off), [start]);
        assert_eq!(returning.velocity_at(off), [speed]);
        let outgoing = wrap(returning.phase_at(off + h)[0] - start) / h;
        assert!((outgoing - speed).abs() < 1e-5);
        assert_eq!(returning.phase_at(off + fade), [0.0]);
        assert_eq!(returning.velocity_at(off + fade), [0.0]);

        let on = off + 0.1;
        let restarted = returning.retarget(on, false, true, [-speed], fade);
        let resume = returning.phase_at(on)[0];
        assert_eq!(restarted.phase_at(on), [resume]);
        assert_eq!(restarted.velocity_at(on), returning.velocity_at(on));
        let resumed = wrap(restarted.phase_at(on + h)[0] - resume) / h;
        assert!((resumed - returning.velocity_at(on)[0]).abs() < 1e-5);
        assert!((restarted.velocity_at(on + fade)[0] + speed).abs() < 1e-12);
    }
}

#[test]
fn a_moving_pattern_at_home_still_gets_a_return_and_zero_fade_still_cuts() {
    let running = Trajectory::default().retarget(0.0, false, true, [0.5], 0.0);
    assert_eq!(running.phase_at(2.0), [0.0]);
    let returning = running.retarget(2.0, true, false, [0.5], 1.0);
    assert!(returning.phase_at(2.01)[0] > 0.0);
    assert_eq!(returning.phase_at(3.0), [0.0]);
    assert_eq!(running.retarget(1.5, true, false, [0.5], 0.0).phase_at(1.5), [0.0]);
}
