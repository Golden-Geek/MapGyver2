use super::*;
use golden_core::{
    application::ProductionRuntime,
    extensions::{ArchiveLimits, ExtensionChange, PackageArtifact, PackageStore},
    ui_sync::UiProjectFileSpec,
};
use golden_video::{AlphaMode, ColorEncoding, LinearColor, PixelFormat};

#[test]
fn solid_color_channels_keep_backend_extents_linear_alpha_and_one_production_per_shared_channel() {
    let mut engine = engine();
    let first = create(&mut engine, MediaKind::SolidColor);
    let MediaEditResult::Created { reference: second } = edit(
        &mut engine,
        MediaEdit::AddChannel {
            media: first.media,
            label: None,
        },
    ) else {
        panic!()
    };
    let colors = [[0.25, 0.5, 0.75, 0.5], [0.75, 0.5, 0.25, 0.25]];
    let extents = [Extent2D::new(7, 3).unwrap(); 2];
    edit(
        &mut engine,
        MediaEdit::ConfigureMediaResolution {
            media: first.media,
            size: SizePolicy::Fixed { extent: extents[0] },
        },
    );
    for (index, reference) in [first, second].into_iter().enumerate() {
        let mut definition = channel(&engine, reference).unwrap().definition;
        definition.source = ChannelSource::SolidColor { rgba: colors[index] };
        edit(
            &mut engine,
            MediaEdit::ConfigureChannel {
                reference,
                source: definition.source,
            },
        );
    }
    let probe = renderer();
    let observations = probe.source_observations();
    close(probe);
    let routes = [first, first, second]
        .into_iter()
        .enumerate()
        .map(|(index, channel)| ChannelRoute {
            output: OutputId::new(index as u64 + 1).unwrap(),
            channel,
        })
        .collect::<Vec<_>>();
    let plan = color_plan(
        &capture_channels(&engine, &[first, second], 4).unwrap(),
        &routes,
        &observations,
        &HashMap::new(),
    );
    assert_eq!(plan.passes.len(), 2);
    assert_eq!(plan.outputs.len(), 3);
    assert_eq!(plan.outputs[0].source, plan.outputs[1].source);
    assert_ne!(plan.outputs[0].source, plan.outputs[2].source);
    assert!(plan.external_textures.is_empty());
    for (index, pass) in plan.passes.iter().enumerate() {
        assert_eq!(pass.descriptor.extent, extents[index]);
        assert_eq!(pass.descriptor.format, PixelFormat::Rgba16Float);
        assert_eq!(pass.descriptor.color_encoding, ColorEncoding::Linear);
        assert_eq!(pass.descriptor.alpha_mode, AlphaMode::Premultiplied);
        let rgba = colors[index];
        let golden_video::plan::RenderOperation::Clear(color) = &pass.operation else {
            panic!()
        };
        assert_eq!(
            *color,
            LinearColor::from_straight(rgba[0], rgba[1], rgba[2], rgba[3]).unwrap()
        );
    }
}

fn color_plan(
    capture: &CapturedChannels,
    routes: &[ChannelRoute],
    observations: &SourceObservations,
    paint: &HashMap<ChannelReference, super::super::source_preparation::PreparedSource>,
) -> golden_video::plan::RenderPlan {
    super::super::plan::build(
        capture,
        super::super::plan::Targets {
            routes,
            screens: &[],
            preview: None,
        },
        super::super::plan::Previous {
            channels: &HashMap::new(),
            screens: &HashMap::new(),
            preview_images: &Default::default(),
        },
        &mut 0,
        config().plan_limits,
        super::super::plan::Sources {
            observations,
            paint,
            pictures: None,
            #[cfg(particle_gpu)]
            particles: None,
            #[cfg(all(windows, feature = "native-video"))]
            shaders: None,
            #[cfg(feature = "video-files")]
            videos: None,
            calibration: &mut Default::default(),
        },
    )
    .unwrap()
    .submission
    .plan
}

#[test]
fn prepared_color_follows_selection_history_and_package_availability() {
    const MANIFEST: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/extensions/invert-color/manifest.json"
    ));
    const BEHAVIOR: &[u8] = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/extensions/invert-color/behavior.js"
    ));
    let profile = tempfile::tempdir().unwrap();
    let mut engine = engine();
    golden_core::app::prepare_engine_for_runtime(&mut engine).unwrap();
    let runtime = ProductionRuntime::with_extension_store(
        engine,
        UiProjectFileSpec::default(),
        Some(PackageStore::open(profile.path(), ArchiveLimits::default()).unwrap()),
    )
    .unwrap();
    let apply = |intent| {
        let receipt = runtime.apply_ui_transaction(intent, None).unwrap().acknowledgement;
        assert!(receipt.success, "{receipt:?}");
        receipt.result
    };
    let media = |edit| {
        apply(UiEditIntent::InvokeAppOperation {
            namespace: MEDIA_NAMESPACE.into(),
            operation: MEDIA_OPERATION.into(),
            payload: serde_json::to_value(edit).unwrap(),
        })
        .unwrap()
    };
    let MediaEditResult::Created { reference } = serde_json::from_value(
        media(MediaEdit::CreateMediaByType {
            media_type: "mapgyver.media.solid_color".into(),
            folder: None,
            label: None,
        })
        .value,
    )
    .unwrap() else {
        panic!()
    };
    let rgba = [0.125, 0.25, 0.75, 0.5];
    media(MediaEdit::ConfigureChannel {
        reference,
        source: ChannelSource::SolidColor { rgba },
    });
    let manager = runtime.extensions();
    let selection = if let Some(path) = std::env::var_os("MAPGYVER_TEST_COLOR_PACKAGE") {
        manager.stage_file(std::path::Path::new(&path)).unwrap()
    } else {
        let archive = PackageArtifact::pack(
            serde_json::from_str(MANIFEST).unwrap(),
            [("behavior.js".parse().unwrap(), BEHAVIOR.to_vec())].into(),
            ArchiveLimits::default(),
        )
        .unwrap();
        manager.stage(archive.archive_bytes().to_vec()).unwrap()
    };
    let enable = || {
        manager
            .apply(ExtensionChange::Enable {
                selection: selection.clone(),
            })
            .unwrap()
    };
    enable();
    let capture = || {
        runtime
            .capture_app(move |engine| capture_channels(engine, &[reference], 4))
            .unwrap()
            .unwrap()
    };
    let mut owner = renderer().with_extension_host(&runtime);
    let mut check = |capture: &CapturedChannels, expected, requested: Option<&str>| {
        assert_eq!(
            capture.color_provider.as_ref().map(ToString::to_string).as_deref(),
            requested
        );
        let authored = &capture.channels[0].definition.as_ref().unwrap().source;
        assert_eq!(*authored, ChannelSource::SolidColor { rgba });
        let (_, colors) = owner.paint.prepare(&runtime, capture).unwrap();
        let plan = color_plan(capture, &routes(reference), &owner.source_observations(), &colors);
        let golden_video::plan::RenderOperation::Clear(color) = plan.passes[0].operation else {
            panic!()
        };
        assert_eq!(color.components(), expected);
    };
    let original = [0.0625, 0.125, 0.375, 0.5];
    let inverted = [0.4375, 0.375, 0.125, 0.5];
    let provider = "studio.invert-color:invert";
    let initial = capture();
    check(&initial, original, None);
    apply(UiEditIntent::SetExtensionProjectChoice {
        contract: crate::media::prepared_color::key().to_string(),
        project_generation: runtime.current_project_generation().get().to_string(),
        registry_epoch: runtime.extension_registry().epoch().get().to_string(),
        expected: None,
        requested: Some(provider.into()),
    });
    assert!(!initial.is_current());
    check(&capture(), inverted, Some(provider));
    apply(UiEditIntent::Undo);
    check(&capture(), original, None);
    apply(UiEditIntent::Redo);
    let selected = capture();
    check(&selected, inverted, Some(provider));
    manager
        .apply(ExtensionChange::Disable {
            package: selection.package.clone(),
        })
        .unwrap();
    check(&selected, original, Some(provider));
    enable();
    check(&selected, inverted, Some(provider));
    let request = owner
        .publish_observed(selected, routes(reference), owner.source_observations())
        .unwrap();
    installed(&owner, request);
    assert!(owner.refresh().unwrap().is_none());
    manager
        .apply(ExtensionChange::Disable {
            package: selection.package.clone(),
        })
        .unwrap();
    let fallback = owner.refresh().unwrap().unwrap();
    installed(&owner, fallback);
    enable();
    let restored = owner.refresh().unwrap().unwrap();
    installed(&owner, restored);
    close(owner);
}
