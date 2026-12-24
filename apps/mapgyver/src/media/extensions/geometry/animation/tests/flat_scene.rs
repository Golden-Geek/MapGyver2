//! Opt-in measurement of the installed flat geometry source, including its
//! actual motion sampler and one 1080p Color output with BGRA readback.
use crate::{
    app::AppNode,
    media::{
        capture::{CaptureTime, CapturedChannels, capture_channels_with_time},
        extensions::CapturedSource,
        protocol::{ChannelReference, MEDIA_NAMESPACE, MEDIA_OPERATION, MediaEdit, SizePolicy},
        rendering::{ChannelRenderer, ChannelRoute},
    },
};
use golden_core::{
    app::{create_new_project_engine, from_sparse_project_json, prepare_engine_for_runtime},
    application::{ProductionRuntime, ProjectReplacement},
    extensions::{ArchiveLimits, PackageStore},
    parameter::{ParamValue, ParameterEventBehaviour},
    ui_sync::{UiEditIntent, UiProjectFileSpec},
};
use golden_time::{MonotonicTime, PlaybackRate, ShowPosition, SystemClock, TimeAuthority, TimeSnapshot};
use golden_video::{
    Extent2D, OutputId,
    native::{self, D3d11Config, DiagnosticEvent, DiagnosticsConfig, InputLimits, OutputBinding},
    procedure::ProcedureFrameParameters,
    readback::readback_channel,
    runtime::{OutcomeKind, VideoRuntime},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    num::NonZeroUsize,
    path::PathBuf,
    time::{Duration, Instant},
};

const WAIT: Duration = Duration::from_secs(12);
const WARMUP: u64 = 60;
const SLOTS: u64 = 180;

fn distribution(samples: impl IntoIterator<Item = f64>) -> Value {
    let mut sorted: Vec<_> = samples.into_iter().collect();
    assert!(!sorted.is_empty());
    sorted.sort_by(f64::total_cmp);
    let rank = |p: usize| sorted[(sorted.len() * p).div_ceil(100) - 1];
    json!({"count":sorted.len(), "p50":rank(50), "p95":rank(95), "p99":rank(99), "max":rank(100)})
}

fn capture(host: &ProductionRuntime<AppNode>, reference: ChannelReference, clock: CaptureTime) -> CapturedChannels {
    host.capture_app(move |engine| capture_channels_with_time(engine, &[reference], 4, clock, &[]))
        .unwrap()
        .unwrap()
}

fn sample_cpu(host: &ProductionRuntime<AppNode>, channels: &CapturedChannels, time: TimeSnapshot) -> Value {
    let Some(CapturedSource::Geometry(source)) = &channels.channels[0].extension_source else {
        panic!("expected installed geometry source");
    };
    let prepared = source.prepare(host).unwrap();
    let (descriptor, stream) = prepared.texture.unwrap();
    let rows = descriptor.extent.height();
    assert_eq!(rows, 64);
    let motion = source.motion.as_ref().unwrap();
    let mut uniforms = source.data.parameters.to_vec();
    let mut samples = Vec::new();
    for frame in 0..WARMUP + SLOTS {
        let at = time
            .at_monotonic(MonotonicTime::from_nanos(
                time.monotonic().as_nanos() + frame * 1_000_000_000 / 60,
            ))
            .unwrap();
        let start = Instant::now();
        motion.apply(at, &mut uniforms);
        let image = stream.sample_at(at).unwrap().image.unwrap();
        let ms = start.elapsed().as_secs_f64() * 1000.;
        assert_eq!(image.pixels().len(), source.data.values.len() * 16);
        std::hint::black_box((&uniforms, &image));
        if frame >= WARMUP {
            samples.push(ms);
        }
    }
    json!({"rows":rows, "instances":source.data.instances, "resolve":source.resolve,
        "uniformBytes":uniforms.len()*16, "textureBytes":source.data.values.len()*16,
        "sampleAndPackMs":distribution(samples)})
}

fn child<'a>(node: &'a Value, name: &str) -> &'a Value {
    node["children"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["meta"]["decl_id"] == name)
        .unwrap()
}

fn measure(events: &[DiagnosticEvent], warm_end: u64, hz: f64, images: &[u64]) -> Value {
    use native::{DiagnosticContext, GpuSampleStatus, GpuStage, GpuWork};
    use std::collections::{BTreeMap, BTreeSet};

    let tokens: BTreeSet<_> = events
        .iter()
        .filter_map(|event| match event {
            DiagnosticEvent::Schedule(slot) if slot.frame_index > warm_end && slot.frame_index <= warm_end + SLOTS => {
                assert_eq!((slot.rate_numerator, slot.rate_denominator), (60, 1));
                slot.token.map(|t| t.serial)
            }
            _ => None,
        })
        .collect();
    let gpu: BTreeMap<_, _> = events
        .iter()
        .filter_map(|event| match event {
            DiagnosticEvent::Gpu(row)
                if row.context == DiagnosticContext::Renderer
                    && row.status == GpuSampleStatus::Valid
                    && tokens.contains(&row.token.serial) =>
            {
                Some((row.token.serial, row))
            }
            _ => None,
        })
        .collect();
    let mut cpu = Vec::new();
    let mut uploads = Vec::new();
    let mut bytes = 0;
    let mut draws = BTreeSet::new();
    let mut raster = BTreeMap::<u32, Vec<f64>>::new();
    let mut submitted = Vec::new();
    for event in events {
        match event {
            DiagnosticEvent::FrameCpu(row) if tokens.contains(&row.token.serial) => {
                let wall = row.wall.unwrap();
                cpu.push((wall.end - wall.begin) as f64 * 1000. / hz);
                submitted.push(wall.begin);
            }
            DiagnosticEvent::ImageUpload(row) if tokens.contains(&row.token.serial) => {
                let api = row.cpu.unwrap();
                uploads.push((api.end - api.begin) as f64 * 1000. / hz);
                assert_eq!(row.rows, 64);
                assert_eq!(row.bytes, u64::from(row.row_pitch) * 64);
                bytes += row.bytes;
            }
            DiagnosticEvent::Procedure(row) if tokens.contains(&row.token.serial) && row.vertices_per_instance > 0 => {
                draws.insert((row.elements, row.vertices_per_instance));
            }
            DiagnosticEvent::GpuPass(row) if gpu.contains_key(&row.token.serial) => {
                if let GpuWork::Render {
                    width,
                    height,
                    stage: GpuStage::Raster(_),
                    ..
                } = row.work
                {
                    assert_eq!((width, height), (1920, 1080));
                    raster
                        .entry(row.ordinal)
                        .or_default()
                        .push((row.end - row.begin) as f64 * 1000. / gpu[&row.token.serial].frequency.unwrap() as f64);
                }
            }
            _ => {}
        }
    }
    assert_eq!(cpu.len(), tokens.len());
    assert!(tokens.len() <= SLOTS as usize && gpu.len() >= tokens.len() / 2);
    assert!(!draws.is_empty() && !raster.is_empty());
    let raster_ms: BTreeMap<_, _> = raster
        .into_iter()
        .map(|(ordinal, times)| (ordinal, distribution(times)))
        .collect();
    let interval_ms = distribution(submitted.windows(2).map(|w| (w[1] - w[0]) as f64 * 1000. / hz));
    let readbacks = images.iter().filter(|s| tokens.contains(s)).count();
    assert!(readbacks > 0);
    let gpu_ms = distribution(
        gpu.values()
            .map(|g| (g.end.unwrap() - g.begin.unwrap()) as f64 * 1000. / g.frequency.unwrap() as f64),
    );
    let render_ms = distribution(gpu.values().map(|g| {
        (g.renderer_render_end.unwrap() - g.renderer_inputs_end.unwrap()) as f64 * 1000. / g.frequency.unwrap() as f64
    }));
    json!({
        "submitted": tokens.len(), "readbacks": readbacks, "submitIntervalMs":interval_ms,
        "cpuWallMs": distribution(cpu), "gpuMs": gpu_ms, "gpuRenderMs": render_ms,
        "rasterMsByOrdinal": raster_ms, "drawElementsAndVertices": draws,
        "textureUploadBytes": bytes, "uploadApiMs": distribution(uploads)
    })
}

#[test]
#[ignore = "requires an installed D3D11 adapter, a Previs archive and the optics carriage example"]
fn flat_scene_baseline() {
    let path = |name| PathBuf::from(env::var_os(name).unwrap_or_else(|| panic!("Set {name}")));
    let archive = path("MAPGYVER_TEST_PREVIS_ARCHIVE");
    let project = fs::read_to_string(path("MAPGYVER_TEST_PREVIS_EXAMPLE")).unwrap();
    let output = path("MAPGYVER_SCENE_BASELINE");
    let needle = env::var("MAPGYVER_SCENE_ADAPTER").unwrap();
    let adapters = native::adapters().unwrap();
    let mut matches = adapters
        .iter()
        .filter(|a| !a.software && a.description.contains(&needle));
    let adapter = matches.next().expect("expected matching hardware");
    assert!(matches.next().is_none());
    let extent = Extent2D::new(1920, 1080).unwrap();
    let profile = tempfile::tempdir().unwrap();
    let mut engine = create_new_project_engine::<AppNode>().unwrap();
    prepare_engine_for_runtime(&mut engine).unwrap();
    let host = ProductionRuntime::with_extension_store(
        engine,
        UiProjectFileSpec::default(),
        Some(PackageStore::open(profile.path(), ArchiveLimits::default()).unwrap()),
    )
    .unwrap();
    let selection = host.extensions().install_local_file(&archive).unwrap();
    host.replace_project(ProjectReplacement {
        engine: from_sparse_project_json(&project).unwrap(),
        project_file: UiProjectFileSpec::default(),
        reason: "Flat scene measurement".into(),
        recover: false,
    })
    .unwrap();
    let document: Value = serde_json::from_str(&project).unwrap();
    let manager = document["root"]["children"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["type"] == "mapgyver.media.manager")
        .unwrap();
    let media = &manager["children"][0];
    let reference: ChannelReference = serde_json::from_value(json!({
        "media":media["uuid"], "channel":child(child(media,"channels"),"view/color")["uuid"]
    }))
    .unwrap();
    let settings = child(child(media, "parameters"), "extension_settings");
    // The timeline overrides camera and lighting values at the playhead. Wire opacity is untracked.
    let opacity = serde_json::from_value(child(child(settings, "render"), "opacity")["uuid"].clone()).unwrap();
    let opacity = host
        .capture_app(move |engine| engine.node_id_by_uuid(opacity).unwrap())
        .unwrap();
    let apply = |intent| {
        let ack = host.apply_ui_transaction(intent, None).unwrap().acknowledgement;
        assert!(ack.success, "{ack:?}");
    };
    apply(UiEditIntent::InvokeAppOperation {
        namespace: MEDIA_NAMESPACE.into(),
        operation: MEDIA_OPERATION.into(),
        payload: serde_json::to_value(MediaEdit::ConfigureMediaResolution {
            media: reference.media,
            size: SizePolicy::Fixed { extent },
        })
        .unwrap(),
    });
    let time = TimeAuthority::new(SystemClock::new(), ShowPosition::from_nanos(0), PlaybackRate::NORMAL)
        .unwrap()
        .sample()
        .unwrap();
    let mut trials = Vec::new();
    for _ in 0..3 {
        let channels = capture(&host, reference, CaptureTime::Recording(time));
        let cpu = sample_cpu(&host, &channels, time);
        let memory = native::query_adapter_memory(adapter.id).unwrap();
        let config = crate::preview::config::configuration(memory.admission_limit(u64::MAX).unwrap(), None).video;
        let limits = config.plan_limits;
        let id = OutputId::new(1).unwrap();
        let (sink, receiver) = readback_channel();
        let runtime = VideoRuntime::spawn_d3d11_with_pass_timing(
            config,
            D3d11Config {
                adapter: adapter.id,
                diagnostics: Some(DiagnosticsConfig {
                    capacity: NonZeroUsize::new(16384).unwrap(),
                }),
                outputs: vec![OutputBinding::Readback {
                    id,
                    extent,
                    frames: sink,
                }],
                output_rates: vec![],
                inputs: InputLimits::default(),
            },
        )
        .unwrap();
        let mut renderer = ChannelRenderer::new(runtime, limits).with_extension_host(&host);
        let control = renderer.native_control().unwrap();
        let route = ChannelRoute {
            output: id,
            channel: reference,
        };
        let publish = |renderer: &mut ChannelRenderer, capture| {
            let request = renderer.publish(capture, vec![route]).unwrap();
            let start = Instant::now();
            let mut outcomes = Vec::new();
            loop {
                renderer.drain_outcomes(&mut outcomes, NonZeroUsize::new(16).unwrap());
                if let Some(outcome) = outcomes.iter().find(|o| o.request == request) {
                    let OutcomeKind::Installed { generation, .. } = &outcome.result else {
                        panic!("{outcome:?}")
                    };
                    return generation.identity;
                }
                assert!(start.elapsed() < WAIT, "{:?}", renderer.snapshot().failure);
                std::thread::sleep(Duration::from_millis(1));
            }
        };
        let plan = publish(&mut renderer, channels);
        let start = Instant::now();
        let first = loop {
            if let Some(frame) = renderer.snapshot().last_frame {
                assert_eq!(frame.identity, plan);
                break frame;
            }
            assert!(start.elapsed() < WAIT);
            std::thread::sleep(Duration::from_millis(1));
        };
        let warm_end = first.frame_index + WARMUP;
        let mut images = Vec::new();
        while renderer.snapshot().last_frame.unwrap().frame_index < warm_end + SLOTS + 8 {
            assert!(start.elapsed() < WAIT, "{:?}", renderer.snapshot().failure);
            if let Ok(frame) = receiver.recv_timeout(Duration::from_millis(50)) {
                assert_eq!(frame.plan, plan);
                images.push(frame.submission.serial);
            }
        }
        let allocation = control.allocations_snapshot();
        let live_memory = native::query_adapter_memory(adapter.id).unwrap();
        // Bracket an ordinary paused parameter edit through the first readback of that exact plan.
        let mut latency = Vec::new();
        let mut last = None;
        for i in 0..24 {
            let start = Instant::now();
            apply(UiEditIntent::SetParam {
                node: opacity,
                value: ParamValue::Float(if i % 2 == 0 { 0.75 } else { 0.0 }),
                behaviour: ParameterEventBehaviour::Append,
            });
            let plan = publish(&mut renderer, capture(&host, reference, CaptureTime::Live(None)));
            let frame = loop {
                let frame = receiver.recv_timeout(WAIT.saturating_sub(start.elapsed())).unwrap();
                if frame.plan == plan {
                    break frame;
                }
            };
            if i >= 4 {
                latency.push(start.elapsed().as_secs_f64() * 1000.);
            }
            assert_eq!(frame.pixels.len(), 1920 * 1080 * 4);
            let digest = Sha256::digest(frame.pixels);
            assert_ne!(last.replace(digest), Some(digest));
        }
        let retirement = renderer.retirement();
        renderer.close();
        drop(renderer);
        assert!(retirement.wait(WAIT));
        assert_eq!(control.allocations_snapshot().owned_texel_bytes, Some(0));
        let mut events = Vec::new();
        while control.drain_diagnostics(&mut events, NonZeroUsize::new(512).unwrap()) > 0 {}
        let stats = control.diagnostics_snapshot();
        assert_eq!(stats.dropped_full, 0);
        assert_eq!(stats.clock_failures, 0);
        let render = measure(&events, warm_end, stats.qpc_frequency.unwrap() as f64, &images);
        trials.push(
            json!({"cpu":cpu,"render":render,"edit":"render/opacity", "editToReadbackMs":distribution(latency),
            "allocations":allocation,"before":memory,"live":live_memory}),
        );
    }
    let report = json!({"adapter":adapter,"extent":extent,"rateHz":60,"warmupSlots":WARMUP,"slots":SLOTS,
        "package":selection,"projectSha256":format!("{:x}",Sha256::digest(project)),"trials":trials});
    fs::write(output, serde_json::to_vec_pretty(&report).unwrap()).unwrap();
}
