use super::*;
use golden_video::{
    Extent2D, OutputId,
    native::{D3d11Config, InputLimits, OutputBinding, adapters},
    plan::{PlanLimits, UnitRect},
    readback::readback_channel,
    runtime::{OutcomeKind, ResourceLimits, RuntimeConfig, VideoRuntime},
};
use mapgyver::{
    media::{
        capture_channels,
        protocol::*,
        rendering::{ChannelRenderer, ScreenRoute},
    },
    screens::protocol::{Point, Quad, SurfaceDefinition},
};
use std::{
    num::NonZeroUsize,
    time::{Duration, Instant},
};

fn media_edit(engine: &mut AppEngine, payload: MediaEdit) -> MediaEditResult {
    let ack = apply_project_intent(
        engine,
        UiEditIntent::InvokeAppOperation {
            namespace: MEDIA_NAMESPACE.into(),
            operation: MEDIA_OPERATION.into(),
            payload: serde_json::to_value(payload).unwrap(),
        },
    );
    assert!(ack.success, "{ack:?}");
    serde_json::from_value(ack.result.unwrap().value).unwrap()
}

fn config() -> RuntimeConfig {
    RuntimeConfig {
        plan_limits: PlanLimits {
            max_passes: 16,
            max_external_textures: 16,
            max_outputs: 16,
            max_dependencies: 64,
            max_texture_dimension: 4096,
            max_texture_bytes: 64 * 1024 * 1024,
        },
        resource_limits: ResourceLimits {
            max_bytes: 128 * 1024 * 1024,
            max_in_flight: NonZeroUsize::new(2).unwrap(),
            max_retiring: 2,
        },
        additional_frame_rates: Vec::new(),
        frame_rate: golden_time::RationalRate::new(60, 1).unwrap(),
        max_outstanding: NonZeroUsize::new(16).unwrap(),
        max_input_bytes: NonZeroUsize::new(65536).unwrap(),
        max_retained_input_bytes: NonZeroUsize::new(262144).unwrap(),
        recovery_delay: Duration::from_millis(10),
        max_recovery_delay: Duration::from_millis(100),
        notifier: None,
    }
}

#[test]
#[ignore = "requires a Windows D3D11 hardware adapter"]
fn surface_mask_feather_follows_the_cropped_warp_and_screen_feather_stays_in_output_space() {
    let mut engine = golden_core::app::create_new_project_engine::<AppNode>().unwrap();
    engine.apply_edits().unwrap();
    let MediaEditResult::Created { reference: source } = media_edit(
        &mut engine,
        MediaEdit::CreateMedia {
            media_kind: MediaKind::SolidColor,
            label: None,
        },
    ) else {
        panic!()
    };
    let extent = Extent2D::new(96, 96).unwrap();
    media_edit(
        &mut engine,
        MediaEdit::ConfigureMediaResolution {
            media: source.media,
            size: SizePolicy::Fixed { extent },
        },
    );
    media_edit(
        &mut engine,
        MediaEdit::ConfigureChannel {
            reference: source,
            source: ChannelSource::SolidColor {
                rgba: [1.0, 0.0, 0.0, 0.5],
            },
        },
    );
    let ScreenEditResult::Manager { snapshot } = edit(&mut engine, ScreenEdit::InspectManager) else {
        panic!()
    };
    let screen = snapshot.screens[0].id;
    let surface = snapshot.screens[0].surfaces[0].reference;
    edit(
        &mut engine,
        ScreenEdit::ConfigureSurface {
            reference: surface,
            definition: SurfaceDefinition {
                source: Some(source),
                crop: UnitRect {
                    x: 0.25,
                    y: 0.25,
                    width: 0.5,
                    height: 0.5,
                },
                quad: Quad {
                    corners: [
                        Point { x: 0.25, y: 0.125 },
                        Point { x: 0.875, y: 0.125 },
                        Point { x: 0.75, y: 0.875 },
                        Point { x: 0.125, y: 0.875 },
                    ],
                },
                ..Default::default()
            },
        },
    );
    let ScreenEditResult::MaskCreated { mask } = edit(
        &mut engine,
        ScreenEdit::AddSurfaceMask {
            reference: surface,
            shape: MaskShape::Rectangle,
        },
    ) else {
        panic!()
    };
    set(&mut engine, mask, "size", ParamValue::Vec2(0.25, 1.0));
    set(&mut engine, mask, "feather", ParamValue::Float(8.0));
    let ScreenEditResult::MaskCreated { mask } = edit(
        &mut engine,
        ScreenEdit::AddMask {
            screen,
            shape: MaskShape::Rectangle,
        },
    ) else {
        panic!()
    };
    set(&mut engine, mask, "center", ParamValue::Vec2(0.765625, 0.5));
    set(&mut engine, mask, "size", ParamValue::Vec2(0.125, 1.0));
    set(&mut engine, mask, "feather", ParamValue::Float(8.0));

    let output = OutputId::new(1).unwrap();
    let (sink, receiver) = readback_channel();
    let adapter = adapters()
        .unwrap()
        .into_iter()
        .find(|value| !value.software)
        .unwrap()
        .id;
    let runtime = VideoRuntime::spawn_d3d11(
        config(),
        D3d11Config {
            adapter,
            diagnostics: None,
            outputs: vec![OutputBinding::Readback {
                id: output,
                extent,
                frames: sink,
            }],
            output_rates: Vec::new(),
            inputs: InputLimits::default(),
        },
    )
    .unwrap();
    let mut renderer = ChannelRenderer::new(runtime, config().plan_limits);
    let request = renderer
        .publish_screen_targets(
            capture_channels(&engine, &[source], 8).unwrap(),
            Vec::new(),
            vec![ScreenRoute {
                output: Some(output),
                extent,
                screen: capture_screen(&engine, screen, 8).unwrap(),
            }],
            None,
        )
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(8);
    let frame = loop {
        let mut outcomes = Vec::new();
        renderer.drain_outcomes(&mut outcomes, NonZeroUsize::new(8).unwrap());
        for outcome in outcomes.into_iter().filter(|outcome| outcome.request == request) {
            if let OutcomeKind::Rejected(error) = outcome.result {
                panic!("{error:?}");
            }
        }
        if let Ok(frame) = receiver.recv_timeout(Duration::from_millis(20)) {
            break frame;
        }
        assert!(Instant::now() < deadline, "{:?}", renderer.snapshot().failure);
    };
    let red = |x: usize, y: usize| frame.pixels[(y * 96 + x) * 4 + 2];
    let samples = [24, 33, 48, 67, 74].map(|x| red(x, 48));
    assert!(
        (186..=190).contains(&samples[0]),
        "masking preserves translucent red: {samples:?}"
    );
    assert!(
        (90..=170).contains(&samples[1]),
        "the cropped and warped edge has partial coverage: {samples:?}"
    );
    assert_eq!(samples[2], 0);
    assert!(
        (90..=170).contains(&samples[3]),
        "the screen mask softens the output-space edge: {samples:?}"
    );
    assert_eq!(samples[4], 0);
}
