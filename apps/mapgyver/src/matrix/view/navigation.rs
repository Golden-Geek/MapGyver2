//! Step from committed playback through the cached document order.
use super::super::controls::WaitMode;
use super::ViewIndex;
use crate::{
    app::{AppEngine, AppNode},
    matrix::protocol::{
        ColumnGroupId, ColumnId, ColumnItemId, LaunchMode, LayerId, MatrixNavigationDirection, MatrixPlaybackSnapshot,
    },
    media::protocol::{MediaEditResult, MediaId},
};
use MatrixNavigationDirection::{Next, Previous};
use golden_core::node::{Node, NodeId};

pub(crate) fn play_at_load(engine: &mut AppEngine) -> Result<(), String> {
    let matrices = engine
        .nodes
        .iter()
        .filter_map(|(_, node)| match node {
            AppNode::Media(media) if media.matrix_play_at_load() && crate::media::routing_enabled(engine, node) => {
                Some(MediaId(media.node_data().meta.uuid))
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    for media in matrices {
        let root = crate::matrix::playback::root(engine, media)?;
        if matches!(engine.nodes.get(root), Some(AppNode::MediaChannel(channel))
            if channel.matrix_playback().is_some_and(|control| control.snapshot().request_id.is_some()))
        {
            continue;
        }
        let index = super::index(engine, media)?;
        if let Some(first) = adjacent_column(engine, &index, None, Next) {
            crate::matrix::playback::launch(engine, media, first, LaunchMode::Configured)?;
        }
    }
    Ok(())
}

#[derive(Clone, Copy)]
pub(in crate::matrix) enum StepScope {
    Column,
    TopLevel,
    GroupDepth(u8),
    Layer(LayerId),
    Children(ColumnGroupId),
    Siblings(ColumnId),
}

#[derive(Clone, Copy)]
pub(in crate::matrix) struct Step {
    pub scope: StepScope,
    pub direction: MatrixNavigationDirection,
    pub target: ColumnId,
}

pub(in crate::matrix) fn step_group_depth(
    engine: &mut AppEngine,
    media: MediaId,
    depth: u8,
    direction: MatrixNavigationDirection,
) -> Result<MediaEditResult, String> {
    if usize::from(depth) >= crate::matrix::document::MAX_DEPTH {
        return Err("Column Group navigation depth exceeds the Matrix limit".into());
    }
    if depth == 0 {
        return crate::matrix::controls::matrix_pulse(
            engine,
            media,
            crate::matrix::controls::Action::NavigateColumnGroup(direction),
        );
    }
    let node = engine
        .node_id_by_uuid(media.0)
        .and_then(|id| engine.nodes.get(id))
        .ok_or("Matrix is missing")?;
    if !crate::media::routing_enabled(engine, node) {
        return Err("Matrix control owner is disabled".into());
    }
    step(engine, media, StepScope::GroupDepth(depth), direction, None)
}

pub(in crate::matrix) fn step(
    engine: &mut AppEngine,
    media: MediaId,
    scope: StepScope,
    direction: MatrixNavigationDirection,
    wait: Option<WaitMode>,
) -> Result<MediaEditResult, String> {
    let root = crate::matrix::playback::root(engine, media)?;
    let Some(AppNode::MediaChannel(channel)) = engine.nodes.get(root) else {
        unreachable!()
    };
    let control = channel.matrix_playback().ok_or("Matrix playback is missing")?.clone();
    let snapshot = control.snapshot();
    control.cancel_navigation(scope);
    let Some(target) = target(engine, media, &control, &snapshot, scope, direction)? else {
        return Ok(MediaEditResult::MatrixPlayback { snapshot });
    };
    let step = Step {
        scope,
        direction,
        target,
    };
    let wait = wait.unwrap_or_else(|| navigation_wait(engine, media, &snapshot, scope));
    if wait != WaitMode::Direct && control.wait_for_navigation(engine, media, &snapshot, step, wait)? {
        return Ok(MediaEditResult::MatrixPlayback { snapshot });
    }
    launch_step(engine, media, step)
}

pub(in crate::matrix) fn target(
    engine: &AppEngine,
    media: MediaId,
    control: &crate::matrix::playback::PlaybackControl,
    snapshot: &MatrixPlaybackSnapshot,
    scope: StepScope,
    direction: MatrixNavigationDirection,
) -> Result<Option<ColumnId>, String> {
    let index = super::index(engine, media)?;
    let anchor = snapshot
        .desired_column
        .and_then(|column| index.column_positions.get(&column).copied());
    Ok(match scope {
        StepScope::Column => adjacent_column(engine, &index, anchor, direction),
        StepScope::TopLevel => adjacent_top_level_item(engine, &index, anchor, direction),
        StepScope::GroupDepth(depth) => adjacent_group(engine, &index, depth, anchor, direction),
        StepScope::Layer(layer) => {
            let configuration = crate::matrix::configuration::index(engine, media, control)?;
            let anchor = snapshot
                .layers
                .iter()
                .find(|request| request.layer == layer)
                .map_or(snapshot.desired_column, |request| request.column);
            layer_cell_target(engine, &index, &configuration, layer, anchor, direction, false)
        }
        StepScope::Children(group) => group_child(engine, &index, group, snapshot.desired_column, direction)?,
        StepScope::Siblings(column) => {
            let Some(&node) = index.column_nodes.get(&column) else {
                return Ok(None);
            };
            if let Some(group) = crate::matrix::column_axis::parent(engine, node) {
                group_child(engine, &index, group, Some(column), direction)?
            } else {
                adjacent_top_level_item(engine, &index, index.column_positions.get(&column).copied(), direction)
            }
        }
    })
}

fn navigation_wait(
    engine: &AppEngine,
    media: MediaId,
    snapshot: &MatrixPlaybackSnapshot,
    scope: StepScope,
) -> WaitMode {
    let mut node = match scope {
        StepScope::Siblings(column) => engine.node_id_by_uuid(column.0),
        StepScope::Children(group) => {
            let owner = engine.node_id_by_uuid(group.0);
            snapshot
                .desired_column
                .and_then(|column| {
                    let column = engine.node_id_by_uuid(column.0)?;
                    let mut ancestor = Some(column);
                    while let Some(id) = ancestor {
                        if Some(id) == owner {
                            return Some(column);
                        }
                        ancestor = engine.nodes.get(id)?.node_data().parent;
                    }
                    None
                })
                .or(owner)
        }
        _ => snapshot
            .desired_column
            .and_then(|column| engine.node_id_by_uuid(column.0)),
    };
    while let Some(current) = node.and_then(|id| engine.nodes.get(id)) {
        let wait = match current {
            AppNode::MatrixColumn(column) => column.navigation_wait(),
            AppNode::MatrixColumnGroup(group) => group.navigation_wait(),
            _ => break,
        };
        if let Some(wait) = wait {
            return wait;
        }
        node = current.node_data().parent;
    }
    match engine.node_id_by_uuid(media.0).and_then(|id| engine.nodes.get(id)) {
        Some(AppNode::Media(matrix)) => matrix.navigation_wait(),
        _ => WaitMode::Direct,
    }
}

pub(in crate::matrix) fn launch_step(
    engine: &mut AppEngine,
    media: MediaId,
    step: Step,
) -> Result<MediaEditResult, String> {
    match step.scope {
        StepScope::Layer(layer) => {
            crate::matrix::playback::launch_cell(engine, media, layer, step.target, LaunchMode::Configured)
        }
        _ => crate::matrix::playback::launch(engine, media, step.target, LaunchMode::Configured),
    }
}

pub(in crate::matrix) fn layer_cell_target(
    engine: &AppEngine,
    index: &ViewIndex,
    configuration: &crate::matrix::configuration::Configuration,
    layer: LayerId,
    anchor: Option<ColumnId>,
    direction: MatrixNavigationDirection,
    wrap: bool,
) -> Option<ColumnId> {
    let cells = index.layer_cells.get(&layer)?;
    let anchor = anchor.and_then(|column| index.column_positions.get(&column).copied());
    let column_of = |id: NodeId| match engine.nodes.get(id) {
        Some(AppNode::MatrixCell(cell)) => cell.column(),
        _ => unreachable!("The Matrix view index contains current Cell nodes"),
    };
    let (candidates, wrapped) = match (direction, anchor) {
        (Previous, Some(anchor)) => {
            let split = cells.partition_point(|&id| index.column_positions[&column_of(id)] < anchor);
            cells.split_at(split)
        }
        (Next, Some(anchor)) => {
            let split = cells.partition_point(|&id| index.column_positions[&column_of(id)] <= anchor);
            let (before, after) = cells.split_at(split);
            (after, before)
        }
        (_, None) => (cells.as_slice(), &[][..]),
    };
    let eligible = |&id: &NodeId| {
        let column = column_of(id);
        (anchor != index.column_positions.get(&column).copied()
            && configuration.playable.contains(&(layer, column))
            && column_enabled(engine, index, column)
            && engine
                .nodes
                .get(id)
                .is_some_and(|cell| crate::media::routing_enabled(engine, cell)))
        .then_some(column)
    };
    find_in_direction(candidates, direction, eligible).or_else(|| {
        if wrap {
            find_in_direction(wrapped, direction, eligible)
        } else {
            None
        }
    })
}

pub(in crate::matrix) fn play_group(
    engine: &mut AppEngine,
    media: MediaId,
    group: ColumnGroupId,
) -> Result<MediaEditResult, String> {
    let index = super::index(engine, media)?;
    match first_enabled_column(engine, &index, group) {
        Some(column) => crate::matrix::playback::launch(engine, media, column, LaunchMode::Configured),
        None => crate::matrix::playback::inspect(engine, media),
    }
}

fn group_child(
    engine: &AppEngine,
    index: &ViewIndex,
    group: ColumnGroupId,
    current: Option<ColumnId>,
    direction: MatrixNavigationDirection,
) -> Result<Option<ColumnId>, String> {
    let Some((_, group_node)) = index.groups.get(&group) else {
        return Ok(None);
    };
    let children = crate::matrix::document::children(engine, *group_node)?
        .into_iter()
        .filter_map(|node| match engine.nodes.get(node)? {
            AppNode::MatrixColumn(column) => Some(ColumnItemId::Column {
                id: ColumnId(column.node_data().meta.uuid),
            }),
            AppNode::MatrixColumnGroup(group) => Some(ColumnItemId::Group {
                id: ColumnGroupId(group.node_data().meta.uuid),
            }),
            _ => None,
        })
        .collect::<Vec<_>>();
    // A Column anywhere under a nested Group anchors to that one direct child.
    let anchor = current.and_then(|column| {
        children.iter().position(|item| match *item {
            ColumnItemId::Column { id } => id == column,
            ColumnItemId::Group { id } => column_in_group(index, column, id),
        })
    });
    let candidates = match (direction, anchor) {
        (Previous, Some(position)) => &children[..position],
        (Next, Some(position)) => &children[position + 1..],
        (_, None) => &children,
    };
    Ok(find_in_direction(candidates, direction, |&item| {
        item_target(engine, index, item)
    }))
}

pub(in crate::matrix) fn column_in_group(index: &ViewIndex, column: ColumnId, group: ColumnGroupId) -> bool {
    let Some((span, _)) = index.groups.get(&group) else {
        return false;
    };
    index.column_positions.get(&column).is_some_and(|position| {
        (span.axis_start as usize..(span.axis_start + span.axis_count) as usize).contains(position)
    })
}

fn adjacent_column(
    engine: &AppEngine,
    index: &ViewIndex,
    anchor: Option<usize>,
    direction: MatrixNavigationDirection,
) -> Option<ColumnId> {
    let axis = match (direction, anchor) {
        (Previous, Some(index_at)) => &index.axis[..index_at],
        (Next, Some(index_at)) => &index.axis[index_at + 1..],
        (_, None) => &index.axis,
    };
    enabled_column_in(engine, index, axis, direction)
}

fn enabled_column_in(
    engine: &AppEngine,
    index: &ViewIndex,
    axis: &[ColumnItemId],
    direction: MatrixNavigationDirection,
) -> Option<ColumnId> {
    find_in_direction(axis, direction, |item| match *item {
        ColumnItemId::Column { id } if column_enabled(engine, index, id) => Some(id),
        _ => None,
    })
}

fn adjacent_top_level_item(
    engine: &AppEngine,
    index: &ViewIndex,
    anchor: Option<usize>,
    direction: MatrixNavigationDirection,
) -> Option<ColumnId> {
    let roots = &index.top_level_items;
    let position = anchor.map(|axis_position| roots.partition_point(|&(end, _)| end <= axis_position));
    let candidates = match (direction, position) {
        (Previous, Some(position)) => &roots[..position],
        (Next, Some(position)) => &roots[position + 1..],
        (_, None) => roots,
    };
    find_in_direction(candidates, direction, |&(_, item)| item_target(engine, index, item))
}

fn adjacent_group(
    engine: &AppEngine,
    index: &ViewIndex,
    depth: u8,
    anchor: Option<usize>,
    direction: MatrixNavigationDirection,
) -> Option<ColumnId> {
    let groups = index.groups_by_depth.get(usize::from(depth))?;
    let span = |id: ColumnGroupId| {
        let group = &index.groups[&id].0;
        group.axis_start as usize..(group.axis_start + group.axis_count) as usize
    };
    let mut remaining = 0..index.axis.len();
    let candidates = match (direction, anchor) {
        (_, Some(anchor)) => {
            let split = groups.partition_point(|&id| span(id).end <= anchor);
            let current = groups
                .get(split)
                .map(|&id| span(id))
                .filter(|range| range.contains(&anchor));
            match direction {
                Previous => {
                    remaining.end = current.map_or(anchor, |range| range.start);
                    &groups[..split]
                }
                Next => {
                    let start = split + usize::from(current.is_some());
                    remaining.start = current.map_or(anchor + 1, |range| range.end);
                    &groups[start..]
                }
            }
        }
        (_, None) => groups,
    };

    // At this depth a Group is one item, but columns between Group spans still count.
    // Use the axis gaps in document order without expanding and storing every depth's axis.
    find_in_direction(candidates, direction, |&group| {
        let range = span(group);
        let gap = match direction {
            Previous => range.end..std::mem::replace(&mut remaining.end, range.start),
            Next => std::mem::replace(&mut remaining.start, range.end)..range.start,
        };
        enabled_column_in(engine, index, &index.axis[gap], direction)
            .or_else(|| first_enabled_column(engine, index, group))
    })
    .or_else(|| enabled_column_in(engine, index, &index.axis[remaining], direction))
}

fn item_target(engine: &AppEngine, index: &ViewIndex, item: ColumnItemId) -> Option<ColumnId> {
    match item {
        ColumnItemId::Column { id } => column_enabled(engine, index, id).then_some(id),
        ColumnItemId::Group { id } => first_enabled_column(engine, index, id),
    }
}

fn first_enabled_column(engine: &AppEngine, index: &ViewIndex, group: ColumnGroupId) -> Option<ColumnId> {
    let (group, _) = index.groups.get(&group)?;
    let start = group.column_start as usize;
    let end = start + group.column_count as usize;
    index.columns[start..end]
        .iter()
        .find_map(|&(column, _)| column_enabled(engine, index, column).then_some(column))
}

pub(in crate::matrix) fn column_enabled(engine: &AppEngine, index: &ViewIndex, column: ColumnId) -> bool {
    engine
        .nodes
        .get(index.column_nodes[&column])
        .is_some_and(|node| crate::media::routing_enabled(engine, node))
}

fn find_in_direction<T>(
    values: &[T],
    direction: MatrixNavigationDirection,
    eligible: impl FnMut(&T) -> Option<ColumnId>,
) -> Option<ColumnId> {
    match direction {
        Previous => values.iter().rev().find_map(eligible),
        Next => values.iter().find_map(eligible),
    }
}
