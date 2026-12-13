use std::{
    collections::HashMap,
    fs::File,
    io::BufWriter,
    num::{NonZeroU64, NonZeroUsize},
    path::PathBuf,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use golden_core::{app::load_sparse_project_file, extensions::ExtensionStore};
use golden_video::{
    AlphaMode, ColorEncoding, Extent2D, OutputId, PixelFormat, TextureDescriptor,
    native::{
        D3d11Config, DiagnosticCapture, DiagnosticCaptureLimits, DiagnosticsConfig, InputLimits, OutputBinding,
        adapters, query_adapter_memory,
    },
    plan::RenderOperation,
    runtime::{LatePolicy, PlanActivation, VideoRuntime},
};

use super::{ChannelRenderer, close, renderer};
use crate::{
    app::AppEngine,
    media::{
        extensions,
        rendering::{
            PreviewLayout,
            plan::{self, Previous, Sources, Targets},
        },
    },
    preview::{capture::capture_presentation, config},
};

#[test]
#[ignore = "requires packed sample extensions and a hardware D3D11 adapter"]
fn compare_extension_screen_1080p60() {
    let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/media-extensions");
    let traces = PathBuf::from(std::env::var_os("MAPGYVER_M20_TRACE_DIR").expect("trace output directory"));
    std::fs::create_dir_all(&traces).unwrap();
    let adapter = if let Ok(key) = std::env::var("MAPGYVER_M20_ADAPTER") {
        adapters()
            .unwrap()
            .into_iter()
            .find(|adapter| !adapter.software && adapter.id.key() == key)
    } else {
        adapters().unwrap().into_iter().find(|adapter| !adapter.software)
    }
    .expect("hardware adapter");
    let scratch = tempfile::tempdir().unwrap();
    let mut capabilities = extensions::capabilities();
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
    let store = ExtensionStore::new(scratch.path().join("extensions"));
    for variable in ["MAPGYVER_TEST_DRAWING_PACKAGE", "MAPGYVER_TEST_SLIME_PACKAGE"] {
        let archive = PathBuf::from(std::env::var_os(variable).expect(variable));
        store.install(&archive, &capabilities).unwrap();
    }
    let discovery = Arc::new(store.discover(&capabilities, &[]).unwrap());
    assert!(discovery.issues.is_empty(), "{:?}", discovery.issues);
    for (name, expected_compute) in [("drawing", 0), ("slime", 1)] {
        let filename = format!("{name}-1080p60.mapgyver");
        let project = scratch.path().join(&filename);
        std::fs::copy(fixtures.join(filename), &project).unwrap();
        let mut engine: AppEngine = load_sparse_project_file(project).unwrap();
        engine.set_extension_discovery(Some(discovery.clone()));
        extensions::configure(&mut engine).unwrap();
        engine.apply_edits().unwrap();
        let mut capture = capture_presentation(&engine, &[], config::MAX_CAPTURE_CHANNELS, 128, &[]).unwrap();
        let extent = Extent2D::new(1920, 1080).unwrap();
        assert_eq!(capture.screens.len(), 1);
        assert_eq!(capture.screens[0].extent, extent);
        assert_eq!(capture.outputs.len(), 1);
        let output = OutputId::new(2).unwrap();
        capture.screens[0].output = Some(output);
        let maximum = query_adapter_memory(adapter.id)
            .unwrap()
            .admission_limit(u64::MAX)
            .unwrap();
        let cfg = config::configuration(maximum, None).video;
        let probe = renderer();
        let mut observations = probe.source_observations();
        observations.gpu_procedures = true;
        close(probe);
        let mut next = PreviewLayout::RESERVED_TEXTURES;
        let prepared = plan::build(
            &capture.channels,
            Targets {
                routes: &[],
                screens: &capture.screens,
                preview: None,
            },
            Previous {
                channels: &HashMap::new(),
                screens: &HashMap::new(),
                preview_images: &HashMap::new(),
            },
            &mut next,
            cfg.plan_limits,
            Sources {
                observations: &observations,
                pictures: None,
                particles: None,
                shaders: None,
                #[cfg(feature = "video-files")]
                videos: None,
                calibration: &mut Default::default(),
            },
        )
        .unwrap();
        assert_eq!(
            prepared
                .submission
                .plan
                .passes
                .iter()
                .filter(|pass| matches!(pass.operation, RenderOperation::Compute(_)))
                .count(),
            expected_compute
        );

        for mode in ["sdk", "direct"] {
            let trace_file = traces.join(format!("{name}-{mode}.jsonl"));
            let mut runtime = VideoRuntime::spawn_d3d11(
                cfg.clone(),
                D3d11Config {
                    adapter: adapter.id,
                    diagnostics: Some(DiagnosticsConfig {
                        capacity: NonZeroUsize::new(16384).unwrap(),
                    }),
                    inputs: InputLimits {
                        max_sources: config::MAX_NATIVE_PRODUCERS,
                        max_storage_bytes: 256 * 1024 * 1024,
                    },
                    outputs: vec![OutputBinding::Spout {
                        id: output,
                        name: format!("M20 {mode} {name} {}", std::process::id()),
                        descriptor: TextureDescriptor {
                            extent,
                            format: PixelFormat::Bgra8Unorm,
                            color_encoding: ColorEncoding::Srgb,
                            alpha_mode: AlphaMode::Straight,
                        },
                    }],
                    output_rates: vec![(output, golden_time::RationalRate::new(60, 1).unwrap())],
                },
            )
            .unwrap();
            let control = runtime.d3d11_control().unwrap();
            let diagnostics = DiagnosticCapture::spawn(
                control.clone(),
                BufWriter::new(File::create(trace_file).unwrap()),
                DiagnosticCaptureLimits {
                    max_bytes: NonZeroU64::new(64 * 1024 * 1024).unwrap(),
                    max_duration: Duration::from_secs(30),
                },
                None,
            )
            .unwrap();
            if mode == "sdk" {
                let mut renderer = ChannelRenderer::new(runtime, cfg.plan_limits);
                renderer
                    .publish_screen_targets(capture.channels.clone(), Vec::new(), capture.screens.clone(), None)
                    .unwrap();
                let started = Instant::now();
                while control.snapshot().accepted_outputs < 600 && started.elapsed() < Duration::from_secs(15) {
                    renderer.refresh().unwrap();
                    thread::sleep(Duration::from_millis(10));
                }
                close(renderer);
            } else {
                // Use the same authored render plan and output through Golden's runtime
                // directly. Both measurements use a single Screen without a window or encoder.
                let epoch = runtime.read_time().unwrap().epoch();
                runtime
                    .submit_plan(
                        runtime.project_epoch(),
                        prepared.submission.plan.clone(),
                        PlanActivation::NextFrame(epoch),
                        LatePolicy::Activate,
                    )
                    .unwrap();
                let started = Instant::now();
                while control.snapshot().accepted_outputs < 600 && started.elapsed() < Duration::from_secs(15) {
                    thread::sleep(Duration::from_millis(10));
                }
                let retirement = runtime.retirement();
                runtime.close();
                drop(runtime);
                assert!(retirement.wait(Duration::from_secs(5)));
            }
            let diagnostics = diagnostics.finish().unwrap();
            let accepted = control.snapshot().accepted_outputs;
            assert!(accepted >= 600, "{mode} {name} accepted only {accepted} frames");
            assert_eq!(diagnostics.diagnostics.dropped_full, 0);
        }
    }
}
