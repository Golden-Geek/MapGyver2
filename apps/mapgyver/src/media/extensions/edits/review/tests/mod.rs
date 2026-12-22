use std::{path::PathBuf, sync::atomic::AtomicBool};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use golden_core::{
    app::{ProjectLifecycle, create_new_project_engine, ensure_preferences_defaults, prepare_engine_for_runtime},
    extensions::{ArchiveLimits, ExtensionChange, PackageStore, PermissionScope},
    ui_sync::{UiEditIntent, UiProjectFileSpec},
};
use golden_video::Extent2D;
use serde_json::json;

use super::{Host, Request, stage, target};
use crate::app::AppNode;
use crate::media::{
    protocol::{MEDIA_NAMESPACE, MEDIA_OPERATION, MediaEdit, MediaEditResult, SizePolicy},
    source_parameters::children,
};

#[test]
#[ignore = "requires a desktop rendering adapter and the packaged Previs archive"]
fn installed_previs_stages_motion_without_changing_the_project() {
    let archive = std::env::var_os("MAPGYVER_TEST_PREVIS_ARCHIVE")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../extensions/previs/dist/Previs-0.28.0.golden-extension")
        });
    let profile = tempfile::tempdir().unwrap();
    let mut engine = create_new_project_engine::<AppNode>().unwrap();
    ensure_preferences_defaults(
        &mut engine,
        AppNode::preferences_tree(profile.path().display().to_string()),
    );
    prepare_engine_for_runtime(&mut engine).unwrap();
    let host = Host::with_extension_store(
        engine,
        UiProjectFileSpec::default(),
        Some(PackageStore::open(profile.path(), ArchiveLimits::default()).unwrap()),
    )
    .unwrap();
    let manager = host.extensions();
    let selection = manager.stage_file(&archive).unwrap();
    let review = manager.review_activation(&selection).unwrap();
    let scopes = review
        .proposed
        .manifest
        .permissions
        .iter()
        .map(PermissionScope::from)
        .collect();
    manager.approve_activation(&selection, review.epoch, &scopes).unwrap();
    manager.apply(ExtensionChange::Enable { selection }).unwrap();

    let edit = |edit| {
        let ack = host
            .apply_ui_transaction(
                UiEditIntent::InvokeAppOperation {
                    namespace: MEDIA_NAMESPACE.into(),
                    operation: MEDIA_OPERATION.into(),
                    payload: serde_json::to_value(edit).unwrap(),
                },
                None,
            )
            .unwrap()
            .acknowledgement;
        assert!(ack.success, "{ack:?}");
        serde_json::from_value::<MediaEditResult>(ack.result.unwrap().value).unwrap()
    };
    let MediaEditResult::Created { reference } = edit(MediaEdit::CreateMediaByType {
        media_type: "blueprint::extensions::studio.previs:source".into(),
        folder: None,
        label: Some("Staged test shot".into()),
    }) else {
        panic!("media creation should return a reference");
    };
    let media = reference.media;
    edit(MediaEdit::ConfigureMediaResolution {
        media,
        size: SizePolicy::Fixed {
            extent: Extent2D::new(640, 360).unwrap(),
        },
    });
    let cues = host
        .capture_app(move |engine| {
            use golden_core::node::Node;
            let sequence = target(engine, media).unwrap().sequence.unwrap();
            children(engine, sequence.node_data().id)
                .find(|child| child.node_data().meta.decl_id.0 == "cues")
                .unwrap()
                .node_data()
                .id
        })
        .unwrap();
    let added = host
        .apply_ui_transaction(
            UiEditIntent::CreateUserItem {
                parent: cues,
                node_type: "golden.timeline.cue".into(),
                label: Some("Start crossing".into()),
                initial_params: Vec::new(),
            },
            None,
        )
        .unwrap();
    assert!(added.acknowledgement.success, "{:?}", added.acknowledgement);
    let snapshot = || {
        host.capture_app(move |engine| target(engine, media).unwrap().guard)
            .unwrap()
    };
    let before = snapshot();
    let request = || Request {
        id: uuid::Uuid::new_v4(),
        media,
        guard: before.clone(),
        proposal: json!({
            "objects": [
                {"id": "ball", "shape": "sphere", "position": [-2, 1, 0],
                 "rotation": [0, 0, 0], "size": [2, 2, 2], "color": [1, 0, 0]}
            ],
            "cameras": [{"cue": 0, "eye": [0, 1, -8], "target": [0, 1, 0], "fov": 50}],
            "actions": [
                {"target": "ball", "channel": "position", "start": 0, "end": 4,
                 "from": [-2, 1, 0], "to": [2, 1, 0]}
            ]
        }),
        frames: vec![0, 120, 239],
    };
    let images = stage(&host, request(), &AtomicBool::new(false)).unwrap();
    assert_eq!(images.len(), 3);
    let centers: Vec<f64> = images
        .into_iter()
        .map(|encoded| {
            let frame = image::load_from_memory(&STANDARD.decode(encoded).unwrap())
                .unwrap()
                .to_rgb8();
            assert_eq!(frame.dimensions(), (512, 288));
            let mut count = 0;
            let mut sum = 0.0;
            for (x, _, pixel) in frame.enumerate_pixels() {
                let [r, g, b] = pixel.0;
                if r > 100 && r > g.saturating_mul(2) && r > b.saturating_mul(2) {
                    count += 1;
                    sum += f64::from(x);
                }
            }
            assert!(count > 300, "The subject should be visible");
            sum / f64::from(count)
        })
        .collect();
    assert!(centers.windows(2).all(|pair| pair[1] - pair[0] > 30.0), "{centers:?}");
    eprintln!("Draft subject centers at frames 0, 120 and 239 {centers:?}");
    assert_eq!(snapshot(), before);
    assert_eq!(
        stage(&host, request(), &AtomicBool::new(true)).unwrap_err(),
        "Preview cancelled"
    );
    assert_eq!(snapshot(), before);
}
