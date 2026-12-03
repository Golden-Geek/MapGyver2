//! MapGyver's selective projection of streamed OSCQuery feedback into the Golden graph.
use crate::app::AppEngine;
use golden_core::{
    node::{NodeId, NodeUuid},
    parameter::{ParamValue, ParameterEventBehaviour},
    process_ctx::ProcessCtx,
    transport::oscquery::{Catalog, Listener},
};
use golden_io::RevisionGuard;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    io,
    net::SocketAddr,
    sync::Arc,
    time::{Duration, Instant},
};

const MAX_SOCKETS: usize = 64;
const MAX_PATHS: usize = 256;
const CONNECT_TIMEOUT: Duration = Duration::from_millis(200);
const RETRY: Duration = Duration::from_secs(2);

pub(super) struct Candidate {
    pub address: SocketAddr,
    pub control: NodeId,
    pub root: NodeId,
    pub guard: RevisionGuard,
    pub catalog: Arc<Catalog>,
    pub app_parameters: Arc<[String]>,
}

pub(super) struct Route {
    node: NodeId,
    uuid: NodeUuid,
    guard: RevisionGuard,
    catalog: Arc<Catalog>,
}

pub(super) type Routes = BTreeMap<SocketAddr, BTreeMap<String, Vec<Route>>>;

pub(super) fn capture(engine: &AppEngine, candidates: Vec<Candidate>, actions: &[NodeId]) -> Routes {
    if candidates.is_empty() {
        return Routes::new();
    }
    let actions = crate::matrix::oscquery_actions::feedback_paths(engine, actions);
    let mut routes = Routes::new();
    for candidate in candidates {
        if routes.len() == MAX_SOCKETS && !routes.contains_key(&candidate.address) {
            continue;
        }
        let paths = routes.entry(candidate.address).or_default();
        let selected = actions.get(&candidate.control).into_iter().flatten();
        for path in candidate.app_parameters.iter().chain(selected) {
            if paths.len() == MAX_PATHS && !paths.contains_key(path) {
                continue;
            }
            let Some(remote) = candidate
                .catalog
                .parameter(path)
                .filter(|remote| remote.readable && !remote.is_trigger())
            else {
                continue;
            };
            let Some((node, uuid)) = super::graph::projected_parameter(engine, candidate.root, remote) else {
                continue;
            };
            let targets = paths.entry(path.clone()).or_default();
            if !targets.iter().any(|target: &Route| target.node == node) {
                targets.push(Route {
                    node,
                    uuid,
                    guard: candidate.guard.clone(),
                    catalog: candidate.catalog.clone(),
                });
            }
        }
    }
    routes.retain(|_, paths| !paths.is_empty());
    routes
}

pub(super) struct Update {
    pub node: NodeId,
    uuid: NodeUuid,
    guard: RevisionGuard,
    value: ParamValue,
}

impl Update {
    pub(super) fn apply(self, ctx: &mut ProcessCtx, source: NodeId) {
        if !self.guard.is_current() {
            return;
        }
        let Some(node) = ctx.tree_snapshot().and_then(|tree| tree.node(self.node)) else {
            return;
        };
        if node.uuid == self.uuid
            && let Some(previous) = &node.param_value
            && std::mem::discriminant(previous) == std::mem::discriminant(&self.value)
            && let Some(value) = node
                .param_constraints
                .as_ref()
                .and_then(|constraints| constraints.normalize(self.value).ok())
            && *previous != value
        {
            // Media Manager attribution distinguishes inbound feedback from user writes.
            ctx.set_param_from(source, self.node, value, ParameterEventBehaviour::Coalesce);
        }
    }
}

#[derive(Default)]
pub(super) struct Streams {
    active: BTreeMap<SocketAddr, Stream>,
}

struct Stream {
    listener: Option<Listener>,
    retry: Instant,
    subscribed: BTreeSet<String>,
    latest: HashMap<String, Latest>,
}

struct Latest {
    values: Vec<serde_json::Value>,
    published: HashMap<NodeId, RevisionGuard>,
}

impl Streams {
    pub(super) fn poll(&mut self, routes: &Routes, now: Instant) -> HashMap<NodeId, Update> {
        self.active.retain(|address, _| routes.contains_key(address));
        let mut connect = true;
        let mut updates = HashMap::new();
        for (address, paths) in routes {
            let stream = self.active.entry(*address).or_insert_with(|| Stream {
                listener: None,
                retry: now,
                subscribed: BTreeSet::new(),
                latest: HashMap::new(),
            });
            if stream.listener.is_none() && now >= stream.retry && connect {
                connect = false;
                stream.listener = Listener::connect(*address, CONNECT_TIMEOUT).ok();
                stream.retry = now + RETRY;
            }
            if stream.listener.is_some() && stream.receive(paths, &mut updates).is_err() {
                stream.listener = None;
                stream.subscribed.clear();
                stream.latest.clear();
                stream.retry = now + RETRY;
            }
        }
        updates
    }
}

impl Stream {
    fn receive(
        &mut self,
        paths: &BTreeMap<String, Vec<Route>>,
        updates: &mut HashMap<NodeId, Update>,
    ) -> io::Result<()> {
        let Some(listener) = self.listener.as_mut() else {
            return Ok(());
        };
        for path in self.subscribed.iter().filter(|path| !paths.contains_key(*path)) {
            listener.ignore(path)?;
        }
        self.subscribed.retain(|path| paths.contains_key(path));
        self.latest.retain(|path, _| paths.contains_key(path));
        for path in paths.keys() {
            if self.subscribed.insert(path.clone()) {
                listener.listen(path)?;
            }
        }
        for sample in listener.poll()? {
            if paths.contains_key(&sample.path)
                && self
                    .latest
                    .get(&sample.path)
                    .is_none_or(|last| last.values != sample.values)
            {
                self.latest.insert(
                    sample.path,
                    Latest {
                        values: sample.values,
                        published: HashMap::new(),
                    },
                );
            }
        }
        // A shared stream may acquire another Column while the server's value is unchanged.
        // Replay the latest sample to that new projection without resubscribing upstream.
        for (path, sample) in &mut self.latest {
            let targets = &paths[path];
            sample
                .published
                .retain(|node, guard| guard.is_current() && targets.iter().any(|target| target.node == *node));
            for target in targets.iter().filter(|target| target.guard.is_current()) {
                if sample.published.contains_key(&target.node) {
                    continue;
                }
                let Some(value) = target
                    .catalog
                    .parameter(path)
                    .and_then(|remote| super::graph::feedback_value(remote, &sample.values))
                else {
                    continue;
                };
                sample.published.insert(target.node, target.guard.clone());
                updates.insert(
                    target.node,
                    Update {
                        node: target.node,
                        uuid: target.uuid,
                        guard: target.guard.clone(),
                        value,
                    },
                );
            }
        }
        Ok(())
    }
}
