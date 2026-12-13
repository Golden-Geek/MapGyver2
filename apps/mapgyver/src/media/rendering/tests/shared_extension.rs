use super::{
    super::plan::{self, Prepared, Previous, Sources, Targets},
    screens::{screen, screen_edit},
    *,
};
use crate::{
    preview::{
        capture::capture_presentation,
        layout::{PreviewFrameRoute, PreviewOutputs, RecordingAtlas},
        protocol::PreviewSource,
    },
    screens::protocol::{Calibration, ScreenDefinition, ScreenEdit, ScreenTarget},
};
use golden_core::extensions::ExtensionStore;
use golden_video::{
    AlphaMode, ColorEncoding, PassId, PixelFormat, TextureDescriptor, TextureId,
    plan::{LayerSource, RenderOperation, UnitRect},
    preview::{PreviewSnapshot, ResolvedView},
};
use std::{path::PathBuf, sync::Arc};

#[test]
fn screen_editor_and_recorder_keep_one_installed_slime_compute_pass() {
    let store = tempfile::tempdir().unwrap();
    let example = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/extensions/slime");
    let package = store.path().join("slime");
    std::fs::create_dir(&package).unwrap();
    for asset in ["extension.json", "index.html", "slime.wgsl", "icon.svg"] {
        std::fs::copy(example.join(asset), package.join(asset)).unwrap();
    }
    let mut capabilities = crate::media::extensions::capabilities();
    capabilities.apis.extend(
        [
            "golden.extensions",
            "golden.extensions.panels",
            "golden.extensions.panel-controls",
            "golden.extensions.records",
        ]
        .into_iter()
        .map(|api| (api.into(), 1)),
    );
    let discovery = ExtensionStore::new(store.path().join("installed"))
        .discover(&capabilities, &[package])
        .unwrap();
    assert!(discovery.issues.is_empty(), "{:?}", discovery.issues);
    let mut engine = engine();
    engine.set_extension_discovery(Some(Arc::new(discovery)));
    crate::media::extensions::configure(&mut engine).unwrap();
    let MediaEditResult::Created { reference } = edit(
        &mut engine,
        MediaEdit::CreateMediaByType {
            media_type: "mapgyver.media.extension:mapgyver.examples.slime:slime".into(),
            folder: None,
            label: None,
        },
    ) else {
        panic!("Slime did not register");
    };
    let extent = Extent2D::new(64, 36).unwrap();
    let (screen, _) = screen(&mut engine, reference);
    screen_edit(
        &mut engine,
        ScreenEdit::ConfigureScreen {
            screen,
            definition: ScreenDefinition {
                enabled: true,
                target: Some(ScreenTarget::Spout {
                    sender: "Shared Slime".into(),
                    extent,
                }),
                ..Default::default()
            },
        },
    );

    let screen_source = PreviewSource::Screen { screen };
    let calibration = PreviewSource::Calibration {
        extent,
        mode: Calibration::Grid,
    };
    let transparent = PreviewSource::ChannelTransparency { reference };
    let descriptor = TextureDescriptor {
        extent,
        format: PixelFormat::Rgba16Float,
        color_encoding: ColorEncoding::Linear,
        alpha_mode: AlphaMode::Premultiplied,
    };
    let id = |number| OutputId::new(number).unwrap();
    let view_revision = golden_io::RevisionSource::default();
    let reader = view_revision.reader();
    let window = PreviewLayout {
        output: id(1),
        particle_editor_rate: None,
        descriptor,
        layout: PreviewSnapshot::new(
            reader.current(),
            [transparent, calibration]
                .into_iter()
                .map(|source| ResolvedView {
                    id: uuid::Uuid::new_v4(),
                    source: serde_json::to_string(&source).unwrap(),
                    destination: UnitRect::FULL,
                    source_rect: UnitRect::FULL,
                    backdrop: UnitRect::FULL,
                    overlays: Arc::from([]),
                    overlay_scale: 1.,
                    overlay_capacity: 0,
                    raster_parameters: Default::default(),
                    tile_groups: None,
                })
                .collect(),
            reader.guard_at(reader.current()),
            golden_video::LinearColor::from_srgba8([24, 24, 24, 255]),
        ),
    };
    let browser = [transparent, calibration, screen_source]
        .into_iter()
        .enumerate()
        .map(|(index, source)| PreviewFrameRoute {
            output: id(index as u64 + 3),
            source,
            #[cfg(portable_preview)]
            particle_camera: None,
        })
        .collect();
    let atlas = RecordingAtlas::new(extent, Arc::from([screen_source])).unwrap();
    let preview = PreviewOutputs::from(window)
        .with_frames(browser, descriptor)
        .with_recording(atlas, id(6), descriptor);

    let probe = renderer();
    let mut observations = probe.source_observations();
    observations.gpu_procedures = true;
    close(probe);
    let limits = crate::preview::config::configuration(128 * 1024 * 1024, None)
        .video
        .plan_limits;
    let mut next = PreviewLayout::RESERVED_TEXTURES;
    let mut build = |previous: Option<&Prepared>, preview: Option<&PreviewOutputs>, sources: &[PreviewSource]| {
        let mut capture = capture_presentation(&engine, sources, 8, 128, &[]).unwrap();
        assert_eq!(capture.screens.len(), 1);
        capture.screens[0].output = Some(id(2));
        plan::build(
            &capture.channels,
            Targets {
                routes: &[],
                screens: &capture.screens,
                preview,
            },
            Previous {
                channels: previous.map(|plan| &plan.entries).unwrap_or(&HashMap::new()),
                screens: previous.map(|plan| &plan.screens).unwrap_or(&HashMap::new()),
                preview_images: previous.map(|plan| &plan.preview_images).unwrap_or(&HashMap::new()),
            },
            &mut next,
            limits,
            Sources {
                observations: &observations,
                pictures: None,
                particles: None,
                #[cfg(native_d3d11)]
                shaders: None,
                #[cfg(feature = "video-files")]
                videos: None,
                calibration: &mut Default::default(),
            },
        )
        .unwrap()
    };

    let screen_only = build(None, None, &[]);
    let combined = build(
        Some(&screen_only),
        Some(&preview),
        &[screen_source, transparent, calibration],
    );
    let returned = build(Some(&combined), None, &[]);
    let inspect_compute = |plan: &Prepared| -> (PassId, TextureId) {
        let compute = plan
            .submission
            .plan
            .passes
            .iter()
            .filter(|pass| matches!(pass.operation, RenderOperation::Compute(_)))
            .collect::<Vec<_>>();
        assert_eq!(compute.len(), 1);
        (compute[0].id, compute[0].output)
    };
    assert_eq!(inspect_compute(&screen_only), inspect_compute(&combined));
    assert_eq!(inspect_compute(&combined), inspect_compute(&returned));
    let compiled = combined.submission.plan.compile(&limits).unwrap();
    assert_eq!(compiled.outputs().len(), 6);
    let source_for = |output| {
        compiled
            .outputs()
            .iter()
            .find(|row| row.id == id(output))
            .unwrap()
            .source
    };
    assert_eq!(
        source_for(2),
        source_for(5),
        "the browser uses the actual Screen texture"
    );
    let recorder_pass = compiled
        .passes()
        .iter()
        .find(|pass| pass.output == source_for(6))
        .unwrap();
    let RenderOperation::Composite { layers } = &recorder_pass.operation else {
        panic!("recorder did not composite the Screen")
    };
    assert!(
        matches!(layers.as_slice(), [layer] if matches!(layer.source, LayerSource::Texture(source) if source == source_for(2)))
    );
}
