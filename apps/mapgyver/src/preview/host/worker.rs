use crate::{
    app::AppNode,
    media::rendering::{ChannelRenderer, PreviewLayout},
    preview::{
        browser::{
            native_desktop::{self as browser, Frames},
            textures,
        },
        capture::{CapturedPreview, capture_presentation_at, capture_presentation_with_time},
        layout::PreviewOutputs,
        live_recording::LiveRecording,
        protocol::{PREVIEW_INSTALLATION_EVENT, PREVIEW_STATUS_EVENT, PreviewSource, PreviewStatus},
        recording::RecordingDemand,
    },
};
use golden_core::{app::NativePresentationStop, application::ProductionRuntime};
use golden_io::WorkerNotifier;
use golden_video::native::{
    AdapterInfo, D3d11Config, D3d11Control, InputLimits, OutputAttachment, OutputBinding, OutputState, WindowTarget,
    query_adapter_memory,
};
use golden_video::preview::{HostViewport, PreviewController, PreviewReceiver};
use golden_video::runtime::{CompletionToken, GenerationInfo, OutcomeKind, RequestId, VideoRuntime};
use golden_video::{AlphaMode, ColorEncoding, Extent2D, OutputId, PixelFormat, TextureDescriptor};
use std::{
    io,
    num::NonZeroUsize,
    sync::{Arc, Mutex, mpsc},
    time::{Duration, Instant},
};
use tauri::Emitter;

struct Owner {
    renderer: ChannelRenderer,
    browser: Frames,
    recording: LiveRecording,
    gpu: String,
    targets: Vec<super::targets::Target>,
    outputs: Vec<ScreenOutput>,
    retired_windows: Vec<OutputAttachment>,
    pending_outputs: Option<OutputUpdate>,
    escapes: Vec<(super::targets::Target, Arc<std::sync::atomic::AtomicBool>)>,
    diagnostics: Option<super::diagnostics::Capture>,
}

struct ScreenOutput {
    id: OutputId,
    attachment: OutputAttachment,
    window: Option<Arc<super::output_windows::WindowLease>>,
    #[cfg(target_arch = "x86_64")]
    omt: Option<super::omt_output::Publisher>,
}

struct OutputUpdate {
    targets: Vec<super::targets::Target>,
    added: Vec<ScreenOutput>,
    receipt: mpsc::Receiver<Result<(), String>>,
}

impl Drop for Owner {
    fn drop(&mut self) {
        let pictures = self.renderer.picture_retirement();
        #[cfg(feature = "video-files")]
        let videos = self.renderer.video_retirement();
        self.renderer.close();
        while !self.renderer.retirement().wait(Duration::from_millis(20)) {}
        if let Some(pictures) = pictures {
            while !pictures.wait(Duration::from_millis(20)) {}
        }
        #[cfg(feature = "video-files")]
        if let Some(videos) = videos {
            while !videos.wait(Duration::from_millis(20)) {}
        }
        self.pending_outputs.take();
        self.outputs.clear();
        if let Some(capture) = self.diagnostics.take() {
            capture.finish();
        }
    }
}

impl Owner {
    fn sync_outputs(
        &mut self,
        desired: &[super::targets::Target],
        windows: &mut super::output_windows::OutputWindows,
        notifier: WorkerNotifier,
    ) -> Result<Option<bool>, String> {
        self.retired_windows.retain(OutputAttachment::window_lease_retained);
        let changed = if let Some(update) = &self.pending_outputs {
            let result = match update.receipt.try_recv() {
                Ok(result) => result,
                Err(mpsc::TryRecvError::Empty)
                    if self.renderer.snapshot().state != golden_video::runtime::RuntimeState::Stopped =>
                {
                    return Ok(None);
                }
                Err(_) => Err("The native renderer stopped during the output update".into()),
            };
            let update = self.pending_outputs.take().unwrap();
            if let Err(error) = result {
                windows.retain(&self.targets);
                return Err(error);
            }
            self.outputs.retain(|output| {
                let keep = update.targets.iter().any(|target| target.id == output.id);
                if !keep && output.window.is_some() {
                    self.retired_windows.push(output.attachment.clone());
                }
                keep
            });
            self.outputs.extend(update.added);
            self.targets = update.targets;
            windows.retain(&self.targets);
            true
        } else {
            false
        };
        if !super::targets::same_bindings(&self.targets, desired) {
            let added = desired
                .iter()
                .filter(|target| !self.outputs.iter().any(|output| output.id == target.id))
                .map(|target| ScreenOutput::new(target, windows, notifier.clone()))
                .collect::<Result<Vec<_>, _>>();
            let pending = added.and_then(|added| {
                let attachments = desired
                    .iter()
                    .map(|target| {
                        self.outputs
                            .iter()
                            .chain(&added)
                            .find(|output| output.id == target.id)
                            .expect("each target has an attachment")
                            .attachment
                            .clone()
                    })
                    .chain(self.recording.active_attachment())
                    .collect();
                let receipt = self.renderer.replace_native_outputs(attachments)?;
                Ok(OutputUpdate {
                    targets: desired.to_vec(),
                    added,
                    receipt,
                })
            });
            match pending {
                Ok(update) => self.pending_outputs = Some(update),
                Err(error) => {
                    windows.retain(&self.targets);
                    return Err(error);
                }
            }
            return Ok(None);
        }
        if changed || self.targets != desired {
            windows.update_bounds(desired)?;
            self.escapes = desired
                .iter()
                .filter_map(|target| {
                    let window = self
                        .outputs
                        .iter()
                        .find(|output| output.id == target.id)?
                        .window
                        .as_ref()?;
                    Some((target.clone(), window.pressed.clone()))
                })
                .collect();
            self.targets = desired.to_vec();
        }
        Ok(Some(changed))
    }

    fn process_input(&self, runtime: &ProductionRuntime<AppNode>) {
        use crate::screens::protocol::{SCREEN_NAMESPACE, SCREEN_OPERATION, ScreenEdit};
        use golden_core::application::ProjectTransactions;
        for (target, pressed) in &self.escapes {
            if !pressed.swap(false, std::sync::atomic::Ordering::AcqRel) {
                continue;
            }
            let edit = ScreenEdit::DisableOutput {
                project: target.project,
                screen: target.screen,
                target: target.authored.clone(),
            };
            let result = serde_json::to_value(edit)
                .map_err(|error| error.to_string())
                .and_then(|payload| {
                    runtime
                        .apply_transaction(golden_core::ui_sync::UiEditIntent::InvokeAppOperation {
                            namespace: SCREEN_NAMESPACE.into(),
                            operation: SCREEN_OPERATION.into(),
                            payload,
                        })
                        .map_err(|error| error.to_string())
                });
            if let Err(error) = result {
                eprintln!("[mapgyver-output] Escape request ignored: {error}");
            }
        }
    }
}

impl ScreenOutput {
    fn new(
        target: &super::targets::Target,
        windows: &mut super::output_windows::OutputWindows,
        notifier: WorkerNotifier,
    ) -> Result<Self, String> {
        #[cfg(target_arch = "x86_64")]
        if let crate::screens::rendering::ResolvedTarget::Omt { sender, extent } = &target.kind {
            let (publisher, frames) = super::omt_output::Publisher::spawn(sender.clone(), *extent, target.frame_rate)
                .map_err(|error| error.to_string())?;
            let binding = OutputBinding::Readback {
                id: target.id,
                extent: *extent,
                frames,
            };
            return Ok(Self {
                id: target.id,
                attachment: OutputAttachment::new(binding, target.frame_rate),
                window: None,
                omt: Some(publisher),
            });
        }
        let (binding, window) = windows.binding(target, notifier)?;
        let mut attachment = OutputAttachment::new(binding, target.frame_rate);
        if let Some(lease) = &window {
            // SAFETY: OutputWindows obtained the exact HWND from this owning lease.
            attachment = unsafe { attachment.with_window_lease(Arc::new(lease.clone())) };
        }
        Ok(Self {
            id: target.id,
            attachment,
            window,
            #[cfg(target_arch = "x86_64")]
            omt: None,
        })
    }
}

struct SessionOwner(PreviewController);
impl Drop for SessionOwner {
    fn drop(&mut self) {
        self.0.close();
    }
}

fn create(
    host: &ProductionRuntime<AppNode>,
    adapter: &AdapterInfo,
    hwnd: isize,
    extent: Extent2D,
    notifier: WorkerNotifier,
    recording: RecordingDemand,
    #[cfg(feature = "video-files")] file_budget: &mut Option<(u64, golden_video::native::GpuFrameBudget)>,
) -> io::Result<(Owner, D3d11Control)> {
    // Unknown or zero adapter budgets fail admission and retry on this worker.
    let admission = query_adapter_memory(adapter.id)
        .map_err(io::Error::other)?
        .admission_limit(u64::MAX)
        .map_err(io::Error::other)?;
    #[cfg(feature = "video-files")]
    let admission = {
        // One cap survives renderer/device recreation, including retained old source pools.
        // Carve out source storage instead of adding it to renderer target admission.
        let (reserved, _) = file_budget.get_or_insert_with(|| {
            let reserved = (admission / 4).min(768 * 1024 * 1024);
            let budget = if std::env::var_os("MAPGYVER_NATIVE_DIAGNOSTICS").is_some_and(|value| !value.is_empty()) {
                golden_video::native::GpuFrameBudget::new_with_upload_accounting(reserved)
            } else {
                golden_video::native::GpuFrameBudget::new(reserved)
            };
            (reserved, budget)
        });
        admission
            .checked_sub(*reserved)
            .filter(|remaining| *remaining > 0)
            .ok_or_else(|| io::Error::other("adapter memory cannot cover retained Video source admission"))?
    };
    let mut config = crate::preview::config::configuration(admission, Some(notifier.clone()));
    config.video.plan_limits.max_outputs += browser::SLOTS + 1;
    config.video.plan_limits.max_passes += golden_core::transport::BrowserPreviews::SOURCE_LIMIT + 1;
    let limits = config.video.plan_limits;
    let mut outputs = vec![OutputBinding::Window {
        id: OutputId::new(1).unwrap(),
        // SAFETY: Golden retains this HWND until this task and GPU retirement finish.
        window: unsafe { WindowTarget::from_raw(hwnd).map_err(io::Error::other)? },
        extent,
    }];
    let (bindings, browser) = Frames::new(&notifier);
    outputs.extend(bindings);
    let diagnostics = super::diagnostics::prepare();
    let spawn = if diagnostics.is_some() && std::env::var("MAPGYVER_GPU_PASSES").as_deref() == Ok("1") {
        VideoRuntime::spawn_d3d11_with_pass_timing
    } else {
        VideoRuntime::spawn_d3d11
    };
    let runtime = spawn(
        config.video,
        D3d11Config {
            output_rates: vec![(
                OutputId::new(1).unwrap(),
                golden_time::RationalRate::new(60, 1).unwrap(),
            )]
            .into_iter()
            .chain(browser::rates())
            .collect(),
            diagnostics: diagnostics.as_ref().map(super::diagnostics::Pending::config),
            adapter: adapter.id,
            inputs: InputLimits {
                max_sources: crate::preview::config::MAX_NATIVE_PRODUCERS,
                max_storage_bytes: 256 * 1024 * 1024,
            },
            outputs,
        },
    )
    .map_err(io::Error::other)?;
    let mut owner = Owner {
        renderer: ChannelRenderer::new(runtime, limits).with_extension_host(host),
        browser,
        recording: LiveRecording::native(recording, notifier.clone()),
        gpu: adapter.description.clone(),
        targets: Vec::new(),
        outputs: Vec::new(),
        retired_windows: Vec::new(),
        pending_outputs: None,
        escapes: Vec::new(),
        diagnostics: None,
    };
    let native = owner
        .renderer
        .native_control()
        .ok_or_else(|| io::Error::other("native preview control missing"))?;
    native.set_output_notifier(notifier.clone());
    #[cfg(feature = "video-files")]
    let source_budget = file_budget.as_ref().map(|(_, budget)| budget.clone());
    #[cfg(not(feature = "video-files"))]
    let source_budget = None;
    owner.diagnostics = diagnostics.and_then(|pending| pending.start(native.clone(), source_budget));
    #[cfg(feature = "video-files")]
    owner
        .renderer
        .enable_hardware_videos(
            &std::env::current_dir()?,
            Some(notifier.clone()),
            adapter.id,
            file_budget.as_ref().unwrap().1.clone(),
        )
        .map_err(io::Error::other)?;
    #[cfg(target_arch = "x86_64")]
    owner.renderer.enable_ndi(Some(notifier.clone()));
    #[cfg(webcam_runtime)]
    owner.renderer.enable_webcam(notifier.clone());
    #[cfg(kinect_runtime)]
    owner.renderer.enable_kinect(notifier.clone());
    owner.renderer.enable_web(adapter.id, notifier.clone());
    owner
        .renderer
        .enable_shaders(&std::env::current_dir()?, notifier.clone())
        .map_err(io::Error::other)?;
    owner.renderer.enable_particles(notifier.clone());
    owner
        .renderer
        .enable_pictures(&std::env::current_dir()?, config.pictures, Some(notifier))
        .map_err(io::Error::other)?;
    Ok((owner, native))
}

pub(super) struct Input {
    pub runtime: ProductionRuntime<AppNode>,
    pub browser: golden_core::transport::BrowserPreviews,
    pub browser_role: browser::DesktopRoutes,
    pub recording: RecordingDemand,
    pub window: tauri::WebviewWindow,
    pub hwnd: isize,
    pub initial_extent: Extent2D,
    pub controller: PreviewController,
    pub receiver: PreviewReceiver,
    pub viewport: Arc<Mutex<Option<HostViewport>>>,
    pub notifier: WorkerNotifier,
    pub signal: mpsc::Receiver<()>,
    pub stop: NativePresentationStop,
    pub discovery: super::discovery::Discovery,
    pub displays: super::displays::Catalog,
    pub status: Arc<crate::preview::runtime_status::StatusView>,
}

pub(super) fn run(input: Input) -> io::Result<()> {
    let _session = SessionOwner(input.controller.clone());
    input.recording.set_notifier(input.notifier.clone());
    #[cfg(feature = "video-files")]
    let _videos = crate::media::video::metadata::Service::start(input.runtime.clone())?;
    let mut owner: Option<Owner> = None;
    #[cfg(feature = "video-files")]
    let mut file_budget = None;
    // Pin even automatic selection for this presentation task. Recreating outputs must not
    // silently reconnect existing shared textures on a different GPU.
    let mut adapter = super::adapters::Selection::default();
    let mut web_inputs = crate::media::WebInputService::default();
    let mut web_textures = textures::Requests::default();
    let mut status_sampler = crate::preview::runtime_status::StatusSampler::default();
    let mut output_sampler = super::output_status::OutputSampler::default();
    let mut editor_cadence = crate::preview::editor_cadence::EditorCadence::default();
    let mut published_editor_rate = editor_cadence.rate();
    let mut installed_editor_rate = None;
    let mut native: Option<D3d11Control> = None;
    let mut capture: Option<CapturedPreview> = None;
    let mut _capture_subscriptions = Vec::new();
    let mut published = None;
    let mut pending_plan = None;
    let mut installed: Option<(u64, RequestId, GenerationInfo, Option<CompletionToken>)> = None;
    let mut observation_events = super::observations::Observations::default();
    let mut confirmed = None;
    let mut retry = Instant::now();
    let mut discovery = None;
    let mut sender_catalog = crate::media::sender_catalog::native::Catalog::default();
    #[cfg(target_arch = "x86_64")]
    let mut ndi_catalog = crate::media::sender_catalog::native::NdiCatalog::default();
    #[cfg(target_arch = "x86_64")]
    let mut omt_catalog = crate::media::sender_catalog::native::OmtCatalog::default();
    let mut targets = super::targets::Targets::new(super::targets::DisplayOutputs::from_environment());
    let mut topology = Vec::new();
    let mut output_windows = super::output_windows::OutputWindows::default();
    let mut last_error = None;
    let mut output_states = Vec::new();
    let mut accepted_outputs = std::collections::HashMap::new();
    let mut next_display_scan = Instant::now();
    let mut display_snapshot = crate::screens::protocol::DisplayCatalogSnapshot::default();
    let mut display_source: Option<crate::screens::catalog_runtime::Source> = None;
    let mut _display_subscription = None;
    let mut display_options = crate::screens::catalog_runtime::display_options(&[]);
    let mut display_published = None;
    let mut display_retry = Instant::now();
    let mut applications = crate::applications::driver::ApplicationDriver::default();
    let mut application_retry = Instant::now();
    let mut application_error = None;
    let mut application_observer: Option<(uuid::Uuid, crate::applications::runtime::ApplicationSubscription)> = None;
    let mut observation_retry = Instant::now();
    let mut callback_retry = observation_retry;
    let mut supervision_retry = observation_retry;
    let mut supervisor: Option<crate::applications::runtime::supervision::Supervisor> = None;
    let mut application_callbacks: Option<(
        uuid::Uuid,
        crate::applications::runtime::ApplicationCallbackSubscription,
    )> = None;
    while !input.stop.is_requested() {
        input.receiver.set_host_suspended(input.stop.is_ui_suspended());
        adapter.service(&input.runtime);
        web_inputs.service(&input.runtime, &input.notifier, || Ok(adapter.adapter()?.id));
        sender_catalog.service(&input.runtime);
        #[cfg(target_arch = "x86_64")]
        ndi_catalog.service(&input.runtime);
        #[cfg(target_arch = "x86_64")]
        omt_catalog.service(&input.runtime);
        if let Some(owner) = &owner {
            owner.process_input(&input.runtime);
        }
        if supervisor.as_ref().is_some_and(|owner| !owner.is_current()) {
            supervisor.take();
        }
        if supervisor.is_none() && Instant::now() >= supervision_retry {
            match input
                .runtime
                .capture_app(crate::applications::runtime::supervision::Source::capture)
                .map_err(|error| error.to_string())
                .and_then(|source| source)
                .and_then(|source| source.claim(crate::applications::protocol::ApplicationHost::Desktop))
            {
                Ok(owner) => supervisor = Some(owner),
                Err(error) => {
                    eprintln!("[mapgyver-applications] supervision: {error}");
                    supervision_retry = Instant::now() + Duration::from_secs(1);
                }
            }
        }
        if supervisor.is_some() && applications.needs_service() && Instant::now() >= application_retry {
            let result = input
                .runtime
                .capture_app(applications.service_capture())
                .map_err(|error| error.to_string())
                .and_then(|capture| capture);
            let result = result.and_then(|prepared| {
                supervisor.as_ref().unwrap().validate_project(prepared.project())?;
                applications.apply_prepared(prepared, input.notifier.clone())
            });
            if let Some(owner) = &supervisor {
                owner
                    .publisher()
                    .demand(result.as_ref().map(|_| ()).map_err(Clone::clone));
            }
            match result {
                Ok(_) => {
                    application_error = None;
                }
                Err(error) => {
                    if application_error.as_ref() != Some(&error) {
                        eprintln!("[mapgyver-applications] {error}");
                    }
                    application_error = Some(error);
                    application_retry = Instant::now() + Duration::from_millis(500);
                }
            }
        }
        let callback_source = supervisor
            .as_ref()
            .map(|owner| owner.callbacks())
            .filter(|source| source.is_current());
        if callback_source.as_ref().map(|source| source.project())
            != application_callbacks.as_ref().map(|(project, _)| *project)
        {
            application_callbacks.take();
        }
        if let Some(source) = callback_source
            && application_callbacks.is_none()
            && Instant::now() >= callback_retry
        {
            let runtime = input.runtime.clone();
            let publisher = supervisor.as_ref().unwrap().publisher();
            let attempt = publisher.callback_attempt();
            let delivery = publisher.clone();
            match source.start(move |ticket| {
                use golden_core::application::ProjectTransactions;
                let result = runtime
                    .apply_transaction(golden_core::ui_sync::UiEditIntent::InvokeAppOperation {
                        namespace: crate::media::protocol::MEDIA_NAMESPACE.into(),
                        operation: crate::media::protocol::MEDIA_OPERATION.into(),
                        payload: serde_json::to_value(crate::media::protocol::MediaEdit::Applications {
                            edit: crate::applications::protocol::ApplicationEdit::DispatchCallbacks { ticket },
                        })
                        .map_err(|error| error.to_string())?,
                    })
                    .map_err(|error| error.to_string())
                    .and_then(|ack| {
                        if ack.success {
                            Ok(())
                        } else {
                            Err(format!("lifecycle callback delivery rejected: {ack:?}"))
                        }
                    });
                delivery.callbacks(result.clone());
                result
            }) {
                Ok(subscription) => {
                    application_callbacks = Some((source.project(), subscription));
                    publisher.callbacks_started(attempt);
                }
                Err(error) => {
                    publisher.callbacks(Err(error.clone()));
                    eprintln!("[mapgyver-applications] callbacks unavailable: {error}");
                    callback_retry = Instant::now() + Duration::from_secs(1);
                }
            }
        }
        let observation_source = supervisor
            .as_ref()
            .map(|owner| owner.observations())
            .filter(|source| source.is_current());
        if observation_source.as_ref().map(|source| source.project())
            != application_observer.as_ref().map(|(project, _)| *project)
        {
            application_observer.take();
        }
        if let Some(source) = observation_source
            && application_observer
                .as_ref()
                .is_none_or(|(project, _)| *project != source.project())
            && Instant::now() >= observation_retry
        {
            let window = input.window.clone();
            match source.subscribe(move |snapshot| {
                let _ = window.emit(crate::media::protocol::APPLICATION_RUNTIME_EVENT, snapshot);
            }) {
                Ok(subscription) => application_observer = Some((source.project(), subscription)),
                Err(error) => {
                    eprintln!("[mapgyver-applications] observation unavailable: {error}");
                    observation_retry = Instant::now() + Duration::from_secs(1);
                }
            }
        }
        let refresh = input.displays.take_refresh();
        if refresh || Instant::now() >= next_display_scan {
            next_display_scan = Instant::now() + Duration::from_secs(1);
            if let Some(snapshot) = input.displays.update(super::displays::scan()) {
                eprintln!(
                    "[mapgyver-displays] revision={} active={} error={:?}",
                    snapshot.revision,
                    snapshot.displays.len(),
                    snapshot.error
                );
                let _ = input
                    .window
                    .emit(crate::screens::protocol::DISPLAY_CATALOG_EVENT, &snapshot);
                display_snapshot = snapshot;
                display_options = crate::screens::catalog_runtime::display_options(&display_snapshot.displays);
            }
        }
        let source_changed = display_source
            .as_ref()
            .is_none_or(|source| source.publisher.is_closed() || !source.guard.is_current());
        if Instant::now() >= display_retry && (source_changed || display_published != Some(display_snapshot.revision)) {
            let result = (|| -> Result<(), String> {
                if source_changed {
                    let source = input
                        .runtime
                        .capture_app(crate::screens::catalog_runtime::Source::capture)
                        .map_err(|error| error.to_string())??;
                    _display_subscription = Some(source.guard.subscribe(input.notifier.clone()));
                    display_source = Some(source);
                }
                let source = display_source.as_ref().ok_or("display metadata source missing")?;
                source
                    .publisher
                    .publish(source.prepare(display_snapshot.displays.clone().into(), &display_options))?;
                display_published = Some(display_snapshot.revision);
                Ok(())
            })();
            if let Err(error) = result {
                eprintln!("[mapgyver-displays] metadata delivery: {error}");
                display_retry = Instant::now() + Duration::from_secs(1);
            }
        }
        if let Some(revision) = input.discovery.take() {
            let result = (|| {
                if discovery.is_none() {
                    discovery = Some(golden_video::native::SpoutDiscovery::new().map_err(|error| error.to_string())?);
                }
                let catalog = discovery
                    .as_mut()
                    .unwrap()
                    .snapshot(NonZeroUsize::new(super::discovery::MAX_NAMES).unwrap())
                    .map_err(|error| error.to_string())?;
                Ok((catalog.names, catalog.truncated))
            })();
            if result.is_err() {
                discovery = None;
            }
            if let Some(snapshot) = input.discovery.complete(revision, result) {
                let _ = input
                    .window
                    .emit(crate::media::protocol::SENDER_DISCOVERY_EVENT, snapshot);
            }
        }
        let layout = input.receiver.snapshot();
        let host = *input
            .viewport
            .lock()
            .map_err(|_| io::Error::other("preview viewport lock poisoned"))?;
        if Instant::now() >= retry {
            let result = (|| -> Result<(), String> {
                let extent = host
                    .filter(|host| host.client_width > 0 && host.client_height > 0)
                    .map(|host| Extent2D::new(host.client_width, host.client_height))
                    .transpose()
                    .map_err(|e| e.to_string())?
                    .unwrap_or(input.initial_extent);
                let preview = PreviewLayout {
                    particle_editor_rate: Some(golden_time::RationalRate::new(editor_cadence.rate().fps(), 1).unwrap()),
                    output: OutputId::new(1).unwrap(),
                    descriptor: TextureDescriptor {
                        extent,
                        format: PixelFormat::Rgba16Float,
                        color_encoding: ColorEncoding::Linear,
                        alpha_mode: AlphaMode::Premultiplied,
                    },
                    layout: layout.clone(),
                };
                let current =
                    |capture: &CapturedPreview| capture.is_current_at(input.runtime.extension_registry().epoch());
                let needs_particle_sample = capture
                    .as_ref()
                    .is_some_and(|capture| capture.channels.needs_particle_sample());
                if capture.as_ref().is_some_and(|capture| {
                    capture.allocation_pending && current(capture) && !capture.channels.needs_live_sample()
                }) {
                    return Ok(());
                }
                let mut presentation_changed =
                    published.is_none_or(|(routing, _)| routing != layout.routing_generation);
                let generation = input.runtime.current_project_generation().get();
                let mut browser_routes = browser::live_routes(&input.browser, generation, &input.browser_role);
                browser_routes.extend(web_textures.routes(&input.runtime, generation, &input.notifier));
                let record_request = input.recording.request(generation);
                let mut changed = presentation_changed
                    || (needs_particle_sample && pending_plan.is_none())
                    || capture
                        .as_ref()
                        .is_none_or(|capture| !current(capture) || capture.channels.needs_live_sample())
                    || owner.as_ref().is_some_and(|owner| {
                        owner.browser.changed(&browser_routes)
                            || owner.recording.planned != record_request.as_ref().map(|request| request.key)
                    });
                let sources = || {
                    let mut sources = preview.sources()?;
                    sources.extend(browser::sources(&browser_routes));
                    if let Some(request) = &record_request {
                        sources.extend(request.atlas.sources.iter().copied());
                    }
                    Ok::<_, String>(sources)
                };
                if changed {
                    let time = owner
                        .as_ref()
                        .map(|owner| owner.renderer.read_time())
                        .transpose()
                        .map_err(|e| e.to_string())?;
                    let sources = sources()?;
                    let displays = display_snapshot.displays.clone();
                    let mut next = input
                        .runtime
                        .capture_app(move |engine| {
                            capture_presentation_with_time(
                                engine,
                                &sources,
                                crate::preview::config::MAX_CAPTURE_CHANNELS,
                                128,
                                &displays,
                                time,
                            )
                        })
                        .map_err(|e| e.to_string())??;
                    next.add_revision_guard(input.displays.guard());
                    presentation_changed |= published.is_some_and(|(_, project)| project != next.channels.project);
                    if next.allocation_pending {
                        // Pending display metadata is not target removal. Retain the visible
                        // HWND until the allocation commits; its revision wakes this capture.
                        if presentation_changed {
                            input.receiver.mark_uninstalled(layout.generation);
                            confirmed = None;
                        }
                        _capture_subscriptions = next.subscribe(input.notifier.clone());
                        capture = Some(next);
                        return Ok(());
                    }
                    topology = targets.assign(&mut next)?;
                    _capture_subscriptions = next.subscribe(input.notifier.clone());
                    capture = Some(next);
                }
                if owner.is_none() {
                    if layout.views.is_empty()
                        && topology.is_empty()
                        && browser_routes.is_empty()
                        && record_request.is_none()
                    {
                        let next = capture.as_ref().ok_or("presentation capture missing")?;
                        sync_applications(
                            &input,
                            &mut applications,
                            &supervisor,
                            next.channels.project,
                            next.channels.application_demand(),
                            next.channels.guards.clone(),
                        )?;
                        published = Some((layout.routing_generation, next.channels.project));
                        observation_events.publish(layout.generation, vec![], |statuses| {
                            input
                                .window
                                .emit(PREVIEW_STATUS_EVENT, statuses)
                                .map_err(|error| error.to_string())
                        })?;
                        return Ok(());
                    }
                    let (created, control) = create(
                        &input.runtime,
                        adapter.adapter()?,
                        input.hwnd,
                        extent,
                        input.notifier.clone(),
                        input.recording.clone(),
                        #[cfg(feature = "video-files")]
                        &mut file_budget,
                    )
                    .map_err(|e| e.to_string())?;
                    native = Some(control);
                    owner = Some(created);
                    // Topology discovery precedes runtime construction. Recapture timed demand
                    // against the newly created authority before publishing its first frame.
                    let time = owner
                        .as_ref()
                        .unwrap()
                        .renderer
                        .read_time()
                        .map_err(|e| e.to_string())?;
                    let sources = sources()?;
                    let displays = display_snapshot.displays.clone();
                    let mut next = input
                        .runtime
                        .capture_app(move |engine| {
                            capture_presentation_at(
                                engine,
                                &sources,
                                crate::preview::config::MAX_CAPTURE_CHANNELS,
                                128,
                                &displays,
                                time,
                            )
                        })
                        .map_err(|e| e.to_string())??;
                    next.add_revision_guard(input.displays.guard());
                    if targets.assign(&mut next)? != topology {
                        return Err("output topology changed during time binding; recapture required".into());
                    }
                    _capture_subscriptions = next.subscribe(input.notifier.clone());
                    capture = Some(next);
                    changed = true;
                    presentation_changed = true;
                }
                if !owner.as_mut().unwrap().recording.poll_attachment() {
                    return Ok(());
                }
                let Some(bindings_changed) =
                    owner
                        .as_mut()
                        .unwrap()
                        .sync_outputs(&topology, &mut output_windows, input.notifier.clone())?
                else {
                    return Ok(());
                };
                changed |= bindings_changed;
                if bindings_changed {
                    accepted_outputs.retain(|id, _| topology.iter().any(|target| target.id == *id));
                }
                let Owner {
                    renderer,
                    browser,
                    recording,
                    outputs: screen_outputs,
                    ..
                } = owner.as_mut().unwrap();
                let attached = recording.reconcile_with(
                    record_request.as_ref(),
                    renderer,
                    screen_outputs.iter().map(|output| output.attachment.clone()),
                    || targets.next_id(),
                );
                let recording_ready = if let Some(request) = &record_request {
                    attached && recording.ready_to_submit(request, renderer)?
                } else {
                    true
                };
                let project = input.runtime.read_model().current_project_file();
                let root = project
                    .current_path
                    .as_deref()
                    .and_then(|path| std::path::Path::new(path).parent())
                    .map(std::path::Path::to_path_buf)
                    .unwrap_or(std::env::current_dir().map_err(|e| e.to_string())?);
                changed |= renderer.set_file_root(&root)?;
                changed |= published_editor_rate != editor_cadence.rate();
                if changed && recording_ready {
                    let next = capture.as_ref().ok_or("presentation capture missing")?;
                    let project = next.channels.project;
                    let demand = next.channels.application_demand();
                    if let Some(retainer) = sync_applications(
                        &input,
                        &mut applications,
                        &supervisor,
                        project,
                        demand,
                        next.channels.guards.clone(),
                    )? {
                        renderer.bind_applications(retainer);
                    }
                    if input.runtime.current_project_generation().get() != generation {
                        return Ok(());
                    }
                    let mut outputs = browser::plan(PreviewOutputs::from(preview), &browser_routes);
                    let mut recording_key = None;
                    if let Some(request) = &record_request
                        && let Some(output) = recording.output(request, next)
                    {
                        outputs = outputs.with_recording(output.atlas, output.output, output.descriptor);
                        recording_key = Some(request.key);
                    }
                    pending_plan = match renderer.publish_presentation(next, outputs) {
                        Ok(request) => Some(request),
                        Err(error) => {
                            if next.is_current()
                                && let Some(key) = recording_key
                            {
                                recording.demand.fail(key, error.clone());
                            }
                            return Err(error);
                        }
                    };
                    recording.planned = recording_key;
                    browser.submitted(browser_routes);
                    published_editor_rate = editor_cadence.rate();
                    // A change to pixels or the Sequence playhead does not invalidate already
                    // presented geometry. Keep it visible until the replacement frame arrives.
                    if presentation_changed {
                        input.receiver.mark_uninstalled(layout.generation);
                        confirmed = None;
                    }
                    published = Some((layout.routing_generation, project));
                    installed = None;
                } else if !changed && let Some(request) = renderer.refresh()? {
                    pending_plan = Some(request);
                }
                let project = capture.as_ref().ok_or("presentation capture missing")?.channels.project;
                let demand = renderer.application_demand();
                if applications.needs_sync(project, &demand)
                    && let Some(retainer) = sync_applications(
                        &input,
                        &mut applications,
                        &supervisor,
                        project,
                        demand,
                        capture.as_ref().unwrap().channels.guards.clone(),
                    )?
                {
                    renderer.bind_applications(retainer);
                }
                let mut outcomes = Vec::new();
                renderer.drain_outcomes(&mut outcomes, NonZeroUsize::new(8).unwrap());
                for outcome in outcomes {
                    if pending_plan == Some(outcome.request) {
                        pending_plan = None;
                        // The notification for the coalesced sample may have already been consumed.
                        if capture
                            .as_ref()
                            .is_some_and(|capture| capture.channels.needs_particle_sample())
                        {
                            input.notifier.notify();
                        }
                    }
                    if recording.observe_reset(&outcome) {
                        continue;
                    }
                    match outcome.result {
                        OutcomeKind::Installed { generation, .. }
                            if Some(outcome.request) == renderer.latest_request() =>
                        {
                            if confirmed != Some(layout.routing_generation) {
                                eprintln!(
                                    "[mapgyver-presentation] plan installed; channels={} screens={} outputs={}",
                                    renderer.channels().len(),
                                    capture.as_ref().map_or(0, |capture| capture.screens.len()),
                                    topology.len()
                                );
                            }
                            recording.confirm(generation.identity);
                            browser.installed(generation.identity, capture.as_ref(), renderer);
                            installed = Some((layout.routing_generation, outcome.request, generation, None));
                            installed_editor_rate = Some(published_editor_rate);
                        }
                        OutcomeKind::Rejected(failure) if Some(outcome.request) == renderer.latest_request() => {
                            if failure.code() != golden_video::runtime::FailureCode::StaleSource
                                && let Some(key) = recording.planned
                            {
                                recording.demand.fail(key, failure.to_string());
                            }
                            return Err(failure.to_string());
                        }
                        _ => {}
                    }
                }
                recording.deliver(record_request.as_ref(), renderer);
                browser.deliver()?;
                if let Some((generation, request, plan, first)) = &mut installed
                    && let Some(frame) = renderer
                        .snapshot()
                        .last_frame
                        .filter(|frame| frame.identity == plan.identity)
                {
                    let first = first.get_or_insert(frame.completion);
                    let accepted = native
                        .as_ref()
                        .unwrap()
                        .output_snapshots()
                        .iter()
                        .find(|out| out.id == OutputId::new(1).unwrap())
                        .and_then(|out| out.last_accepted)
                        .filter(|done| done.device == first.device && done.serial >= first.serial);
                    if accepted
                        .and_then(|accepted| input.receiver.mark_frame_installed(*generation, accepted))
                        .is_some()
                    {
                        renderer.confirm_preview(*request);
                        if confirmed != Some(*generation) {
                            eprintln!(
                                "[mapgyver-preview] native layout {generation} installed; channels={}",
                                renderer.channels().len()
                            );
                            confirmed = Some(*generation);
                            // Wake the workbench on the acceptance edge. The session verifies
                            // its own current layout with the ordinary native Status request.
                            let _ = input.window.emit(PREVIEW_INSTALLATION_EVENT, ());
                        }
                    }
                }
                let mut statuses = capture
                    .as_ref()
                    .map(|capture| capture.statuses(renderer.channels()))
                    .unwrap_or_default();
                for status in statuses.iter_mut() {
                    if let PreviewSource::ParticleView { reference } = status.source
                        && let Some(message) = renderer.particle_status(reference)
                    {
                        status.message = Some(message);
                    }
                }
                let observations = native.as_ref().unwrap().output_snapshots();
                for (reference, matrix) in renderer.matrix_statuses() {
                    if let Some(status) = statuses
                        .iter_mut()
                        .find(|status| status.source == PreviewSource::Channel { reference })
                    {
                        status.matrix = Some(matrix);
                    }
                }
                for output in observations
                    .iter()
                    .filter(|output| output.id != OutputId::new(1).unwrap())
                {
                    if let Some(token) = output.last_accepted
                        && accepted_outputs.get(&output.id) != Some(&token.device)
                    {
                        eprintln!(
                            "[mapgyver-output] id={} first API acceptance serial={}",
                            output.id.get(),
                            token.serial
                        );
                        accepted_outputs.insert(output.id, token.device);
                    }
                }
                let states = observations
                    .iter()
                    .filter(|output| output.id != OutputId::new(1).unwrap())
                    // Healthy delivery can alternate between Ready and Busy every frame.
                    .filter(|output| !matches!(output.state, OutputState::Ready | OutputState::Busy))
                    .map(|output| (output.id, output.state, output.generation, output.hresult))
                    .collect::<Vec<_>>();
                for entry in states.iter().filter(|entry| !output_states.contains(*entry)) {
                    let (id, state, generation, hresult) = entry;
                    eprintln!(
                        "[mapgyver-output] id={} state={state:?} incarnation={generation} hresult={hresult:?}",
                        id.get()
                    );
                }
                output_states = states;
                if let Some(capture) = &capture {
                    for route in capture.screens.iter().filter(|route| route.output.is_some()) {
                        if let Some(output) = observations.iter().find(|output| Some(output.id) == route.output)
                            && let Some(status) = statuses.iter_mut().find(|status| {
                                status.source
                                    == PreviewSource::Screen {
                                        screen: route.screen.id(),
                                    }
                            })
                            && !matches!(output.state, OutputState::Ready)
                        {
                            status.message = Some(format!("Screen output {:?}", output.state));
                            status.error = output.error.as_deref().map(str::to_owned).or_else(|| {
                                output
                                    .hresult
                                    .map(|hresult| format!("Screen output error 0x{:08X}", hresult as u32))
                            });
                        }
                    }
                }
                // A newly registered/reconnected preview needs the current snapshot even when
                // output metadata is unchanged; frame progression alone still emits nothing.
                observation_events.publish(layout.generation, statuses, |statuses| {
                    let mut statuses = statuses.to_vec();
                    if statuses
                        .iter()
                        .any(|status| status.matrix.as_ref().is_some_and(|matrix| matrix.mix.is_some()))
                    {
                        let observed_at_ms =
                            renderer.read_time().map_err(|e| e.to_string())?.monotonic().as_nanos() / 1_000_000;
                        for matrix in statuses.iter_mut().filter_map(|status| status.matrix.as_mut()) {
                            if matrix.mix.is_some() {
                                matrix.observed_at_ms = Some(observed_at_ms);
                            }
                        }
                    }
                    input
                        .window
                        .emit(PREVIEW_STATUS_EVENT, statuses)
                        .map_err(|error| error.to_string())
                })?;
                last_error = None;
                Ok(())
            })();
            if let Err(error) = result {
                if !layout.guard.is_current()
                    || capture
                        .as_ref()
                        .is_some_and(|capture| !capture.is_current_at(input.runtime.extension_registry().epoch()))
                    || supervisor.as_ref().is_some_and(|owner| !owner.is_current())
                {
                    // A newer edit/layout superseded preparation. Keep the displayed frame and
                    // recapture immediately instead of exposing a transient error for 500 ms.
                    // Discard the obsolete metadata so a stable recapture failure cannot keep
                    // inheriting its stale guard and bypassing the normal recovery backoff.
                    // New/Load can return a current capture after revoking its previous
                    // application supervisor; that old owner's admission failure is stale too.
                    capture = None;
                    _capture_subscriptions.clear();
                    published = None;
                    retry = Instant::now();
                    continue;
                }
                if last_error.as_ref() != Some(&error) {
                    eprintln!("[mapgyver-presentation] {error}");
                    last_error = Some(error.clone());
                }
                input.receiver.mark_uninstalled(layout.generation);
                let statuses = layout
                    .views
                    .iter()
                    .filter_map(|view| serde_json::from_str::<PreviewSource>(&view.source).ok())
                    .map(|source| PreviewStatus {
                        matrix: None,
                        shader_file_revision: None,
                        source,
                        extent: None,
                        error: Some(error.clone()),
                        message: None,
                    })
                    .collect::<Vec<_>>();
                let _ = observation_events.publish(layout.generation, statuses, |statuses| {
                    input
                        .window
                        .emit(PREVIEW_STATUS_EVENT, statuses)
                        .map_err(|error| error.to_string())
                });
                published = None;
                retry = Instant::now() + Duration::from_millis(500);
            }
        }
        let now = Instant::now();
        if status_sampler.due(now) {
            let snapshot = owner.as_ref().map(|owner| owner.renderer.snapshot());
            // A capture or refresh error can skip the normal outcome drain. Clear activity
            // on a stopped/lost device in that case as well.
            if let Some((owner, snapshot)) = owner.as_ref().zip(snapshot.as_ref()) {
                owner.renderer.report_activity(snapshot);
            }
            let observed = snapshot
                .as_ref()
                .zip(owner.as_ref())
                .map(|(snapshot, owner)| (snapshot, owner.gpu.as_str()));
            if let Some(mut status) = status_sampler.sample(now, observed, last_error.as_deref()) {
                adapter.decorate(&mut status);
                status.gpu_adapter = native
                    .as_ref()
                    .and_then(|native| native.snapshot().adapter)
                    .map(|adapter| adapter.key());
                let routes = owner
                    .as_ref()
                    .map(|_| {
                        topology
                            .iter()
                            .map(|target| (target.screen, target.id, target.descriptor.extent))
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                let outputs = native.as_ref().map(D3d11Control::output_snapshots).unwrap_or_default();
                #[cfg(target_arch = "x86_64")]
                let outputs = {
                    let mut outputs = outputs;
                    if let Some(owner) = &owner {
                        for screen in &owner.outputs {
                            if let Some(publisher) = &screen.omt
                                && let Some(output) = outputs.iter_mut().find(|output| output.id == screen.id)
                            {
                                publisher.decorate(output);
                            }
                        }
                    }
                    outputs
                };
                status.screens = output_sampler.sample(now, &routes, &outputs);
                let editor_open = layout.views.iter().any(|view| {
                    view.tile_groups.is_none()
                        && matches!(
                            serde_json::from_str::<PreviewSource>(&view.source),
                            Ok(PreviewSource::ParticleView { .. })
                        )
                        && layout.raster_parameters(view.id).is_some()
                });
                // OutputSampler already discards rates from older device/endpoint generations.
                // Ignore hidden and disconnected outputs. Allow a small window boundary error.
                let screen_under_pressure = status.screens.iter().any(|screen| {
                    matches!(screen.state.as_str(), "Ready" | "Busy")
                        && screen.accepted_fps.is_some_and(|fps| {
                            topology
                                .iter()
                                .find(|target| target.screen == screen.screen)
                                .is_some_and(|target| {
                                    let rate = target.frame_rate;
                                    let required = f64::from(rate.numerator()) / f64::from(rate.denominator());
                                    fps + 2.0 < required
                                })
                        })
                });
                if !editor_open || installed_editor_rate == Some(editor_cadence.rate()) {
                    editor_cadence.sample(editor_open, snapshot.as_ref(), screen_under_pressure);
                }
                if editor_open && status.state == crate::preview::protocol::VideoRuntimeState::Running {
                    status.particle_editor_target_fps = installed_editor_rate.map(|rate| rate.fps());
                }
                input.status.publish(status.clone());
                let _ = input
                    .window
                    .emit(crate::preview::protocol::VIDEO_RUNTIME_EVENT, &status);
            }
        }
        // Authored dependency invalidation, file/GPU/geometry completions wake this worker.
        // The timeout serves coarse supervision, lease expiry and recovery deadlines only.
        let _ = input.signal.recv_timeout(Duration::from_millis(100));
    }
    input.controller.close();
    drop(owner);
    let _ = observation_events.publish(input.receiver.snapshot().generation, vec![], |statuses| {
        input
            .window
            .emit(PREVIEW_STATUS_EVENT, statuses)
            .map_err(|error| error.to_string())
    });
    let stopped = crate::preview::protocol::VideoRuntimeStatus {
        sequence: input.status.read().sequence.saturating_add(1),
        state: crate::preview::protocol::VideoRuntimeState::Stopped,
        ..Default::default()
    };
    input.status.publish(stopped.clone());
    let _ = input
        .window
        .emit(crate::preview::protocol::VIDEO_RUNTIME_EVENT, &stopped);
    Ok(())
}

fn sync_applications(
    input: &Input,
    applications: &mut crate::applications::driver::ApplicationDriver,
    supervisor: &Option<crate::applications::runtime::supervision::Supervisor>,
    project: uuid::Uuid,
    demand: Vec<crate::applications::demand::ApplicationDemand>,
    admission: std::sync::Arc<[golden_io::RevisionGuard]>,
) -> Result<Option<crate::applications::runtime::PlanRetainer>, String> {
    let owner = supervisor.as_ref().ok_or("application supervision is not attached")?;
    let publisher = owner.publisher();
    let result = input
        .runtime
        .capture_app(applications.rendered_capture(project, demand, admission))
        .map_err(|e| e.to_string())
        .and_then(|capture| capture)
        .and_then(|prepared| {
            owner.validate_project(prepared.project())?;
            applications.apply_prepared(prepared, input.notifier.clone())
        });
    publisher.demand(result.as_ref().map(|_| ()).map_err(Clone::clone));
    result
}
