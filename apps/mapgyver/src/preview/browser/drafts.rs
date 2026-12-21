//! Short-lived output-only renderer. Never attaches to desktop surfaces,
//! playback channels, thumbnail caches, recorders or other media.
use super::*;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use golden_video::{
    plan::RenderPlan,
    runtime::{LatePolicy, PlanActivation},
};

pub(crate) const MAX_FRAMES: usize = 8;
const BUDGET: u64 = 192 * 1024 * 1024;

pub(crate) fn render(
    host: &ProductionRuntime<AppNode>,
    build: impl FnOnce(golden_video::plan::PlanLimits) -> Result<RenderPlan, String>,
    extent: Extent2D,
    check: impl Fn() -> Result<(), String>,
) -> Result<Vec<String>, String> {
    #[cfg(native_d3d11)]
    let adapter = preferred_adapter(host)?;
    #[cfg(native_d3d11)]
    let admission = query_adapter_memory(adapter)
        .map_err(|e| e.to_string())?
        .admission_limit(BUDGET)
        .map_err(|e| e.to_string())?;
    #[cfg(portable_preview)]
    let admission = BUDGET;
    let mut config = config::configuration(admission, None).video;
    config.plan_limits.max_outputs = MAX_FRAMES;
    config.frame_rate = golden_time::RationalRate::new(10, 1).unwrap();
    let plan = build(config.plan_limits)?;
    if !(1..=MAX_FRAMES).contains(&plan.outputs.len()) {
        return Err("Expected one to eight preview frames".into());
    }
    let mut receivers = Vec::new();
    let outputs = plan
        .outputs
        .iter()
        .map(|o| {
            let (frames, rx) = readback_channel();
            receivers.push(rx);
            #[cfg(native_d3d11)]
            {
                OutputBinding::Readback {
                    id: o.id,
                    extent,
                    frames,
                }
            }
            #[cfg(portable_preview)]
            {
                ReadbackOutput {
                    id: o.id,
                    extent,
                    frames,
                }
            }
        })
        .collect();
    check()?;
    #[cfg(native_d3d11)]
    let runtime = VideoRuntime::spawn_d3d11(
        config,
        D3d11Config {
            diagnostics: None,
            adapter,
            outputs,
            output_rates: vec![],
            inputs: InputLimits {
                max_sources: config::MAX_NATIVE_PRODUCERS,
                max_storage_bytes: 32 * 1024 * 1024,
            },
        },
    );
    #[cfg(portable_preview)]
    let runtime = VideoRuntime::spawn_wgpu_with_plan_readbacks(
        config,
        WgpuConfig {
            outputs,
            windows: None,
            #[cfg(linux_web)]
            dma_buf: None,
            #[cfg(macos_web)]
            io_surface: None,
        },
        vec![],
    );
    let mut runtime = runtime.map_err(|e| e.to_string())?;
    let deadline = Instant::now() + Duration::from_secs(15);
    let wait = || {
        check()?;
        if Instant::now() >= deadline {
            return Err("Timed out rendering the draft".to_owned());
        }
        std::thread::sleep(Duration::from_millis(4));
        Ok(())
    };
    while runtime.snapshot().state == RuntimeState::Starting {
        wait()?;
    }
    let epoch = runtime.read_time().map_err(|e| e.to_string())?.epoch();
    let request = runtime
        .submit_plan(
            runtime.project_epoch(),
            plan,
            PlanActivation::NextFrame(epoch),
            LatePolicy::Activate,
        )
        .map_err(|e| e.to_string())?;
    let mut outcomes = Vec::new();
    let identity = loop {
        wait()?;
        runtime.drain_outcomes(&mut outcomes, NonZeroUsize::new(8).unwrap());
        if let Some(outcome) = outcomes.drain(..).find(|o| o.request == request) {
            match outcome.result {
                OutcomeKind::Installed { generation, .. } => break generation.identity,
                OutcomeKind::Rejected(e) => return Err(e.to_string()),
                _ => return Err("Draft render plan retired".into()),
            }
        }
    };
    let mut images = Vec::with_capacity(receivers.len());
    for rx in receivers {
        let frame = loop {
            wait()?;
            if let Ok(frame) = rx.try_recv()
                && frame.plan == identity
            {
                break frame;
            }
        };
        let jpeg = encode_preview_jpeg(&frame.pixels, extent, extent, extent, 86).map_err(|e| e.to_string())?;
        if jpeg.len() > 512 * 1024 {
            return Err("Preview exceeds the review image budget".into());
        }
        images.push(STANDARD.encode(jpeg));
    }
    runtime.close();
    Ok(images)
}
