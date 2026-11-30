use super::{configuration::Configuration, playback::PlaybackControl, protocol::*};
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
use std::sync::Arc;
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
    let recipients = recipients(engine, column);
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
    owner: Option<NodeId>,
    column: ColumnId,
    layer: LayerId,
    launch: Uuid,
) -> Option<Prepared> {
    let owner = engine.nodes.get(owner?)?.node_data().meta.uuid;
    let actions = action_batch(engine, control, owner, column, Some(layer), launch);
    (!actions.is_empty())
        .then(|| link(engine, media, control))
        .flatten()
        .map(|link| Prepared {
            link,
            column: None,
            actions,
        })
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
            Some(Action {
                id,
                target: target(engine, application)?,
                column,
                layer,
                launch,
                authored: control.osc_authoring(),
                definition,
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
        .is_some_and(|node| matches!(node, AppNode::MatrixColumn(_) | AppNode::MatrixColumnGroup(_)));
    Some(Target {
        application,
        connection,
        guard: control.guard(),
        automatic,
    })
}

fn recipients(engine: &AppEngine, column: ColumnId) -> Vec<Recipient> {
    let Some(AppNode::MatrixColumn(node)) = engine.node_id_by_uuid(column.0).and_then(|id| engine.nodes.get(id)) else {
        return Vec::new();
    };
    let mut next = node.node_data().parent;
    let mut name = node.node_data().meta.label.clone();
    let mut groups = Vec::new();
    for _ in 0..super::document::MAX_DEPTH {
        let Some(AppNode::MatrixColumnGroup(group)) = next.and_then(|id| engine.nodes.get(id)) else {
            break;
        };
        groups.push((ApplicationId(group.node_data().meta.uuid), name.clone()));
        name = format!("{}.{}", group.node_data().meta.label, name);
        next = group.node_data().parent;
    }
    let own = target(engine, ApplicationId(column.0))
        .map(|target| Recipient::new(target, node.node_data().meta.label.clone(), usize::MAX));
    let group_recipients = groups
        .into_iter()
        .rev()
        .enumerate()
        .filter_map(|(rank, (application, name))| Some(Recipient::new(target(engine, application)?, name, rank)));
    own.into_iter().chain(group_recipients).collect()
}
