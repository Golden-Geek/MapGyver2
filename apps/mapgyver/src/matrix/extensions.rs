//! Index spans by column ranges so a long extension does not allocate one entry per Cell.
use super::{document::Document, protocol::*};
use std::{
    collections::{BTreeMap, HashMap},
    ops::Range,
};

#[derive(Clone, Copy)]
pub(super) struct Origin {
    pub column: ColumnId,
    pub cell: CellId,
    position: usize,
}

#[derive(Default)]
pub(super) struct Extensions {
    base: usize,
    columns: HashMap<ColumnId, usize>,
    rows: HashMap<LayerId, usize>,
    ranges: HashMap<usize, BTreeMap<usize, Origin>>,
}

impl Extensions {
    pub fn build(document: &Document) -> Self {
        let spans = document
            .snapshot
            .cells
            .iter()
            .filter(|cell| cell.media.is_some() && cell.definition.settings.extend > 0);
        if spans.clone().next().is_none() {
            return Self::default();
        }
        let mut index = Self {
            base: document.snapshot.columns.len().next_power_of_two(),
            columns: document
                .snapshot
                .columns
                .iter()
                .enumerate()
                .map(|(position, column)| (column.id, position))
                .collect(),
            rows: HashMap::new(),
            ranges: HashMap::new(),
        };
        for (order, item) in document.snapshot.items.iter().enumerate() {
            if let MatrixItemId::Layer { id } = item.id {
                index.rows.insert(id, order);
            }
        }
        for cell in spans {
            let count = cell.definition.settings.extend as usize;
            let column = cell.definition.column;
            let position = index.columns[&column];
            let origin = Origin {
                column,
                cell: cell.id,
                position,
            };
            let mut start = index.base + position + 1;
            let mut end = index.base + (position + 1 + count).min(index.columns.len());
            // Store the span in the largest aligned ranges that fit inside it.
            while start < end {
                if start % 2 == 1 {
                    index.insert(start, cell.layer, origin);
                    start += 1;
                }
                if end % 2 == 1 {
                    end -= 1;
                    index.insert(end, cell.layer, origin);
                }
                start /= 2;
                end /= 2;
            }
        }
        index
    }

    fn insert(&mut self, range: usize, layer: LayerId, origin: Origin) {
        let current = self
            .ranges
            .entry(range)
            .or_default()
            .entry(self.rows[&layer])
            .or_insert(origin);
        if origin.position > current.position {
            *current = origin;
        }
    }

    fn covering(&self, column: ColumnId) -> impl Iterator<Item = &BTreeMap<usize, Origin>> {
        self.columns
            .get(&column)
            .map(|position| self.base + position)
            .into_iter()
            .flat_map(|leaf| std::iter::successors(Some(leaf), |&node| (node > 1).then_some(node / 2)))
            .filter_map(|node| self.ranges.get(&node))
    }

    pub fn at(&self, layer: LayerId, column: ColumnId) -> Option<Origin> {
        let row = *self.rows.get(&layer)?;
        self.next(column, row..row + 1).map(|(_, origin)| origin)
    }

    pub fn next(&self, column: ColumnId, rows: Range<usize>) -> Option<(usize, Origin)> {
        self.covering(column)
            .filter_map(|range| range.range(rows.clone()).next())
            .map(|(&row, &origin)| (row, origin))
            .min_by_key(|(row, origin)| (*row, std::cmp::Reverse(origin.position)))
    }
}
