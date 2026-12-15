//! Cached authored addresses/control policy, independent of render/source demand.
use super::{document::Document, extensions::Extensions, playback::AutoNext, protocol::*};
use crate::app::{AppEngine, AppNode};
use golden_core::node::{Node, NodeId, NodeUuid};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};
pub(crate) struct Configuration {
    pub layers: HashSet<LayerId>,
    pub cell_nodes: HashMap<(LayerId, ColumnId), NodeId>,
    pub(super) column_cells: HashMap<ColumnId, Vec<(LayerId, NodeUuid)>>,
    pub(super) osc_columns: Vec<(u32, ColumnId)>,
    pub(super) preset_columns: Vec<(u32, ColumnId)>,
    pub(super) column_positions: HashMap<ColumnId, u32>,
    extensions: Extensions,
    media_cells: HashSet<(LayerId, ColumnId)>,
    pub disabled: HashMap<ColumnId, Vec<LayerId>>,
    pub overrides: HashMap<ColumnId, HashMap<LayerId, TransitionDefinition>>,
    pub transitions: HashMap<ColumnId, Option<TransitionDefinition>>,
    pub layer_base: TransitionDefinition,
    pub layer_overrides: HashMap<LayerId, TransitionDefinition>,
    pub playable: HashSet<(LayerId, ColumnId)>,
    #[cfg(feature = "video-files")]
    pub audio_columns: HashMap<ColumnId, Arc<std::sync::atomic::AtomicBool>>,
    pub(super) auto_next: HashMap<LayerId, LayerAutoNext>,
}

#[derive(Default)]
pub(super) struct LayerAutoNext {
    pub default: Option<AutoNext>,
    pub cells: HashMap<ColumnId, AutoNext>,
}
impl Configuration {
    pub(super) fn media_column(&self, layer: LayerId, column: ColumnId) -> Option<ColumnId> {
        if self.media_cells.contains(&(layer, column)) {
            Some(column)
        } else {
            self.extensions.at(layer, column).map(|origin| origin.column)
        }
    }

    pub(super) fn transition_for(&self, layer: LayerId, column: Option<ColumnId>) -> TransitionDefinition {
        column
            .and_then(|column| self.overrides.get(&column).and_then(|rows| rows.get(&layer)).copied())
            .or_else(|| column.and_then(|column| self.transitions.get(&column).copied().flatten()))
            .unwrap_or_else(|| self.layer_overrides.get(&layer).copied().unwrap_or(self.layer_base))
    }
}
pub(crate) fn index(
    engine: &AppEngine,
    media: crate::media::protocol::MediaId,
    control: &super::playback::PlaybackControl,
) -> Result<Arc<Configuration>, String> {
    if let Some(index) = control.configuration() {
        return Ok(index);
    }
    let document = Document::load(engine, media)?;
    let mut disabled = HashMap::<_, Vec<_>>::new();
    let mut overrides = HashMap::<_, HashMap<_, _>>::new();
    let mut cell_apps = HashMap::new();
    let mut auto_next = HashMap::<LayerId, LayerAutoNext>::new();
    let mut column_cells = HashMap::<ColumnId, Vec<(LayerId, NodeUuid)>>::new();
    for id in &document.elements {
        match engine.nodes.get(*id) {
            Some(AppNode::MatrixElement(node)) => {
                node.bind_runtime(control.binding());
                if let Some(settings) = node.auto_next() {
                    auto_next
                        .entry(LayerId(node.node_data().meta.uuid))
                        .or_default()
                        .default = Some(settings);
                }
            }
            Some(AppNode::MatrixColumn(node)) => node.bind_runtime(control.binding()),
            Some(AppNode::MatrixColumnGroup(node)) => node.bind_runtime(control.binding()),
            Some(AppNode::MatrixCell(node)) => node.bind_runtime(control.binding()),
            _ => unreachable!(),
        }
    }
    for cell in &document.snapshot.cells {
        let Some(AppNode::MatrixCell(node)) = engine.nodes.get(document.cells[&(cell.layer, cell.definition.column)])
        else {
            unreachable!()
        };
        if let Some(AppNode::Application(app)) = node.application_node().and_then(|id| engine.nodes.get(id)) {
            super::cell_applications::bind(app, control);
            if super::oscquery_actions::children(engine, app.id()).next().is_some() {
                column_cells
                    .entry(cell.definition.column)
                    .or_default()
                    .push((cell.layer, cell.id.0));
            }
        }
        if !node.node_data().meta.enabled {
            disabled.entry(cell.definition.column).or_default().push(cell.layer);
        }
        if let Some(settings) = node.auto_next() {
            auto_next
                .entry(cell.layer)
                .or_default()
                .cells
                .insert(cell.definition.column, settings);
        }
        if let Some(transition) = cell.definition.transition {
            overrides
                .entry(cell.definition.column)
                .or_default()
                .insert(cell.layer, transition);
        }
        if crate::applications::control_node(engine, cell.definition.application)
            .is_some_and(|app| app.configured() && app.enabled(engine))
        {
            cell_apps.insert((cell.layer, cell.definition.column), cell.definition.application);
        }
    }
    let Some(AppNode::Media(owner)) = engine.nodes.get(document.media) else {
        return Err("Matrix media is missing".into());
    };
    owner.bind_matrix_runtime(control.binding());
    let layer_base = owner.matrix_transition();
    let layer_overrides = document
        .items
        .iter()
        .filter_map(|(item, &node)| match (item, engine.nodes.get(node)) {
            (MatrixItemId::Layer { id }, Some(AppNode::MatrixElement(layer))) => layer
                .transition_override(engine)
                .filter(|transition| *transition != layer_base)
                .map(|transition| (*id, transition)),
            _ => None,
        })
        .collect();
    let playable = document
        .snapshot
        .cells
        .iter()
        .filter(|cell| {
            let address = (cell.layer, cell.definition.column);
            cell.media.is_some()
                || cell_apps.contains_key(&address)
                || matches!(engine.nodes.get(document.cells[&address]), Some(AppNode::MatrixCell(node))
                    if node.audio_label().is_some() || super::oscquery_playback::has_actions(engine, node))
        })
        .map(|cell| (cell.layer, cell.definition.column))
        .collect();
    let osc_columns = document.snapshot.columns.iter().filter(|column| {
        column_cells.contains_key(&column.id)
            || matches!(engine.nodes.get(document.columns[&column.id]), Some(AppNode::MatrixColumn(node))
                if node.application_node().is_some_and(|app| super::oscquery_actions::children(engine, app).next().is_some()))
    }).map(|column| (column.axis_index, column.id)).collect();
    let index = Arc::new(Configuration {
        playable,
        extensions: Extensions::build(&document),
        media_cells: document
            .snapshot
            .cells
            .iter()
            .filter(|cell| cell.media.is_some())
            .map(|cell| (cell.layer, cell.definition.column))
            .collect(),
        #[cfg(feature = "video-files")]
        audio_columns: document
            .columns
            .iter()
            .filter_map(|(&id, node)| match engine.nodes.get(*node) {
                Some(AppNode::MatrixColumn(column)) => Some((id, column.audio_enabled())),
                _ => None,
            })
            .collect(),
        auto_next,
        layer_base,
        layer_overrides,
        layers: document
            .snapshot
            .items
            .iter()
            .filter_map(|item| match item.id {
                MatrixItemId::Layer { id } => Some(id),
                _ => None,
            })
            .collect(),
        cell_nodes: document.cells,
        column_cells,
        osc_columns,
        preset_columns: document
            .snapshot
            .columns
            .iter()
            .filter_map(|column| {
                let AppNode::MatrixColumn(node) = engine.nodes.get(document.columns[&column.id])? else {
                    return None;
                };
                node.preset_link()
                    .is_some_and(|(_, continues)| continues)
                    .then_some((column.axis_index, column.id))
            })
            .collect(),
        column_positions: document
            .snapshot
            .columns
            .iter()
            .map(|column| (column.id, column.axis_index))
            .collect(),
        disabled,
        overrides,
        transitions: document
            .snapshot
            .columns
            .iter()
            .map(|column| (column.id, column.definition.transition))
            .collect(),
    });
    control.cache_configuration(index.clone());
    Ok(index)
}
