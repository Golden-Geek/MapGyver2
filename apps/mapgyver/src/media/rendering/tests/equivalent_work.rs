use super::*;
use crate::app::AppNode;
use golden_core::{
    application::ProductionRuntime,
    extensions::{ArchiveLimits, ChoiceRequest, ChoiceStatus, ExtensionChange, PackageStore},
    ui_sync::UiProjectFileSpec,
};
use golden_video::{
    native::{
        AdapterId, D3d11Config, DiagnosticContext, DiagnosticEvent, DiagnosticsConfig, GpuSampleStatus, InputLimits,
        OutputBinding,
    },
    readback::{ReadbackFrame, readback_channel},
    runtime::{OutcomeKind, RuntimeState},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    env, fs,
    path::{Path, PathBuf},
    sync::mpsc::Receiver,
};

const SOLID: [f32; 4] = [0.25, 0.5, 0.75, 1.0];
const PROVIDER: &str = "studio.equivalent-color:identity";
const WARM_SLOTS: u64 = 30;
const SLOTS: u64 = 180;
const TRIALS: usize = 3;
const WAIT: Duration = Duration::from_secs(8);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Lane {
    Direct,
    Registered,
    External,
}

impl Lane {
    fn name(self) -> &'static str {
        match self {
            Self::Direct => "direct",
            Self::Registered => "registered",
            Self::External => "external",
        }
    }
}

fn elapsed_ms(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.0
}

fn distribution(samples: impl IntoIterator<Item = f64>) -> Value {
    let mut samples: Vec<_> = samples.into_iter().collect();
    samples.sort_by(f64::total_cmp);
    if samples.is_empty() {
        return Value::Null;
    }
    let rank = |percent: usize| samples[(samples.len() * percent).div_ceil(100) - 1];
    json!({ "count": samples.len(), "p50": rank(50), "p95": rank(95), "max": rank(100) })
}

fn write(path: &Path, value: &Value) {
    fs::write(path, serde_json::to_vec_pretty(value).unwrap()).unwrap();
}

fn project(extent: Extent2D) -> (String, ChannelReference) {
    let mut scene = engine();
    let reference = create(&mut scene, MediaKind::SolidColor);
    edit(
        &mut scene,
        MediaEdit::ConfigureMediaResolution {
            media: reference.media,
            size: SizePolicy::Fixed { extent },
        },
    );
    edit(
        &mut scene,
        MediaEdit::ConfigureChannel {
            reference,
            source: ChannelSource::SolidColor { rgba: SOLID },
        },
    );
    (
        golden_core::app::to_sparse_project_json_pretty(&scene).unwrap(),
        reference,
    )
}

fn host(
    scene: &str,
    archive: &Path,
    profile: &Path,
    reference: ChannelReference,
    lane: Lane,
) -> (ProductionRuntime<AppNode>, CapturedChannels, Value) {
    let mut engine = golden_core::app::from_sparse_project_json::<AppNode>(scene).unwrap();
    golden_core::app::prepare_engine_for_runtime(&mut engine).unwrap();
    let host = ProductionRuntime::with_extension_store(
        engine,
        UiProjectFileSpec::default(),
        Some(PackageStore::open(profile, ArchiveLimits::default()).unwrap()),
    )
    .unwrap();
    let manager = host.extensions();
    let key = crate::media::prepared_color::key();
    let provider = PROVIDER.parse().unwrap();
    let requested = (lane == Lane::External).then_some(&provider);
    if lane == Lane::External {
        let selection = manager.stage_file(archive).unwrap();
        manager.apply(ExtensionChange::Enable { selection }).unwrap();
        let receipt = host
            .apply_ui_transaction(
                UiEditIntent::SetExtensionProjectChoice {
                    contract: key.to_string(),
                    project_generation: host.current_project_generation().get().to_string(),
                    registry_epoch: host.extension_registry().epoch().get().to_string(),
                    expected: None,
                    requested: Some(PROVIDER.into()),
                },
                None,
            )
            .unwrap()
            .acknowledgement;
        assert!(receipt.success, "{receipt:?}");
    }
    assert_eq!(manager.status().active.len(), usize::from(lane == Lane::External));
    let decision = host
        .invoke_extension_decision::<_, [f32; 4]>(key, ChoiceRequest::Selected(requested), SOLID)
        .unwrap();
    assert_eq!(decision.output, SOLID);
    assert_eq!(
        decision.implementation.to_string(),
        if lane == Lane::External {
            PROVIDER
        } else {
            "mapgyver:identity-color"
        }
    );
    assert_eq!(
        decision.status,
        if lane == Lane::External {
            ChoiceStatus::Selected
        } else {
            ChoiceStatus::Default
        }
    );
    let capture = host
        .capture_app(move |engine| capture_channels(engine, &[reference], 4))
        .unwrap()
        .unwrap();
    assert_eq!(capture.color_provider.as_ref(), requested);
    let decision = json!({ "provider": decision.implementation, "status": decision.status, "output": decision.output });
    (host, capture, decision)
}

fn source_preparation(
    host: &ProductionRuntime<AppNode>,
    capture: &CapturedChannels,
    reference: ChannelReference,
) -> Value {
    let mut cold = Vec::new();
    let mut cached = Vec::new();
    for _ in 0..50 {
        let mut preparation = source_preparation::SourcePreparation::default();
        for samples in [&mut cold, &mut cached] {
            let started = Instant::now();
            let (_, colors) = preparation.prepare(host, capture).unwrap();
            samples.push(elapsed_ms(started));
            let source_preparation::PreparedSource::Color(value) = colors[&reference] else {
                panic!("expected prepared solid color")
            };
            assert_eq!(value, SOLID);
        }
    }
    json!({ "uncachedMs": distribution(cold.iter().copied()), "cachedMs": distribution(cached.iter().copied()),
        "uncachedSamplesMs": cold, "cachedSamplesMs": cached })
}

fn frame(receiver: &Receiver<ReadbackFrame>, expected: &mut Vec<u8>, extent: Extent2D, serials: &mut Vec<u64>) {
    let image = match receiver.recv_timeout(Duration::from_millis(12)) {
        Ok(image) => image,
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => return,
        Err(error) => panic!("readback disconnected: {error}"),
    };
    assert_eq!(
        image.pixels.len(),
        extent.width() as usize * extent.height() as usize * 4
    );
    if expected.is_empty() {
        let pixel: [u8; 4] = image.pixels[..4].try_into().unwrap();
        let wanted = [225_u8, 188, 137, 255];
        assert!(
            wanted.into_iter().zip(pixel).all(|(want, got)| want.abs_diff(got) <= 2),
            "{pixel:?}"
        );
        assert!(image.pixels.chunks_exact(4).all(|other| other == pixel));
        *expected = image.pixels;
    } else {
        assert!(
            image.pixels == *expected,
            "equivalent work must produce byte-identical readback"
        );
    }
    assert!(serials.last().is_none_or(|last| *last < image.submission.serial));
    serials.push(image.submission.serial);
}

fn run(
    lane: Lane,
    host: &ProductionRuntime<AppNode>,
    capture: CapturedChannels,
    reference: ChannelReference,
    adapter: AdapterId,
    extent: Extent2D,
    expected: &mut Vec<u8>,
    directory: &Path,
) -> Value {
    let config = config();
    let limits = config.plan_limits;
    let id = OutputId::new(1).unwrap();
    let (sink, receiver) = readback_channel();
    let runtime = VideoRuntime::spawn_d3d11(
        config,
        D3d11Config {
            adapter,
            diagnostics: Some(DiagnosticsConfig {
                capacity: NonZeroUsize::new(8192).unwrap(),
            }),
            outputs: vec![OutputBinding::Readback {
                id,
                extent,
                frames: sink,
            }],
            output_rates: Vec::new(),
            inputs: InputLimits::default(),
        },
    )
    .unwrap();
    let mut renderer = ChannelRenderer::new(runtime, limits);
    if lane != Lane::Direct {
        renderer = renderer.with_extension_host(host);
    }
    let control = renderer.native_control().unwrap();
    let start = Instant::now();
    while renderer
        .snapshot()
        .resources
        .is_none_or(|resources| !resources.initialized)
    {
        assert!(
            start.elapsed() < WAIT,
            "D3D11 renderer failed to initialize: {:?}",
            renderer.snapshot().failure
        );
        std::thread::sleep(Duration::from_millis(2));
    }
    let baseline = control.allocations_snapshot();
    let submit_started = Instant::now();
    let request = renderer
        .publish(
            capture,
            vec![ChannelRoute {
                output: id,
                channel: reference,
            }],
        )
        .unwrap();
    let publish_ms = elapsed_ms(submit_started);
    let mut outcomes = Vec::new();
    let observed = loop {
        renderer.drain_outcomes(&mut outcomes, NonZeroUsize::new(16).unwrap());
        if let Some(outcome) = outcomes.iter().find(|row| row.request == request) {
            assert!(matches!(outcome.result, OutcomeKind::Installed { .. }), "{outcome:?}");
            if let Some(observation) = renderer.snapshot().last_frame {
                break observation;
            }
        }
        assert!(submit_started.elapsed() < WAIT, "plan did not render");
        std::thread::sleep(Duration::from_millis(1));
    };
    let installed_and_submitted_ms = elapsed_ms(submit_started);
    let warm_end = observed.frame_index + WARM_SLOTS;
    let last_index = warm_end + SLOTS;
    let mut readbacks = Vec::new();
    let deadline = Instant::now() + WAIT;
    let allocations = loop {
        frame(&receiver, expected, extent, &mut readbacks);
        let snapshot = renderer.snapshot();
        assert_eq!(snapshot.state, RuntimeState::Running, "{:?}", snapshot.failure);
        if snapshot
            .last_frame
            .is_some_and(|last| last.frame_index >= last_index + 8)
        {
            break control.allocations_snapshot();
        }
        assert!(Instant::now() < deadline, "render sampling exceeded its deadline");
    };
    let resources = renderer.snapshot().resources.unwrap();
    let retirement = renderer.retirement();
    renderer.close();
    drop(renderer);
    assert!(retirement.wait(WAIT));
    let idle = control.allocations_snapshot();
    assert_eq!(
        idle.owned_texel_bytes,
        Some(0),
        "native textures remain owned after retirement"
    );
    assert_eq!(idle.plan.live, 0);
    let mut rows = Vec::new();
    while control.drain_diagnostics(&mut rows, NonZeroUsize::new(512).unwrap()) > 0 {}
    let diagnostics = control.diagnostics_snapshot();
    assert_eq!(diagnostics.dropped_full, 0, "renderer telemetry ring overflowed");
    assert_eq!(diagnostics.clock_failures, 0);
    let slots: Vec<_> = rows
        .iter()
        .filter_map(|row| match row {
            DiagnosticEvent::Schedule(slot)
                if slot.frame_index > warm_end
                    && slot.frame_index <= last_index
                    && slot.rate_numerator == 60
                    && slot.rate_denominator == 1
                    && slot.device == observed.completion.device =>
            {
                Some(slot)
            }
            _ => None,
        })
        .collect();
    let tokens: BTreeSet<_> = slots
        .iter()
        .filter_map(|slot| slot.token.map(|token| token.serial))
        .collect();
    assert!(!tokens.is_empty() && tokens.len() <= SLOTS as usize);
    let first_slot = slots.first().expect("workload has schedule evidence");
    assert!(slots.iter().all(|slot| slot.cadence == first_slot.cadence));
    let hz = diagnostics.qpc_frequency.unwrap() as f64;
    let milliseconds = |begin: u64, end: u64| end.saturating_sub(begin) as f64 * 1000.0 / hz;
    let cpu: Vec<_> = rows
        .iter()
        .filter_map(|row| match row {
            DiagnosticEvent::FrameCpu(row)
                if row.token.device == observed.completion.device && tokens.contains(&row.token.serial) =>
            {
                Some(row)
            }
            _ => None,
        })
        .collect();
    assert_eq!(cpu.len(), tokens.len());
    let gpu: Vec<_> = rows
        .iter()
        .filter_map(|row| match row {
            DiagnosticEvent::Gpu(row)
                if row.context == DiagnosticContext::Renderer
                    && row.token.device == observed.completion.device
                    && tokens.contains(&row.token.serial) =>
            {
                Some(row)
            }
            _ => None,
        })
        .collect();
    let gpu_ms = distribution(
        gpu.iter()
            .filter(|row| row.status == GpuSampleStatus::Valid)
            .filter_map(|row| Some(row.end?.checked_sub(row.begin?)? as f64 * 1000.0 / row.frequency? as f64)),
    );
    assert!(!gpu_ms.is_null(), "GPU queries yielded no timing samples");
    let delivered = readbacks.iter().filter(|token| tokens.contains(token)).count();
    assert!(delivered > 0);
    let row = json!({
        "lane": lane.name(), "publishMs": publish_ms, "installedAndSubmittedMs": installed_and_submitted_ms,
        "nativePreparationMs": distribution(rows.iter().filter_map(|row| match row {
            DiagnosticEvent::Preparation(row) if row.succeeded => row.wall.map(|wall| milliseconds(wall.begin, wall.end)),
            _ => None,
        })),
        "cpuWallMs": distribution(cpu.iter().filter_map(|row| row.wall.map(|wall| milliseconds(wall.begin, wall.end)))),
        "cpuThreadMs": distribution(cpu.iter().filter_map(|row| row.thread_cpu.map(|time| (time.kernel_100ns + time.user_100ns) as f64 / 10000.0))),
        "gpuMs": gpu_ms, "gpuRows": gpu.len(), "scheduledSlots": SLOTS,
        "submitted": tokens.len(), "readbacks": delivered, "missedSlots": SLOTS as usize - tokens.len(),
        "missingReadbacks": tokens.len() - delivered,
        "renderedPasses": cpu.iter().map(|row| row.rendered_passes).sum::<u64>(),
        "reusedPasses": cpu.iter().map(|row| row.reused_passes).sum::<u64>(),
        "allocations": { "baseline": baseline, "live": allocations, "retired": idle,
            "retiredBytes": allocations.owned_texel_bytes.unwrap(),
            "admittedPeakBytes": resources.peak_bytes },
        "pixelSha256": format!("{:x}", Sha256::digest(&*expected)),
        "pixel": expected[..4], "diagnostics": diagnostics, "warmEnd": warm_end,
        "lastIndex": last_index, "readbackSerials": readbacks
    });
    let mut trace = fs::File::create(directory.join("native.jsonl")).unwrap();
    for item in &rows {
        use std::io::Write;
        serde_json::to_writer(&mut trace, item).unwrap();
        writeln!(trace).unwrap();
    }
    row
}

#[test]
#[ignore = "explicit X23 equivalent-work comparison on a named D3D11 adapter"]
fn equivalent_color_workload_measures_prepare_frames_and_retirement() {
    let path = |name| PathBuf::from(env::var_os(name).unwrap_or_else(|| panic!("Set {name}")));
    let directory = path("MAPGYVER_EQUIVALENT_EVIDENCE");
    fs::create_dir(&directory).unwrap();
    let archive = path("MAPGYVER_EQUIVALENT_ARCHIVE");
    let needle = env::var("MAPGYVER_EQUIVALENT_ADAPTER").expect("Set MAPGYVER_EQUIVALENT_ADAPTER");
    let devices = golden_video::native::adapters().unwrap();
    let mut matching = devices
        .iter()
        .filter(|device| !device.software && device.description.contains(&needle));
    let adapter = matching.next().expect("no hardware adapter matched");
    assert!(matching.next().is_none(), "adapter name is ambiguous");
    let extent = Extent2D::new(1920, 1080).unwrap();
    let (scene, reference) = project(extent);
    fs::write(directory.join("scene.mapgyver"), &scene).unwrap();
    let mut image = Vec::new();
    let mut results = Vec::new();
    let lanes = [Lane::Direct, Lane::Registered, Lane::External];
    for trial in 0..TRIALS {
        for offset in 0..lanes.len() {
            let lane = lanes[(trial + offset) % lanes.len()];
            let sample = directory.join(format!("{}-{}", trial + 1, lane.name()));
            fs::create_dir(&sample).unwrap();
            let (host, capture, decision) = host(&scene, &archive, &sample.join("profile"), reference, lane);
            let prepare = (lane != Lane::Direct).then(|| source_preparation(&host, &capture, reference));
            let mut observed = run(lane, &host, capture, reference, adapter.id, extent, &mut image, &sample);
            observed["decision"] = decision;
            observed["sourcePreparation"] = json!(prepare);
            write(&sample.join("result.json"), &observed);
            println!(
                "{} frames={} readbacks={} gpu={} publish_ms={}",
                sample.display(),
                observed["submitted"],
                observed["readbacks"],
                observed["gpuMs"],
                observed["publishMs"]
            );
            results.push(observed);
        }
    }
    write(
        &directory.join("verification.json"),
        &json!({
            "result": "pass", "adapter": adapter, "extent": extent, "cadenceHz": 60,
            "consumers": 1, "archiveSha256": format!("{:x}", Sha256::digest(fs::read(archive).unwrap())),
            "measurements": results
        }),
    );
}
