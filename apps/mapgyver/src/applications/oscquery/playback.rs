//! Receipt-settled OSC playback state shared by the Matrix and its host worker.
use super::Connection;
use crate::{
    applications::{
        demand::{DemandHold, DemandReason},
        protocol::ApplicationId,
    },
    matrix::{oscquery_actions::Definition, protocol::*},
    media::protocol::MediaId,
};
use golden_core::node::NodeUuid;
use golden_io::{RevisionGuard, RevisionSource, WorkerNotifier};
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use uuid::Uuid;

#[derive(Clone)]
pub(crate) struct Target {
    pub application: ApplicationId,
    pub connection: Connection,
    pub guard: RevisionGuard,
    pub automatic: bool,
}

pub(crate) struct Action {
    pub id: NodeUuid,
    pub target: Target,
    pub column: ColumnId,
    pub layer: Option<LayerId>,
    pub launch: Uuid,
    pub authored: RevisionGuard,
    pub topology: RevisionGuard,
    pub definition: Definition,
    pub inherited: bool,
}

#[derive(Clone)]
pub(crate) struct Recipient {
    pub target: Target,
    pub name: String,
    pub rank: usize,
    terminal_hold: Arc<AtomicBool>,
}

impl Recipient {
    pub(crate) fn new(target: Target, name: String, rank: usize) -> Self {
        Self {
            target,
            name,
            rank,
            terminal_hold: Arc::new(AtomicBool::new(false)),
        }
    }

    pub(super) fn retain_for_terminal(&self) {
        self.terminal_hold.store(true, Ordering::Release);
    }
}

pub(crate) struct ColumnLaunch {
    pub column: ColumnId,
    pub full_state: String,
    pub transition: TransitionDefinition,
    pub recipients: Vec<Recipient>,
}

pub(crate) struct Prepared {
    pub link: Link,
    pub column: Option<ColumnLaunch>,
    pub actions: Vec<Action>,
}

#[derive(Clone)]
pub(crate) struct Link {
    pub hub: Hub,
    pub matrix: MediaId,
    pub lifetime: RevisionGuard,
    pub demand_revision: Weak<RevisionSource>,
}

#[derive(Clone, Default)]
pub(crate) struct Hub(Arc<Mutex<Shared>>);

#[derive(Default)]
struct Shared {
    revision: u64,
    order: u64,
    matrices: HashMap<MediaId, Matrix>,
    warnings: HashMap<NodeUuid, Option<String>>,
    wake: Option<WorkerNotifier>,
}

struct Matrix {
    lifetime: RevisionGuard,
    demand_revision: Weak<RevisionSource>,
    actions: Vec<Arc<TrackedAction>>,
    column: Option<ColumnId>,
    transition: Option<Arc<Transition>>,
    terminal: bool,
}

pub(super) struct TrackedAction {
    pub action: Action,
    pub order: u64,
    active: AtomicBool,
}

impl TrackedAction {
    pub fn current(&self) -> bool {
        self.active.load(Ordering::Acquire)
            && self.action.target.guard.is_current()
            && self.action.authored.is_current()
            && self.action.topology.is_current()
    }
}

pub(super) struct Transition {
    pub order: u64,
    pub full_state: String,
    pub current: Vec<Recipient>,
    pub previous: Vec<Recipient>,
    pub retired: Vec<Recipient>,
    pub reload: bool,
    start: Instant,
    timing: TransitionDefinition,
    current_from: f32,
    previous_from: f32,
    active: AtomicBool,
}

impl Transition {
    pub fn current(&self) -> bool {
        self.active.load(Ordering::Acquire)
    }

    pub fn sample(&self, now: Instant) -> (f32, f32, bool) {
        let elapsed = now.saturating_duration_since(self.start);
        let duration = Duration::from_millis(self.timing.duration_ms.into());
        let progress = if elapsed >= duration {
            1.0
        } else {
            (elapsed.as_secs_f64() / duration.as_secs_f64()) as f32
        };
        let weight = match self.timing.curve {
            TransitionCurve::Linear => progress,
            TransitionCurve::Smooth => progress * progress * (3.0 - 2.0 * progress),
        };
        (
            self.current_from + (1.0 - self.current_from) * weight,
            self.previous_from * (1.0 - weight),
            elapsed < duration,
        )
    }

    pub fn terminal_deadline(&self) -> Instant {
        self.start + Duration::from_millis(u64::from(self.timing.duration_ms) + 1000)
    }
}

pub(super) struct MatrixView {
    pub id: MediaId,
    pub lifetime: RevisionGuard,
    pub actions: Vec<Arc<TrackedAction>>,
    pub transition: Option<Arc<Transition>>,
    pub terminal: bool,
}

impl Link {
    /// Called once after the normal Matrix edit receipt commits, including scoped stops.
    pub(crate) fn commit(
        &self,
        playback: &MatrixPlaybackSnapshot,
        column: Option<ColumnLaunch>,
        actions: Vec<Action>,
        now: Instant,
    ) {
        if !self.lifetime.is_current() {
            return;
        }
        let mut shared = self.hub.0.lock().expect("OSC playback lock poisoned");
        let mut matrix = shared
            .matrices
            .remove(&self.matrix)
            .filter(|matrix| matrix.lifetime.is_current())
            .unwrap_or_else(|| Matrix {
                lifetime: self.lifetime.clone(),
                demand_revision: self.demand_revision.clone(),
                actions: Vec::new(),
                column: None,
                transition: None,
                terminal: false,
            });
        let mut changed = false;
        matrix.actions.retain(|entry| {
            let action = &entry.action;
            let layer = action
                .layer
                .and_then(|layer| playback.layers.iter().find(|request| request.layer == layer));
            let active = match layer {
                Some(request) => request.column == Some(action.column) && request.launch_id == Some(action.launch),
                None => playback.desired_column == Some(action.column) && playback.launch_id == Some(action.launch),
            };
            if !active {
                entry.active.store(false, Ordering::Release);
                shared.warnings.insert(action.id, None);
                changed = true;
            }
            active
        });
        for action in actions {
            shared.order = shared.order.wrapping_add(1);
            shared.warnings.insert(action.id, None);
            matrix.actions.push(Arc::new(TrackedAction {
                action,
                order: shared.order,
                active: AtomicBool::new(true),
            }));
            changed = true;
        }
        if let Some(launch) = column {
            shared.order = shared.order.wrapping_add(1);
            matrix.launch(launch, now, shared.order);
            changed = true;
        } else if matrix.column.is_some() && playback.desired_column.is_none() {
            shared.order = shared.order.wrapping_add(1);
            matrix.stop(now, shared.order);
            changed = true;
        }
        if matrix.transition.is_some() || !matrix.actions.is_empty() {
            shared.matrices.insert(self.matrix, matrix);
        }
        if changed {
            shared.revision = shared.revision.wrapping_add(1);
        }
        let wake = changed.then(|| shared.wake.clone()).flatten();
        drop(shared);
        if let Some(wake) = wake {
            wake.notify();
        }
    }
}

impl Matrix {
    fn launch(&mut self, mut launch: ColumnLaunch, now: Instant, order: u64) {
        let old = self.transition.take();
        if let Some(old) = &old {
            old.active.store(false, Ordering::Release);
        }
        let (previous_current, previous_outgoing, loading) =
            old.as_ref().map_or((0.0, 0.0, false), |old| old.sample(now));
        let same = self.column == Some(launch.column);
        let reload = same && !loading;
        let old_current = old.as_ref().map_or_else(Vec::new, |old| old.current.clone());
        let old_previous = old.as_ref().map_or_else(Vec::new, |old| old.previous.clone());
        for recipient in &mut launch.recipients {
            let unfinished = old
                .iter()
                .filter(|_| !self.terminal)
                .flat_map(|previous| previous.previous.iter().chain(&previous.retired));
            if let Some(prior) = old_current.iter().chain(unfinished).find(|prior| {
                prior.target.application == recipient.target.application
                    && prior.target.connection == recipient.target.connection
                    && prior.target.guard.is_current()
            }) {
                recipient.terminal_hold = prior.terminal_hold.clone();
            }
        }
        let mut previous = if same { old_previous.clone() } else { old_current };
        if reload && self.terminal {
            // Keep the previous label for scopes still participating in the same state.
            // Completed outgoing scopes have already received their terminal update.
            previous.retain(|recipient| {
                launch
                    .recipients
                    .iter()
                    .any(|current| current.target.application == recipient.target.application)
            });
        }
        let mut retired = Vec::new();
        if !self.terminal
            && let Some(old) = &old
        {
            for recipient in old_previous.into_iter().chain(old.retired.iter().cloned()) {
                if !previous
                    .iter()
                    .chain(&launch.recipients)
                    .chain(&retired)
                    .any(|existing| existing.target.application == recipient.target.application)
                {
                    retired.push(recipient);
                }
            }
        }
        let timing = if reload {
            TransitionDefinition {
                duration_ms: 0,
                ..launch.transition
            }
        } else {
            launch.transition
        };
        self.column = Some(launch.column);
        self.terminal = false;
        self.transition = Some(Arc::new(Transition {
            order,
            full_state: launch.full_state,
            current: launch.recipients,
            previous,
            retired,
            reload,
            start: now,
            timing,
            current_from: if same { previous_current } else { 0.0 },
            previous_from: if same { previous_outgoing } else { previous_current },
            active: AtomicBool::new(true),
        }));
    }

    fn stop(&mut self, now: Instant, order: u64) {
        self.column = None;
        let Some(old) = self.transition.take() else { return };
        old.active.store(false, Ordering::Release);
        let retired = if self.terminal {
            Vec::new()
        } else {
            old.previous
                .iter()
                .chain(&old.retired)
                .filter(|recipient| {
                    !old.current
                        .iter()
                        .any(|current| current.target.application == recipient.target.application)
                })
                .cloned()
                .collect()
        };
        self.terminal = false;
        self.transition = Some(Arc::new(Transition {
            order,
            full_state: String::new(),
            current: Vec::new(),
            previous: old.current.clone(),
            retired,
            reload: false,
            start: now,
            timing: TransitionDefinition {
                duration_ms: 0,
                curve: TransitionCurve::Linear,
            },
            current_from: 0.0,
            previous_from: 0.0,
            active: AtomicBool::new(true),
        }));
    }
}

impl Hub {
    pub(crate) fn holds(&self, matrix: MediaId) -> Vec<DemandHold> {
        let shared = self.0.lock().expect("OSC playback lock poisoned");
        let Some(matrix) = shared
            .matrices
            .get(&matrix)
            .filter(|matrix| matrix.lifetime.is_current())
        else {
            return Vec::new();
        };
        let active = matrix
            .actions
            .iter()
            .filter(|action| action.current())
            .map(|action| DemandHold {
                application: action.action.target.application,
                reason: DemandReason::Preparation,
            });
        let outgoing = matrix
            .transition
            .iter()
            .filter(|_| !matrix.terminal)
            .flat_map(|state| {
                state.previous.iter().chain(&state.retired).filter(|recipient| {
                    recipient.terminal_hold.load(Ordering::Acquire)
                        && recipient.target.guard.is_current()
                        && !state
                            .current
                            .iter()
                            .any(|current| current.target.application == recipient.target.application)
                })
            })
            .map(|recipient| DemandHold {
                application: recipient.target.application,
                reason: DemandReason::Outgoing,
            });
        active.chain(outgoing).collect()
    }

    pub(super) fn snapshot(&self, known: u64, wake: &WorkerNotifier) -> Option<(u64, Vec<MatrixView>)> {
        let mut shared = self.0.lock().expect("OSC playback lock poisoned");
        shared.wake = Some(wake.clone());
        let original = shared.matrices.len();
        shared.matrices.retain(|_, matrix| matrix.lifetime.is_current());
        if original != shared.matrices.len() {
            shared.revision = shared.revision.wrapping_add(1);
        }
        (known != shared.revision).then(|| {
            (
                shared.revision,
                shared
                    .matrices
                    .iter()
                    .map(|(&id, matrix)| MatrixView {
                        id,
                        lifetime: matrix.lifetime.clone(),
                        actions: matrix.actions.clone(),
                        transition: matrix.transition.clone(),
                        terminal: matrix.terminal,
                    })
                    .collect(),
            )
        })
    }

    pub(super) fn finish(&self, id: MediaId, order: u64) {
        let mut shared = self.0.lock().expect("OSC playback lock poisoned");
        let Some(matrix) = shared.matrices.get_mut(&id).filter(|matrix| {
            !matrix.terminal
                && matrix
                    .transition
                    .as_ref()
                    .is_some_and(|transition| transition.order == order)
        }) else {
            return;
        };
        matrix.terminal = true;
        let revision = matrix.demand_revision.upgrade();
        if matrix.column.is_none() && matrix.actions.is_empty() {
            shared.matrices.remove(&id);
        }
        shared.revision = shared.revision.wrapping_add(1);
        drop(shared);
        if let Some(revision) = revision {
            revision.advance();
        }
    }

    pub(super) fn warn(&self, action: &TrackedAction, message: String) {
        let mut shared = self.0.lock().expect("OSC playback lock poisoned");
        if action.current() && (shared.warnings.len() < 8192 || shared.warnings.contains_key(&action.action.id)) {
            shared.warnings.insert(action.action.id, Some(message));
        }
    }

    pub(super) fn take_warnings(&self) -> HashMap<NodeUuid, Option<String>> {
        std::mem::take(&mut self.0.lock().expect("OSC playback lock poisoned").warnings)
    }
}
