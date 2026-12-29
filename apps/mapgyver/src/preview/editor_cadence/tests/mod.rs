use super::*;
use uuid::Uuid;

fn counters(generation: u64) -> DeadlineCounter {
    let runtime = Uuid::nil();
    DeadlineCounter {
        project: serde_json::from_value(serde_json::json!({ "runtime": runtime, "generation": 1 })).unwrap(),
        device: serde_json::from_value(serde_json::json!({ "runtime": runtime, "generation": generation })).unwrap(),
        submitted: 100,
        missed: 0,
    }
}

#[test]
fn editor_throttles_one_step_per_sample_and_recovers_after_six_clean_observations_per_step() {
    let mut policy = EditorCadence::default();
    let mut sample = counters(1);
    let mut step = |policy: &mut EditorCadence, missed, screen_under_pressure| {
        sample.missed += missed;
        sample.submitted += 60 - missed;
        policy.observe(Some(sample), screen_under_pressure);
        policy.rate()
    };

    assert_eq!(step(&mut policy, 0, true), EditorRate::Fps60);
    assert_eq!(step(&mut policy, 2, false), EditorRate::Fps30);
    assert_eq!(step(&mut policy, 2, false), EditorRate::Fps20);
    assert_eq!(step(&mut policy, 0, true), EditorRate::Fps15);
    for _ in 0..5 {
        assert_eq!(step(&mut policy, 0, false), EditorRate::Fps15);
    }
    assert_eq!(step(&mut policy, 1, false), EditorRate::Fps15);
    for _ in 0..5 {
        assert_eq!(step(&mut policy, 0, false), EditorRate::Fps15);
    }
    assert_eq!(step(&mut policy, 0, false), EditorRate::Fps20);
    for _ in 0..5 {
        assert_eq!(step(&mut policy, 0, false), EditorRate::Fps20);
    }
    assert_eq!(step(&mut policy, 0, false), EditorRate::Fps30);
    for _ in 0..5 {
        assert_eq!(step(&mut policy, 0, false), EditorRate::Fps30);
    }
    assert_eq!(step(&mut policy, 0, false), EditorRate::Fps60);
}

#[test]
fn idle_and_device_replacement_clear_history_and_unchanged_counters_do_not_count_as_recovery() {
    let mut policy = EditorCadence::default();
    let sample = counters(1);
    policy.observe(Some(sample), false);
    policy.observe(Some(sample), true);
    assert_eq!(policy.rate(), EditorRate::Fps30);
    for _ in 0..10 {
        policy.observe(Some(sample), false);
    }
    assert_eq!(policy.rate(), EditorRate::Fps30);
    policy.observe(Some(counters(2)), true);
    assert_eq!(policy.rate(), EditorRate::Fps60);
    policy.observe(Some(counters(2)), true);
    assert_eq!(policy.rate(), EditorRate::Fps30);
    policy.sample(false, None, true);
    assert_eq!(policy.rate(), EditorRate::Fps60);
}
