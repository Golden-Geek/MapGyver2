use super::*;
mod extent;

#[test]
fn desktop_preview_reuses_one_ready_worker_and_expires_an_empty_lease() {
    use crate::media::{capture_channels, protocol::*};
    use golden_core::{application::apply_project_intent, ui_sync::UiEditIntent};

    let mut engine = golden_core::app::create_new_project_engine::<crate::app::AppNode>().unwrap();
    engine.apply_edits().unwrap();
    let mut edit = |edit| {
        let ack = apply_project_intent(
            &mut engine,
            UiEditIntent::InvokeAppOperation {
                namespace: MEDIA_NAMESPACE.into(),
                operation: MEDIA_OPERATION.into(),
                payload: serde_json::to_value(edit).unwrap(),
            },
        );
        assert!(ack.success, "{ack:?}");
        serde_json::from_value::<MediaEditResult>(ack.result.unwrap().value).unwrap()
    };
    let MediaEditResult::Created { reference } = edit(MediaEdit::CreateMedia {
        media_kind: MediaKind::Video,
        label: None,
    }) else {
        panic!("video creation must provide a channel");
    };
    edit(MediaEdit::ConfigureVideoFile {
        reference,
        file: "h264.mp4".into(),
    });
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../golden/crates/golden_video/src/decode/tests/fixtures");
    let mut files = Files::new(&root, None);
    let visible = capture_channels(&engine, &[reference], 8).unwrap();
    let hidden = capture_channels(&engine, &[], 8).unwrap();
    files.sync(&visible, &[reference], true).unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    while files.source(reference).is_none() {
        assert!(Instant::now() < deadline, "Video must publish a prepared source");
        std::thread::sleep(Duration::from_millis(5));
    }
    let original = files.entries[&reference].output.clone();
    files.sync(&hidden, &[], true).unwrap();
    let expires = files.idle_until.unwrap();
    files.sync(&hidden, &[], true).unwrap();
    assert_eq!(files.idle_until, Some(expires), "empty layouts do not renew the grace");
    files.sync(&visible, &[reference], true).unwrap();
    assert!(Arc::ptr_eq(&files.entries[&reference].output, &original));
    assert!(files.idle_until.is_none());
    files.sync(&hidden, &[], true).unwrap();
    files.expire_idle(files.idle_until.unwrap());
    assert!(files.entries.is_empty());
    assert!(files.idle_until.is_none());
}

#[test]
fn cpu_admission_survives_cancelled_owner_and_last_image_observer_with_stable_identity() {
    let files = Files::new(Path::new("."), None);
    let observer = files.retirement();
    let initial = observer.cpu_admission();
    assert_eq!(initial.retained_bytes, 0);
    let lease = Arc::new(files.budget.reserve(64 * 48, 0).unwrap());
    let descriptor = golden_video::TextureDescriptor {
        extent: golden_video::Extent2D::new(1, 1).unwrap(),
        format: golden_video::PixelFormat::Rgba8Unorm,
        color_encoding: golden_video::ColorEncoding::Srgb,
        alpha_mode: golden_video::AlphaMode::Straight,
    };
    let image = golden_video::image::ImageData::new(descriptor, vec![127; 4])
        .unwrap()
        .retain(lease.clone());
    let held = observer.cpu_admission();
    assert_eq!(held.id, initial.id);
    assert_eq!(held.limit_bytes, MAX_BYTES);
    assert_eq!(held.allocations, 1);
    assert_eq!(held.retained_bytes, 64 * 48 * 40 + 16 * 1024 * 1024);
    assert_eq!(held.peak_bytes, held.retained_bytes);
    drop(lease);
    drop(files);
    assert_eq!(observer.cpu_admission(), held);
    assert!(!observer.wait(Duration::ZERO));
    drop(image);
    assert!(observer.wait(Duration::from_millis(100)));
    let retired = observer.cpu_admission();
    assert_eq!(retired.id, initial.id);
    assert_eq!(retired.retained_bytes, 0);
    assert_eq!(retired.allocations, 0);
    assert_eq!(retired.peak_bytes, held.peak_bytes);
}

#[test]
fn cpu_capacity_zero_and_overflow_rejections_leave_the_snapshot_unchanged() {
    let budget = Arc::new(Budget::default());
    let initial = budget.snapshot();
    assert!(budget.reserve(u64::MAX, 0).is_err());
    assert!(budget.reserve_bytes(0).is_err());
    assert_eq!(budget.snapshot(), initial);
    let lease = budget.reserve_bytes(MAX_BYTES).unwrap();
    let full = budget.snapshot();
    assert!(budget.reserve_bytes(1).is_err());
    assert_eq!(budget.snapshot(), full);
    drop(lease);
    assert_eq!(budget.snapshot().retained_bytes, 0);
    assert_eq!(budget.snapshot().allocations, 0);
    assert_eq!(budget.snapshot().peak_bytes, MAX_BYTES);
}

#[test]
fn concurrent_cpu_admission_and_retirement_keep_group_bytes_and_peak_coherent() {
    let budget = Arc::new(Budget::default());
    std::thread::scope(|scope| {
        for _ in 0..4 {
            let budget = budget.clone();
            scope.spawn(move || {
                for _ in 0..1000 {
                    let lease = budget.reserve_bytes(16).unwrap();
                    let snapshot = budget.snapshot();
                    assert_eq!(snapshot.retained_bytes, snapshot.allocations * 16);
                    assert!(snapshot.peak_bytes >= snapshot.retained_bytes);
                    assert!(snapshot.peak_bytes <= 64);
                    drop(lease);
                }
            });
        }
    });
    assert_eq!(budget.snapshot().retained_bytes, 0);
    assert_eq!(budget.snapshot().allocations, 0);
}
