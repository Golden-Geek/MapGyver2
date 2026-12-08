//! Deferred navigation and Cell advances share the Matrix deadline and actor transaction.
use super::*;
use crate::{
    matrix::view::navigation::{self, Step},
    media::video::VideoControl,
};
use golden_core::{
    node::{NodeId, NodeUuid},
    process_ctx::ProcessCtx,
    script::ScriptAppOperationRequest,
};
use golden_io::{RevisionSubscription, WorkerNotifier};
use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

#[derive(Clone, Copy)]
pub(in crate::matrix) enum AutoNext {
    Disabled,
    Time(Duration),
    MediaEnd { include_transition: bool },
}

impl AutoNext {
    pub(in crate::matrix) const MODES: &[&str] = &["None", "End of Media", "Specific Time"];

    pub(in crate::matrix) fn from_parameters(mode: &str, time_ms: f64, include_transition: bool) -> Self {
        match mode {
            "Specific Time" => Duration::try_from_secs_f64(time_ms / 1000.0).map_or(Self::Disabled, Self::Time),
            "End of Media" => Self::MediaEnd { include_transition },
            _ => Self::Disabled,
        }
    }

    pub(in crate::matrix) fn validate_time(time_ms: f64) -> Result<(), String> {
        if !(1.0..=4294967295.0).contains(&time_ms) {
            return Err("Auto Next time must be in 1..4294967295 ms".into());
        }
        Ok(())
    }
}

#[derive(Default)]
pub(super) struct Runtime {
    launched: HashMap<uuid::Uuid, Instant>,
    fired: HashSet<(LayerId, uuid::Uuid)>,
    subscriptions: Vec<RevisionSubscription>,
    request: Option<uuid::Uuid>,
    pub(super) deadline: Option<Instant>,
}

enum Scheduled {
    Step(Step),
    Cell(LayerId, ColumnId),
}

impl Runtime {
    pub(super) fn track_launches(&mut self, ids: &HashSet<uuid::Uuid>, now: Instant) {
        self.launched.retain(|id, _| ids.contains(id));
        self.fired.retain(|(_, id)| ids.contains(id));
        for &id in ids {
            self.launched.entry(id).or_insert(now);
        }
        if ids.is_empty() {
            self.disarm();
        }
    }

    pub(super) fn disarm(&mut self) {
        self.deadline = None;
        self.subscriptions.clear();
    }
}

impl Control {
    pub(super) fn wake_auto_next(&self) {
        self.auto_next_dirty.store(true, Ordering::Release);
        if let Some(waker) = self.auto_next_waker.get() {
            let _ = waker.wake();
        }
    }
}

impl PlaybackControl {
    pub(crate) fn request_scheduled_navigation(&self, ctx: &mut ProcessCtx, source: NodeId, root: NodeUuid) {
        let mut state = self.0.state.lock().expect("Matrix playback lock poisoned");
        if !state.video_enabled || state.auto_next.launched.is_empty() || state.auto_next.request.is_some() {
            return;
        }
        if !self.0.auto_next_dirty.load(Ordering::Acquire)
            && state.auto_next.deadline.is_none_or(|at| at > Instant::now())
        {
            return;
        }
        state.auto_next.deadline = None;
        state.schedule_video_deadline();
        if state.video_request.is_some() || self.0.video_dirty.load(Ordering::Acquire) {
            // Route reconciliation will wake us with the committed Video uses.
            return;
        }
        let token = uuid::Uuid::new_v4();
        let request = ScriptAppOperationRequest::reserve(
            &format!("matrix-navigation:{token}"),
            super::super::controls::NAMESPACE,
            "scheduled-navigation",
        )
        .and_then(|reservation| {
            reservation
                .finish(serde_json::json!([root, token]))
                .map_err(|error| error.to_string())
        });
        match request {
            Ok(request) => {
                state.auto_next.request = Some(token);
                ctx.enqueue_app_operation(source, Arc::downgrade(&state.video_owner), request);
            }
            Err(error) => {
                self.0.auto_next_dirty.store(false, Ordering::Release);
                ctx.set_node_warning_with(source, Some("scheduled-navigation"), error, None);
            }
        }
    }

    pub(crate) fn scheduled_navigation_result(&self, ctx: &mut ProcessCtx, source: NodeId, event: &CustomEvent) {
        if event.topic != golden_core::script::APP_OPERATION_RESULT_TOPIC || event.origin != Some(source) {
            return;
        }
        let reply = &event.payload["args"][0];
        let Some(token) = reply["request_id"]
            .as_str()
            .and_then(|id| id.strip_prefix("matrix-navigation:"))
            .and_then(|id| id.parse().ok())
        else {
            return;
        };
        let mut state = self.0.state.lock().expect("Matrix playback lock poisoned");
        if state.auto_next.request == Some(token) {
            state.auto_next.request = None;
        }
        if reply["status"] == "rejected" {
            ctx.set_node_warning_with(
                source,
                Some("scheduled-navigation"),
                reply["message"]
                    .as_str()
                    .unwrap_or("Scheduled Matrix navigation failed"),
                None,
            );
        } else {
            ctx.clear_node_warning(source, Some("scheduled-navigation"));
        }
    }

    fn select_advance(&self, engine: &AppEngine, media: MediaId) -> Result<Option<Scheduled>, String> {
        let snapshot = self.snapshot();
        let config = super::super::configuration::index(engine, media, self)?;
        let view = (!config.auto_next.is_empty())
            .then(|| super::super::view::index(engine, media))
            .transpose()?;
        let mut state = self.0.state.lock().expect("Matrix playback lock poisoned");
        state.auto_next.disarm();
        if state.video_request.is_some() || self.0.video_dirty.load(Ordering::Acquire) {
            return Ok(None);
        }
        if !state.video_enabled || state.auto_next.launched.is_empty() {
            return Ok(None);
        }
        let notifier = {
            let weak = Arc::downgrade(&self.0);
            WorkerNotifier::new(move || {
                if let Some(control) = weak.upgrade() {
                    control.wake_auto_next();
                }
            })
        };
        let now = Instant::now();
        let mut subscriptions = Vec::new();
        let mut samples = HashMap::new();
        let mut observe = |video: &Arc<VideoControl>| {
            let sample = match samples.entry(Arc::as_ptr(video)) {
                std::collections::hash_map::Entry::Occupied(entry) => *entry.get(),
                std::collections::hash_map::Entry::Vacant(entry) => {
                    let revisions = video.revisions();
                    subscriptions.push(revisions.guard_at(revisions.current()).subscribe(notifier.clone()));
                    *entry.insert(video.sample()?)
                }
            };
            Ok(sample)
        };
        let (step, waiting_deadline) = {
            let State {
                videos,
                navigation_waits,
                ..
            } = &mut *state;
            navigation_waits.poll(videos, now, &mut observe)?
        };
        self.0
            .auto_next_interested
            .store(view.is_some() || !state.navigation_waits.is_empty(), Ordering::Release);
        if let Some(step) = step {
            state.auto_next.subscriptions = subscriptions;
            return Ok(Some(Scheduled::Step(step)));
        }
        let Some(view) = view else {
            state.auto_next.subscriptions = subscriptions;
            state.auto_next.deadline = waiting_deadline;
            state.schedule_video_deadline();
            return Ok(None);
        };
        let overrides: HashMap<_, _> = snapshot.layers.iter().map(|request| (request.layer, request)).collect();
        let mut live = HashSet::new();
        let mut next = None;
        for (&layer, policy) in &config.auto_next {
            let (column, launch) = overrides
                .get(&layer)
                .map_or((snapshot.desired_column, snapshot.launch_id), |row| {
                    (row.column, row.launch_id)
                });
            let (Some(column), Some(launch)) = (column, launch) else {
                continue;
            };
            let Some(settings) = policy.cells.get(&column).copied().or(policy.default) else {
                continue;
            };
            let looping = policy.default.is_some();
            let media_column = config.media_column(layer, column);
            if matches!(settings, AutoNext::Disabled)
                || (looping && media_column.is_none() && !config.playable.contains(&(layer, column)))
            {
                continue;
            }
            if !navigation::column_enabled(engine, &view, column)
                || !config
                    .cell_nodes
                    .get(&(layer, column))
                    .or_else(|| media_column.and_then(|origin| config.cell_nodes.get(&(layer, origin))))
                    .and_then(|id| engine.nodes.get(*id))
                    .is_some_and(|cell| crate::media::routing_enabled(engine, cell))
            {
                continue;
            }
            live.insert((layer, launch));
            if state.auto_next.fired.contains(&(layer, launch)) {
                continue;
            }
            let Some(target) = navigation::layer_cell_target(
                engine,
                &view,
                &config,
                layer,
                Some(column),
                MatrixNavigationDirection::Next,
                looping,
            ) else {
                continue;
            };
            let deadline = match settings {
                AutoNext::Disabled => None,
                AutoNext::Time(delay) => state
                    .auto_next
                    .launched
                    .get(&launch)
                    .and_then(|start| start.checked_add(delay)),
                AutoNext::MediaEnd { include_transition } => {
                    let Some(video) = state.videos.active_source(layer, launch, column).cloned() else {
                        continue;
                    };
                    let lead = if include_transition {
                        Duration::from_millis(config.transition_for(layer, Some(target)).duration_ms.into())
                    } else {
                        Duration::ZERO
                    };
                    observe(&video)?
                        .finite_end_delay()
                        .and_then(|remaining| now.checked_add(remaining.saturating_sub(lead)))
                }
            };
            if let Some(at) = deadline {
                // Stable order for deadlines shared by a Matrix-wide launch.
                let candidate = (at, layer.0.0, target.0.0, launch);
                next = Some(next.map_or(candidate, |previous| candidate.min(previous)));
            }
        }
        state.auto_next.subscriptions = subscriptions;
        state.auto_next.fired.retain(|identity| live.contains(identity));
        let Some((at, layer, column, launch)) = next else {
            state.auto_next.deadline = waiting_deadline;
            state.schedule_video_deadline();
            return Ok(None);
        };
        if at > now {
            state.auto_next.deadline = Some(waiting_deadline.map_or(at, |wait| wait.min(at)));
            state.schedule_video_deadline();
            return Ok(None);
        }
        let layer = LayerId(NodeUuid(layer));
        state.auto_next.fired.insert((layer, launch));
        Ok(Some(Scheduled::Cell(layer, ColumnId(NodeUuid(column)))))
    }
}

pub(in crate::matrix) fn apply(
    engine: &mut AppEngine,
    payload: serde_json::Value,
) -> Result<serde_json::Value, String> {
    let (root, token): (NodeUuid, uuid::Uuid) = serde_json::from_value(payload).map_err(|error| error.to_string())?;
    let id = engine.node_id_by_uuid(root).ok_or("Matrix Final is missing")?;
    let Some(AppNode::MediaChannel(channel)) = engine.nodes.get(id) else {
        return Err("not a Matrix Final channel".into());
    };
    let control = channel.matrix_playback().ok_or("not a Matrix Final channel")?.clone();
    let media = crate::media::channels::owner(engine, channel.as_ref())
        .and_then(|parent| engine.nodes.get(parent))
        .map(|owner| MediaId(owner.node_data().meta.uuid))
        .ok_or("Matrix owner is missing")?;
    {
        let mut state = control.0.state.lock().expect("Matrix playback lock poisoned");
        if state.auto_next.request != Some(token) {
            return Err("Scheduled Matrix navigation requires an unconsumed live request".into());
        }
        state.auto_next.request = None;
        control.0.auto_next_dirty.store(false, Ordering::Release);
    }
    if let Some(scheduled) = control.select_advance(engine, media)? {
        // Reconsider other Layers after this transaction commits or rejects.
        control.0.wake_auto_next();
        match scheduled {
            Scheduled::Cell(layer, column) => {
                super::launch_cell(engine, media, layer, column, LaunchMode::Configured)?;
            }
            Scheduled::Step(step) => {
                let snapshot = control.snapshot();
                if navigation::target(engine, media, &control, &snapshot, step.scope, step.direction)?
                    == Some(step.target)
                {
                    navigation::launch_step(engine, media, step)?;
                }
            }
        }
    }
    Ok(serde_json::Value::Null)
}
