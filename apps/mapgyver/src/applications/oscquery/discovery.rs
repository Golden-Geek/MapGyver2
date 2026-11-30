use super::{Advertisement, Connection, Unresolved};
use crate::app::{AppEngine, AppNode};
use golden_core::{
    application::ProductionRuntime,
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
    entries: HashMap<Connection, Interest>,
    services: Arc<[Discovered]>,
    wake: Option<WorkerNotifier>,
    browse_until: Option<Instant>,
    values: VecDeque<ValueRequest>,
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
    guard: RevisionGuard,
    directory: Directory,
    playback: super::playback::Hub,
}

impl Project {
    fn capture(engine: &AppEngine) -> Result<Self, String> {
        let manager = crate::media::authoring::manager(engine)?;
        let Some(AppNode::MediaManager(manager)) = engine.nodes.get(manager) else {
            return Err("Media manager is missing".into());
        };
        Ok(Self {
            guard: manager.project_guard(),
            directory: manager.oscquery.clone(),
            playback: manager.osc_playback.clone(),
        })
    }
}

pub(crate) fn start(runtime: ProductionRuntime<AppNode>) -> io::Result<(BoundedWorker<(), ()>, BoundedWorker<(), ()>)> {
    let delivery = start_delivery(runtime.clone())?;
    static POOL: OnceLock<RetirementPool> = OnceLock::new();
    BoundedWorker::spawn(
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
                            network_tick(network, project, now);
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
    .map(|discovery| (discovery, delivery))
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
}

impl Network {
    fn new(now: Instant) -> io::Result<Self> {
        Ok(Self {
            http: Client::new()?,
            browser: None,
            next_browser: now,
            services: Vec::new(),
            attempted: HashMap::new(),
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
        let catalog = match previous.filter(|previous| previous.host == host && previous.query == query) {
            Some(previous) => previous.catalog.clone(),
            None => Arc::new(self.http.catalog(query)?),
        };
        Ok(Endpoint { query, host, catalog })
    }
}

fn network_tick(network: &mut Network, project: &Project, now: Instant) {
    network.browse(now);
    if let Some(request) = project.directory.next(now) {
        let observation = network.connect(&request);
        project.directory.publish(request, observation, &project.guard);
    }
    if project.guard.is_current() {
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
