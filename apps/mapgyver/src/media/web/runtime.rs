use std::collections::{BTreeMap, HashMap, HashSet};
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use golden_io::{
    BoundedWorker, RetirementPool, RevisionGuard, RevisionSource, WorkerContext, WorkerLimits, WorkerNotifier,
};
use golden_video::Extent2D;
use golden_video::web::{Command, Connection, ControlValue, Event, OpenPage, PROTOCOL_VERSION, PageSource, Profile};
use uuid::Uuid;

use super::declarations::Declaration;
use super::input::Controls;
use super::provisioning;

mod transport;
pub(crate) use transport::Adapter;
use transport::{Device, Frames, Publisher, Stream};

use crate::media::{
    capture::CapturedChannels,
    protocol::{AssetLocator, ChannelId, ChannelReference, ChannelSource, SizePolicy, WebSource},
    resolution,
};

pub(crate) const MAX_PAGES: usize = 16;
const RETRY: Duration = Duration::from_secs(2);

#[derive(Clone)]
pub(super) struct Request {
    reference: ChannelReference,
    source: Arc<PageSource>,
    extent: Extent2D,
    binding: Binding,
    relative: bool,
    authored: WebSource,
    texture: Option<ChannelReference>,
}

#[derive(Clone)]
pub(crate) struct Binding {
    pub lifecycle: RevisionGuard,
    pub source: RevisionGuard,
    pub media: RevisionGuard,
    pub controls: Arc<Controls>,
}

impl Request {
    fn current(&self) -> bool {
        self.binding.lifecycle.is_current() && self.binding.source.is_current() && self.binding.media.is_current()
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Observation {
    source: Arc<PageSource>,
    stream: Stream,
}

impl PartialEq for Observation {
    fn eq(&self, other: &Self) -> bool {
        self.source == other.source && self.stream.id() == other.stream.id()
    }
}

impl Observation {
    pub fn external_source(&self) -> (golden_video::TextureDescriptor, golden_video::plan::ExternalSource) {
        (self.stream.descriptor(), transport::source(self.stream.clone()))
    }

    pub fn matches(&self, authored: &WebSource) -> bool {
        match (self.source.as_ref(), authored) {
            (PageSource::Url { url }, WebSource::Url { url: authored }) => url == authored,
            (PageSource::LocalHtml { directory, entry }, WebSource::LocalHtml { file: Some(file) }) => match file {
                AssetLocator::ProjectRelative { path } => entry == path,
                AssetLocator::Absolute { path } => directory.join(entry.as_str()) == Path::new(path.as_str()),
            },
            _ => false,
        }
    }
}

type Observations = HashMap<ChannelReference, Observation>;

pub(crate) fn texture_project(engine: &crate::app::AppEngine) -> Result<Arc<Project>, String> {
    let id = crate::media::authoring::manager(engine)?;
    let Some(crate::app::AppNode::MediaManager(manager)) = engine.nodes.get(id) else {
        return Err("Medias is missing".into());
    };
    Ok(manager.web.clone())
}

pub(super) fn requests(capture: &CapturedChannels, demanded: &[ChannelReference], root: &Path) -> Vec<Request> {
    let wanted: HashSet<_> = demanded.iter().copied().collect();
    let graph = capture
        .channels
        .iter()
        .map(|channel| (channel.reference, channel))
        .collect::<HashMap<_, _>>();
    capture
        .channels
        .iter()
        .filter(|channel| channel.enabled && wanted.contains(&channel.reference))
        .filter_map(|channel| {
            let definition = channel.definition.as_ref()?;
            let ChannelSource::Web { input, .. } = &definition.source else {
                return None;
            };
            let (source, relative) = match input {
                WebSource::Url { url } if !url.is_empty() => (PageSource::Url { url: url.clone() }, false),
                WebSource::LocalHtml {
                    file: Some(AssetLocator::ProjectRelative { path }),
                } if root.is_absolute() => (
                    PageSource::LocalHtml {
                        directory: root.to_path_buf(),
                        entry: path.clone(),
                    },
                    true,
                ),
                WebSource::LocalHtml {
                    file: Some(AssetLocator::Absolute { path }),
                } => {
                    let path = Path::new(path.as_str());
                    let directory = path.parent()?.to_path_buf();
                    let entry = path.file_name()?.to_str()?.to_owned().try_into().ok()?;
                    (PageSource::LocalHtml { directory, entry }, false)
                }
                _ => return None,
            };
            let extent = match definition.size {
                SizePolicy::Automatic => resolution::default_canvas(),
                SizePolicy::Fixed { extent } => extent,
            };
            Some(Request {
                reference: channel.reference,
                source: Arc::new(source),
                extent,
                binding: channel.web_control.clone()?,
                relative,
                authored: input.clone(),
                texture: channel.web_texture.filter(|source| {
                    let mut pending = vec![*source];
                    let mut seen = HashSet::new();
                    while let Some(reference) = pending.pop() {
                        if reference == channel.reference {
                            return false;
                        }
                        if seen.insert(reference)
                            && let Some(dependency) = graph.get(&reference).filter(|dependency| dependency.enabled)
                        {
                            pending.extend(dependency.dependencies().chain(dependency.web_texture));
                        }
                    }
                    true
                }),
            })
        })
        .collect()
}

struct Demand {
    requests: Vec<Request>,
    notify: WorkerNotifier,
}

#[derive(Default)]
struct State {
    demands: HashMap<Uuid, Demand>,
    interactions: Vec<Request>,
    streams: Observations,
    texture_input: bool,
    textures: HashMap<ChannelReference, (Instant, Arc<String>)>,
    texture_notifier: Option<WorkerNotifier>,
    #[cfg(portable_web)]
    open_pages: usize,
}

#[derive(Default)]
struct InteractionRoots {
    channels: HashSet<ChannelId>,
    notifier: Option<WorkerNotifier>,
    revision: RevisionSource,
}

#[derive(Default)]
pub(crate) struct Project {
    state: Arc<Mutex<State>>,
    worker: Mutex<Option<BoundedWorker<(), ()>>>,
    roots: Mutex<InteractionRoots>,
}

impl Project {
    pub(crate) fn texture_sources(&self, notifier: &WorkerNotifier) -> Vec<ChannelReference> {
        let mut state = self.state.lock().unwrap();
        state.texture_notifier = Some(notifier.clone());
        let mut sources = Vec::new();
        if state.texture_input {
            sources.extend(
                state
                    .demands
                    .values()
                    .flat_map(|demand| &demand.requests)
                    .filter(|request| request.current())
                    .filter_map(|request| request.texture),
            );
            sources.sort_unstable_by_key(|source| (source.media.0.0, source.channel.0.0));
            sources.dedup();
            sources.truncate(MAX_PAGES);
        }
        state.textures.retain(|source, _| sources.contains(source));
        sources
    }

    pub(crate) fn publish_texture(&self, source: ChannelReference, bgra: Option<String>) {
        let mut state = self.state.lock().unwrap();
        if let Some(bgra) = bgra {
            state.textures.insert(source, (Instant::now(), Arc::new(bgra)));
        } else {
            state.textures.remove(&source);
        }
    }

    pub(super) fn set_interaction(&self, channel: ChannelId, wanted: bool) -> bool {
        let mut roots = self.roots.lock().unwrap();
        let changed = if wanted {
            if roots.channels.contains(&channel) {
                return true;
            }
            if roots.channels.len() >= MAX_PAGES {
                return false;
            }
            roots.channels.insert(channel)
        } else {
            roots.channels.remove(&channel)
        };
        if changed {
            roots.revision.advance();
            if let Some(notifier) = &roots.notifier {
                notifier.notify();
            }
        }
        wanted
    }

    pub(super) fn watch_interactions(&self, notifier: WorkerNotifier) {
        self.roots.lock().unwrap().notifier = Some(notifier);
    }

    pub(super) fn interaction_roots(&self) -> (HashSet<ChannelId>, RevisionGuard) {
        let roots = self.roots.lock().unwrap();
        let revision = roots.revision.reader();
        (roots.channels.clone(), revision.guard_at(revision.current()))
    }

    fn update_demand(
        &self,
        document: Uuid,
        needed: bool,
        adapter: impl FnOnce() -> Result<Adapter, String>,
        update: impl FnOnce(&mut State),
    ) -> Result<(), String> {
        let mut worker = self.worker.lock().unwrap();
        if worker.is_none() && needed {
            let adapter = adapter()?;
            let state = self.state.clone();
            static POOL: OnceLock<RetirementPool> = OnceLock::new();
            let pool = POOL.get_or_init(|| RetirementPool::new(NonZeroUsize::new(4).unwrap()));
            *worker = Some(
                BoundedWorker::spawn(
                    "mapgyver-web",
                    pool,
                    WorkerLimits {
                        command_items: 1,
                        command_weight: 1,
                        event_items: 1,
                        event_weight: 1,
                    },
                    move |worker| run(state, document, adapter, worker),
                )
                .map_err(|error| error.to_string())?,
            );
        }
        if let Some(worker) = worker.as_ref() {
            update(&mut self.state.lock().unwrap());
            worker.wake_notifier().notify();
        }
        Ok(())
    }

    fn sync(&self, client: Uuid, document: Uuid, adapter: Adapter, demand: Demand) -> Result<(), String> {
        self.update_demand(
            document,
            !demand.requests.is_empty(),
            || Ok(adapter),
            |state| {
                state.demands.insert(client, demand);
                if let Some(notifier) = &state.texture_notifier {
                    notifier.notify();
                }
            },
        )
    }

    pub(super) fn sync_interactions(
        &self,
        document: Uuid,
        requests: Vec<Request>,
        adapter: impl FnOnce() -> Result<Adapter, String>,
    ) -> Result<(), String> {
        self.update_demand(document, !requests.is_empty(), adapter, |state| {
            state.interactions = requests;
        })
    }

    fn remove(&self, client: Uuid) {
        {
            let mut state = self.state.lock().unwrap();
            state.demands.remove(&client);
            if let Some(notifier) = &state.texture_notifier {
                notifier.notify();
            }
        }
        if let Some(worker) = self.worker.lock().unwrap().as_ref() {
            worker.wake_notifier().notify();
        }
    }
}

pub(crate) struct Consumer {
    id: Uuid,
    adapter: Adapter,
    notify: WorkerNotifier,
    project: Option<Arc<Project>>,
    root: PathBuf,
}

impl Consumer {
    pub fn new(adapter: Adapter, notify: WorkerNotifier) -> Self {
        Self {
            id: Uuid::new_v4(),
            adapter,
            notify,
            project: None,
            root: PathBuf::new(),
        }
    }

    pub fn set_root(&mut self, root: &Path) -> bool {
        if self.root == root {
            return false;
        }
        self.root = root.to_path_buf();
        true
    }

    pub fn sync(&mut self, capture: &CapturedChannels, demanded: &[ChannelReference]) -> Result<(), String> {
        let project = &capture.web;
        if !self.project.as_ref().is_some_and(|old| Arc::ptr_eq(old, project)) {
            self.clear();
            self.project = Some(project.clone());
        }
        #[cfg(native_d3d11)]
        let adapter = self.adapter;
        #[cfg(portable_web)]
        let adapter = self.adapter.clone();
        project.sync(
            self.id,
            capture.document,
            adapter,
            Demand {
                requests: requests(capture, demanded, &self.root),
                notify: self.notify.clone(),
            },
        )
    }

    pub fn observations(&self) -> Observations {
        let Some(project) = &self.project else {
            return HashMap::new();
        };
        let state = project.state.lock().unwrap();
        state
            .demands
            .get(&self.id)
            .into_iter()
            .flat_map(|demand| &demand.requests)
            .filter(|request| request.current())
            .filter_map(|request| {
                let observation = state.streams.get(&request.reference)?;
                if request.relative
                    && let PageSource::LocalHtml { directory, .. } = request.source.as_ref()
                    && directory != &self.root
                {
                    return None;
                }
                (transport::accepts(&self.adapter, &observation.stream)
                    && observation.stream.descriptor().extent == request.extent
                    && observation.source == request.source)
                    .then(|| (request.reference, observation.clone()))
            })
            .collect()
    }

    #[cfg(portable_web)]
    pub fn retains_pages(&self) -> bool {
        self.project.as_ref().is_some_and(|project| {
            let state = project.state.lock().unwrap();
            state.open_pages != 0
                || state
                    .demands
                    .get(&self.id)
                    .is_some_and(|demand| !demand.requests.is_empty())
        })
    }

    pub fn clear(&mut self) {
        if let Some(project) = self.project.take() {
            project.remove(self.id);
        }
    }
}

impl Drop for Consumer {
    fn drop(&mut self) {
        self.clear();
    }
}

struct Page {
    id: Uuid,
    request: Request,
    revision: u64,
    opened: bool,
    loaded: bool,
    visible: bool,
    publisher: Option<Publisher>,
    failure: Option<String>,
    declaration: Option<Arc<Declaration>>,
    sent: BTreeMap<String, ControlValue>,
    sent_texture: Option<Arc<String>>,
}

struct WantedPage {
    request: Request,
    visible: bool,
}

#[derive(Default)]
struct Browsers {
    pages: HashMap<ChannelReference, Page>,
    refs: HashMap<Uuid, ChannelReference>,
    failed: HashMap<ChannelReference, Arc<PageSource>>,
    ready: bool,
    texture_input: bool,
}

fn run(state: Arc<Mutex<State>>, document: Uuid, adapter: Adapter, worker: WorkerContext<(), ()>) {
    let wake = worker.wake_notifier();
    let mut connection = None;
    let mut browsers = Browsers::default();
    let mut retry = Instant::now();
    let mut handshake = Instant::now();
    let mut previous_device = None;
    let mut frames = Frames::new(wake.clone());
    while !worker.cancellation().is_cancelled() {
        let checkpoint = worker.wake_checkpoint();
        let wanted = {
            let data = state.lock().unwrap();
            let mut wanted = data
                .interactions
                .iter()
                .filter(|request| request.current())
                .map(|request| {
                    (
                        request.reference,
                        WantedPage {
                            request: request.clone(),
                            visible: false,
                        },
                    )
                })
                .collect::<HashMap<_, _>>();
            wanted.extend(
                data.demands
                    .values()
                    .flat_map(|demand| &demand.requests)
                    .filter(|request| request.current())
                    .map(|request| {
                        (
                            request.reference,
                            WantedPage {
                                request: request.clone(),
                                visible: true,
                            },
                        )
                    }),
            );
            wanted
        };
        let device = transport::device(&adapter);
        if device != previous_device {
            reset_connection(&mut browsers, &mut connection, &mut frames, &state, &wake);
            previous_device = device;
            retry = Instant::now();
        }
        if let Some(device) = device {
            if connection.is_none() && !wanted.is_empty() && Instant::now() >= retry {
                connection = launch(document, device, wake.clone(), || worker.cancellation().is_cancelled())
                    .inspect_err(|error| trace(error))
                    .ok();
                handshake = Instant::now() + Duration::from_secs(20);
                retry = Instant::now() + RETRY;
            }
            if let Some(pipe) = &connection {
                let result = browsers.events(pipe, device, &frames, &state, document).and_then(|()| {
                    if browsers.ready {
                        browsers.sync(pipe, document, device, &wanted, &state, &wake)
                    } else if Instant::now() >= handshake {
                        Err(())
                    } else {
                        Ok(())
                    }
                });
                if result.is_err() {
                    reset_connection(&mut browsers, &mut connection, &mut frames, &state, &wake);
                    retry = Instant::now() + RETRY;
                }
            }
        } else if !wanted.is_empty() {
            transport::report_unavailable(&adapter);
        }
        #[cfg(portable_web)]
        {
            state.lock().unwrap().open_pages = browsers.pages.len();
        }
        let texture_active = browsers.texture_input
            && wanted
                .values()
                .any(|page| page.visible && page.request.texture.is_some());
        worker.wait_until(
            checkpoint,
            Instant::now() + Duration::from_millis(if texture_active { 50 } else { 250 }),
        );
    }
    drop(browsers);
    drop(connection);
}

fn reset_connection(
    browsers: &mut Browsers,
    connection: &mut Option<Connection>,
    frames: &mut Frames,
    state: &Mutex<State>,
    wake: &WorkerNotifier,
) {
    *browsers = Browsers::default();
    {
        let mut state = state.lock().unwrap();
        state.texture_input = false;
        state.textures.clear();
    }
    set_streams(state, |streams| {
        let changed = !streams.is_empty();
        streams.clear();
        changed
    });
    connection.take();
    frames.reset(wake.clone());
}

fn launch(
    document: Uuid,
    device: Device,
    wake: WorkerNotifier,
    cancelled: impl Fn() -> bool,
) -> std::io::Result<Connection> {
    let local = transport::data_home()?;
    let data = local.join("MapGyver2").join("web");
    let executable = provisioning::executable(&data, cancelled)?;
    let profiles = std::env::var_os("MAPGYVER_WEB_PROFILE_ROOT").map_or_else(|| data.join("profiles"), PathBuf::from);
    Connection::launch(
        &executable,
        &profiles.join(document.simple().to_string()),
        &transport::frame_transport(device).helper_arguments(),
        Some(wake),
    )
    .inspect_err(provisioning::launch_failed)
}

fn send(pipe: &Connection, command: Command) -> Result<(), ()> {
    pipe.send(command).map_err(|_| ())
}

fn trace(message: impl std::fmt::Display) {
    if std::env::var_os("MAPGYVER_WEB_DIAGNOSTICS").is_some() {
        eprintln!("[mapgyver-web] {message}");
    }
}

fn set_streams(state: &Mutex<State>, update: impl FnOnce(&mut Observations) -> bool) {
    let mut state = state.lock().unwrap();
    if update(&mut state.streams) {
        for demand in state.demands.values() {
            demand.notify.notify();
        }
    }
}

impl Browsers {
    fn sync(
        &mut self,
        pipe: &Connection,
        document: Uuid,
        device: Device,
        wanted: &HashMap<ChannelReference, WantedPage>,
        state: &Mutex<State>,
        wake: &WorkerNotifier,
    ) -> Result<(), ()> {
        self.failed
            .retain(|reference, source| wanted.get(reference).is_some_and(|page| &page.request.source == source));
        let obsolete: Vec<_> = self
            .pages
            .iter()
            .filter_map(|(&reference, page)| {
                (!page.request.binding.lifecycle.is_current()
                    || wanted
                        .get(&reference)
                        .is_some_and(|wanted| wanted.request.source != page.request.source))
                .then_some(reference)
            })
            .collect();
        for reference in obsolete {
            self.close(pipe, reference, state)?;
            self.failed.remove(&reference);
        }
        for (&reference, page) in &mut self.pages {
            if !page.opened {
                continue;
            }
            let wanted = wanted.get(&reference);
            let request = wanted.map(|page| &page.request);
            let visible = wanted.is_some_and(|page| page.visible);
            if page.visible != visible {
                send(pipe, Command::Visibility { page: page.id, visible })?;
                page.visible = visible;
                if !visible {
                    page.clear_publisher();
                    set_streams(state, |streams| streams.remove(&reference).is_some());
                }
            }
            if let Some(request) = request
                && page.request.extent != request.extent
            {
                page.revision = page.revision.checked_add(1).ok_or(())?;
                page.clear_publisher();
                set_streams(state, |streams| streams.remove(&reference).is_some());
                send(
                    pipe,
                    Command::Resize {
                        page: page.id,
                        extent: request.extent,
                        revision: page.revision,
                    },
                )?;
            }
            if let Some(request) = request {
                page.request = request.clone();
            }
            if page.loaded && page.request.current() {
                page.loaded = !page.request.binding.controls.send(pipe, page.id)?;
                if page.loaded {
                    page.send_values(pipe)?;
                } else {
                    page.set_declaration(None);
                }
            }
            if self.texture_input && page.loaded {
                page.send_texture(pipe, state, document, reference)?;
            }
        }
        for (&reference, WantedPage { request, visible }) in wanted {
            if self.pages.len() == MAX_PAGES {
                break;
            }
            if self.pages.contains_key(&reference) || self.failed.contains_key(&reference) {
                continue;
            }
            let id = Uuid::new_v4();
            request.binding.controls.bind(wake.clone());
            send(
                pipe,
                Command::Open {
                    page: id,
                    config: OpenPage {
                        profile: Profile {
                            document,
                            channel: reference.channel.0.0,
                        },
                        source: request.source.as_ref().clone(),
                        extent: request.extent,
                        visible: *visible,
                        transport: transport::frame_transport(device),
                    },
                },
            )?;
            self.refs.insert(id, reference);
            self.pages.insert(
                reference,
                Page {
                    id,
                    request: request.clone(),
                    revision: 1,
                    opened: false,
                    loaded: false,
                    visible: *visible,
                    publisher: None,
                    failure: None,
                    declaration: None,
                    sent: BTreeMap::new(),
                    sent_texture: None,
                },
            );
        }
        Ok(())
    }

    fn events(
        &mut self,
        pipe: &Connection,
        device: Device,
        frames: &Frames,
        state: &Mutex<State>,
        project: Uuid,
    ) -> Result<(), ()> {
        for event in pipe.events() {
            match event.map_err(trace)? {
                Event::Ready {
                    version: PROTOCOL_VERSION,
                    texture_input,
                } => {
                    self.ready = true;
                    self.texture_input = texture_input;
                    let mut data = state.lock().unwrap();
                    data.texture_input = texture_input;
                    if let Some(notifier) = &data.texture_notifier {
                        notifier.notify();
                    }
                    trace("browser helper ready");
                }
                Event::Ready { .. } => return Err(()),
                Event::Error { page: None, message } => {
                    trace(message);
                    return Err(());
                }
                Event::Opened { page } => {
                    if let Some(reference) = self.refs.get(&page) {
                        self.pages.get_mut(reference).unwrap().opened = true;
                    }
                }
                #[cfg(native_d3d11)]
                Event::Frame { page, frame } => {
                    if let Some(reference) = self.refs.get(&page).copied() {
                        let current = self.pages.get_mut(&reference).unwrap();
                        let result = current.receive(pipe, device, frames, frame);
                        current.observe(reference, state, result);
                    }
                    send(
                        pipe,
                        Command::ReleaseFrame {
                            page,
                            sequence: frame.sequence,
                        },
                    )?;
                }
                #[cfg(portable_web)]
                Event::Frame { .. } => return Err(()),
                #[cfg(linux_web)]
                Event::DmaBufReady => {}
                #[cfg(macos_web)]
                Event::IoSurfaceReady => {}
                Event::Error {
                    page: Some(page),
                    message,
                } => {
                    trace(message);
                    if let Some(reference) = self.refs.get(&page).copied() {
                        let source = self.pages[&reference].request.source.clone();
                        self.close(pipe, reference, state)?;
                        self.failed.insert(reference, source);
                    }
                }
                Event::Closed { page } => {
                    if let Some(reference) = self.refs.remove(&page) {
                        self.pages.remove(&reference);
                        set_streams(state, |streams| streams.remove(&reference).is_some());
                    }
                }
                Event::Loaded { page, status } => {
                    if let Some(reference) = self.refs.get(&page) {
                        self.pages.get_mut(reference).unwrap().loaded = true;
                    }
                    trace(format_args!("page loaded with HTTP status {status}"));
                }
                Event::Controls { page, controls } => {
                    if let Some(reference) = self.refs.get(&page).copied() {
                        let current = self.pages.get_mut(&reference).ok_or(())?;
                        let declaration = controls.and_then(|controls| {
                            Declaration::new(
                                &current.request.authored,
                                controls,
                                current.request.binding.lifecycle.clone(),
                                project,
                                reference,
                            )
                        });
                        current.set_declaration(declaration.map(Arc::new));
                    }
                }
            }
        }
        #[cfg(portable_web)]
        self.frame_events(pipe, device, frames, state)?;
        Ok(())
    }

    #[cfg(portable_web)]
    fn frame_events(
        &mut self,
        pipe: &Connection,
        device: Device,
        frames: &Frames,
        state: &Mutex<State>,
    ) -> Result<(), ()> {
        frames.flush(pipe)?;
        for _ in 0..(2 * MAX_PAGES) {
            let Some(frame) = transport::receive(pipe).map_err(trace)? else {
                break;
            };
            let release = frames.release(frame.page, frame.sequence);
            if let Some(reference) = self.refs.get(&frame.page).copied() {
                let current = self.pages.get_mut(&reference).ok_or(())?;
                let result = current.receive(device, frame, release);
                current.observe(reference, state, result);
            } else {
                release();
            }
        }
        frames.flush(pipe)
    }

    fn close(&mut self, pipe: &Connection, reference: ChannelReference, state: &Mutex<State>) -> Result<(), ()> {
        if let Some(page) = self.pages.remove(&reference) {
            self.refs.remove(&page.id);
            set_streams(state, |streams| streams.remove(&reference).is_some());
            send(pipe, Command::Close { page: page.id })?;
        }
        Ok(())
    }
}

impl Page {
    fn clear_publisher(&mut self) {
        #[cfg(portable_web)]
        if let Some(publisher) = &self.publisher {
            publisher.clear();
        }
        self.publisher = None;
    }

    fn observe(
        &mut self,
        reference: ChannelReference,
        state: &Mutex<State>,
        result: Result<Option<Observation>, String>,
    ) {
        if let Err(error) = &result
            && self.failure.as_ref() != Some(error)
        {
            trace(error);
            self.failure = Some(error.clone());
        }
        if let Ok(Some(observation)) = result {
            self.failure = None;
            set_streams(state, |streams| {
                if streams.get(&reference) == Some(&observation) {
                    return false;
                }
                trace("browser texture ready");
                streams.insert(reference, observation);
                true
            });
        }
    }

    fn set_declaration(&mut self, declaration: Option<Arc<Declaration>>) {
        self.request.binding.controls.set_declaration(declaration.clone());
        self.declaration = declaration;
        self.sent.clear();
        self.sent_texture = None;
    }

    fn send_values(&mut self, pipe: &Connection) -> Result<(), ()> {
        let Some(declaration) = &self.declaration else {
            return Ok(());
        };
        let values = self.request.binding.controls.values();
        for (key, control) in declaration.controls() {
            let default;
            let value = match values.get(key).filter(|value| control.kind.accepts(value)) {
                Some(value) => value,
                None if self.sent.contains_key(&control.id) => {
                    default = control.kind.default_value();
                    &default
                }
                None => continue,
            };
            if self.sent.get(&control.id) == Some(value) {
                continue;
            }
            let command = Command::SetControl {
                page: self.id,
                document: declaration.snapshot.document,
                id: control.id.clone(),
                value: value.clone(),
            };
            match pipe.send(command) {
                Ok(()) => {
                    self.sent.insert(control.id.clone(), value.clone());
                }
                Err(std::sync::mpsc::TrySendError::Full(_)) => break,
                Err(std::sync::mpsc::TrySendError::Disconnected(_)) => return Err(()),
            }
        }
        Ok(())
    }

    fn send_texture(
        &mut self,
        pipe: &Connection,
        state: &Mutex<State>,
        project: Uuid,
        reference: ChannelReference,
    ) -> Result<(), ()> {
        let Some(declaration) = &self.declaration else {
            return Ok(());
        };
        let Ok(url) = reqwest::Url::parse(&declaration.snapshot.url) else {
            return Ok(());
        };
        let authorized = match &self.request.authored {
            WebSource::LocalHtml { .. } => {
                let host = format!("p{}.c{}.invalid", project.simple(), reference.channel.0.0.simple());
                url.scheme() == "https" && url.host_str() == Some(host.as_str()) && url.port().is_none()
            }
            WebSource::Url { url: authored } => {
                reqwest::Url::parse(authored).is_ok_and(|authored| authored.origin() == url.origin())
            }
        };
        if !authorized {
            return Ok(());
        }
        let texture = self
            .request
            .texture
            .filter(|_| self.visible && self.request.current())
            .and_then(|source| {
                let state = state.lock().unwrap();
                let (updated, frame) = state.textures.get(&source)?;
                (updated.elapsed() < Duration::from_millis(500)).then(|| frame.clone())
            });
        if self.sent_texture == texture {
            return Ok(());
        }
        let command = Command::SetTexture {
            page: self.id,
            document: declaration.snapshot.document,
            bgra: texture.as_deref().cloned(),
        };
        match pipe.send(command) {
            Ok(()) => self.sent_texture = texture,
            Err(std::sync::mpsc::TrySendError::Full(_)) => {}
            Err(std::sync::mpsc::TrySendError::Disconnected(_)) => return Err(()),
        }
        Ok(())
    }

    #[cfg(native_d3d11)]
    fn receive(
        &mut self,
        pipe: &Connection,
        device: Device,
        frames: &Frames,
        frame: golden_video::web::FrameOffer,
    ) -> Result<Option<Observation>, String> {
        if !self.accepts_frame(frame.revision, frame.descriptor.extent) {
            return Ok(None);
        }
        let stream = frames.receive(pipe, device, &mut self.publisher, frame)?;
        Ok(stream.map(|stream| Observation {
            source: self.request.source.clone(),
            stream,
        }))
    }

    #[cfg(portable_web)]
    fn receive(
        &mut self,
        device: Device,
        frame: transport::Frame,
        release: impl FnOnce() + Send + Sync + 'static,
    ) -> Result<Option<Observation>, String> {
        if !self.accepts_frame(frame.revision, transport::descriptor(&frame).extent) {
            release();
            return Ok(None);
        }
        let publisher = self
            .publisher
            .get_or_insert_with(|| Stream::new(self.request.extent, device.generation));
        // SAFETY: this verified helper owns each exported surface, has finished writing it, and
        // waits for the matching release on this connection before offering its storage again.
        unsafe { publisher.publish(frame, release) }.map_err(str::to_owned)?;
        Ok(Some(Observation {
            source: self.request.source.clone(),
            stream: publisher.clone(),
        }))
    }

    fn accepts_frame(&self, revision: u64, extent: Extent2D) -> bool {
        self.visible && revision == self.revision && extent == self.request.extent && self.request.current()
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        self.clear_publisher();
        self.request.binding.controls.set_declaration(None);
    }
}
