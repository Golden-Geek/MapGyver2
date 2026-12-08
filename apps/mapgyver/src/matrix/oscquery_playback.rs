use super::{
    configuration::Configuration,
    oscquery_actions::{Operation, Scope},
    playback::PlaybackControl,
    protocol::*,
};
use crate::{
    app::{AppEngine, AppNode},
    applications::{
        control_node,
        oscquery::playback::{Action, ColumnLaunch, Link, Prepared, Recipient, Target},
        protocol::ApplicationId,
    },
    media::protocol::MediaId,
};
use golden_core::node::{Node, NodeId, NodeUuid};
use std::{collections::HashSet, sync::Arc};
use uuid::Uuid;

pub(super) fn column(
    engine: &AppEngine,
    media: MediaId,
    control: &PlaybackControl,
    index: &Configuration,
    desired: &MatrixPlaybackSnapshot,
    column: ColumnId,
    launch: Uuid,
) -> Option<Prepared> {
    let mut actions = action_batch(engine, control, column.0, column, None, launch);
    for &(layer, owner) in index.column_cells.get(&column).into_iter().flatten() {
        if let Some(request) = desired.layers.iter().find(|request| request.layer == layer)
            && (request.launch_id != Some(launch) || request.column != Some(column))
        {
            continue;
        }
        if engine
            .node_id_by_uuid(owner)
            .and_then(|id| engine.nodes.get(id))
            .is_some_and(|node| node.node_data().meta.enabled)
        {
            actions.extend(action_batch(engine, control, owner, column, Some(layer), launch));
        }
    }
    let (recipients, full_state) = recipients(engine, column);
    inherit(
        engine,
        control,
        index,
        column,
        launch,
        None,
        |layer| {
            desired
                .layers
                .iter()
                .find(|request| request.layer == layer)
                .is_none_or(|request| request.launch_id == Some(launch) && request.column == Some(column))
        },
        &recipients,
        &mut actions,
    );
    if actions.is_empty() && recipients.is_empty() && !control.has_osc_playback() {
        return None;
    }
    let transition = desired
        .layers
        .iter()
        .filter(|request| request.launch_id == Some(launch) && request.column == Some(column))
        .map(|request| request.transition)
        .chain([desired.transition])
        .max_by_key(|transition| transition.duration_ms)
        .unwrap_or_default();
    Some(Prepared {
        link: link(engine, media, control)?,
        column: Some(ColumnLaunch {
            column,
            full_state,
            transition,
            recipients,
        }),
        actions,
    })
}

pub(super) fn cell(
    engine: &AppEngine,
    media: MediaId,
    control: &PlaybackControl,
    index: &Configuration,
    owner: Option<NodeId>,
    column: ColumnId,
    layer: LayerId,
    launch: Uuid,
) -> Option<Prepared> {
    let mut actions = owner
        .and_then(|owner| engine.nodes.get(owner))
        .map(|owner| {
            action_batch(
                engine,
                control,
                owner.node_data().meta.uuid,
                column,
                Some(layer),
                launch,
            )
        })
        .unwrap_or_default();
    let (recipients, _) = recipients(engine, column);
    inherit(
        engine,
        control,
        index,
        column,
        launch,
        Some(layer),
        |_| true,
        &recipients,
        &mut actions,
    );
    (!actions.is_empty())
        .then(|| link(engine, media, control))
        .flatten()
        .map(|link| Prepared {
            link,
            column: None,
            actions,
        })
}

/// Walk only authored action columns. A temporary action shadows an earlier persistent
/// value on its own column, but is never replayed when seeking or stepping past it.
#[allow(clippy::too_many_arguments)]
fn inherit(
    engine: &AppEngine,
    control: &PlaybackControl,
    index: &Configuration,
    column: ColumnId,
    launch: Uuid,
    only_layer: Option<LayerId>,
    participates: impl Fn(LayerId) -> bool,
    recipients: &[Recipient],
    actions: &mut Vec<Action>,
) {
    let active_apps = recipients
        .iter()
        .map(|recipient| recipient.target.application)
        .collect::<HashSet<_>>();
    if active_apps.is_empty() {
        return;
    }
    let mut claimed = actions
        .iter()
        .filter(|action| !matches!(action.definition.operation, Operation::Trigger))
        .map(|action| (action.target.application, action.definition.path.clone()))
        .collect::<HashSet<_>>();
    let mut inherited = Vec::new();
    let position = index.column_positions[&column];
    let earlier = index.osc_columns.partition_point(|(ordinal, _)| *ordinal < position);
    for &(_, earlier) in index.osc_columns[..earlier].iter().rev() {
        if engine
            .node_id_by_uuid(earlier.0)
            .and_then(|id| engine.nodes.get(id))
            .is_none_or(|node| !crate::media::routing_enabled(engine, node))
        {
            continue;
        }
        let mut candidates = if only_layer.is_none() {
            action_batch(engine, control, earlier.0, column, None, launch)
        } else {
            Vec::new()
        };
        for &(layer, owner) in index.column_cells.get(&earlier).into_iter().flatten() {
            if only_layer.is_none_or(|filter| layer == filter)
                && participates(layer)
                && engine
                    .node_id_by_uuid(owner)
                    .and_then(|id| engine.nodes.get(id))
                    .is_some_and(|node| crate::media::routing_enabled(engine, node))
            {
                candidates.extend(action_batch(engine, control, owner, column, Some(layer), launch));
            }
        }
        for mut action in candidates.into_iter().rev() {
            if active_apps.contains(&action.target.application)
                && action.definition.scope == Scope::UntilNextChange
                && !matches!(action.definition.operation, Operation::Trigger)
                && claimed.insert((action.target.application, action.definition.path.clone()))
            {
                action.inherited = true;
                inherited.push(action);
            }
        }
    }
    inherited.reverse();
    inherited.append(actions);
    *actions = inherited;
}
fn link(engine: &AppEngine, media: MediaId, control: &PlaybackControl) -> Option<Link> {
    let manager = crate::media::authoring::manager(engine).ok()?;
    let AppNode::MediaManager(manager) = engine.nodes.get(manager)? else {
        return None;
    };
    control.bind_application_parent(&manager.application_revision, &manager.application_definition_revision);
    Some(Link {
        hub: manager.osc_playback.clone(),
        matrix: media,
        lifetime: control.osc_lifetime(),
        demand_revision: Arc::downgrade(&manager.application_revision),
    })
}

fn action_batch(
    engine: &AppEngine,
    control: &PlaybackControl,
    owner: NodeUuid,
    column: ColumnId,
    layer: Option<LayerId>,
    launch: Uuid,
) -> Vec<Action> {
    super::oscquery_actions::for_playback(engine, owner)
        .into_iter()
        .filter_map(|(id, application, definition)| {
            let AppNode::OscQueryAction(action) = engine.nodes.get(engine.node_id_by_uuid(id)?)? else {
                return None;
            };
            Some(Action {
                id,
                target: target(engine, application)?,
                column,
                layer,
                launch,
                authored: action.guard(),
                topology: control.osc_topology(),
                definition,
                inherited: false,
            })
        })
        .collect()
}

pub(super) fn has_actions(engine: &AppEngine, cell: &super::cell_node::CellNode) -> bool {
    let Some(control) = cell.application_node() else {
        return false;
    };
    super::oscquery_actions::children(engine, control).next().is_some()
        && super::oscquery_actions::for_playback(engine, cell.node_data().meta.uuid)
            .iter()
            .any(|(_, application, _)| target(engine, *application).is_some())
}

fn target(engine: &AppEngine, application: ApplicationId) -> Option<Target> {
    let control = control_node(engine, application)?;
    if !control.enabled(engine) {
        return None;
    }
    let connection = control.oscquery_connection().ok().flatten()?;
    let automatic = engine
        .node_id_by_uuid(application.0)
        .and_then(|node| engine.nodes.get(node))
        .is_some_and(crate::applications::automatic_owner);
    Some(Target {
        application,
        connection,
        guard: control.guard(),
        automatic,
    })
}

fn recipients(engine: &AppEngine, column: ColumnId) -> (Vec<Recipient>, String) {
    let Some(AppNode::MatrixColumn(node)) = engine.node_id_by_uuid(column.0).and_then(|id| engine.nodes.get(id)) else {
        return (Vec::new(), String::new());
    };
    let mut next = node.node_data().parent;
    let mut name = node.node_data().meta.label.clone();
    let mut path = vec![name.clone()];
    let mut groups = Vec::new();
    for _ in 0..super::document::MAX_DEPTH {
        let Some(AppNode::MatrixColumnGroup(group)) = next.and_then(|id| engine.nodes.get(id)) else {
            break;
        };
        groups.push((ApplicationId(group.node_data().meta.uuid), name.clone()));
        path.push(group.node_data().meta.label.clone());
        name = format!("{}.{}", group.node_data().meta.label, name);
        next = group.node_data().parent;
    }
    let own = target(engine, ApplicationId(column.0))
        .map(|target| Recipient::new(target, node.node_data().meta.label.clone(), usize::MAX));
    let matrix = super::controls::matrix_owner(engine, node.id())
        .and_then(|media| target(engine, ApplicationId(media.0)))
        .map(|target| Recipient::new(target, name, 0));
    let group_recipients = groups
        .into_iter()
        .rev()
        .enumerate()
        .filter_map(|(rank, (application, name))| Some(Recipient::new(target(engine, application)?, name, rank + 1)));
    path.reverse();
    (
        own.into_iter().chain(group_recipients).chain(matrix).collect(),
        path.join("/"),
    )
}
