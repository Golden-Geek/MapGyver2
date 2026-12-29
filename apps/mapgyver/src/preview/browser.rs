//! Browser demand selects the same editor sources and render plans as local preview.
#[cfg(portable_web)]
use crate::media::WebAdapter;
use crate::{
    app::AppNode,
    media::rendering::ChannelRenderer,
    preview::{
        capture::{CapturedPreview, capture_preview_with_time},
        config,
        layout::{PreviewFrameRoute, validate_calibration},
        protocol::PreviewSource,
    },
};
use golden_core::{
    application::ProductionRuntime,
    transport::{BrowserPreviewStream, BrowserPreviews},
    ui_sync::{UiBrowserPreviewDependency, UiBrowserPreviewExtent},
};
use golden_io::{BoundedWorker, ReconnectBackoff, RetirementPool, WorkerLimits, WorkerNotifier};
#[cfg(all(windows, feature = "native-video"))]
use golden_video::native::{AdapterId, D3d11Config, InputLimits, OutputBinding, query_adapter_memory};
#[cfg(not(all(windows, feature = "native-video")))]
use golden_video::wgpu_backend::{ReadbackOutput, WgpuConfig, WindowOutputs};
use golden_video::{
    AlphaMode, ColorEncoding, Extent2D, OutputId, PixelFormat, TextureDescriptor,
    browser::encode_preview_jpeg,
    readback::{ReadbackFrame, readback_channel},
    runtime::{OutcomeKind, PlanIdentity, RuntimeState, VideoRuntime},
};
use std::{
    collections::{HashMap, HashSet},
    io,
    num::NonZeroUsize,
    path::Path,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc::Receiver,
    },
    time::{Duration, Instant},
};

const OUTPUT_SLOTS: usize = BrowserPreviews::SOURCE_LIMIT;
#[cfg(web_runtime)]
pub(super) const SHARED_OUTPUT_SLOTS: usize = OUTPUT_SLOTS + textures::SLOTS;
#[cfg(not(web_runtime))]
pub(super) const SHARED_OUTPUT_SLOTS: usize = OUTPUT_SLOTS;
// Keep room for targets and readback while a live edit replaces the particle program.
// Admission charges each generation until its last GPU submission completes.
const MAX_BUDGET: u64 =
    768 * 1024 * 1024 + (1 + config::MAX_RETIRING_PLANS as u64) * crate::media::particle::MAX_POOL_BYTES;
const MATRIX_THUMBNAIL_PREFIX: &str = "matrix-thumbnail:";
const MEDIA_THUMBNAIL_PREFIX: &str = "media-thumbnail:";
const TIMED_THUMBNAIL_PREFIX: &str = "sequence-thumbnail:";
const STILL_THUMBNAIL_PREFIX: &str = "sequence-still:";
const THUMBNAIL_TIMEOUT: Duration = Duration::from_secs(4);

#[cfg(web_runtime)]
pub(super) mod textures;

#[cfg(not(all(windows, feature = "native-video")))]
mod desktop;
#[cfg(native_d3d11)]
pub(crate) mod native_desktop;
#[cfg(portable_preview)]
mod particle_views;
use super::{live_recording::LiveRecording, recording::RecordingDemand};
pub(crate) mod drafts;
pub(crate) mod live_recorder;
pub(crate) mod recorder;
#[cfg(not(all(windows, feature = "native-video")))]
use desktop::Desktop;
#[cfg(not(all(windows, feature = "native-video")))]
pub(crate) use desktop::presentation;

pub(super) struct Route {
    sink: Sink,
    source: PreviewSource,
    thumbnail: Option<Thumbnail>,
}

enum Thumbnail {
    Isolated {
        position: Option<Duration>,
        stills: LiveStills,
    },
    Live(Arc<AtomicBool>),
}

/// Stills with a live GPU field dependency are read once by the presentation owner.
/// Stream IDs are scoped to this server and entries are kept only for current leases.
#[derive(Clone, Default)]
struct LiveStills(Arc<Mutex<HashMap<u64, Arc<AtomicBool>>>>);

impl LiveStills {
    fn promote(&self, stream: &BrowserPreviewStream) {
        self.0.lock().unwrap().entry(stream.id()).or_default();
    }

    fn retain(&self, active: &[BrowserPreviewStream]) {
        self.0
            .lock()
            .unwrap()
            .retain(|id, _| active.iter().any(|stream| stream.id() == *id));
    }
}

enum Sink {
    Preview(BrowserPreviewStream),
    #[cfg(web_runtime)]
    Texture(Arc<crate::media::WebProject>),
}

impl Route {
    fn stream(&self) -> Option<&BrowserPreviewStream> {
        match &self.sink {
            Sink::Preview(stream) => Some(stream),
            #[cfg(web_runtime)]
            Sink::Texture(_) => None,
        }
    }

    fn identity(&self) -> (Option<u64>, PreviewSource) {
        (self.stream().map(BrowserPreviewStream::id), self.source)
    }

    fn is_isolated(&self) -> bool {
        matches!(self.thumbnail, Some(Thumbnail::Isolated { .. }))
    }

    fn publish_preview(
        &self,
        stream: &BrowserPreviewStream,
        frame: &ReadbackFrame,
        extent: Extent2D,
        content: Extent2D,
        dependencies: &Arc<[UiBrowserPreviewDependency]>,
    ) -> Result<(), String> {
        if let Some(Thumbnail::Live(done)) = &self.thumbnail {
            if done.load(Ordering::Acquire) {
                return Ok(());
            }
            publish_frame(stream, frame, extent, content, dependencies)?;
            done.store(true, Ordering::Release);
            return Ok(());
        }
        publish_frame(stream, frame, extent, content, dependencies)
    }

    fn prepare_delivery(&self, renderer: &ChannelRenderer) -> bool {
        let ready = renderer.channels().iter().any(|channel| {
            Some(channel.reference) == self.source.reference()
                && channel.resolution.availability == crate::media::resolution::ChannelAvailability::Ready
        });
        // An unavailable channel may have no output pass and never deliver an empty frame.
        #[cfg(web_runtime)]
        if !ready && let (Sink::Texture(project), Some(source)) = (&self.sink, self.source.reference()) {
            project.publish_texture(source, None);
        }
        ready
    }

    fn deliver(
        &self,
        frame: &ReadbackFrame,
        content: Extent2D,
        ready: bool,
        dependencies: &Arc<[UiBrowserPreviewDependency]>,
    ) -> Result<bool, String> {
        match &self.sink {
            Sink::Preview(stream) if ready || self.thumbnail.is_none() => {
                self.publish_preview(stream, frame, browser_capture_extent(), content, dependencies)?;
                Ok(self.is_isolated())
            }
            Sink::Preview(_) => Ok(false),
            #[cfg(web_runtime)]
            Sink::Texture(project) => {
                use base64::{Engine, engine::general_purpose::STANDARD};
                if let Some(source) = self.source.reference() {
                    project.publish_texture(source, ready.then(|| STANDARD.encode(&frame.pixels)));
                }
                Ok(false)
            }
        }
    }
}

fn readback_slots(routes: &[Route]) -> impl Iterator<Item = (usize, &Route)> {
    let mut preview = 0;
    #[cfg(web_runtime)]
    let mut texture = OUTPUT_SLOTS;
    routes.iter().map(move |route| {
        let next = match route.sink {
            Sink::Preview(_) => &mut preview,
            #[cfg(web_runtime)]
            Sink::Texture(_) => &mut texture,
        };
        let slot = *next;
        *next += 1;
        (slot, route)
    })
}

fn readback_extent(_slot: usize) -> Extent2D {
    #[cfg(web_runtime)]
    if _slot >= OUTPUT_SLOTS {
        return textures::extent();
    }
    browser_capture_extent()
}

fn routes(active: Vec<BrowserPreviewStream>, live_stills: &LiveStills) -> Vec<Route> {
    let promoted = live_stills.0.lock().unwrap();
    active
        .into_iter()
        .filter_map(|stream| {
            let key = stream.source();
            let timed = key.strip_prefix(TIMED_THUMBNAIL_PREFIX);
            let thumbnail_key = key
                .strip_prefix(MATRIX_THUMBNAIL_PREFIX)
                .or_else(|| key.strip_prefix(MEDIA_THUMBNAIL_PREFIX))
                .or_else(|| key.strip_prefix(STILL_THUMBNAIL_PREFIX));
            let (source_key, thumbnail_position) = if let Some(timed) = timed {
                let (_, timed) = timed.split_once(':')?;
                let (nanos, source) = timed.split_once(':')?;
                (source, Some(Duration::from_nanos(nanos.parse::<u64>().ok()?)))
            } else {
                (
                    match thumbnail_key {
                        Some(key) => key.split_once(':')?.1,
                        None => key,
                    },
                    None,
                )
            };
            let source = serde_json::from_str(source_key).ok()?;
            let thumbnail = timed.is_some() || thumbnail_key.is_some();
            if thumbnail && !matches!(source, PreviewSource::Channel { .. }) {
                return None;
            }
            #[cfg(not(all(windows, feature = "native-video")))]
            if !matches!(
                source,
                PreviewSource::Channel { .. }
                    | PreviewSource::ChannelTransparency { .. }
                    | PreviewSource::MatrixCell { .. }
                    | PreviewSource::Screen { .. }
                    | PreviewSource::BrowserParticleView { .. }
            ) {
                return None;
            }
            match source {
                PreviewSource::MatrixPlayback { .. } | PreviewSource::ParticleView { .. } => return None,
                #[cfg(native_d3d11)]
                PreviewSource::BrowserParticleView { .. } => return None,
                PreviewSource::Calibration { mode, extent } => validate_calibration(mode, extent).ok()?,
                _ => {}
            }
            let thumbnail = if thumbnail {
                match promoted.get(&stream.id()) {
                    Some(done) if done.load(Ordering::Acquire) => return None,
                    Some(done) => Some(Thumbnail::Live(done.clone())),
                    None => Some(Thumbnail::Isolated {
                        position: thumbnail_position,
                        stills: live_stills.clone(),
                    }),
                }
            } else {
                None
            };
            Some(Route {
                sink: Sink::Preview(stream),
                source,
                thumbnail,
            })
        })
        .collect()
}

#[derive(Default)]
struct Thumbnails {
    owner: Option<Owner>,
    completed: HashSet<u64>,
    attempt: Option<(u64, Instant)>,
}

impl Thumbnails {
    fn service(
        &mut self,
        runtime: &ProductionRuntime<AppNode>,
        generation: u64,
        routes: Vec<Route>,
        open: impl FnOnce() -> Result<Owner, String>,
    ) -> bool {
        self.completed.retain(|id| {
            routes
                .iter()
                .any(|route| route.stream().is_some_and(|stream| stream.id() == *id))
        });
        let active = !routes.is_empty();
        let Some(route) = routes.into_iter().find(|route| {
            route
                .stream()
                .is_some_and(|stream| !self.completed.contains(&stream.id()))
        }) else {
            self.attempt = None;
            if let Some(owner) = &mut self.owner {
                // Release source demand between requests while keeping the readback device warm.
                if !active
                    || (!owner.routes.is_empty()
                        && owner
                            .service(
                                runtime,
                                generation,
                                Vec::new(),
                                #[cfg(not(all(windows, feature = "native-video")))]
                                None,
                                #[cfg(not(all(windows, feature = "native-video")))]
                                false,
                            )
                            .is_err())
                {
                    self.owner = None;
                }
            }
            return active;
        };
        let id = route.stream().unwrap().id();
        let now = Instant::now();
        if self.attempt.is_none_or(|(old, _)| old != id) {
            self.attempt = Some((id, now + THUMBNAIL_TIMEOUT));
        } else if self.attempt.is_some_and(|(_, deadline)| now >= deadline) {
            self.completed.insert(id);
            self.attempt = None;
            return true;
        }
        let result = (|| {
            if self.owner.is_none() {
                let mut owner = open()?;
                owner.renderer.ignore_media_activity();
                self.owner = Some(owner);
            }
            self.owner.as_mut().unwrap().service(
                runtime,
                generation,
                vec![route],
                #[cfg(not(all(windows, feature = "native-video")))]
                None,
                #[cfg(not(all(windows, feature = "native-video")))]
                false,
            )
        })();
        match result {
            Ok(true) => {
                self.completed.insert(id);
                self.attempt = None;
            }
            Ok(false) => {}
            Err(_) => {
                self.completed.insert(id);
                self.attempt = None;
                self.owner = None;
            }
        }
        true
    }
}

pub(crate) fn start(
    runtime: ProductionRuntime<AppNode>,
    previews: BrowserPreviews,
    #[cfg(native_d3d11)] desktop_routes: native_desktop::DesktopRoutes,
    recording: RecordingDemand,
) -> io::Result<BoundedWorker<(), ()>> {
    static POOL: OnceLock<RetirementPool> = OnceLock::new();
    let pool = POOL.get_or_init(|| RetirementPool::new(NonZeroUsize::new(4).unwrap()));
    start_worker(
        runtime,
        previews,
        pool,
        #[cfg(native_d3d11)]
        desktop_routes,
        #[cfg(not(all(windows, feature = "native-video")))]
        None,
        #[cfg(portable_preview)]
        particle_views::Views::default(),
        recording,
    )
}

fn start_worker(
    runtime: ProductionRuntime<AppNode>,
    previews: BrowserPreviews,
    pool: &RetirementPool,
    #[cfg(native_d3d11)] desktop_routes: native_desktop::DesktopRoutes,
    #[cfg(not(all(windows, feature = "native-video")))] mut desktop: Option<Desktop>,
    #[cfg(portable_preview)] views: particle_views::Views,
    recording: RecordingDemand,
) -> io::Result<BoundedWorker<(), ()>> {
    BoundedWorker::spawn(
        "mapgyver-browser-preview",
        pool,
        WorkerLimits {
            command_items: 1,
            command_weight: 1,
            event_items: 1,
            event_weight: 1,
        },
        move |context| {
            let notifier = context.wake_notifier();
            previews.set_notifier(notifier.clone());
            recording.set_notifier(notifier.clone());
            #[cfg(all(windows, feature = "native-video"))]
            let mut adapter = None;
            #[cfg(portable_web)]
            let web_adapter = WebAdapter::new(Some(notifier.clone()));
            #[cfg(portable_web)]
            let mut web_inputs = crate::media::WebInputService::default();
            let mut owner: Option<Owner> = None;
            let mut thumbnails = Thumbnails::default();
            #[cfg(native_d3d11)]
            let live_stills = desktop_routes.live_stills();
            #[cfg(portable_preview)]
            let live_stills = LiveStills::default();
            #[cfg(web_runtime)]
            let mut textures = textures::Requests::default();
            let mut last_error = None;
            let mut reconnect = ReconnectBackoff::new(Duration::from_millis(250), Duration::from_secs(4));
            let mut retry_at = Instant::now();
            while !context.cancellation().is_cancelled() {
                let checkpoint = context.wake_checkpoint();
                let generation = runtime.current_project_generation().get();
                let active = previews.active(generation);
                live_stills.retain(&active);
                let (thumbnail_routes, routes): (Vec<_>, Vec<_>) =
                    routes(active, &live_stills).into_iter().partition(Route::is_isolated);
                #[cfg(native_d3d11)]
                let owns_live_outputs = !desktop_routes.claimed();
                #[cfg(portable_preview)]
                let owns_live_outputs = true;
                let routes = if owns_live_outputs {
                    #[cfg(web_runtime)]
                    let routes = routes
                        .into_iter()
                        .chain(textures.routes(&runtime, generation, &notifier))
                        .collect();
                    routes
                } else {
                    Vec::new()
                };
                let now = Instant::now();
                #[cfg(not(all(windows, feature = "native-video")))]
                let desktop_changed = match desktop
                    .as_mut()
                    .map(|desktop| desktop.refresh(&runtime, &notifier))
                    .transpose()
                {
                    Ok(changed) => changed.unwrap_or(false),
                    Err(error) => {
                        if last_error.as_ref() != Some(&error) {
                            eprintln!("[mapgyver-browser-preview] {error}");
                        }
                        last_error = Some(error);
                        context.wait_until(checkpoint, now + Duration::from_millis(250));
                        continue;
                    }
                };
                #[cfg(not(all(windows, feature = "native-video")))]
                let has_display_output = desktop.as_ref().is_some_and(Desktop::has_outputs);
                #[cfg(all(windows, feature = "native-video"))]
                let has_display_output = false;
                #[cfg(portable_web)]
                let has_web = web_inputs.service(&runtime, &notifier, || Ok(web_adapter.clone()))
                    || owner.as_ref().is_some_and(|owner| {
                        owner.project_generation == generation && owner.renderer.retains_web_pages()
                    });
                #[cfg(not(portable_web))]
                let has_web = false;
                let has_visual_demand = !routes.is_empty() || has_display_output;
                let has_visual_demand =
                    has_visual_demand || (owns_live_outputs && recording.request(generation).is_some());
                let next = if !has_visual_demand && !has_web {
                    if owner.take().is_some() {
                        eprintln!("[mapgyver-browser-preview] renderer retired");
                    }
                    reconnect.reset();
                    retry_at = now;
                    now + Duration::from_secs(10)
                } else if owner.is_none() && now < retry_at {
                    retry_at
                } else {
                    let result = (|| -> Result<(), String> {
                        if owner.is_none() {
                            #[cfg(all(windows, feature = "native-video"))]
                            let id = match adapter {
                                Some(id) => id,
                                None => {
                                    let id = preferred_adapter(&runtime)?;
                                    adapter = Some(id);
                                    id
                                }
                            };
                            let next = Owner::new(
                                &runtime,
                                (0..SHARED_OUTPUT_SLOTS).map(readback_extent),
                                None,
                                #[cfg(all(windows, feature = "native-video"))]
                                id,
                                #[cfg(not(all(windows, feature = "native-video")))]
                                desktop.as_ref().map(Desktop::windows),
                                #[cfg(portable_web)]
                                web_adapter.clone(),
                                notifier.clone(),
                                owns_live_outputs.then(|| recording.clone()),
                            )?;
                            #[cfg(portable_preview)]
                            let next = next.use_particle_views(views.clone());
                            owner = Some(next);
                        }
                        owner.as_mut().unwrap().service(
                            &runtime,
                            generation,
                            routes,
                            #[cfg(not(all(windows, feature = "native-video")))]
                            desktop.as_mut(),
                            #[cfg(not(all(windows, feature = "native-video")))]
                            desktop_changed,
                        )?;
                        Ok(())
                    })();
                    let error = result.err();
                    let status = owner.as_ref().map(|owner| owner.renderer.snapshot().state);
                    let next = match status {
                        None | Some(RuntimeState::Stopped) => {
                            owner.take();
                            retry_at = reconnect.schedule(now);
                            retry_at
                        }
                        state => {
                            if state == Some(RuntimeState::Running) {
                                reconnect.reset();
                            }
                            now + Duration::from_millis(if error.is_some() || !has_visual_demand { 250 } else { 25 })
                        }
                    };
                    if error != last_error
                        && let Some(error) = &error
                    {
                        eprintln!("[mapgyver-browser-preview] {error}");
                    }
                    last_error = error;
                    next
                };
                let thumbnail_work = thumbnails.service(&runtime, generation, thumbnail_routes, || {
                    #[cfg(all(windows, feature = "native-video"))]
                    let id = match adapter {
                        Some(id) => id,
                        None => {
                            let id = preferred_adapter(&runtime)?;
                            adapter = Some(id);
                            id
                        }
                    };
                    Owner::new(
                        &runtime,
                        [browser_capture_extent()].into_iter(),
                        None,
                        #[cfg(all(windows, feature = "native-video"))]
                        id,
                        #[cfg(not(all(windows, feature = "native-video")))]
                        None,
                        #[cfg(portable_web)]
                        web_adapter.clone(),
                        notifier.clone(),
                        None,
                    )
                });
                let next = if thumbnail_work {
                    next.min(now + Duration::from_millis(25))
                } else {
                    next
                };
                #[cfg(any(target_os = "macos", target_os = "linux"))]
                let next = desktop.as_ref().map_or(next, |desktop| next.min(desktop.deadline()));
                context.wait_until(checkpoint, next);
            }
        },
    )
    .map_err(io::Error::other)
}

#[cfg(all(windows, feature = "native-video"))]
fn preferred_adapter(runtime: &ProductionRuntime<AppNode>) -> Result<AdapterId, String> {
    let value = runtime
        .capture_app(crate::preferences::Source::capture)
        .map_err(|error| error.to_string())??
        .value;
    Ok(crate::preferences::native::select(&value)?.id)
}

struct Owner {
    renderer: ChannelRenderer,
    extent: Extent2D,
    frames: Vec<Receiver<ReadbackFrame>>,
    routes: Vec<Route>,
    captured: Option<CapturedPreview>,
    project_generation: u64,
    installed: Option<Installed>,
    pending_plan: Option<golden_video::runtime::RequestId>,
    #[cfg(portable_preview)]
    particle_views: Option<particle_views::Views>,
    recording: Option<LiveRecording>,
}

struct Installed {
    plan: PlanIdentity,
    extents: Vec<Extent2D>,
    dependencies: Arc<[UiBrowserPreviewDependency]>,
    ready: Vec<bool>,
}

impl Installed {
    fn new(
        plan: PlanIdentity,
        routes: &[Route],
        capture: Option<&CapturedPreview>,
        renderer: &ChannelRenderer,
    ) -> Self {
        Self {
            plan,
            extents: source_extents(routes, capture, renderer, browser_capture_extent()),
            dependencies: source_dependencies(renderer),
            ready: routes.iter().map(|route| route.prepare_delivery(renderer)).collect(),
        }
    }

    fn deliver(&self, routes: &[Route], frames: &[Receiver<ReadbackFrame>]) -> Result<bool, String> {
        let mut thumbnail_published = false;
        for (index, (slot, route)) in readback_slots(routes).enumerate() {
            let Ok(frame) = frames[slot].try_recv() else { continue };
            if frame.plan == self.plan {
                thumbnail_published |=
                    route.deliver(&frame, self.extents[index], self.ready[index], &self.dependencies)?;
            }
        }
        Ok(thumbnail_published)
    }
}

fn browser_capture_extent() -> Extent2D {
    let (width, height) = BrowserPreviews::CAPTURE_SIZE;
    Extent2D::new(width, height).unwrap()
}

impl Owner {
    fn new(
        host: &ProductionRuntime<AppNode>,
        extents: impl ExactSizeIterator<Item = Extent2D>,
        capture_rate: Option<golden_time::RationalRate>,
        #[cfg(all(windows, feature = "native-video"))] adapter: AdapterId,
        #[cfg(not(all(windows, feature = "native-video")))] windows: Option<WindowOutputs>,
        #[cfg(portable_web)] web_adapter: WebAdapter,
        notifier: WorkerNotifier,
        recording: Option<RecordingDemand>,
    ) -> Result<Self, String> {
        let mut extents = extents.peekable();
        let extent = *extents.peek().ok_or("A readback owner needs an output")?;
        let slots = extents.len();
        #[cfg(all(windows, feature = "native-video"))]
        let admission = query_adapter_memory(adapter)
            .map_err(|error| error.to_string())?
            .admission_limit(MAX_BUDGET)
            .map_err(|error| error.to_string())?;
        #[cfg(not(all(windows, feature = "native-video")))]
        let admission = MAX_BUDGET;
        #[cfg(all(windows, feature = "native-video", feature = "video-files"))]
        let (admission, video_budget) = (
            admission - admission / 4,
            golden_video::native::GpuFrameBudget::new(admission / 4),
        );
        let mut config = config::configuration(admission, None);
        #[cfg(portable_preview)]
        let preview_only = windows.is_none() && recording.is_none();
        #[cfg(native_d3d11)]
        let preview_only = recording.is_none();
        if let Some(rate) = capture_rate {
            config.video.frame_rate = rate;
        } else if preview_only {
            config.video.frame_rate = golden_time::RationalRate::new(15, 1).unwrap();
        }
        config.video.plan_limits.max_outputs += slots;
        #[cfg(not(all(windows, feature = "native-video")))]
        {
            config.video.notifier = Some(notifier.clone());
        }
        let mut frames = Vec::with_capacity(slots);
        let outputs = extents
            .enumerate()
            .map(|(slot, extent)| {
                let (sender, receiver) = readback_channel();
                let sender = if capture_rate.is_some() {
                    sender.with_notifier(notifier.clone())
                } else {
                    sender
                };
                frames.push(receiver);
                #[cfg(all(windows, feature = "native-video"))]
                {
                    OutputBinding::Readback {
                        id: output(slot),
                        extent,
                        frames: sender,
                    }
                }
                #[cfg(not(all(windows, feature = "native-video")))]
                {
                    ReadbackOutput {
                        id: output(slot),
                        extent,
                        frames: sender,
                    }
                }
            })
            .collect();
        let limits = config.video.plan_limits;
        #[cfg(all(windows, feature = "native-video"))]
        let runtime = VideoRuntime::spawn_d3d11(
            config.video,
            D3d11Config {
                diagnostics: None,
                adapter,
                outputs,
                output_rates: (OUTPUT_SLOTS..slots)
                    .map(|slot| (output(slot), golden_time::RationalRate::new(15, 1).unwrap()))
                    .collect(),
                inputs: InputLimits {
                    max_sources: config::MAX_NATIVE_PRODUCERS,
                    max_storage_bytes: 128 * 1024 * 1024,
                },
            },
        )
        .map_err(|error| error.to_string())?;
        #[cfg(portable_preview)]
        let (recording, readbacks) = if let Some(demand) = recording {
            let (sink, owner) = LiveRecording::portable(demand, notifier.clone());
            (Some(owner), vec![sink])
        } else {
            (None, Vec::new())
        };
        #[cfg(portable_preview)]
        let runtime = VideoRuntime::spawn_wgpu_with_plan_readbacks(
            config.video,
            WgpuConfig {
                outputs,
                windows,
                #[cfg(linux_web)]
                dma_buf: Some(web_adapter.clone()),
                #[cfg(macos_web)]
                io_surface: Some(web_adapter.clone()),
            },
            readbacks,
        )
        .map_err(|error| error.to_string())?;
        #[cfg(native_d3d11)]
        let recording = recording.map(|demand| LiveRecording::native(demand, notifier.clone()));
        let mut owner = Self {
            renderer: ChannelRenderer::new(runtime, limits).with_extension_host(host),
            extent,
            frames,
            routes: Vec::new(),
            captured: None,
            project_generation: 0,
            installed: None,
            pending_plan: None,
            #[cfg(portable_preview)]
            particle_views: None,
            recording,
        };
        let root = std::env::current_dir().map_err(|error| error.to_string())?;
        #[cfg(all(windows, feature = "native-video"))]
        {
            #[cfg(feature = "video-files")]
            owner
                .renderer
                .enable_hardware_videos(&root, Some(notifier.clone()), adapter, video_budget)?;
            #[cfg(target_arch = "x86_64")]
            owner.renderer.enable_ndi(Some(notifier.clone()));
            #[cfg(webcam_runtime)]
            owner.renderer.enable_webcam(notifier.clone());
            #[cfg(kinect_runtime)]
            owner.renderer.enable_kinect(notifier.clone());
            owner.renderer.enable_shaders(&root, notifier.clone())?;
            owner.renderer.enable_web(adapter, notifier.clone());
        }
        #[cfg(all(feature = "video-files", not(all(windows, feature = "native-video"))))]
        owner.renderer.enable_videos(&root, Some(notifier.clone()))?;
        #[cfg(portable_web)]
        owner.renderer.enable_web(web_adapter, notifier.clone());
        owner.renderer.enable_particles(notifier.clone());
        owner.renderer.enable_pictures(&root, config.pictures, Some(notifier))?;
        Ok(owner)
    }

    #[cfg(portable_preview)]
    fn use_particle_views(mut self, views: particle_views::Views) -> Self {
        self.particle_views = Some(views);
        self
    }

    fn service(
        &mut self,
        runtime: &ProductionRuntime<AppNode>,
        generation: u64,
        routes: Vec<Route>,
        #[cfg(not(all(windows, feature = "native-video")))] desktop: Option<&mut Desktop>,
        #[cfg(not(all(windows, feature = "native-video")))] desktop_changed: bool,
    ) -> Result<bool, String> {
        let mut outcomes = Vec::new();
        self.renderer
            .drain_outcomes(&mut outcomes, NonZeroUsize::new(8).unwrap());
        for outcome in outcomes {
            if self.pending_plan == Some(outcome.request) {
                self.pending_plan = None;
            }
            if self
                .recording
                .as_mut()
                .is_some_and(|recording| recording.observe_reset(&outcome))
            {
                self.captured = None;
                continue;
            }
            if Some(outcome.request) == self.renderer.latest_request() {
                match outcome.result {
                    OutcomeKind::Installed { generation, .. } => {
                        if let Some(recording) = &mut self.recording {
                            recording.confirm(generation.identity);
                        }
                        self.installed = Some(Installed::new(
                            generation.identity,
                            &self.routes,
                            self.captured.as_ref(),
                            &self.renderer,
                        ));
                    }
                    OutcomeKind::Rejected(error) => {
                        self.captured = None;
                        if error.code() != golden_video::runtime::FailureCode::StaleSource
                            && let Some(recording) = &self.recording
                            && let Some(key) = recording.planned
                        {
                            recording.demand.fail(key, error.to_string());
                        }
                        return Err(error.to_string());
                    }
                    _ => {}
                }
            }
        }

        let record_request = self
            .recording
            .as_ref()
            .and_then(|recording| recording.demand.request(generation));
        #[cfg(native_d3d11)]
        if let Some(recording) = &mut self.recording
            && !recording.reconcile(record_request.as_ref(), &self.renderer)
            && record_request.is_some()
        {
            return Ok(false);
        }
        if let (Some(recording), Some(request)) = (&mut self.recording, &record_request)
            && !recording.ready_to_submit(request, &mut self.renderer)?
        {
            return Ok(false);
        }
        let record_changed = self
            .recording
            .as_ref()
            .is_some_and(|recording| recording.planned != record_request.as_ref().map(|request| request.key));

        let project = runtime.read_model().current_project_file();
        let root = project
            .current_path
            .as_deref()
            .and_then(|path| Path::new(path).parent())
            .map(Path::to_path_buf)
            .map_or_else(std::env::current_dir, Ok)
            .map_err(|error| error.to_string())?;
        let root_changed = self.renderer.set_file_root(&root)?;
        let routes_changed = self.project_generation != generation
            || !self
                .routes
                .iter()
                .map(Route::identity)
                .eq(routes.iter().map(Route::identity));
        #[cfg(all(windows, feature = "native-video"))]
        let desktop_changed = false;
        if desktop_changed {
            self.captured = None;
        }
        if routes_changed
            || root_changed
            || record_changed
            || !self.captured.as_ref().is_some_and(|capture| {
                capture.is_current_at(runtime.extension_registry().epoch()) && !capture.channels.needs_live_sample()
            })
            || (self.pending_plan.is_none()
                && self
                    .captured
                    .as_ref()
                    .is_some_and(|capture| capture.channels.needs_particle_sample()))
        {
            let mut sources = routes.iter().map(|route| route.source).collect::<Vec<_>>();
            #[cfg(portable_preview)]
            if let Some(desktop) = desktop.as_ref() {
                sources.extend(desktop.sources());
            }
            if let Some(request) = &record_request {
                sources.extend(request.atlas.sources.iter().copied());
            }
            let isolated = routes.first().and_then(|route| match &route.thumbnail {
                Some(Thumbnail::Isolated { position, stills }) => Some((route, *position, stills)),
                _ => None,
            });
            // Thumbnails must not substitute their renderer's clock for Matrix playback.
            let time = if isolated.is_some() {
                None
            } else {
                Some(self.renderer.read_time().map_err(|error| error.to_string())?)
            };
            let capture = runtime
                .capture_app(move |engine| {
                    capture_preview_with_time(engine, &sources, config::MAX_CAPTURE_CHANNELS, 128, time)
                })
                .map_err(|error| error.to_string())??;
            if runtime.current_project_generation().get() != generation {
                return Ok(false);
            }
            if let Some((route, _, stills)) = isolated
                && capture.channels.has_live_extension_field()
            {
                stills.promote(route.stream().unwrap());
                return Ok(true);
            }
            #[cfg(not(all(windows, feature = "native-video")))]
            let capture = if let Some(desktop) = desktop {
                let mut capture = capture;
                desktop.bind(&mut capture)?;
                capture
            } else {
                capture
            };
            #[cfg(any(feature = "video-files", all(windows, feature = "native-video")))]
            let capture = if let Some(thumbnail) = isolated {
                let mut capture = capture;
                #[cfg(feature = "video-files")]
                capture.channels.isolate_thumbnail_videos(thumbnail.1)?;
                #[cfg(all(windows, feature = "native-video"))]
                if let (route, Some(position), _) = thumbnail
                    && let Some(reference) = route.source.reference()
                {
                    capture
                        .channels
                        .set_thumbnail_shader_position(reference, position.as_nanos() as u64);
                }
                capture
            } else {
                capture
            };
            let outputs = readback_slots(&routes)
                .map(|(slot, route)| PreviewFrameRoute {
                    output: output(slot),
                    source: route.source,
                    #[cfg(portable_preview)]
                    particle_camera: match route.source {
                        PreviewSource::BrowserParticleView { reference, view } => self
                            .particle_views
                            .as_ref()
                            .and_then(|views| views.camera(generation, reference, view)),
                        _ => None,
                    },
                })
                .collect();
            let recording_output = record_request
                .as_ref()
                .and_then(|request| self.recording.as_ref()?.output(request, &capture));
            let planned_recording = recording_output
                .as_ref()
                .and(record_request.as_ref())
                .map(|request| request.key);
            let publication = self.renderer.publish_preview_frames(
                capture.clone(),
                outputs,
                TextureDescriptor {
                    extent: browser_capture_extent(),
                    format: PixelFormat::Rgba16Float,
                    color_encoding: ColorEncoding::Linear,
                    alpha_mode: AlphaMode::Premultiplied,
                },
                recording_output,
            );
            self.pending_plan = match publication {
                Ok(request) => Some(request),
                Err(error) => {
                    if capture.is_current()
                        && let (Some(recording), Some(key)) = (&self.recording, planned_recording)
                    {
                        recording.demand.fail(key, error.clone());
                    }
                    return Err(error);
                }
            };
            if let Some(recording) = &mut self.recording {
                recording.planned = planned_recording;
            }
            self.captured = Some(capture);
            self.routes = routes;
            self.project_generation = generation;
            if routes_changed || self.routes.iter().any(|route| route.stream().is_none()) {
                self.installed = None;
            }
        } else if let Some(request) = self.renderer.refresh()? {
            self.pending_plan = Some(request);
        }
        #[cfg(portable_preview)]
        if let Some(views) = &self.particle_views {
            for route in &self.routes {
                if let PreviewSource::BrowserParticleView { reference, view } = route.source {
                    views.report(generation, reference, view, self.renderer.particle_status(reference));
                }
            }
        }

        let thumbnail_published = self
            .installed
            .as_ref()
            .map(|installed| installed.deliver(&self.routes, &self.frames))
            .transpose()?
            .unwrap_or(false);
        if let Some(recording) = &self.recording {
            recording.deliver(record_request.as_ref(), &self.renderer);
        }
        Ok(thumbnail_published)
    }
}

fn source_extents(
    routes: &[Route],
    captured: Option<&CapturedPreview>,
    renderer: &ChannelRenderer,
    extent: Extent2D,
) -> Vec<Extent2D> {
    routes
        .iter()
        .map(|route| {
            match route.source {
                PreviewSource::Calibration { extent, .. } => Some(extent),
                PreviewSource::BrowserParticleView { .. } => Some(super::layout::particle_extent()),
                PreviewSource::Screen { screen } => captured.and_then(|capture| {
                    capture
                        .screens
                        .iter()
                        .find(|route| route.screen.id() == screen)
                        .map(|route| route.extent)
                }),
                source => source.reference().and_then(|reference| {
                    renderer
                        .channels()
                        .iter()
                        .find(|channel| channel.reference == reference)
                        .and_then(|channel| channel.resolution.extent)
                }),
            }
            .unwrap_or(extent)
        })
        .collect()
}

fn source_dependencies(renderer: &ChannelRenderer) -> Arc<[UiBrowserPreviewDependency]> {
    let mut dependencies = renderer
        .channels()
        .iter()
        .filter_map(|channel| {
            let extent = browser_extent(channel.resolution.extent?);
            let source = serde_json::to_string(&PreviewSource::Channel {
                reference: channel.reference,
            })
            .ok()?;
            Some(UiBrowserPreviewDependency { source, extent })
        })
        .collect::<Vec<_>>();
    dependencies.sort_unstable_by(|left, right| left.source.cmp(&right.source));
    dependencies.into()
}

fn publish_frame(
    stream: &BrowserPreviewStream,
    frame: &ReadbackFrame,
    backing: Extent2D,
    content: Extent2D,
    dependencies: &Arc<[UiBrowserPreviewDependency]>,
) -> Result<(), String> {
    stream
        .publish_frame(browser_extent(content), dependencies, |encoding| {
            let limit = Extent2D::new(encoding.width, encoding.height).expect("valid browser preview preset");
            encode_preview_jpeg(&frame.pixels, backing, content, limit, encoding.jpeg_quality)
        })
        .map_err(|error| error.to_string())
}

fn browser_extent(extent: Extent2D) -> UiBrowserPreviewExtent {
    UiBrowserPreviewExtent {
        width: extent.width(),
        height: extent.height(),
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        let pictures = self.renderer.picture_retirement();
        #[cfg(feature = "video-files")]
        let videos = self.renderer.video_retirement();
        self.renderer.close();
        let delay = Duration::from_millis(20);
        while !self.renderer.retirement().wait(delay) {}
        if let Some(pictures) = pictures {
            while !pictures.wait(delay) {}
        }
        #[cfg(feature = "video-files")]
        if let Some(videos) = videos {
            while !videos.wait(delay) {}
        }
    }
}

fn output(slot: usize) -> OutputId {
    OutputId::new(slot as u64 + 1).unwrap()
}
