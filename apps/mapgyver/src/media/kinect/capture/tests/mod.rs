use super::*;

#[test]
fn kinect_grading_updates_the_existing_depth_stream() {
    let settings = KinectSettings {
        mode: KinectMode::Depth,
        ..Default::default()
    };
    let live = Arc::new(LiveSettings::default());
    live.set(settings);
    let output = Output::new(live.clone(), WorkerNotifier::new(|| {}));
    let mut feed = Feed::new(settings);
    let extent = settings.mode.extent();
    let samples = Samples::Depth(vec![500; (extent.width() * extent.height()) as usize]);
    feed.publish(&samples, Instant::now());
    output.observe(&feed);
    let original = output.state.lock().unwrap().observation.clone().unwrap().stream;
    assert_eq!(
        &original.sample().unwrap().image.unwrap().pixels()[..4],
        &[0, 0, 0, 255]
    );

    let settings = KinectSettings {
        gradient: crate::media::protocol::KinectGradient::WhiteToBlack,
        ..settings
    };
    live.set(settings);
    assert!(feed.configure(settings));
    feed.publish(&samples, Instant::now());
    output.observe(&feed);
    let edited = output.state.lock().unwrap().observation.clone().unwrap().stream;
    assert_eq!(edited.id(), original.id());
    assert_eq!(&edited.sample().unwrap().image.unwrap().pixels()[..4], &[255; 4]);
}

#[test]
#[ignore = "requires a connected Kinect v2"]
fn live_kinect_grading_updates_without_restarting_the_stream() {
    let settings = KinectSettings {
        contrast: 0,
        ..Default::default()
    };
    let live = Arc::new(LiveSettings::default());
    live.set(settings);
    let output = Arc::new(Output::new(live.clone(), WorkerNotifier::new(|| {})));
    register(&output).unwrap();
    let initial_deadline = Instant::now() + Duration::from_secs(12);
    let original = loop {
        if let Some(observation) = output.state.lock().unwrap().observation.as_ref() {
            break observation.stream.clone();
        }
        assert!(Instant::now() < initial_deadline, "Kinect RGB did not start");
        thread::sleep(ACTIVE_POLL);
    };
    let mut longest = Duration::ZERO;
    for brightness in [100, -100].into_iter().cycle().take(16) {
        let expected = if brightness == 100 { 255 } else { 0 };
        let started = Instant::now();
        live.set(KinectSettings { brightness, ..settings });
        loop {
            let current = output.state.lock().unwrap().observation.clone().unwrap();
            assert_eq!(current.stream.id(), original.id());
            if original
                .sample()
                .and_then(|sample| sample.image)
                .is_some_and(|image| image.pixels()[0] == expected)
            {
                break;
            }
            assert!(
                started.elapsed() < Duration::from_millis(700),
                "graded frame with brightness {brightness} took too long"
            );
            thread::sleep(ACTIVE_POLL);
        }
        longest = longest.max(started.elapsed());
    }
    eprintln!("Longest of 16 live grading changes: {longest:?}");
}
