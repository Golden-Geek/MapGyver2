use super::*;
use crate::media::extensions::source_contract::SurfaceField;
use std::collections::HashSet;

#[derive(Default)]
pub(super) struct Surfaces {
    owners: HashMap<NodeUuid, (NodeId, bool)>,
    targets: HashMap<Path, HashMap<NodeUuid, NodeId>>,
}

impl Surfaces {
    pub(super) fn collect(
        geometry: &Geometry,
        engine: &AppEngine,
        settings: NodeId,
        transforms: NodeId,
    ) -> Result<Self, String> {
        let Some(surface) = &geometry.surface else {
            return Ok(Self::default());
        };
        let members: HashSet<_> = engine
            .authored_collection_rows(transforms)
            .map(|row| row.node_data().meta.uuid)
            .collect();
        let mut result = Self::default();
        let collection = field(engine, settings, &surface.collection)?;
        for row in engine.authored_collection_rows(collection) {
            let owner = reference(engine, Some(field(engine, row.id(), &surface.owner)?))?;
            if owner.projection.is_none()
                && members.contains(&owner.uuid)
                && result
                    .owners
                    .insert(owner.uuid, (row.id(), row.node_data().effective_enabled))
                    .is_some()
            {
                return Err("A spatial row has multiple owned surfaces".into());
            }
        }
        let columns = geometry.columns.iter().filter_map(|column| match column {
            Column::SurfaceField { field, .. } | Column::SurfaceChoice { field, .. } => Some(field),
            _ => None,
        });
        for link in [&surface.bounds_center, &surface.bounds_size]
            .into_iter()
            .chain(columns)
            .filter_map(|field| field.through.as_ref())
        {
            if !result.targets.contains_key(&link.collection) {
                let collection = field(engine, settings, &link.collection)?;
                let targets = engine
                    .authored_collection_rows(collection)
                    .map(|row| (row.node_data().meta.uuid, row.id()))
                    .collect();
                result.targets.insert(link.collection.clone(), targets);
            }
        }
        Ok(result)
    }

    pub(super) fn owner(&self, transform: NodeUuid) -> Option<(NodeId, bool)> {
        self.owners.get(&transform).copied()
    }

    pub(super) fn resolve(
        &self,
        engine: &AppEngine,
        row: Option<NodeId>,
        binding: &SurfaceField,
    ) -> Result<Option<NodeId>, String> {
        let Some(mut row) = row else { return Ok(None) };
        if let Some(link) = &binding.through {
            let target = reference(engine, Some(field(engine, row, &link.link)?))?;
            if target.projection.is_some() {
                return Ok(None);
            }
            let Some(&node) = self.targets[&link.collection].get(&target.uuid) else {
                return Ok(None);
            };
            row = node;
        }
        field(engine, row, &binding.path).map(Some)
    }
}
