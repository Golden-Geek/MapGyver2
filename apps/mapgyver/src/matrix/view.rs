//! Cached address/order indices and bounded viewport DTOs; labels and payloads read live.
use super::{document::Document, extensions::Extensions, protocol::*};
use crate::{
    app::{AppEngine, AppNode},
    media::protocol::{MediaEditResult, MediaId},
};
use golden_core::node::{Node, NodeId};
use std::{collections::HashMap, sync::Arc};
mod cell_layout;
mod group_spans;
pub(super) mod navigation;
pub(crate) use cell_layout::inspect as inspect_cells;

pub(crate) struct ViewIndex {
    rows: Vec<ViewRow>,
    visible_rows: Vec<usize>,
    visible_groups: Vec<usize>,
    row_groups: HashMap<GroupId, MatrixGroupSpan>,
    row_positions: HashMap<MatrixItemId, usize>,
    columns: Vec<(ColumnId, NodeId)>,
    axis: Vec<ColumnItemId>,
    groups: HashMap<ColumnGroupId, (ColumnGroupSnapshot, NodeId)>,
    // Exclusive end of each top-level item's span on the flattened axis.
    top_level_items: Vec<(usize, ColumnItemId)>,
    groups_by_depth: Vec<Vec<ColumnGroupId>>,
    axis_depth: u8,
    column_nodes: HashMap<ColumnId, NodeId>,
    column_positions: HashMap<ColumnId, usize>,
    cells: HashMap<(LayerId, ColumnId), NodeId>,
    extensions: Extensions,
    span_ends: HashMap<(LayerId, ColumnId), Vec<(usize, CellId)>>,
    layer_cells: HashMap<LayerId, Vec<NodeId>>,
}
struct ViewRow {
    id: MatrixItemId,
    parent: Option<GroupId>,
    node: NodeId,
    depth: u8,
    channel: crate::media::protocol::ChannelReference,
    visible_index: Option<u32>,
    groups_before: u32,
    collapsed: bool,
    has_children: bool,
}
impl ViewIndex {
    pub(super) fn inherits_cell(&self, layer: LayerId, column: ColumnId, cell: CellId) -> bool {
        !self.cells.contains_key(&(layer, column))
            && self
                .extensions
                .at(layer, column)
                .is_some_and(|origin| origin.cell == cell)
    }

    fn build(engine: &AppEngine, document: Document) -> Self {
        let positions = document
            .snapshot
            .columns
            .iter()
            .map(|column| (column.id, column.axis_index))
            .collect::<HashMap<_, _>>();
        let mut ordered = HashMap::<LayerId, Vec<(u32, NodeId)>>::new();
        for (&(layer, column), &node) in &document.cells {
            ordered.entry(layer).or_default().push((positions[&column], node));
        }
        let layer_cells = ordered
            .into_iter()
            .map(|(layer, mut cells)| {
                cells.sort_unstable_by_key(|entry| entry.0);
                (layer, cells.into_iter().map(|entry| entry.1).collect())
            })
            .collect();
        let mut depths = HashMap::new();
        let mut rows: Vec<_> = document
            .snapshot
            .items
            .iter()
            .map(|item| {
                let depth = item
                    .parent
                    .map_or(0, |parent| depths[&MatrixItemId::Group { id: parent }] + 1);
                depths.insert(item.id, depth);
                ViewRow {
                    id: item.id,
                    parent: item.parent,
                    node: document.items[&item.id],
                    depth,
                    channel: item.channel,
                    visible_index: None,
                    groups_before: 0,
                    collapsed: false,
                    has_children: false,
                }
            })
            .collect();
        let mut visible_rows = Vec::new();
        let mut visible_groups = Vec::new();
        let mut hidden_depth = None;
        for position in 0..rows.len() {
            let has_children = rows
                .get(position + 1)
                .is_some_and(|next| next.depth > rows[position].depth);
            let row = &mut rows[position];
            row.has_children = has_children;
            row.collapsed = matches!(row.id, MatrixItemId::Group { .. })
                && engine
                    .nodes
                    .get(row.node)
                    .is_some_and(|node| node.node_data().meta.presentation.collapsed);
            if hidden_depth.is_some_and(|depth| row.depth > depth) {
                continue;
            }
            hidden_depth = None;
            row.visible_index = Some(visible_rows.len() as u32);
            row.groups_before = visible_groups.len() as u32;
            if matches!(row.id, MatrixItemId::Group { .. }) {
                visible_groups.push(visible_rows.len());
                if row.collapsed {
                    hidden_depth = Some(row.depth);
                }
            }
            visible_rows.push(position);
        }
        let row_groups = group_spans::build(&rows, &visible_rows, visible_groups.len());
        let columns: Vec<_> = document
            .snapshot
            .columns
            .iter()
            .map(|column| (column.id, document.columns[&column.id]))
            .collect();
        let mut span_ends = HashMap::<_, Vec<_>>::new();
        for cell in &document.snapshot.cells {
            if cell.media.is_none() || cell.definition.settings.extend == 0 {
                continue;
            }
            let origin = columns
                .binary_search_by_key(&positions[&cell.definition.column], |(id, _)| positions[id])
                .expect("validated Cell Column");
            let end = (origin + cell.definition.settings.extend as usize).min(columns.len() - 1);
            if end > origin {
                span_ends
                    .entry((cell.layer, columns[end].0))
                    .or_default()
                    .push((origin, cell.id));
            }
        }
        for origins in span_ends.values_mut() {
            origins.sort_unstable_by_key(|&(index, _)| index);
        }
        let mut axis = vec![None; columns.len() + document.snapshot.column_groups.iter().filter(|g| g.empty).count()];
        for column in &document.snapshot.columns {
            axis[column.axis_index as usize] = Some(ColumnItemId::Column { id: column.id });
        }
        for group in &document.snapshot.column_groups {
            if group.empty {
                axis[group.axis_start as usize] = Some(ColumnItemId::Group { id: group.id });
            }
        }
        let mut top_level_items: Vec<_> = document
            .snapshot
            .columns
            .iter()
            .filter(|column| column.parent.is_none())
            .map(|column| (column.axis_index as usize + 1, ColumnItemId::Column { id: column.id }))
            .chain(
                document
                    .snapshot
                    .column_groups
                    .iter()
                    .filter(|group| group.parent.is_none())
                    .map(|group| {
                        (
                            (group.axis_start + group.axis_count) as usize,
                            ColumnItemId::Group { id: group.id },
                        )
                    }),
            )
            .collect();
        top_level_items.sort_unstable_by_key(|&(end, _)| end);
        let axis_depth = document
            .snapshot
            .column_groups
            .iter()
            .map(|group| group.depth + 1)
            .max()
            .unwrap_or(0);
        let mut groups_by_depth = vec![Vec::new(); usize::from(axis_depth)];
        // The document's depth-first axis walk already emits each level in axis order.
        for group in &document.snapshot.column_groups {
            groups_by_depth[usize::from(group.depth)].push(group.id);
        }
        Self {
            extensions: Extensions::build(&document),
            span_ends,
            column_positions: document
                .snapshot
                .columns
                .iter()
                .map(|column| (column.id, column.axis_index as usize))
                .collect(),
            axis: axis.into_iter().map(Option::unwrap).collect(),
            axis_depth,
            groups_by_depth,
            top_level_items,
            groups: document
                .snapshot
                .column_groups
                .into_iter()
                .map(|g| {
                    let node = document.column_groups[&g.id];
                    (g.id, (g, node))
                })
                .collect(),
            row_positions: rows
                .iter()
                .enumerate()
                .map(|(position, row)| (row.id, position))
                .collect(),
            rows,
            visible_rows,
            visible_groups,
            row_groups,
            columns,
            column_nodes: document.columns,
            cells: document.cells,
            layer_cells,
        }
    }
}
pub(super) fn index(engine: &AppEngine, media: MediaId) -> Result<Arc<ViewIndex>, String> {
    let root = super::playback::root(engine, media)?;
    let Some(AppNode::MediaChannel(node)) = engine.nodes.get(root) else {
        unreachable!()
    };
    let control = node.matrix_playback().ok_or("Matrix playback owner is missing")?;
    Ok(if let Some(index) = control.view() {
        index
    } else {
        let document = Document::load(engine, media)?;
        for id in &document.elements {
            match engine.nodes.get(*id) {
                Some(AppNode::MatrixElement(node)) => node.bind_runtime(control.binding()),
                Some(AppNode::MatrixColumn(node)) => node.bind_runtime(control.binding()),
                Some(AppNode::MatrixColumnGroup(node)) => node.bind_runtime(control.binding()),
                Some(AppNode::MatrixCell(node)) => node.bind_runtime(control.binding()),
                _ => unreachable!(),
            }
        }
        let index = Arc::new(ViewIndex::build(engine, document));
        control.cache_view(index.clone());
        index
    })
}

pub(super) fn targets(engine: &AppEngine, media: MediaId, query: MatrixTargetQuery) -> Result<MediaEditResult, String> {
    if query.count == 0 || query.count > 128 || query.search.len() > 256 {
        return Err("Matrix targets require 1..128 results and at most 256 search bytes".into());
    }
    let index = index(engine, media)?;
    if let MatrixTargetScope::Items { parent: Some(parent) } = query.scope
        && !index
            .rows
            .iter()
            .any(|row| row.id == MatrixItemId::Group { id: parent })
    {
        return Err("Matrix target parent is missing".into());
    }
    let search = query.search.to_lowercase();
    let group_paths = matches!(query.scope, MatrixTargetScope::Groups);
    let mut page = MatrixTargetPage {
        choices: vec![],
        total: 0,
        start: query.start,
    };
    let mut admit = |id, node| -> Result<(), String> {
        let mut labels = Vec::new();
        let mut next = Some(node);
        while let Some(id) = next {
            let current = engine.nodes.get(id).ok_or("Matrix target changed")?;
            if !matches!(current, AppNode::MatrixElement(_) | AppNode::MatrixColumn(_)) {
                break;
            }
            labels.push(current.node_data().meta.label.as_str());
            next = if group_paths { current.node_data().parent } else { None };
        }
        labels.reverse();
        let label = labels.join(" / ");
        if label.to_lowercase().contains(&search) {
            let position = page.total;
            page.total += 1;
            if position >= query.start && page.choices.len() < usize::from(query.count) {
                page.choices.push(MatrixTargetChoice { id, label });
            }
        }
        Ok(())
    };
    match query.scope {
        MatrixTargetScope::Columns => {
            for (column, node) in &index.columns {
                admit(MatrixTargetId::Column { column: *column }, *node)?;
            }
        }
        scope => {
            for row in &index.rows {
                let included = match scope {
                    MatrixTargetScope::Groups => matches!(row.id, MatrixItemId::Group { .. }),
                    MatrixTargetScope::Items { parent } => row.parent == parent,
                    MatrixTargetScope::Columns => unreachable!(),
                };
                if included {
                    admit(MatrixTargetId::Item { item: row.id }, row.node)?;
                }
            }
        }
    }
    Ok(MediaEditResult::MatrixTargets { page })
}

fn row_snapshot(engine: &AppEngine, row: &ViewRow) -> Result<MatrixViewRow, String> {
    let Some(AppNode::MatrixElement(node)) = engine.nodes.get(row.node) else {
        return Err("Matrix row changed".into());
    };
    let (ElementDefinition::Layer { settings } | ElementDefinition::Group { settings }) = node.definition();
    Ok(MatrixViewRow {
        item: MatrixItemSnapshot {
            id: row.id,
            parent: row.parent,
            label: node.node_data().meta.label.clone(),
            settings,
            layer: node.layer_settings()?,
            channel: row.channel,
        },
        depth: row.depth,
        visible_index: row.visible_index,
        groups_before: row.groups_before,
        collapsed: row.collapsed,
        has_children: row.has_children,
    })
}

fn column_snapshot(
    engine: &AppEngine,
    index: &ViewIndex,
    id: ColumnId,
    node_id: NodeId,
) -> Result<ColumnSnapshot, String> {
    let Some(AppNode::MatrixColumn(node)) = engine.nodes.get(node_id) else {
        return Err("Matrix column changed".into());
    };
    Ok(ColumnSnapshot {
        id,
        axis_index: index.column_positions[&id] as u32,
        parent: super::column_axis::parent(engine, node_id),
        label: node.node_data().meta.label.clone(),
        definition: node.definition(engine),
        application: crate::applications::protocol::ApplicationId(id.0),
    })
}

fn cell_snapshot(engine: &AppEngine, layer: LayerId, node_id: NodeId) -> Result<MatrixViewCell, String> {
    let Some(AppNode::MatrixCell(cell)) = engine.nodes.get(node_id) else {
        return Err("Matrix cell changed".into());
    };
    let definition = cell.definition(engine)?;
    let mut source = None;
    let mut preview = None;
    let mut next = definition.source;
    let mut seen = std::collections::HashSet::new();
    while let Some(reference) = next {
        if !seen.insert(reference) {
            break;
        }
        let Ok(channel) = crate::media::channel(engine, reference) else {
            break;
        };
        let transparent_alias = matches!(
            channel.definition.source,
            crate::media::protocol::ChannelSource::Reference { .. }
        ) && matches!(channel.definition.size, crate::media::protocol::SizePolicy::Automatic)
            && engine
                .node_id_by_uuid(reference.media.0)
                .and_then(|id| engine.nodes.get(id))
                .is_some_and(|node| node.node_data().effective_enabled);
        if preview.is_none() && !transparent_alias {
            preview = Some(reference);
        }
        if let crate::media::protocol::ChannelSource::Reference { target } = channel.definition.source {
            next = target;
        } else {
            source = Some(channel);
            break;
        }
    }
    let media = cell.selection(engine)?.map(|source| source.media);
    let audio_only = media.is_none() && cell.uses_audio_file();
    Ok(MatrixViewCell {
        audio_only,
        cell: CellSnapshot {
            id: CellId(cell.node_data().meta.uuid),
            media,
            layer,
            definition: definition.clone(),
        },
        source_label: source
            .as_ref()
            .and_then(|source| {
                let media = engine.nodes.get(engine.node_id_by_uuid(source.reference.media.0)?)?;
                use crate::media::protocol::ChannelSource;
                let detail = match &source.definition.source {
                    ChannelSource::Spout { sender } | ChannelSource::Ndi { sender } | ChannelSource::Omt { sender } => {
                        sender.clone()
                    }
                    ChannelSource::Video { file } | ChannelSource::Picture { file } => file.as_ref().and_then(|file| {
                        file.resolve(std::path::Path::new(""))
                            .file_name()
                            .map(|name| name.to_string_lossy().into_owned())
                    }),
                    _ => None,
                };
                let name = format!("{} [{}]", media.node_data().meta.label, source.label);
                Some(detail.map_or(name.clone(), |detail| format!("{name}\n{detail}")))
            })
            .or_else(|| cell.audio_label())
            .or_else(|| audio_only.then(|| "Audio Only".into())),
        source_preview: source.as_ref().and(preview),
        source_video: source.as_ref().and_then(|source| {
            matches!(
                source.definition.source,
                crate::media::protocol::ChannelSource::Video { .. }
            )
            .then_some(source.reference.media)
        }),
        source_missing: cell.content(engine)?.is_some() && source.is_none(),
    })
}

fn selected_snapshot(
    engine: &AppEngine,
    index: &ViewIndex,
    selection: MatrixSelection,
) -> Result<MatrixSelectionSnapshot, String> {
    let row = selection
        .item
        .and_then(|id| index.row_positions.get(&id))
        .map(|position| row_snapshot(engine, &index.rows[*position]))
        .transpose()?;
    let column = selection
        .column
        .and_then(|id| index.column_nodes.get(&id).map(|node| (id, *node)))
        .map(|(id, node)| column_snapshot(engine, index, id, node))
        .transpose()?;
    let cell = match (row.as_ref().map(|row| row.item.id), column.as_ref()) {
        (Some(MatrixItemId::Layer { id: layer }), Some(column)) => index
            .cells
            .get(&(layer, column.id))
            .map(|node| cell_snapshot(engine, layer, *node))
            .transpose()?,
        _ => None,
    };
    Ok(MatrixSelectionSnapshot {
        row_index: selection
            .item
            .and_then(|id| index.row_positions.get(&id))
            .map(|value| *value as u32),
        column_index: selection
            .column
            .and_then(|id| index.column_positions.get(&id))
            .map(|value| *value as u32),
        selection,
        row,
        column,
        cell,
    })
}

pub(super) fn inspect(
    engine: &AppEngine,
    media: MediaId,
    viewport: MatrixViewport,
    selection: Option<MatrixSelection>,
) -> Result<MediaEditResult, String> {
    if viewport.row_count == 0
        || viewport.row_count > 128
        || viewport.axis_count == 0
        || viewport.axis_count > 64
        || u32::from(viewport.row_count) * u32::from(viewport.axis_count) > 4096
    {
        return Err("Matrix viewport admits 1..128 rows, 1..64 columns and at most 4096 addresses".into());
    }
    if engine.node_id_by_uuid(media.0).is_none() {
        return Ok(MediaEditResult::MatrixMissing { media });
    }
    let index = index(engine, media)?;
    let root = super::playback::root(engine, media)?;
    let Some(AppNode::MediaChannel(node)) = engine.nodes.get(root) else {
        unreachable!()
    };
    let control = node.matrix_playback().ok_or("Matrix playback owner is missing")?;
    let row_start = if let Some(layout) = viewport.row_layout {
        if [layout.offset, layout.layer_height, layout.group_height]
            .iter()
            .any(|v| !v.is_finite())
            || layout.offset < 0.0
            || layout.offset > 1e12
            || layout.layer_height <= 0.0
            || layout.layer_height > 50000.0
            || layout.group_height <= 0.0
            || layout.group_height > 50000.0
        {
            return Err("Matrix row layout requires bounded finite positive dimensions".into());
        }
        index
            .visible_rows
            .partition_point(|full| {
                let row = &index.rows[*full];
                let position = f64::from(row.visible_index.unwrap() - row.groups_before) * layout.layer_height
                    + f64::from(row.groups_before) * layout.group_height;
                position <= layout.offset
            })
            .saturating_sub(3)
    } else {
        (viewport.row_start as usize).min(index.visible_rows.len())
    };
    let axis_start = (viewport.axis_start as usize).min(index.axis.len());
    let mut rows = Vec::new();
    let mut columns = Vec::new();
    let mut cells = Vec::new();
    let mut cell_extensions = Vec::new();
    let mut cell_span_ends = Vec::new();
    let mut group_ids = std::collections::HashSet::new();
    for item in index
        .axis
        .iter()
        .skip(axis_start)
        .take(usize::from(viewport.axis_count))
    {
        let mut group = match item {
            ColumnItemId::Column { id } => {
                let column = column_snapshot(engine, &index, *id, index.column_nodes[id])?;
                let parent = column.parent;
                columns.push(column);
                parent
            }
            ColumnItemId::Group { id } => Some(*id),
        };
        while let Some(id) = group {
            if !group_ids.insert(id) {
                break;
            }
            group = index.groups[&id].0.parent;
        }
    }
    let mut column_groups = group_ids
        .into_iter()
        .map(|id| {
            let (snapshot, node) = &index.groups[&id];
            let mut snapshot = snapshot.clone();
            snapshot.label = engine
                .nodes
                .get(*node)
                .ok_or("Column Group changed")?
                .node_data()
                .meta
                .label
                .clone();
            Ok(snapshot)
        })
        .collect::<Result<Vec<_>, String>>()?;
    column_groups.sort_by_key(|g| (g.depth, g.axis_start));
    let playback = control.snapshot();
    let requested_columns = playback
        .desired_column
        .into_iter()
        .chain(
            playback
                .layers
                .iter()
                .filter(|request| !request.individual)
                .filter_map(|request| request.column),
        )
        .collect::<std::collections::HashSet<_>>();
    let mut requested = std::collections::HashSet::new();
    for column in requested_columns {
        let mut group = index
            .column_nodes
            .get(&column)
            .and_then(|node| super::column_axis::parent(engine, *node));
        while let Some(id) = group {
            if !requested.insert(id) {
                break;
            }
            group = index.groups[&id].0.parent;
        }
    }
    let mut requested_column_groups = requested.into_iter().collect::<Vec<_>>();
    requested_column_groups.sort_by_key(|group| group.0.0);
    for full in index
        .visible_rows
        .iter()
        .skip(row_start)
        .take(usize::from(viewport.row_count))
    {
        let row = &index.rows[*full];
        rows.push(row_snapshot(engine, row)?);
        let MatrixItemId::Layer { id: layer } = row.id else {
            continue;
        };
        for column in &columns {
            if let Some(cell_id) = index.cells.get(&(layer, column.id)) {
                cells.push(cell_snapshot(engine, layer, *cell_id)?);
            }
            if let Some(origin) = index.extensions.at(layer, column.id) {
                let origin_label = engine
                    .nodes
                    .get(index.column_nodes[&origin.column])
                    .ok_or("Extension source Column changed")?
                    .node_data()
                    .meta
                    .label
                    .clone();
                cell_extensions.push(MatrixCellExtension {
                    layer,
                    column: column.id,
                    origin: origin.cell,
                    origin_label,
                });
            }
            for &(origin_index, origin) in index.span_ends.get(&(layer, column.id)).into_iter().flatten() {
                let (origin_column, origin_node) = index.columns[origin_index];
                let origin_label = engine
                    .nodes
                    .get(origin_node)
                    .ok_or("Span origin Column changed")?
                    .node_data()
                    .meta
                    .label
                    .clone();
                cell_span_ends.push(MatrixCellSpanEnd {
                    layer,
                    column: column.id,
                    origin,
                    origin_label,
                    origin_index: origin_index as u32,
                    origin_axis: index.column_positions[&origin_column] as u32,
                });
            }
        }
    }
    let row_groups = group_spans::visible(&index, &rows);
    Ok(MediaEditResult::MatrixViewport {
        snapshot: MatrixViewportSnapshot {
            presets: super::presets::summaries(engine, media)?,
            label: engine
                .nodes
                .get(engine.node_id_by_uuid(media.0).ok_or("Matrix media missing")?)
                .ok_or("Matrix media missing")?
                .node_data()
                .meta
                .label
                .clone(),
            media_types: crate::media::creation::media_choices(engine),
            project: crate::media::authoring::project_instance(engine)?,
            media,
            final_output: crate::media::channel(
                engine,
                crate::media::protocol::ChannelReference {
                    media,
                    channel: crate::media::protocol::ChannelId(node.node_data().meta.uuid),
                },
            )?,
            revision: control.authoring_revision(),
            row_total: index.visible_rows.len() as u32,
            group_total: index.visible_groups.len() as u32,
            column_total: index.columns.len() as u32,
            axis_total: index.axis.len() as u32,
            axis_depth: index.axis_depth,
            row_start: row_start as u32,
            axis_start: axis_start as u32,
            column_start: index
                .columns
                .partition_point(|(id, _)| index.column_positions[id] < axis_start) as u32,
            rows,
            row_groups,
            columns,
            column_groups,
            requested_column_groups,
            cells,
            cell_extensions,
            cell_span_ends,
            selected: selection
                .map(|selection| selected_snapshot(engine, &index, selection))
                .transpose()?
                .map(Box::new),
            playback,
        },
    })
}
