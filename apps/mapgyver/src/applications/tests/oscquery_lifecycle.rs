use super::*;

#[test]
fn connection_grace_is_scoped_to_a_running_app_and_resets_after_reconnect_or_relaunch() {
    let mut lifecycle = Lifecycle::default();
    let start = Instant::now();
    let launch = Some(uuid::Uuid::new_v4());
    let phase = |phase| ControlProcess { phase, launch };
    let running = phase(ControlPhase::Running);
    let later = start + CONNECTION_GRACE;
    assert_eq!(
        lifecycle.sample(ControlProcess::default(), false, start),
        (State::Offline, false)
    );
    assert_eq!(
        lifecycle.sample(phase(ControlPhase::Launching), true, start),
        (State::Launching, false)
    );
    assert_eq!(
        lifecycle.sample(phase(ControlPhase::Launching), false, later),
        (State::Launching, false)
    );
    assert_eq!(lifecycle.sample(running, false, later), (State::Running, false));
    assert_eq!(
        lifecycle.sample(running, true, later + Duration::from_secs(1)),
        (State::Connected, false)
    );
    assert_eq!(
        lifecycle.sample(running, false, later + Duration::from_secs(2)),
        (State::Running, false)
    );
    let expired = later + Duration::from_secs(2) + CONNECTION_GRACE;
    assert_eq!(lifecycle.sample(running, false, expired), (State::Running, true));
    let replacement = ControlProcess {
        launch: Some(uuid::Uuid::new_v4()),
        ..running
    };
    assert_eq!(lifecycle.sample(replacement, false, expired), (State::Running, false));
    assert_eq!(
        lifecycle.sample(phase(ControlPhase::Quitting), true, expired),
        (State::Quitting, false)
    );
    assert_eq!(
        lifecycle.sample(ControlProcess::default(), false, expired),
        (State::Offline, false)
    );
}
