use super::{Advertisement, Connection, Unresolved, feedback, graph};
use crate::app::{AppEngine, AppNode};
use golden_core::{
    application::ProductionRuntime,
    edit::Edit,
    engine::NodeWaker,
    node::NodeId,
    parameter::ParamValue,
    process_ctx::ProcessCtx,
    transport::oscquery::{Catalog, Client, HostInfo, Service, ServiceBrowser},
};
use golden_io::{BoundedWorker, RetirementPool, RevisionGuard, WorkerLimits, WorkerNotifier};
use std::{
    collections::{HashMap, VecDeque},
    io,
    net::SocketAddr,
    num::NonZeroUsize,
    sync::{Arc, Mutex, OnceLock, mpsc},
    time::{Duration, Instant},
};

const INTEREST: Duration = Duration::from_secs(10);
const POLL: Duration = Duration::from_millis(250);
const IDLE: Duration = Duration::from_secs(1);
const HEARTBEAT: Duration = Duration::from_secs(2);
const MAX_CONNECTIONS: usize = 256;

#[derive(Clone)]
pub(super) struct Endpoint {
    pub query: SocketAddr,
    pub host: HostInfo,
    pub catalog: Arc<Catalog>,
    pub app_parameters: Arc<[String]>,
}

#[derive(Clone, Default)]
pub(super) enum Observation {
    #[default]
    Waiting,
    Ambiguous,
    Error(String),
    Ready(Endpoint),
}

#[derive(Clone)]
pub(super) struct Discovered {
    pub service: Service,
    pub name: Option<String>,
}

#[derive(Default)]
struct Shared {
    configuration_revision: u64,
    entries: HashMap<Connection, Interest>,
    services: Arc<[Discovered]>,
    wake: Option<WorkerNotifier>,
    browse_until: Option<Instant>,
    values: VecDeque<ValueRequest>,
    writer: Option<WorkerNotifier>,
    writes: VecDeque<Write>,
    graph_waker: Option<NodeWaker>,
    graph: HashMap<golden_core::node::NodeId, graph::Update>,
    feedback: HashMap<NodeId, feedback::Update>,
    target_menus: HashMap<NodeId, Edit>,
    action_warnings: HashMap<golden_core::node::NodeUuid, Option<String>>,
}

pub(super) struct Write {
    pub connection: Connection,
    pub guard: RevisionGuard,
    pub path: String,
    pub tags: String,
    pub value: ParamValue,
}

pub(super) type ValueReply = mpsc::Receiver<Result<Vec<serde_json::Value>, String>>;

struct ValueRequest {
    address: SocketAddr,
    path: String,
    send: mpsc::SyncSender<Result<Vec<serde_json::Value>, String>>,
}

struct Interest {
    last_seen: Instant,
    next_attempt: Instant,
    revision: uuid::Uuid,
    full_refresh: bool,
    observation: Observation,
}

#[derive(Default, Clone)]
pub(crate) struct Directory(Arc<Mutex<Shared>>);

impl Directory {
    /// Also records edits to controls that had no App file when last captured.
    pub(crate) fn configuration_changed(&self) {
        let mut state = self.0.lock().expect("OSCQuery directory lock poisoned");
        state.configuration_revision = state.configuration_revision.wrapping_add(1);
        let wake = state.wake.clone();
        drop(state);
        if let Some(wake) = wake {
            wake.notify();
        }
    }

    fn configuration_revision(&self) -> u64 {
        self.0
            .lock()
            .expect("OSCQuery directory lock poisoned")
            .configuration_revision
    }

    pub(crate) fn refresh(&self, connection: &Connection) {
        self.observe(Some(connection), true);
    }

    pub(crate) fn register_graph(&self, ctx: &ProcessCtx) -> Result<(), String> {
        self.0.lock().expect("OSCQuery directory lock poisoned").graph_waker =
            Some(ctx.node_waker().map_err(|error| error.to_string())?);
        Ok(())
    }

    fn publish_graph(&self, updates: Vec<graph::Update>, target_menus: Vec<(NodeId, Edit)>) {
        if updates.is_empty() && target_menus.is_empty() {
            return;
        }
        let mut state = self.0.lock().expect("OSCQuery directory lock poisoned");
        state.target_menus.extend(target_menus);
        for mut update in updates {
            let node = update.control();
            if let Some(previous) = state.graph.remove(&node) {
                update.keep_pending_catalog(previous);
            }
            state.graph.insert(node, update);
        }
        let waker = state.graph_waker.clone();
        drop(state);
        if let Some(waker) = waker {
            let _ = waker.wake();
        }
    }

    fn publish_feedback(&self, updates: HashMap<NodeId, feedback::Update>) {
        if updates.is_empty() {
            return;
        }
        let mut state = self.0.lock().expect("OSCQuery directory lock poisoned");
        // One latest sample per projected parameter and one wake for the whole batch.
        if state.feedback.len() + updates.len() > 4096 {
            state.feedback.clear();
        }
        state.feedback.extend(updates.into_iter().take(4096));
        let waker = state.graph_waker.clone();
        drop(state);
        if let Some(waker) = waker {
            let _ = waker.wake();
        }
    }

    pub(crate) fn apply_graph(&self, ctx: &mut ProcessCtx, source: golden_core::node::NodeId) {
        if ctx.tree_snapshot().is_none() {
            let state = self.0.lock().expect("OSCQuery directory lock poisoned");
            if (!state.graph.is_empty()
                || !state.feedback.is_empty()
                || !state.target_menus.is_empty()
                || !state.action_warnings.is_empty())
                && let Some(waker) = &state.graph_waker
            {
                let _ = waker.wake();
            }
            return;
        }
        let mut state = self.0.lock().expect("OSCQuery directory lock poisoned");
        let updates = std::mem::take(&mut state.graph);
        let feedback = std::mem::take(&mut state.feedback);
        let target_menus = std::mem::take(&mut state.target_menus);
        let warnings = std::mem::take(&mut state.action_warnings);
        drop(state);
        for update in updates.into_values() {
            update.apply(ctx, source);
        }
        for update in feedback.into_values() {
            update.apply(ctx, source);
        }
        for edit in target_menus.into_values() {
            ctx.edits.push(edit);
        }
        for (id, warning) in warnings {
            let Some(node) = ctx.tree_snapshot().and_then(|tree| tree.node_id_by_uuid(id)) else {
                continue;
            };
            if let Some(message) = warning {
                ctx.set_node_warning_with(node, Some("parameter-control"), &message, None);
            } else {
                ctx.clear_node_warning(node, Some("parameter-control"));
            }
        }
    }

    pub(crate) fn graph_needs_snapshot(&self) -> bool {
        let state = self.0.lock().expect("OSCQuery directory lock poisoned");
        !state.graph.is_empty()
            || !state.feedback.is_empty()
            || !state.target_menus.is_empty()
            || !state.action_warnings.is_empty()
    }

    pub(super) fn publish_action_warnings(&self, hub: &super::playback::Hub) {
        let updates = hub.take_warnings();
        if updates.is_empty() {
            return;
        }
        let mut state = self.0.lock().expect("OSCQuery directory lock poisoned");
        state.action_warnings.extend(updates);
        let waker = state.graph_waker.clone();
        drop(state);
        if let Some(waker) = waker {
            let _ = waker.wake();
        }
    }

    pub(crate) fn write(
        &self,
        connection: Connection,
        guard: RevisionGuard,
        path: &str,
        tags: &str,
        value: ParamValue,
    ) {
        let mut state = self.0.lock().expect("OSCQuery directory lock poisoned");
        if state.writes.len() == MAX_CONNECTIONS {
            state.writes.pop_front();
        }
        state.writes.push_back(Write {
            connection,
            guard,
            path: path.into(),
            tags: tags.into(),
            value,
        });
        let writer = state.writer.clone();
        drop(state);
        if let Some(writer) = writer {
            writer.notify();
        }
    }

    pub(super) fn take_writes(&self, wake: &WorkerNotifier) -> VecDeque<Write> {
        let mut state = self.0.lock().expect("OSCQuery directory lock poisoned");
        state.writer = Some(wake.clone());
        std::mem::take(&mut state.writes)
    }

    pub(super) fn value(&self, address: SocketAddr, path: String) -> Result<ValueReply, String> {
        let mut shared = self.0.lock().expect("OSCQuery directory lock poisoned");
        if shared.values.len() >= MAX_CONNECTIONS {
            return Err("OSCQuery value request capacity reached".into());
        }
        let (send, receive) = mpsc::sync_channel(1);
        shared.values.push_back(ValueRequest { address, path, send });
        let wake = shared.wake.clone();
        drop(shared);
        if let Some(wake) = wake {
            wake.notify();
        }
        Ok(receive)
    }
    pub(super) fn observe(&self, connection: Option<&Connection>, refresh: bool) -> (Arc<[Discovered]>, Observation) {
        let now = Instant::now();
        let mut shared = self.0.lock().expect("OSCQuery directory lock poisoned");
        let mut wake = shared.browse_until.is_none_or(|until| until <= now);
        shared.browse_until = Some(now + INTEREST);
        let observation = if let Some(connection) = connection {
            if shared.entries.len() >= MAX_CONNECTIONS && !shared.entries.contains_key(connection) {
                prune(&mut shared, now);
            }
            if shared.entries.len() >= MAX_CONNECTIONS && !shared.entries.contains_key(connection) {
                Observation::Error("OSCQuery connection capacity reached".into())
            } else {
                let entry = shared.entries.entry(connection.clone()).or_insert_with(|| {
                    wake = true;
                    Interest {
                        last_seen: now,
                        next_attempt: now,
                        revision: uuid::Uuid::new_v4(),
                        full_refresh: true,
                        observation: Observation::Waiting,
                    }
                });
                entry.last_seen = now;
                if refresh {
                    entry.full_refresh = true;
                    entry.revision = uuid::Uuid::new_v4();
                    entry.next_attempt = now;
                    wake = true;
                }
                entry.observation.clone()
            }
        } else {
            Observation::Waiting
        };
        let services = shared.services.clone();
        let notifier = wake.then(|| shared.wake.clone()).flatten();
        drop(shared);
        if let Some(notifier) = notifier {
            notifier.notify();
        }
        (services, observation)
    }

    fn browsing(&self, now: Instant) -> bool {
        let mut shared = self.0.lock().expect("OSCQuery directory lock poisoned");
        prune(&mut shared, now);
        shared.browse_until.is_some_and(|until| until > now) || !shared.entries.is_empty() || !shared.values.is_empty()
    }

    fn next(&self, now: Instant) -> Option<Request> {
        let mut shared = self.0.lock().expect("OSCQuery directory lock poisoned");
        let (connection, entry) = shared
            .entries
            .iter_mut()
            .filter(|(_, entry)| entry.next_attempt <= now)
            .min_by_key(|(_, entry)| entry.next_attempt)?;
        entry.next_attempt = now + HEARTBEAT;
        Some(Request {
            connection: connection.clone(),
            revision: entry.revision,
            previous: match &entry.observation {
                Observation::Ready(endpoint) if !entry.full_refresh => Some(endpoint.clone()),
                _ => None,
            },
        })
    }

    fn publish(&self, request: Request, observation: Observation, guard: &RevisionGuard) {
        let mut shared = self.0.lock().expect("OSCQuery directory lock poisoned");
        if guard.is_current()
            && let Some(entry) = shared.entries.get_mut(&request.connection)
            && entry.revision == request.revision
        {
            entry.full_refresh = false;
            entry.observation = observation;
        }
    }
}

fn prune(shared: &mut Shared, now: Instant) {
    shared
        .entries
        .retain(|_, entry| now.duration_since(entry.last_seen) < INTEREST);
}

struct Request {
    connection: Connection,
    revision: uuid::Uuid,
    previous: Option<Endpoint>,
}

struct Project {
    id: uuid::Uuid,
    guard: RevisionGuard,
    directory: Directory,
    playback: super::playback::Hub,
    applications: crate::applications::runtime::RuntimeView,
}

impl Project {
    fn capture(engine: &AppEngine) -> Result<Self, String> {
        let manager = crate::media::authoring::manager(engine)?;
        let Some(AppNode::MediaManager(manager)) = engine.nodes.get(manager) else {
            return Err("Media manager is missing".into());
        };
        Ok(Self {
            id: manager.instance,
            guard: manager.project_guard(),
            directory: manager.oscquery.clone(),
            playback: manager.osc_playback.clone(),
            applications: manager.applications.clone(),
        })
    }
}

type SharedRoutes = Arc<Mutex<Option<(uuid::Uuid, Arc<feedback::Routes>)>>>;

pub(crate) fn start(
    runtime: ProductionRuntime<AppNode>,
) -> io::Result<(BoundedWorker<(), ()>, BoundedWorker<(), ()>, BoundedWorker<(), ()>)> {
    let delivery = start_delivery(runtime.clone())?;
    let routes: SharedRoutes = Default::default();
    let graph = start_graph(runtime.clone(), routes.clone())?;
    static POOL: OnceLock<RetirementPool> = OnceLock::new();
    let discovery = BoundedWorker::spawn(
        "mapgyver-oscquery-discovery",
        POOL.get_or_init(|| RetirementPool::new(NonZeroUsize::MIN)),
        WorkerLimits {
            command_items: 1,
            command_weight: 1,
            event_items: 1,
            event_weight: 1,
        },
        move |worker| {
            let mut project: Option<Project> = None;
            let mut network = None;
            let wake = worker.wake_notifier();
            let empty = Arc::new(feedback::Routes::new());
            while !worker.cancellation().is_cancelled() {
                let checkpoint = worker.wake_checkpoint();
                if project.as_ref().is_none_or(|project| !project.guard.is_current()) {
                    network = None;
                    project = runtime.capture_app(Project::capture).ok().and_then(Result::ok);
                    if let Some(project) = &project {
                        project
                            .directory
                            .0
                            .lock()
                            .expect("OSCQuery directory lock poisoned")
                            .wake = Some(wake.clone());
                    }
                }
                let now = Instant::now();
                let mut delay = IDLE;
                if let Some(project) = &project
                    && project.directory.browsing(now)
                {
                    match network.as_mut() {
                        Some(network) => {
                            let routes = routes
                                .lock()
                                .unwrap()
                                .as_ref()
                                .filter(|(id, _)| *id == project.id)
                                .map(|(_, routes)| routes.clone())
                                .unwrap_or_else(|| empty.clone());
                            network_tick(network, project, &routes, now);
                            delay = POLL;
                        }
                        None => match Network::new(now) {
                            Ok(client) => {
                                network = Some(client);
                                delay = Duration::ZERO;
                            }
                            Err(error) => {
                                if let Some(request) = project.directory.next(now) {
                                    project.directory.publish(
                                        request,
                                        Observation::Error(error.to_string()),
                                        &project.guard,
                                    );
                                }
                            }
                        },
                    }
                }
                worker.wait_until(checkpoint, Instant::now() + delay);
            }
        },
    )
    .map_err(io::Error::other)?;
    Ok((discovery, delivery, graph))
}

/// Sample committed playback and publish Parameter feedback independently of blocking
/// OSCQuery probes. An unavailable or slow server must never hide Launching or Quitting.
fn start_graph(runtime: ProductionRuntime<AppNode>, routes: SharedRoutes) -> io::Result<BoundedWorker<(), ()>> {
    static POOL: OnceLock<RetirementPool> = OnceLock::new();
    BoundedWorker::spawn(
        "mapgyver-oscquery-graph",
        POOL.get_or_init(|| RetirementPool::new(NonZeroUsize::MIN)),
        WorkerLimits {
            command_items: 1,
            command_weight: 1,
            event_items: 1,
            event_weight: 1,
        },
        move |worker| {
            let mut project: Option<Project> = None;
            let mut bindings = Vec::<graph::Binding>::new();
            let mut action_ids: Arc<[NodeId]> = Arc::default();
            let mut membership = None;
            let mut configuration = None;
            while !worker.cancellation().is_cancelled() {
                let checkpoint = worker.wake_checkpoint();
                if project.as_ref().is_none_or(|project| !project.guard.is_current()) {
                    membership = None;
                    configuration = None;
                    bindings.clear();
                    action_ids = Arc::default();
                    *routes.lock().unwrap() = None;
                    project = runtime.capture_app(Project::capture).ok().and_then(Result::ok);
                }
                if let Some(project) = &project {
                    let directory = project.directory.clone();
                    let current_configuration = directory.configuration_revision();
                    let recapture = configuration != Some(current_configuration)
                        || bindings.iter().any(|binding| !binding.guard.is_current());
                    let previous_actions = action_ids.clone();
                    let candidates = bindings
                        .iter()
                        .filter_map(|binding| binding.feedback_candidate(&directory))
                        .collect();
                    let mut target_menus = Vec::new();
                    if let Ok((revision, captured, actions, menus, feedback)) = runtime.capture_app(move |engine| {
                        let revision = engine.nodes.membership_revision();
                        let changed = membership != Some(revision);
                        let actions = if changed {
                            engine
                                .nodes
                                .iter()
                                .filter_map(|(id, node)| matches!(node, AppNode::OscQueryAction(_)).then_some(id))
                                .collect::<Vec<_>>()
                                .into()
                        } else {
                            previous_actions
                        };
                        let menus = crate::matrix::oscquery_actions::target_menu_updates(engine, &actions);
                        let captured = (recapture || changed).then(|| graph::Binding::capture(engine, &directory));
                        let candidates = captured.as_ref().map_or(candidates, |bindings| {
                            bindings
                                .iter()
                                .filter_map(|binding| binding.feedback_candidate(&directory))
                                .collect()
                        });
                        let feedback = feedback::capture(engine, candidates, &actions);
                        (revision, captured, actions, menus, feedback)
                    }) {
                        membership = Some(revision);
                        configuration = Some(current_configuration);
                        action_ids = actions;
                        target_menus = menus;
                        *routes.lock().unwrap() = Some((project.id, Arc::new(feedback)));
                        if let Some(captured) = captured {
                            graph::Binding::replace(&mut bindings, captured);
                        }
                    }
                    let now = Instant::now();
                    let processes = project.applications.control_processes(now);
                    project.directory.publish_graph(
                        bindings
                            .iter_mut()
                            .filter_map(|binding| binding.update(&project.directory, &processes, now))
                            .collect(),
                        target_menus,
                    );
                }
                worker.wait_until(checkpoint, Instant::now() + POLL);
            }
        },
    )
    .map_err(io::Error::other)
}

fn start_delivery(runtime: ProductionRuntime<AppNode>) -> io::Result<BoundedWorker<(), ()>> {
    static POOL: OnceLock<RetirementPool> = OnceLock::new();
    BoundedWorker::spawn(
        "mapgyver-oscquery-delivery",
        POOL.get_or_init(|| RetirementPool::new(NonZeroUsize::MIN)),
        WorkerLimits {
            command_items: 1,
            command_weight: 1,
            event_items: 1,
            event_weight: 1,
        },
        move |worker| {
            let mut project: Option<Project> = None;
            let mut delivery = super::delivery::Delivery::default();
            let wake = worker.wake_notifier();
            while !worker.cancellation().is_cancelled() {
                let checkpoint = worker.wake_checkpoint();
                if project.as_ref().is_none_or(|project| !project.guard.is_current()) {
                    delivery = super::delivery::Delivery::default();
                    project = runtime.capture_app(Project::capture).ok().and_then(Result::ok);
                }
                let delay = project.as_ref().map_or(IDLE, |project| {
                    delivery.tick(
                        &project.playback,
                        &project.directory,
                        &project.guard,
                        &wake,
                        Instant::now(),
                    )
                });
                worker.wait_until(checkpoint, Instant::now() + delay);
            }
        },
    )
    .map_err(io::Error::other)
}

struct Network {
    http: Client,
    browser: Option<ServiceBrowser>,
    next_browser: Instant,
    services: Vec<Discovered>,
    attempted: HashMap<String, Instant>,
    streams: feedback::Streams,
}

impl Network {
    fn new(now: Instant) -> io::Result<Self> {
        Ok(Self {
            http: Client::new()?,
            browser: None,
            next_browser: now,
            services: Vec::new(),
            attempted: HashMap::new(),
            streams: feedback::Streams::default(),
        })
    }

    fn browse(&mut self, now: Instant) {
        if self.browser.is_none() && now >= self.next_browser {
            self.browser = ServiceBrowser::start().ok();
            self.next_browser = now + HEARTBEAT;
        }
        let Some(browser) = &mut self.browser else { return };
        let previous: HashMap<_, _> = self
            .services
            .drain(..)
            .map(|entry| (entry.service.id.clone(), entry))
            .collect();
        self.services.extend(browser.refresh().map(|service| {
            let current = previous
                .get(&service.id)
                .filter(|previous| previous.service == *service);
            if current.is_none() {
                self.attempted.remove(&service.id);
            }
            Discovered {
                service: service.clone(),
                name: current.and_then(|entry| entry.name.clone()),
            }
        }));
        self.attempted
            .retain(|id, _| self.services.iter().any(|entry| &entry.service.id == id));
    }

    fn probe(&mut self, now: Instant) {
        let Some(entry) = self
            .services
            .iter_mut()
            .filter(|entry| self.attempted.get(&entry.service.id).is_none_or(|at| *at <= now))
            .min_by_key(|entry| (self.attempted.get(&entry.service.id).copied(), !entry.service.local))
        else {
            return;
        };
        self.attempted.insert(entry.service.id.clone(), now + INTEREST);
        if let Some(&address) = entry.service.addresses.first()
            && let Ok(host) = self.http.host_info(address)
        {
            entry.name = host.name;
        }
    }

    fn connect(&self, request: &Request) -> Observation {
        let services = self
            .services
            .iter()
            .map(|entry| Advertisement {
                service: &entry.service,
                name: entry.name.as_deref(),
            })
            .collect::<Vec<_>>();
        let addresses = match request.connection.addresses(&services) {
            Ok(addresses) => addresses,
            Err(Unresolved::Waiting) => return Observation::Waiting,
            Err(Unresolved::Ambiguous) => return Observation::Ambiguous,
        };
        let mut failure = None;
        for query in addresses.into_iter().take(4) {
            match self.read_endpoint(query, request.previous.as_ref()) {
                Ok(endpoint) => return Observation::Ready(endpoint),
                Err(error) => failure = Some(error.to_string()),
            }
        }
        failure.map_or(Observation::Waiting, Observation::Error)
    }

    fn read_endpoint(&self, query: SocketAddr, previous: Option<&Endpoint>) -> io::Result<Endpoint> {
        let host = self.http.host_info(query)?;
        let (catalog, app_parameters) =
            match previous.filter(|previous| previous.host == host && previous.query == query) {
                Some(previous) => (previous.catalog.clone(), previous.app_parameters.clone()),
                None => {
                    let catalog = Arc::new(self.http.catalog(query)?);
                    let parameters = catalog
                        .parameters()
                        .filter(|param| {
                            param.readable
                                && !param.is_trigger()
                                && param.path().rsplit_once('/').is_some_and(|(parent, _)| {
                                    parent
                                        .split('/')
                                        .any(|segment| segment.eq_ignore_ascii_case("AppControl"))
                                })
                        })
                        .take(256)
                        .map(|param| param.path().to_owned())
                        .collect();
                    (catalog, parameters)
                }
            };
        Ok(Endpoint {
            query,
            host,
            catalog,
            app_parameters,
        })
    }
}

fn network_tick(network: &mut Network, project: &Project, routes: &feedback::Routes, now: Instant) {
    network.browse(now);
    if let Some(request) = project.directory.next(now) {
        let observation = network.connect(&request);
        project.directory.publish(request, observation, &project.guard);
    }
    if project.guard.is_current() {
        project.directory.publish_feedback(network.streams.poll(routes, now));
        let request = project
            .directory
            .0
            .lock()
            .expect("OSCQuery directory lock poisoned")
            .values
            .pop_front();
        if let Some(request) = request {
            let result = network
                .http
                .value(request.address, &request.path)
                .or_else(|_| {
                    network.http.catalog(request.address).and_then(|catalog| {
                        catalog
                            .parameter(&request.path)
                            .and_then(|parameter| parameter.value.clone())
                            .ok_or_else(|| io::Error::other("Remote parameter has no readable value"))
                    })
                })
                .map_err(|error| error.to_string());
            let _ = request.send.send(result);
        }
        network.probe(now);
        let mut shared = project.directory.0.lock().expect("OSCQuery directory lock poisoned");
        if project.guard.is_current() {
            shared.services = Arc::from(network.services.clone());
        }
    }
}
