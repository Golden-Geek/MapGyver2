//! Short-lived renderer for private readbacks of staged plans and captured channels.
use super::*;
use crate::media::{CapturedChannels, protocol::ChannelReference, rendering::ChannelRoute};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use golden_video::{
    plan::{PlanLimits, RenderPlan},
    runtime::{LatePolicy, PlanActivation},
};

pub(crate) const MAX_FRAMES: usize = 8;
const BUDGET: u64 = 192 * 1024 * 1024;

enum Draft {
    Plan(RenderPlan),
    Channel {
        capture: Box<CapturedChannels>,
        channel: ChannelReference,
        root: std::path::PathBuf,
    },
}

pub(crate) fn render(
    host: &ProductionRuntime<AppNode>,
    build: impl FnOnce(PlanLimits) -> Result<RenderPlan, String>,
    extent: Extent2D,
    check: impl Fn() -> Result<(), String>,
) -> Result<Vec<String>, String> {
    render_draft(host, |limits| build(limits).map(Draft::Plan), extent, check)
}

pub(crate) fn render_channel(
    host: &ProductionRuntime<AppNode>,
    capture: CapturedChannels,
    channel: ChannelReference,
    root: std::path::PathBuf,
    extent: Extent2D,
    check: impl Fn() -> Result<(), String>,
) -> Result<String, String> {
    render_draft(
        host,
        |_| {
            Ok(Draft::Channel {
                capture: Box::new(capture),
                channel,
                root,
            })
        },
        extent,
        check,
    )?
    .into_iter()
    .next()
    .ok_or_else(|| "Missing rendered frame".into())
}

fn render_draft(
    host: &ProductionRuntime<AppNode>,
    build: impl FnOnce(PlanLimits) -> Result<Draft, String>,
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
    let mut config = config::configuration(admission, None);
    config.video.plan_limits.max_outputs = MAX_FRAMES;
    config.video.frame_rate = golden_time::RationalRate::new(10, 1).unwrap();
    let limits = config.video.plan_limits;
    let draft = build(limits)?;
    let ids = match &draft {
        Draft::Plan(plan) => plan.outputs.iter().map(|o| o.id).collect::<Vec<_>>(),
        Draft::Channel { .. } => vec![OutputId::new(1).unwrap()],
    };
    if !(1..=MAX_FRAMES).contains(&ids.len()) {
        return Err("Expected one to eight preview frames".into());
    }
    let mut receivers = Vec::new();
    let outputs = ids
        .into_iter()
        .map(|id| {
            let (frames, rx) = readback_channel();
            receivers.push(rx);
            #[cfg(native_d3d11)]
            {
                OutputBinding::Readback { id, extent, frames }
            }
            #[cfg(portable_preview)]
            {
                ReadbackOutput { id, extent, frames }
            }
        })
        .collect();
    check()?;
    #[cfg(native_d3d11)]
    let runtime = VideoRuntime::spawn_d3d11(
        config.video,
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
        config.video,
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
    if let Draft::Channel { capture, channel, root } = draft {
        let current = capture.clone();
        let wait = || {
            wait()?;
            if !current.is_current() || !current.extension_sources_are_current(host.extension_registry().epoch()) {
                return Err("A draft image source changed during capture".into());
            }
            Ok(())
        };
        let mut renderer = ChannelRenderer::new(runtime, limits).with_extension_host(host);
        renderer.ignore_media_activity();
        renderer.enable_pictures(&root, config.pictures, None)?;
        #[cfg(feature = "video-files")]
        renderer.enable_videos(&root, None)?;
        let notifier = golden_io::WorkerNotifier::new(|| {});
        #[cfg(native_d3d11)]
        renderer.enable_shaders(&root, notifier.clone())?;
        renderer.enable_particles(notifier);
        let route = ChannelRoute {
            channel,
            output: OutputId::new(1).unwrap(),
        };
        renderer.publish(*capture, vec![route])?;
        let result = read_channel(&mut renderer, channel, &receivers[0], extent, wait);
        renderer.close();
        return result.map(|image| vec![image]);
    }
    let Draft::Plan(plan) = draft else { unreachable!() };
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
        images.push(encode(frame, extent)?);
    }
    runtime.close();
    Ok(images)
}

fn read_channel(
    renderer: &mut ChannelRenderer,
    channel: ChannelReference,
    receiver: &Receiver<ReadbackFrame>,
    extent: Extent2D,
    wait: impl Fn() -> Result<(), String>,
) -> Result<String, String> {
    let mut outcomes = Vec::new();
    let mut installed = None;
    loop {
        wait()?;
        if renderer.refresh()?.is_some() {
            installed = None;
        }
        renderer.drain_outcomes(&mut outcomes, NonZeroUsize::new(8).unwrap());
        for outcome in outcomes.drain(..) {
            if Some(outcome.request) == renderer.latest_request() {
                match outcome.result {
                    OutcomeKind::Installed { generation, .. } => installed = Some(generation.identity),
                    OutcomeKind::Rejected(e) => return Err(e.to_string()),
                    _ => return Err("Draft render plan retired".into()),
                }
            }
        }
        if let Some(output) = renderer.channels().iter().find(|output| output.reference == channel)
            && let Some(error) = &output.extension_failure
        {
            return Err(error.to_string());
        }
        let state = renderer.snapshot();
        if state.state == RuntimeState::Stopped {
            return Err(state
                .failure
                .map_or_else(|| "Draft renderer stopped".into(), |error| error.to_string()));
        }
        if !renderer.draft_inputs_pending()
            && let Some(identity) = installed
            && let Ok(frame) = receiver.try_recv()
            && frame.plan == identity
        {
            return encode(frame, extent);
        }
    }
}

fn encode(frame: ReadbackFrame, extent: Extent2D) -> Result<String, String> {
    let jpeg = encode_preview_jpeg(&frame.pixels, extent, extent, extent, 86).map_err(|e| e.to_string())?;
    if jpeg.len() > 512 * 1024 {
        return Err("Preview exceeds the review image budget".into());
    }
    Ok(STANDARD.encode(jpeg))
}
