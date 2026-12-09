use super::*;

#[test]
fn auto_server_label_shows_the_expected_or_connected_name_without_changing_the_manual_choice() {
    use super::super::discovery::Endpoint;
    use golden_core::transport::oscquery::{Destination, HostInfo, Transport};

    let address = "127.0.0.1:43000".parse().unwrap();
    let mut endpoint = Endpoint {
        query: address,
        host: HostInfo {
            name: Some("FIXTURE PLAYER".into()),
            destination: Destination {
                address,
                transport: Transport::Udp,
            },
            listener: None,
        },
        catalog: Arc::default(),
        app_parameters: Arc::default(),
    };
    let auto = Connection::Auto("Fixture Player".into());
    let manual_id = "Another Player._oscjson._tcp.local.";
    let manual = Connection::Service(manual_id.into());
    let display = |connection, observation| {
        let choices = service_choices(&[], manual_id, auto_server_label(Some(connection), &observation));
        let selected = choices.iter().find(|option| option.variant_id == manual_id).unwrap();
        assert_eq!(selected.value, ParamValue::Enum(manual_id.into()));
        selected.label.clone()
    };

    assert_eq!(display(&auto, Observation::Waiting), "<Fixture Player>");
    assert_eq!(display(&auto, Observation::Ambiguous), "<Fixture Player>");
    assert_eq!(display(&auto, Observation::Ready(endpoint.clone())), "FIXTURE PLAYER");
    endpoint.host.name = None;
    assert_eq!(display(&auto, Observation::Ready(endpoint)), "Fixture Player");
    assert_eq!(
        display(&manual, Observation::Waiting),
        format!("{manual_id} (unavailable)")
    );
}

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
