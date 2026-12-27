//! Structural edits use the same local track samples and parent inverse as a
//! handle drag. Only the children directly under a removed row change parent.
use super::{
    super::{selector, sequence, visit_tracks},
    *,
};
use crate::media::extensions::geometry::MAX_DEPTH;
use golden_core::{edit::Edit, node::NodeReference};
use std::collections::HashSet;

pub(in crate::media::extensions) struct BoundTrack {
    pub clip: NodeId,
    pub row: NodeId,
    pub target: NodeUuid,
    pub property: String,
}

pub(in crate::media::extensions) struct RemovalEdits {
    pub values: Vec<(NodeId, ParamValue)>,
    pub moves: Vec<Edit>,
}

impl Geometry {
    pub(in crate::media::extensions) fn assembly_tracks(
        &self,
        engine: &AppEngine,
        media: NodeId,
        selected: &HashSet<NodeUuid>,
    ) -> Result<Vec<BoundTrack>, String> {
        let mut tracks = Vec::new();
        if let Some(animation) = &self.animation
            && let Some(target) = &animation.target
        {
            // A disabled clip can be re-enabled later. Include its authored links.
            visit_tracks(engine, sequence::sequence_node(engine, media)?, true, |clip, _, row| {
                let link = bind::reference(engine, Some(bind::field(engine, row, target)?))?;
                if selected.contains(&link.uuid()) {
                    tracks.push(BoundTrack {
                        clip,
                        row,
                        target: link.uuid(),
                        property: selector(engine, row, &animation.property)?,
                    });
                }
                Ok(())
            })?;
        }
        Ok(tracks)
    }
}

impl Compiled {
    pub(in crate::media::extensions) fn removal_values(
        mut self,
        engine: &AppEngine,
        geometry: &Geometry,
        settings: NodeId,
        at: u64,
        removed: &HashSet<NodeUuid>,
    ) -> Result<RemovalEdits, String> {
        let local = self.local_fields(at, &Values::new())?;
        let pose = self.evaluate(local.clone())?;
        let mut desired = Vec::new();
        let mut updates = Vec::new();
        let mut moves = Vec::new();
        let mut previous = HashMap::new();
        for index in 0..self.rows.len() {
            let row = &self.rows[index];
            let Some(parent) = row.parent else { continue };
            if removed.contains(&row.uuid) || !removed.contains(&self.rows[parent].uuid) {
                continue;
            }
            let mut next = Some(parent);
            let mut insertion = parent;
            while let Some(p) = next {
                if !removed.contains(&self.rows[p].uuid) {
                    break;
                }
                insertion = p;
                next = self.rows[p].parent;
            }
            let fields = row.spatial.as_ref().ok_or("Missing row transform")?;
            let frame = next.map_or(Transform::IDENTITY, |p| pose.world[p]);
            desired.extend(edit::world_values(fields, &local, pose.world[index], frame)?);
            if let Some(collection) = self.node_hierarchy {
                let anchor = self.rows[insertion].node;
                moves.push(Edit::MoveNode {
                    node: row.node,
                    new_parent: next.map_or(collection, |p| self.rows[p].node),
                    new_prev_sibling: Some(previous.insert(anchor, row.node).unwrap_or(anchor)),
                });
            } else {
                let link = next.map_or_else(NodeReference::empty, |p| NodeReference::new(self.rows[p].uuid));
                updates.push((
                    fields.parent.ok_or("Missing parent binding")?,
                    ParamValue::Reference(link),
                ));
            }
            self.rows[index].parent = next;
        }
        (self.children, self.order) = bind::topology(&mut self.rows, MAX_DEPTH)?;
        // An attached endpoint becomes a world-space endpoint. Preserve its
        // sampled value, including any previous bounds-center offset.
        if let (Some(camera), Some(paths)) = (&mut self.camera, &geometry.camera) {
            for (endpoint, parent, path, bounds) in [
                (camera.eye, &mut camera.eye_parent, &paths.eye_parent, None),
                (
                    camera.target,
                    &mut camera.target_parent,
                    &paths.target_parent,
                    camera.target_bounds,
                ),
            ] {
                if !parent.is_some_and(|p| removed.contains(&self.rows[p].uuid)) {
                    continue;
                }
                let binding = bind::field(engine, settings, path.as_ref().ok_or("Missing camera attachment")?)?;
                updates.push((binding, ParamValue::Reference(NodeReference::empty())));
                desired.push((endpoint, pose.fields[&endpoint].clone(), false));
                *parent = None;
                if let Some(id) = bounds {
                    self.base.insert(id, ParamValue::Bool(false));
                    updates.push((id, ParamValue::Bool(false)));
                }
            }
        }
        Ok(RemovalEdits {
            values: self.solve(engine, at, &local, desired, updates)?,
            moves,
        })
    }
}
