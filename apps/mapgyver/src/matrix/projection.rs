//! Immutable sparse lookup index, rebuilt on edits rather than on launches or frames.
use super::{document::Document, extensions::Extensions, protocol::*};
use crate::{
    app::{AppEngine, AppNode},
    media::{MediaSource, protocol::ChannelReference},
};
use golden_core::node::Node;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    ops::Range,
};
pub(crate) struct RenderItem {
    pub channel: ChannelReference,
    pub parent: Option<GroupId>,
    pub settings: CompositeSettings,
    pub layer: Option<LayerSettings>,
    pub enabled: bool,
    pub order: usize,
    pub end: usize,
}
pub(crate) struct RenderIndex {
    pub applications: std::sync::Arc<super::application_axis::ApplicationAxis>,
    pub items: HashMap<MatrixItemId, RenderItem>,
    cells: HashMap<ColumnId, BTreeMap<usize, CellSource>>,
    extensions: Extensions,
    disabled_cells: HashSet<(LayerId, ColumnId)>,
    pub column_enabled: HashMap<ColumnId, bool>,
}
#[derive(Clone, Copy)]
pub(crate) struct CellSource {
    pub layer: LayerId,
    pub source: MediaSource,
    pub version: u64,
    pub settings: CellSettings,
}
impl RenderIndex {
    pub(super) fn build(
        engine: &AppEngine,
        document: &Document,
        control: &super::playback::PlaybackControl,
    ) -> Result<Self, String> {
        let mut items = HashMap::with_capacity(document.snapshot.items.len());
        let mut groups = Vec::<MatrixItemId>::new();
        for (order, item) in document.snapshot.items.iter().enumerate() {
            while groups
                .last()
                .is_some_and(|id| Some(*id) != item.parent.map(|id| MatrixItemId::Group { id }))
            {
                let entry: &mut RenderItem = items.get_mut(&groups.pop().unwrap()).unwrap();
                entry.end = order;
            }
            let Some(AppNode::MatrixElement(node)) = engine.nodes.get(document.items[&item.id]) else {
                unreachable!()
            };
            items.insert(
                item.id,
                RenderItem {
                    channel: item.channel,
                    parent: item.parent,
                    settings: item.settings.clone(),
                    layer: item.layer,
                    enabled: node.node_data().effective_enabled,
                    order,
                    end: order + 1,
                },
            );
            if matches!(item.id, MatrixItemId::Group { .. }) {
                groups.push(item.id);
            }
        }
        for id in groups {
            items.get_mut(&id).unwrap().end = document.snapshot.items.len();
        }
        let mut cells = HashMap::<ColumnId, BTreeMap<usize, CellSource>>::new();
        for cell in &document.snapshot.cells {
            let AppNode::MatrixCell(node) = engine
                .nodes
                .get(document.cells[&(cell.layer, cell.definition.column)])
                .unwrap()
            else {
                unreachable!()
            };
            if cell.media.is_some() {
                let source = node.selection(engine).expect("validated Cell media").unwrap();
                let entry = &items[&MatrixItemId::Layer { id: cell.layer }];
                if !entry.enabled || entry.settings.opacity == 0.0 {
                    continue;
                }
                cells.entry(cell.definition.column).or_default().insert(
                    items[&MatrixItemId::Layer { id: cell.layer }].order,
                    CellSource {
                        layer: cell.layer,
                        source,
                        version: node.source_version(),
                        settings: CellSettings {
                            enabled: node.node_data().effective_enabled,
                            ..cell.definition.settings
                        },
                    },
                );
            }
        }
        Ok(Self {
            extensions: Extensions::build(document),
            disabled_cells: document
                .snapshot
                .cells
                .iter()
                .filter(|cell| !cell.definition.settings.enabled)
                .map(|cell| (cell.layer, cell.definition.column))
                .collect(),
            column_enabled: document
                .columns
                .iter()
                .map(|(column, id)| {
                    (
                        *column,
                        engine
                            .nodes
                            .get(*id)
                            .expect("validated Column")
                            .node_data()
                            .effective_enabled,
                    )
                })
                .collect(),
            applications: super::application_axis::for_document(engine, document, control)?,
            items,
            cells,
        })
    }

    pub(super) fn cell(&self, layer: LayerId, column: ColumnId, order: usize) -> Option<CellSource> {
        if let Some(cell) = self.cells.get(&column).and_then(|cells| cells.get(&order)) {
            return Some(*cell);
        }
        let origin = self.extensions.at(layer, column)?;
        self.extended_cell(column, origin.column, order)
    }

    fn extended_cell(&self, column: ColumnId, origin: ColumnId, order: usize) -> Option<CellSource> {
        let mut cell = *self.cells.get(&origin)?.get(&order)?;
        cell.settings.enabled &= !self.disabled_cells.contains(&(cell.layer, column));
        Some(cell)
    }

    pub(super) fn next_cell(&self, column: ColumnId, orders: Range<usize>) -> Option<(usize, Option<CellSource>)> {
        let exact = self
            .cells
            .get(&column)
            .and_then(|cells| cells.range(orders.clone()).next());
        match (exact, self.extensions.next(column, orders)) {
            (Some((&order, cell)), extension) if extension.is_none_or(|(next, _)| order <= next) => {
                Some((order, Some(*cell)))
            }
            (_, Some((order, origin))) => Some((order, self.extended_cell(column, origin.column, order))),
            _ => None,
        }
    }
}

pub(super) fn index(
    engine: &AppEngine,
    media: crate::media::protocol::MediaId,
    control: &super::playback::PlaybackControl,
) -> Result<std::sync::Arc<RenderIndex>, String> {
    if let Some(index) = control.cached() {
        return Ok(index);
    }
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
    let index = std::sync::Arc::new(RenderIndex::build(engine, &document, control)?);
    control.cache(index.clone());
    Ok(index)
}
