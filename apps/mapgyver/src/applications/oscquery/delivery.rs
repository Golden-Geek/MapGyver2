//! Host-owned OSC output. Endpoint queries and TCP/UDP writes never run on the Matrix actor.
use super::{
    BuiltIns, Connection, StateFields,
    discovery::{Directory, Endpoint, Observation, ValueReply},
    playback::{Hub, MatrixView, Recipient, TrackedAction, Transition},
};
use crate::matrix::oscquery_actions::{Easing, Operation};
use golden_core::transport::oscquery::{Destination, Message, Parameter, Sender};
use golden_io::{RevisionGuard, WorkerNotifier};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    net::SocketAddr,
    sync::{Arc, mpsc::TryRecvError},
    time::{Duration, Instant},
};

const TICK: Duration = Duration::from_millis(25);
const POLL: Duration = Duration::from_millis(150);
const IDLE: Duration = Duration::from_secs(1);

#[derive(Default)]
pub(super) struct Delivery {
    revision: u64,
    matrices: Vec<MatrixView>,
    output: Output,
}

impl Delivery {
    pub fn tick(
        &mut self,
        hub: &Hub,
        directory: &Directory,
        project: &RevisionGuard,
        wake: &WorkerNotifier,
        now: Instant,
    ) -> Duration {
        if let Some((revision, matrices)) = hub.snapshot(self.revision, wake) {
            self.revision = revision;
            self.matrices = matrices;
        }
        let delay = if self.matrices.is_empty() && !self.output.baselines.values().any(|entry| entry.dirty) {
            IDLE
        } else {
            self.output.tick(&self.matrices, hub, directory, project, now)
        };
        for write in directory.take_writes(wake) {
            let (_, observation) = directory.observe(Some(&write.connection), false);
            if let Observation::Ready(endpoint) = observation
                && let Some(parameter) = endpoint.catalog.parameter(&write.path)
                && parameter.type_tag.as_deref() == Some(write.tags.as_str())
                && let Some(values) = super::graph::arguments(&write.tags, &write.value)
                && let Ok(message) = parameter.message(&values)
            {
                let destination = endpoint.host.destination;
                self.output.jobs.remove(&Key {
                    destination,
                    path: write.path,
                });
                let _ = self.output.send(destination, &message, || {
                    project.is_current() && write.guard.is_current()
                });
            }
        }
        directory.publish_action_warnings(hub);
        delay
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct Key {
    destination: Destination,
    path: String,
}

#[derive(Default)]
struct Output {
    senders: HashMap<Destination, Sender>,
    connect_retry: HashMap<Destination, Instant>,
    delivered: HashSet<u64>,
    writes: HashMap<Key, Arc<TrackedAction>>,
    baselines: HashMap<Key, Baseline>,
    jobs: HashMap<Key, Job>,
    states: HashMap<Destination, SentState>,
    reloaded: HashSet<(Destination, u64)>,
}

struct Baseline {
    connection: Connection,
    query: SocketAddr,
    guard: RevisionGuard,
    lifetime: RevisionGuard,
    tags: String,
    values: Option<Vec<Value>>,
    pending: Option<ValueReply>,
    dirty: bool,
    expires: Option<Instant>,
}

impl Baseline {
    fn current(&self) -> bool {
        self.guard.is_current() && self.lifetime.is_current()
    }

    fn ready(&mut self, parameter: &Parameter) -> bool {
        if let Some(pending) = &self.pending {
            match pending.try_recv() {
                Err(TryRecvError::Empty) => return false,
                Ok(Ok(values)) if parameter.message(&values).is_ok() => self.values = Some(values),
                _ => {}
            }
            self.pending = None;
        }
        true
    }
}

struct SentState {
    frame: Frame,
    catalog: Arc<golden_core::transport::oscquery::Catalog>,
}

#[derive(Clone, PartialEq)]
struct Frame {
    current: String,
    full: String,
    previous: String,
    incoming: f32,
    outgoing: f32,
    loading: bool,
}

impl Frame {
    fn fields(&self) -> StateFields<'_> {
        StateFields {
            current: &self.current,
            full: &self.full,
            previous: &self.previous,
            current_weight: self.incoming,
            previous_weight: self.outgoing,
            loading: self.loading,
        }
    }
}

struct Candidate<'a> {
    owner: &'a MatrixView,
    transition: &'a Transition,
    recipient: &'a Recipient,
    endpoint: &'a Endpoint,
    has_current_scope: bool,
    frame: Frame,
}

impl Candidate<'_> {
    fn priority(&self) -> (usize, bool, std::cmp::Reverse<u64>) {
        (
            self.recipient.rank,
            !self.has_current_scope,
            std::cmp::Reverse(self.transition.order),
        )
    }

    fn current(&self) -> bool {
        self.owner.lifetime.is_current() && self.transition.current() && self.recipient.target.guard.is_current()
    }
}

impl Output {
    fn tick(
        &mut self,
        matrices: &[MatrixView],
        hub: &Hub,
        directory: &Directory,
        project: &RevisionGuard,
        now: Instant,
    ) -> Duration {
        if !project.is_current() {
            return IDLE;
        }
        let mut endpoints = HashMap::new();
        let mut actions = Vec::new();
        for matrix in matrices.iter().filter(|matrix| matrix.lifetime.is_current()) {
            for action in matrix.actions.iter().filter(|action| action.current()) {
                actions.push((action, &matrix.lifetime));
                endpoint(&mut endpoints, directory, &action.action.target.connection);
            }
            if let Some(transition) = &matrix.transition {
                let exiting = (!matrix.terminal)
                    .then_some(transition)
                    .into_iter()
                    .flat_map(|transition| transition.previous.iter().chain(&transition.retired));
                for target in transition
                    .current
                    .iter()
                    .chain(exiting)
                    .filter(|recipient| recipient.target.guard.is_current())
                {
                    endpoint(&mut endpoints, directory, &target.target.connection);
                }
            }
        }
        self.baselines.retain(|_, entry| entry.current());
        for entry in self.baselines.values().filter(|entry| entry.dirty) {
            endpoint(&mut endpoints, directory, &entry.connection);
        }
        let mut candidates: HashMap<Destination, Candidate<'_>> = HashMap::new();
        let mut loading = false;
        let mut settled = Vec::new();
        for matrix in matrices.iter().filter(|matrix| matrix.lifetime.is_current()) {
            let Some(transition) = matrix.transition.as_deref().filter(|transition| transition.current()) else {
                continue;
            };
            let (incoming, outgoing, transitioning) = transition.sample(now);
            loading |= transitioning && !matrix.terminal;
            if !transitioning && !matrix.terminal {
                settled.push((matrix.id, transition.order));
            }
            let offers = transition.current.iter().map(|recipient| {
                let previous = transition
                    .previous
                    .iter()
                    .find(|previous| previous.target.application == recipient.target.application);
                (
                    recipient,
                    Some(recipient.name.as_str()),
                    previous.map(|previous| previous.name.as_str()),
                    incoming,
                    previous.map_or(0.0, |_| outgoing),
                    transitioning,
                )
            });
            let outgoing_offers = transition
                .previous
                .iter()
                .filter(|previous| {
                    !transition
                        .current
                        .iter()
                        .any(|recipient| recipient.target.application == previous.target.application)
                })
                .map(|recipient| {
                    (
                        recipient,
                        None,
                        Some(recipient.name.as_str()),
                        0.0,
                        outgoing,
                        transitioning,
                    )
                });
            let retired_offers = transition
                .retired
                .iter()
                .map(|recipient| (recipient, None, Some(recipient.name.as_str()), 0.0, 0.0, false));
            for (recipient, current, previous, incoming, outgoing, loading) in offers.chain(
                (!matrix.terminal)
                    .then(|| outgoing_offers.chain(retired_offers))
                    .into_iter()
                    .flatten(),
            ) {
                let Some(endpoint) = endpoints.get(&recipient.target.connection).and_then(Option::as_ref) else {
                    continue;
                };
                if !recipient.target.guard.is_current() {
                    continue;
                }
                let frame = Frame {
                    current: current.unwrap_or_default().to_owned(),
                    full: transition.full_state.clone(),
                    previous: previous.unwrap_or_default().to_owned(),
                    incoming,
                    outgoing,
                    loading,
                };
                let candidate = Candidate {
                    owner: matrix,
                    transition,
                    recipient,
                    endpoint,
                    has_current_scope: current.is_some(),
                    frame,
                };
                let destination = endpoint.host.destination;
                if candidates
                    .get(&destination)
                    .is_none_or(|other| candidate.priority() < other.priority())
                {
                    candidates.insert(destination, candidate);
                }
            }
        }
        let known_destinations: HashSet<_> = endpoints
            .values()
            .filter_map(|endpoint| endpoint.as_ref())
            .map(|endpoint| endpoint.host.destination)
            .collect();
        self.senders
            .retain(|destination, _| known_destinations.contains(destination));
        self.connect_retry
            .retain(|destination, _| known_destinations.contains(destination));
        self.reloaded.retain(|(_, order)| {
            matrices.iter().any(|matrix| {
                matrix
                    .transition
                    .as_ref()
                    .is_some_and(|transition| transition.order == *order && transition.reload)
            })
        });
        self.states
            .retain(|destination, _| candidates.contains_key(destination));
        let mut terminal_failures = HashSet::new();
        for (&destination, candidate) in &candidates {
            if !self.send_state(destination, candidate, project) {
                terminal_failures.insert(candidate.owner.id);
            }
        }
        actions.sort_unstable_by_key(|(action, _)| action.order);
        let orders: HashSet<_> = actions.iter().map(|(action, _)| action.order).collect();
        self.delivered.retain(|order| orders.contains(order));
        let waiting_paths: HashSet<_> = actions
            .iter()
            .filter(|(action, _)| {
                !self.delivered.contains(&action.order)
                    && endpoints
                        .get(&action.action.target.connection)
                        .is_none_or(Option::is_none)
            })
            .map(|(action, _)| (&action.action.target.connection, action.action.definition.path.as_str()))
            .collect();
        // An independent Layer may temporarily override a still-active Column action.
        // When that Layer leaves, the remaining winner must regain the destination.
        let winners: HashMap<_, _> = actions
            .iter()
            .filter(|(action, _)| !matches!(action.action.definition.operation, Operation::Trigger))
            .filter_map(|(action, _)| {
                let endpoint = endpoints.get(&action.action.target.connection)?.as_ref()?;
                Some((
                    Key {
                        destination: endpoint.host.destination,
                        path: action.action.definition.path.clone(),
                    },
                    action.order,
                ))
            })
            .collect();
        self.writes.retain(|key, last| {
            winners.contains_key(key) || waiting_paths.contains(&(&last.action.target.connection, key.path.as_str()))
        });
        for (key, &winner) in &winners {
            if self
                .writes
                .get(key)
                .is_some_and(|last| last.order > winner && !orders.contains(&last.order))
            {
                self.writes.remove(key);
                self.delivered.remove(&winner);
            }
        }
        for (key, mut entry) in std::mem::take(&mut self.baselines) {
            if winners.contains_key(&key) || waiting_paths.contains(&(&entry.connection, key.path.as_str())) {
                entry.expires = None;
            } else if entry.dirty {
                self.jobs.remove(&key);
                let expiry = *entry.expires.get_or_insert(now + Duration::from_secs(2));
                if let Some(message) = endpoints
                    .get(&entry.connection)
                    .and_then(Option::as_ref)
                    .filter(|endpoint| endpoint.query == entry.query && endpoint.host.destination == key.destination)
                    .and_then(|endpoint| endpoint.catalog.parameter(&key.path))
                    .filter(|parameter| parameter.type_tag.as_deref() == Some(&entry.tags))
                    .and_then(|parameter| parameter.message(entry.values.as_ref()?).ok())
                    && self
                        .send(key.destination, &message, || project.is_current() && entry.current())
                        .is_ok()
                {
                    entry.dirty = false;
                }
                if entry.dirty && now >= expiry {
                    continue;
                }
            } else if entry.values.is_none() {
                // A launch cancelled before the initial read never touched the receiver.
                continue;
            }
            self.baselines.insert(key, entry);
        }
        for (action, lifetime) in actions {
            if self.delivered.contains(&action.order) {
                continue;
            }
            let Some(endpoint) = endpoints.get(&action.action.target.connection).and_then(Option::as_ref) else {
                continue;
            };
            if !project.is_current() || !lifetime.is_current() || !action.current() {
                continue;
            }
            if self.connect(endpoint.host.destination).is_err() {
                continue;
            }
            let automatic = action.action.target.automatic || candidates.contains_key(&endpoint.host.destination);
            match self.start(action, lifetime, endpoint, automatic, directory, project, now) {
                Ok(false) => {}
                Ok(true) => {
                    self.delivered.insert(action.order);
                }
                Err(error) => {
                    self.delivered.insert(action.order);
                    hub.warn(action, error);
                }
            }
        }
        let jobs = std::mem::take(&mut self.jobs);
        for (key, mut job) in jobs {
            let endpoint = endpoints
                .get(&job.action.action.target.connection)
                .and_then(Option::as_ref);
            let Some(endpoint) = endpoint.filter(|endpoint| {
                project.is_current()
                    && job.current()
                    && endpoint.query == job.query
                    && endpoint.host.destination == key.destination
            }) else {
                continue;
            };
            let Some(parameter) = endpoint.catalog.parameter(&key.path).filter(|parameter| {
                parameter.supports_write()
                    && parameter.is_numeric()
                    && parameter.type_tag.as_deref() == Some(&job.action.action.definition.type_tag)
            }) else {
                hub.warn(&job.action, "The animated OSC parameter is no longer compatible".into());
                continue;
            };
            match job.sample(parameter, now) {
                Ok(Sample::Waiting) => {
                    self.jobs.insert(key, job);
                }
                Ok(Sample::Value(values, done)) => {
                    let result = parameter
                        .message(&values)
                        .map_err(|error| format!("Animation sample: {error}"))
                        .and_then(|message| {
                            self.send(key.destination, &message, || project.is_current() && job.current())
                        });
                    match result {
                        Ok(()) if !done => {
                            self.jobs.insert(key, job);
                        }
                        Err(error) => hub.warn(&job.action, error),
                        _ => {}
                    }
                }
                Err(error) => hub.warn(&job.action, error),
            }
        }
        for (matrix, order) in settled {
            if !terminal_failures.contains(&matrix)
                || matrices.iter().any(|view| {
                    view.id == matrix
                        && view
                            .transition
                            .as_ref()
                            .is_some_and(|transition| transition.terminal_deadline() <= now)
                })
            {
                hub.finish(matrix, order);
            }
        }

        if loading || !self.jobs.is_empty() || self.baselines.values().any(|entry| entry.pending.is_some()) {
            TICK
        } else {
            POLL
        }
    }

    fn send_state(&mut self, destination: Destination, candidate: &Candidate<'_>, project: &RevisionGuard) -> bool {
        let previous = self
            .states
            .get(&destination)
            .filter(|last| Arc::ptr_eq(&last.catalog, &candidate.endpoint.catalog))
            .map(|last| last.frame.clone());
        let builtin = BuiltIns::detect(&candidate.endpoint.catalog);
        let valid = || project.is_current() && candidate.current();
        if candidate.has_current_scope && builtin.has_state_fields() && valid() {
            // Arm retention before the send's last lifetime check. A switch racing
            // this write either retains the receiver or invalidates the write.
            candidate.recipient.retain_for_terminal();
        }
        for packet in builtin.changes(candidate.frame.fields(), previous.as_ref().map(Frame::fields)) {
            let sent = packet
                .map_err(|error| error.to_string())
                .and_then(|packet| self.send(destination, &packet, valid));
            if sent.is_err() {
                return false;
            }
        }
        self.states.insert(
            destination,
            SentState {
                frame: candidate.frame.clone(),
                catalog: candidate.endpoint.catalog.clone(),
            },
        );
        if candidate.transition.reload
            && candidate.has_current_scope
            && !self.reloaded.contains(&(destination, candidate.transition.order))
            && let Some(Ok(message)) = builtin.reload()
        {
            if !valid() || self.connect(destination).is_err() {
                return false;
            }
            self.reloaded.insert((destination, candidate.transition.order));
            if self.send(destination, &message, valid).is_err() {
                return false;
            }
        }
        true
    }

    #[allow(clippy::too_many_arguments)]
    fn start(
        &mut self,
        action: &Arc<TrackedAction>,
        lifetime: &RevisionGuard,
        endpoint: &Endpoint,
        automatic: bool,
        directory: &Directory,
        project: &RevisionGuard,
        now: Instant,
    ) -> Result<bool, String> {
        let path = action.action.definition.path.as_str();
        if automatic && BuiltIns::detect(&endpoint.catalog).reserves(path) {
            return Err("This OSC parameter is controlled by automatic Matrix state".into());
        }
        let parameter = endpoint
            .catalog
            .parameter(path)
            .ok_or("The saved OSC parameter is missing")?;
        if parameter.type_tag.as_deref() != Some(&action.action.definition.type_tag) || !parameter.supports_write() {
            return Err("The saved OSC parameter type or access has changed".into());
        }
        let destination = endpoint.host.destination;
        let key = Key {
            destination,
            path: path.to_owned(),
        };
        let valid = || project.is_current() && lifetime.is_current() && action.current();
        if !valid() {
            return Ok(true);
        }
        let operation = &action.action.definition.operation;
        if matches!(operation, Operation::Trigger) {
            let message = parameter.message(&[]).map_err(|error| error.to_string())?;
            return self.send(destination, &message, valid).map(|_| true);
        }
        if self.writes.get(&key).is_some_and(|winner| winner.order > action.order) {
            return Ok(true);
        }
        if action.action.inherited
            && self.writes.get(&key).is_some_and(|winner| {
                winner.action.id == action.action.id && winner.action.definition == action.action.definition
            })
        {
            if let Some(job) = self.jobs.get_mut(&key) {
                job.action = action.clone();
                job.lifetime = lifetime.clone();
            }
            self.writes.insert(key, action.clone());
            return Ok(true);
        }
        if self
            .baselines
            .get(&key)
            .is_some_and(|entry| entry.query != endpoint.query || entry.tags != action.action.definition.type_tag)
        {
            self.baselines.remove(&key);
        }
        if parameter.readable && !self.baselines.contains_key(&key) {
            if self.baselines.len() >= 4096 {
                self.baselines.retain(|_, entry| entry.dirty || entry.pending.is_some());
            }
            if self.baselines.len() >= 4096 {
                return Err("OSCQuery initial value capacity reached".into());
            }
            let values = parameter
                .value
                .clone()
                .filter(|values| parameter.message(values).is_ok());
            let pending = if values.is_none() {
                Some(directory.value(endpoint.query, path.to_owned())?)
            } else {
                None
            };
            self.baselines.insert(
                key.clone(),
                Baseline {
                    connection: action.action.target.connection.clone(),
                    query: endpoint.query,
                    guard: action.action.target.guard.clone(),
                    lifetime: lifetime.clone(),
                    tags: action.action.definition.type_tag.clone(),
                    values,
                    pending,
                    dirty: false,
                    expires: None,
                },
            );
        }
        if let Some(baseline) = self.baselines.get_mut(&key) {
            if !baseline.ready(parameter) {
                return Ok(false);
            }
            baseline.dirty |= baseline.values.is_some();
        }
        if action.action.inherited
            && let Operation::Animate { values, .. } = operation
        {
            let message = parameter.message(values).map_err(|error| error.to_string())?;
            self.jobs.remove(&key);
            self.writes.insert(key, action.clone());
            return self.send(destination, &message, valid).map(|_| true);
        }
        match operation {
            Operation::Set { values } => {
                let message = parameter.message(values).map_err(|error| error.to_string())?;
                self.jobs.remove(&key);
                self.writes.insert(key, action.clone());
                self.send(destination, &message, valid).map(|_| true)
            }
            Operation::Animate {
                values,
                duration_ms,
                easing,
            } => {
                if !parameter.is_numeric() {
                    return Err("The OSC parameter is not continuously numeric".into());
                }
                parameter
                    .message(values)
                    .map_err(|error| format!("Animation end: {error}"))?;
                let running = self.jobs.remove(&key).and_then(|job| job.value(now));
                self.writes.insert(key.clone(), action.clone());
                let state = if let Some(from) = running {
                    JobState::Running {
                        from: animation_origin(parameter, from)?,
                        start: now,
                    }
                } else {
                    JobState::Waiting(directory.value(endpoint.query, path.to_owned())?)
                };
                self.jobs.insert(
                    key,
                    Job {
                        action: action.clone(),
                        lifetime: lifetime.clone(),
                        query: endpoint.query,
                        to: values.clone(),
                        duration: Duration::from_millis(u64::from(*duration_ms)),
                        easing: *easing,
                        state,
                    },
                );
                Ok(true)
            }
            Operation::Trigger => unreachable!(),
        }
    }

    fn send(&mut self, destination: Destination, message: &Message, valid: impl Fn() -> bool) -> Result<(), String> {
        if !valid() {
            return Ok(());
        }
        self.connect(destination)?;
        if !valid() {
            return Ok(());
        }
        let result = self.senders.get_mut(&destination).unwrap().send(message);
        if result.is_err() {
            self.senders.remove(&destination);
        }
        result.map_err(|error| error.to_string())
    }

    fn connect(&mut self, destination: Destination) -> Result<(), String> {
        let std::collections::hash_map::Entry::Vacant(entry) = self.senders.entry(destination) else {
            return Ok(());
        };
        let now = Instant::now();
        if self.connect_retry.get(&destination).is_some_and(|retry| *retry > now) {
            return Err("Waiting for the OSC destination".into());
        }
        match Sender::connect(destination) {
            Ok(sender) => {
                entry.insert(sender);
                self.connect_retry.remove(&destination);
                Ok(())
            }
            Err(error) => {
                self.connect_retry
                    .insert(destination, Instant::now() + Duration::from_millis(500));
                Err(error.to_string())
            }
        }
    }
}

fn endpoint(endpoints: &mut HashMap<Connection, Option<Endpoint>>, directory: &Directory, connection: &Connection) {
    if !endpoints.contains_key(connection) {
        let (_, result) = directory.observe(Some(connection), false);
        endpoints.insert(
            connection.clone(),
            match result {
                Observation::Ready(endpoint) => Some(endpoint),
                _ => None,
            },
        );
    }
}

struct Job {
    action: Arc<TrackedAction>,
    lifetime: RevisionGuard,
    query: SocketAddr,
    to: Vec<Value>,
    duration: Duration,
    easing: Easing,
    state: JobState,
}

enum JobState {
    Waiting(ValueReply),
    Running { from: Vec<Value>, start: Instant },
}

enum Sample {
    Waiting,
    Value(Vec<Value>, bool),
}

impl Job {
    fn current(&self) -> bool {
        self.lifetime.is_current() && self.action.current()
    }

    fn sample(&mut self, parameter: &Parameter, now: Instant) -> Result<Sample, String> {
        if let JobState::Waiting(reply) = &self.state {
            match reply.try_recv() {
                Ok(Ok(values)) if values.len() == self.to.len() && values.iter().all(Value::is_number) => {
                    self.state = JobState::Running {
                        from: animation_origin(parameter, values)?,
                        start: now,
                    };
                }
                Ok(Err(error)) => return Err(format!("Cannot read the animation start value: {error}")),
                Err(TryRecvError::Empty) => return Ok(Sample::Waiting),
                _ => return Err("Cannot read the animation start value for this OSC parameter".into()),
            }
        }
        let JobState::Running { start, .. } = &self.state else {
            unreachable!()
        };
        let values = self
            .value(now)
            .ok_or("The remote animation start has incompatible numeric arguments")?;
        Ok(Sample::Value(
            values,
            now.saturating_duration_since(*start) >= self.duration,
        ))
    }

    fn value(&self, now: Instant) -> Option<Vec<Value>> {
        let JobState::Running { from, start } = &self.state else {
            return None;
        };
        let elapsed = now.saturating_duration_since(*start);
        if elapsed >= self.duration {
            return Some(self.to.clone());
        }
        let progress = elapsed.as_secs_f64() / self.duration.as_secs_f64();
        let weight = match self.easing {
            Easing::Linear => progress,
            Easing::EaseIn => progress * progress,
            Easing::EaseOut => 1.0 - (1.0 - progress) * (1.0 - progress),
            Easing::EaseInOut if progress < 0.5 => 2.0 * progress * progress,
            Easing::EaseInOut => 1.0 - 2.0 * (1.0 - progress) * (1.0 - progress),
        };
        from.iter()
            .zip(&self.to)
            .zip(self.action.action.definition.type_tag.bytes())
            .map(|((from, to), tag)| {
                if b"ih".contains(&tag) {
                    let from = i128::from(from.as_i64()?);
                    let to = i128::from(to.as_i64()?);
                    let offset = ((to - from) as f64 * weight).round() as i128;
                    return Some(json!(
                        i64::try_from((from + offset).clamp(from.min(to), from.max(to))).ok()?
                    ));
                }
                let from = from.as_f64()?;
                let to = to.as_f64()?;
                Some(json!(
                    (from * (1.0 - weight) + to * weight).clamp(from.min(to), from.max(to))
                ))
            })
            .collect()
    }
}

fn animation_origin(parameter: &Parameter, mut values: Vec<Value>) -> Result<Vec<Value>, String> {
    let tags = parameter.type_tag.as_deref().unwrap_or_default();
    for (index, (tag, value)) in tags.bytes().zip(&mut values).enumerate() {
        let Some(Some(range)) = parameter.ranges.get(index) else {
            continue;
        };
        if matches!(tag, b'i' | b'h') {
            let Some(mut number) = value.as_i64() else {
                continue;
            };
            let bound = |value: &Value, round: fn(f64) -> f64| {
                value
                    .as_i64()
                    .or_else(|| value.as_f64().map(|value| round(value) as i64))
            };
            if let Some(min) = range.min.as_ref().and_then(|value| bound(value, f64::ceil)) {
                number = number.max(min);
            }
            if let Some(max) = range.max.as_ref().and_then(|value| bound(value, f64::floor)) {
                number = number.min(max);
            }
            *value = json!(number);
        } else if let Some(mut number) = value.as_f64() {
            if let Some(min) = range.min.as_ref().and_then(Value::as_f64) {
                number = number.max(min);
            }
            if let Some(max) = range.max.as_ref().and_then(Value::as_f64) {
                number = number.min(max);
            }
            *value = json!(number);
        }
    }
    parameter
        .message(&values)
        .map_err(|error| format!("Animation start: {error}"))?;
    Ok(values)
}
