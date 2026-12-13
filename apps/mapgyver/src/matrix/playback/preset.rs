//! Delivers captured launch destinations on the Matrix actor after recall commits.
use super::*;
use golden_core::{
    node::{NodeId, NodeUuid, curve::Curve},
    process_ctx::ProcessCtx,
    script::{APP_OPERATION_RESULT_TOPIC, ScriptAppOperationRequest},
};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    time::Duration,
};
use uuid::Uuid;

pub(in crate::matrix) const RECALL_EVENT: &str = "mapgyver.matrix.preset-recall";

#[derive(Clone, Copy)]
pub(in crate::matrix) enum LayerDestination {
    Follow,
    Stopped,
    Column(ColumnId),
}

pub(in crate::matrix) enum RecallTiming {
    Configured,
    Cut,
    Preset { duration: Duration, curve: Option<Curve> },
}

impl RecallTiming {
    fn transition(&self, configured: TransitionDefinition) -> TransitionDefinition {
        match self {
            Self::Configured => configured,
            Self::Cut => selected_transition(configured, LaunchMode::Cut),
            Self::Preset { duration, .. } => TransitionDefinition {
                duration_ms: match duration.as_millis() {
                    0 if !duration.is_zero() => 1,
                    millis => millis.min(u128::from(u32::MAX)) as u32,
                },
                curve: TransitionCurve::Smooth,
            },
        }
    }

    fn launch_mode(&self) -> LaunchMode {
        match self {
            Self::Cut => LaunchMode::Cut,
            Self::Configured | Self::Preset { .. } => LaunchMode::Configured,
        }
    }

    fn custom_curve(&self, launch: Uuid) -> Option<super::super::timeline::FadeCurve> {
        let Self::Preset {
            duration,
            curve: Some(curve),
        } = self
        else {
            return None;
        };
        if duration.is_zero() {
            return None;
        }
        let curve = curve.clone();
        curve.segment_count();
        let curve = golden_video::plan::PreparedOpacityCurve::new(move |t| {
            curve
                .sample(t)
                .filter(|sample| sample.is_finite())
                .unwrap_or_else(|| t * t * (3.0 - 2.0 * t))
        });
        Some(super::super::timeline::FadeCurve::new(launch, curve))
    }
}

pub(in crate::matrix) struct Recall {
    pub column: Option<Option<ColumnId>>,
    pub layers: BTreeMap<NodeUuid, LayerDestination>,
    pub timing: RecallTiming,
}

#[derive(Default)]
pub(in crate::matrix) struct PresetPlayback {
    pub snapshot: MatrixPlaybackSnapshot,
    following: HashMap<LayerId, Uuid>,
}

impl PresetPlayback {
    pub fn overrides_column(&self, layer: &LayerPlaybackRequest) -> bool {
        !self.following.contains_key(&layer.layer)
            && (layer.individual || layer.column.is_none() || layer.column != self.snapshot.desired_column)
    }
}

impl PlaybackControl {
    pub(in crate::matrix) fn preset_snapshot(&self) -> PresetPlayback {
        let state = self.0.state.lock().expect("Matrix playback lock poisoned");
        let (snapshot, following) = match &state.pending {
            Some(pending) if !pending.refresh && pending.receipt.status() == EditCompletionStatus::Applied => {
                (&pending.desired, &pending.preset_followers)
            }
            _ => (&state.current, &state.preset_followers),
        };
        PresetPlayback {
            snapshot: snapshot.clone(),
            following: following.clone(),
        }
    }

    pub(crate) fn enqueue_preset_recall(
        &self,
        ctx: &mut ProcessCtx,
        source: NodeId,
        root: NodeUuid,
        event: &CustomEvent,
    ) {
        if event.origin != Some(source) {
            return;
        }
        if event.topic == APP_OPERATION_RESULT_TOPIC {
            let reply = &event.payload["args"][0];
            if reply["request_id"]
                .as_str()
                .is_some_and(|id| id.starts_with("matrix-preset:"))
            {
                if reply["status"] == "rejected" {
                    let error = reply["message"].as_str().unwrap_or("Matrix preset recall failed");
                    ctx.set_node_warning_with(source, Some("preset-recall"), error, None);
                } else {
                    ctx.clear_node_warning(source, Some("preset-recall"));
                }
            }
            return;
        }
        if event.topic != RECALL_EVENT {
            return;
        }
        let Some(recall) = event.local_payload::<Arc<Recall>>() else {
            return;
        };
        let token = Uuid::new_v4();
        let request = ScriptAppOperationRequest::reserve(
            &format!("matrix-preset:{token}"),
            super::super::controls::NAMESPACE,
            "recall-preset",
        )
        .and_then(|reservation| {
            reservation
                .finish(serde_json::json!([root, token]))
                .map_err(|error| error.to_string())
        });
        match request {
            Ok(request) => {
                let mut state = self.0.state.lock().expect("Matrix playback lock poisoned");
                state.preset_recall = Some((token, recall.clone()));
                ctx.enqueue_app_operation(source, Arc::downgrade(&state.video_owner), request);
            }
            Err(error) => ctx.set_node_warning_with(source, Some("preset-recall"), error, None),
        }
    }
}

pub(in crate::matrix) fn apply(
    engine: &mut AppEngine,
    payload: serde_json::Value,
) -> Result<serde_json::Value, String> {
    let (root, token): (NodeUuid, Uuid) = serde_json::from_value(payload).map_err(|error| error.to_string())?;
    let root = engine.node_id_by_uuid(root).ok_or("Matrix playback owner is missing")?;
    let Some(AppNode::MediaChannel(channel)) = engine.nodes.get(root) else {
        return Err("Matrix playback owner is missing".into());
    };
    let control = channel
        .observed_matrix_playback()
        .ok_or("Matrix playback is missing")?
        .clone();
    let recall = {
        let mut state = control.0.state.lock().expect("Matrix playback lock poisoned");
        if state
            .preset_recall
            .as_ref()
            .is_none_or(|(current, _)| *current != token)
        {
            return Ok(serde_json::Value::Null);
        }
        state.preset_recall.take().expect("matched Matrix preset recall").1
    };
    if !crate::media::routing_enabled(engine, engine.nodes.get(root).expect("live Matrix Final channel")) {
        return Err("Matrix playback owner is disabled".into());
    }
    let owner = crate::media::channels::owner(engine, channel.as_ref())
        .and_then(|id| engine.nodes.get(id))
        .ok_or("Matrix media is missing")?;
    let media = MediaId(owner.node_data().meta.uuid);
    recall_loaded(engine, media, root, &control, &recall)?;
    Ok(serde_json::Value::Null)
}

fn recall_loaded(
    engine: &mut AppEngine,
    media: MediaId,
    root: NodeId,
    control: &PlaybackControl,
    recall: &Recall,
) -> Result<(), String> {
    let configuration = super::super::configuration::index(engine, media, control)?;
    let index = configuration.as_ref();
    control.snapshot();
    let observed = control.preset_snapshot();
    let previous = &observed.snapshot;
    let launch = Uuid::new_v4();
    let mut desired = match recall.column {
        Some(Some(column)) if index.transitions.contains_key(&column) => column_snapshot(
            control,
            index,
            previous,
            column,
            index.transitions[&column],
            recall.timing.launch_mode(),
            launch,
        )?,
        Some(None) => MatrixPlaybackSnapshot {
            desired_column: None,
            launch_id: Some(launch),
            transition: previous
                .desired_column
                .and_then(|column| index.transitions.get(&column).copied().flatten())
                .unwrap_or(index.layer_base),
            ..Default::default()
        },
        _ => previous.clone(),
    };
    let base_changed = desired.launch_id == Some(launch);
    if base_changed {
        desired.transition = recall.timing.transition(desired.transition);
    }

    let mut layers = desired
        .layers
        .iter()
        .map(|request| (request.layer, request.clone()))
        .collect::<HashMap<_, _>>();
    // Scoped recalls preserve the independent destinations of Layers that are outside their scope.
    for request in previous.layers.iter() {
        if observed.overrides_column(request) && index.layers.contains(&request.layer) {
            layers.insert(request.layer, request.clone());
        }
    }
    let mut changed = base_changed;
    let mut stopped = Vec::new();
    let mut follows_without_column = HashSet::new();
    for (&uuid, &destination) in &recall.layers {
        let layer = LayerId(uuid);
        if !index.layers.contains(&layer) {
            continue;
        }
        let (column, individual) = match destination {
            LayerDestination::Follow => {
                if base_changed {
                    // Reuse the normal Column launch's per-Layer transition and disabled Cell policy.
                    layers.remove(&layer);
                    if let Some(request) = desired.layers.iter().find(|request| request.layer == layer) {
                        layers.insert(layer, request.clone());
                    }
                    continue;
                }
                if desired.desired_column.is_none() {
                    // This empty Layer request may have an outgoing fade. Future Column
                    // launches still treat the Layer as following their base destination.
                    follows_without_column.insert(layer);
                }
                (desired.desired_column, false)
            }
            LayerDestination::Stopped => (None, false),
            LayerDestination::Column(column) => {
                if !index.transitions.contains_key(&column) || !can_recall_cell(engine, index, layer, column) {
                    continue;
                }
                (Some(column), true)
            }
        };
        let origin = column.is_none().then(|| control.layer_stop_target(layer)).flatten();
        let transition = recall
            .timing
            .transition(index.transition_for(layer, column.or(origin.map(|target| target.0))));
        if let Some((column, individual)) = origin.filter(|_| transition.duration_ms != 0) {
            stopped.push((layer, column, individual));
        }
        layers.insert(
            layer,
            LayerPlaybackRequest {
                layer,
                column,
                launch_id: Some(launch),
                transition,
                individual,
            },
        );
        changed = true;
    }
    if !changed {
        return Ok(());
    }
    if layers.len() > super::super::bindings::MAX_BINDINGS {
        return Err("Matrix recall exceeds 4096 active Layer requests".into());
    }
    let mut layers = layers.into_values().collect::<Vec<_>>();
    layers.sort_by_key(|request| request.layer.0.0);
    for request in layers.iter_mut().filter(|request| request.launch_id == Some(launch)) {
        request.transition = recall.timing.transition(request.transition);
    }
    desired.layers = layers.into();
    desired.request_id = Some(launch);
    if !control.admits(&desired) {
        return Err("Matrix interrupted mix retains 32 runtime clips; use Cut or wait for completion".into());
    }
    let stops = if stopped.is_empty() {
        Vec::new()
    } else {
        let axis = super::super::application_axis::capture(
            engine,
            root,
            control,
            crate::applications::demand::DemandLimits::default().columns,
        )?;
        stopped
            .into_iter()
            .map(|(layer, column, individual)| {
                super::super::stops::prepare_layer_stop(control, &axis, layer, column, individual)
            })
            .collect()
    };
    let mut osc = desired.desired_column.filter(|_| base_changed).and_then(|column| {
        super::super::oscquery_playback::column(engine, media, control, index, &desired, column, launch)
    });
    for request in desired
        .layers
        .iter()
        .filter(|request| request.individual && request.launch_id == Some(launch))
    {
        let Some(column) = request.column else { continue };
        if let Some(cell) = super::super::oscquery_playback::cell(
            engine,
            media,
            control,
            index,
            index.cell_nodes.get(&(request.layer, column)).copied(),
            column,
            request.layer,
            launch,
        ) {
            if let Some(osc) = &mut osc {
                osc.actions.extend(cell.actions);
            } else {
                osc = Some(cell);
            }
        }
    }
    let videos = control.prepare_videos(engine, &desired, index)?;
    let event = CustomEvent::from_latest_payload(MATRIX_PLAYBACK_EVENT, Some(root), &desired)
        .map_err(|error| error.to_string())?;
    engine.edits.push(Edit::EmitCustomEvent { event });
    control.stage_request(
        desired,
        engine.edits.completion(),
        None,
        Some(videos),
        PlaybackEffects {
            curve: recall.timing.custom_curve(launch),
            layer_stops: stops,
            osc_playback: osc,
            follows_without_column,
        },
    );
    Ok(())
}

fn can_recall_cell(
    engine: &AppEngine,
    index: &super::super::configuration::Configuration,
    layer: LayerId,
    column: ColumnId,
) -> bool {
    if let Some(&node) = index.cell_nodes.get(&(layer, column)) {
        return engine.nodes.get(node).is_some_and(|node| node.node_data().meta.enabled);
    }
    index.media_column(layer, column).is_some()
}
