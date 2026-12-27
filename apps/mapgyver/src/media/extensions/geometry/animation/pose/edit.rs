//! Resolve world-space handles against a fresh, disposable pose. Re-sample
//! the proposed local values before publishing one undoable Golden edit.
use super::super::{Mode, editor, read, sequence, spatial_angles};
use super::*;
use crate::media::extensions::geometry::graph::MAX_DEPTH;
use golden_core::{edit::Edit, node::NodeReference, parameter::ParameterEventBehaviour};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::media::extensions) enum Action {
    Transform {
        row: NodeUuid,
        position: Option<[f64; 3]>,
        rotation: Option<[f64; 3]>,
        scale: Option<f64>,
    },
    Pivot {
        row: NodeUuid,
        point: [f64; 3],
    },
    Camera {
        eye: Option<[f64; 3]>,
        target: Option<[f64; 3]>,
    },
    Reparent {
        row: NodeUuid,
        parent: Option<NodeUuid>,
        mode: Preserve,
        #[serde(default, rename = "confirmPathChange")]
        confirm: bool,
    },
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::media::extensions) enum Preserve {
    World,
    Local,
}

impl Geometry {
    pub(in crate::media::extensions) fn edit(
        &self,
        engine: &AppEngine,
        media: NodeId,
        at: &str,
        action: Action,
    ) -> Result<Vec<Edit>, String> {
        let at_ns = self.edit_time(engine, media, at)?;
        let graph = self.compile_pose(engine, media, MAX_DEPTH)?;
        let (values, movement) = graph.prepare(engine, at_ns, action)?;
        let mut edits: Vec<_> = movement.into_iter().collect();
        if !values.is_empty() {
            edits.push(Edit::SetParamsAtomic {
                values,
                behaviour: ParameterEventBehaviour::Append,
            });
        }
        Ok(edits)
    }

    pub(in crate::media::extensions) fn edit_time(
        &self,
        engine: &AppEngine,
        media: NodeId,
        at: &str,
    ) -> Result<u64, String> {
        let at_ns = self.paused_time(engine, media)?;
        if at != at_ns.to_string() {
            return Err("The playhead moved. Refresh the spatial editor.".into());
        }
        Ok(at_ns)
    }

    pub(in crate::media::extensions) fn paused_time(&self, engine: &AppEngine, media: NodeId) -> Result<u64, String> {
        if self.animation.is_none() {
            return Ok(0);
        }
        let timeline = sequence::sequence_node(engine, media)?;
        if editor::playing(engine, timeline) {
            return Err("Pause playback to edit the assembly".into());
        }
        let now = std::time::Instant::now();
        let position = sequence::sample_position(timeline, None, now)?;
        sequence::sample_position(timeline, Some(position), now)
    }
}

fn vec3(v: DVec3) -> ParamValue {
    ParamValue::Vec3(v.x, v.y, v.z)
}
fn quaternion(v: DVec3) -> DQuat {
    spatial_quat([v.x, v.y, v.z, 0.])
}
fn angles(q: DQuat) -> DVec3 {
    let [x, y, z, _] = spatial_angles(q);
    DVec3::new(x, y, z)
}

// Use the closest equivalent representation so crossing a branch cut does
// not discard authored turns on unwrapped angular tracks.
fn nearest(q: DQuat, old: DVec3) -> DVec3 {
    let a = angles(q);
    let b = DVec3::new(a.x + 180., 180. - a.y, a.z + 180.);
    let wrap = |v: DVec3| v + ((old - v) / 360.).round() * 360.;
    let (a, b) = (wrap(a), wrap(b));
    if a.distance_squared(old) <= b.distance_squared(old) {
        a
    } else {
        b
    }
}

enum Change {
    Offset(DVec3),
    Rotate(DQuat),
    Scale(f64),
}
impl Change {
    fn apply(&self, old: &ParamValue) -> Result<ParamValue, String> {
        match (self, old) {
            (Self::Offset(delta), ParamValue::Vec3(x, y, z)) => Ok(vec3(DVec3::new(*x, *y, *z) + *delta)),
            (Self::Rotate(delta), ParamValue::Vec3(x, y, z)) => {
                let v = DVec3::new(*x, *y, *z);
                Ok(vec3(nearest(*delta * quaternion(v), v)))
            }
            (Self::Scale(ratio), ParamValue::Float(value)) => Ok(ParamValue::Float(value * ratio)),
            _ => Err("Incompatible spatial parameter".into()),
        }
    }
}

pub(super) type Desired = (NodeId, ParamValue, bool);
type TransformEdit = (Vec<(NodeId, ParamValue)>, Option<Edit>);

pub(super) fn world_values(
    fields: &SpatialFields,
    local: &Values,
    world: Transform,
    new: Transform,
) -> Result<[Desired; 3], String> {
    let pivot = fields.pivot.map(|p| vector(local, p)).transpose()?.unwrap_or_default();
    Ok([
        (fields.position, vec3(new.local_point(world.point(pivot))), false),
        (
            fields.rotation,
            vec3(angles(new.rotation.conjugate() * world.rotation)),
            true,
        ),
        (fields.scale, ParamValue::Float(world.scale / new.scale), false),
    ])
}

impl Compiled {
    pub(in crate::media::extensions::geometry) fn links(&self) -> Vec<[NodeId; 3]> {
        let mut links: Vec<_> = self
            .tracks
            .iter()
            .flat_map(|(id, t)| t.layer.entries.iter().map(move |track| [track.clip, track.row, *id]))
            .collect();
        links.sort_unstable_by_key(|[clip, row, field]| (clip.0, row.0, field.0));
        links
    }
    fn prepare(mut self, engine: &AppEngine, at: u64, action: Action) -> Result<TransformEdit, String> {
        let local = self.local_fields(at, &Values::new())?;
        let pose = self.evaluate(local.clone())?;
        let mut desired = Vec::new();
        let mut updates = Vec::new();
        let mut movement = None;
        if let Action::Camera { eye, target } = action {
            let camera = self.camera.as_ref().ok_or("Missing camera")?;
            for ((id, frame), point) in camera.frames(&pose)?.into_iter().zip([eye, target]) {
                if let Some(point) = point {
                    desired.push((id, vec3(frame.local_point(point.into())), false));
                }
            }
        } else {
            let uuid = match action {
                Action::Transform { row, .. } | Action::Pivot { row, .. } | Action::Reparent { row, .. } => row,
                Action::Camera { .. } => unreachable!(),
            };
            let index = self.index(uuid).ok_or("Unknown assembly member")?;
            let row = &self.rows[index];
            let fields = row.spatial.as_ref().ok_or("Row has no spatial binding")?;
            let world = pose.world[index];
            let frame = |p: Option<usize>| p.map_or(Transform::IDENTITY, |p| pose.world[p]);
            let parent = frame(row.parent);
            match action {
                Action::Transform {
                    position,
                    rotation,
                    scale,
                    ..
                } => {
                    if let Some(point) = position {
                        desired.push((fields.position, vec3(parent.local_point(point.into())), false));
                    }
                    if let Some(rotation) = rotation {
                        let q = parent.rotation.conjugate() * quaternion(rotation.into());
                        desired.push((fields.rotation, vec3(angles(q)), true));
                    }
                    if let Some(scale) = scale {
                        desired.push((fields.scale, ParamValue::Float(scale / parent.scale), false));
                    }
                }
                Action::Pivot { point, .. } => {
                    let pivot = fields.pivot.ok_or("This object has no pivot control")?;
                    desired.push((pivot, vec3(world.local_point(point.into())), false));
                    desired.push((fields.position, vec3(parent.local_point(point.into())), false));
                }
                Action::Reparent {
                    parent, mode, confirm, ..
                } => {
                    let next = parent
                        .map(|p| self.index(p).ok_or("Unknown attachment parent"))
                        .transpose()?;
                    if next == row.parent {
                        return Err("This is already the parent".into());
                    }
                    if !self.tracks.is_empty() && !confirm {
                        return Err("Reparenting can change the animated path. Confirm the change first.".into());
                    }
                    if matches!(mode, Preserve::World) {
                        desired.extend(world_values(fields, &local, world, frame(next))?);
                    }
                    if let Some(collection) = self.node_hierarchy {
                        let new_parent = next.map_or(collection, |p| self.rows[p].node);
                        movement = Some(Edit::MoveNode {
                            node: row.node,
                            new_parent,
                            new_prev_sibling: engine
                                .nodes
                                .get(new_parent)
                                .and_then(|node| node.node_data().last_child),
                        });
                    } else {
                        let binding = fields.parent.ok_or("This object has no parent binding")?;
                        let reference = parent.map_or_else(NodeReference::empty, NodeReference::new);
                        updates.push((binding, ParamValue::Reference(reference)));
                    }
                    self.rows[index].parent = next;
                    (self.children, self.order) = bind::topology(&mut self.rows, MAX_DEPTH)?;
                }
                Action::Camera { .. } => unreachable!(),
            }
        }
        if desired.is_empty() && updates.is_empty() && movement.is_none() {
            return Err("Missing handle value".into());
        }
        Ok((self.solve(engine, at, &local, desired, updates)?, movement))
    }

    pub(super) fn solve(
        &mut self,
        engine: &AppEngine,
        at: u64,
        local: &Values,
        desired: Vec<Desired>,
        mut updates: Vec<(NodeId, ParamValue)>,
    ) -> Result<Vec<(NodeId, ParamValue)>, String> {
        for (id, value, rotation) in &desired {
            self.adjust(engine, local, *id, value, *rotation, &mut updates)?;
        }
        self.evaluate(self.base.clone())?;
        let sampled = self.local_fields(at, &Values::new())?;
        self.evaluate(sampled.clone())?;
        for (id, value, rotation) in desired {
            let matches = match value {
                ParamValue::Vec3(x, y, z) => {
                    let wanted = DVec3::new(x, y, z);
                    let actual = vector(&sampled, id)?;
                    if rotation {
                        quaternion(wanted).dot(quaternion(actual)).abs() > 1. - 1e-10
                    } else {
                        wanted.abs_diff_eq(actual, 1e-8)
                    }
                }
                ParamValue::Float(v) => (v - scalar(&sampled, id)?).abs() < 1e-8,
                _ => false,
            };
            if !matches {
                return Err("The active tracks cannot reproduce this edit at the playhead".into());
            }
        }
        Ok(updates)
    }

    // Shift absolute endpoints along with the base. Additive channels keep
    // their offsets, except when the unit of length itself changes (scale).
    fn adjust(
        &mut self,
        engine: &AppEngine,
        local: &Values,
        id: NodeId,
        value: &ParamValue,
        rotation: bool,
        updates: &mut Vec<(NodeId, ParamValue)>,
    ) -> Result<(), String> {
        let motion = self.tracks.iter_mut().find(|(target, _)| *target == id).map(|(_, m)| m);
        let change = match value {
            ParamValue::Vec3(x, y, z) => {
                let old = vector(local, id)?;
                let wanted = DVec3::new(*x, *y, *z);
                if rotation {
                    let q = quaternion(wanted);
                    if q.dot(quaternion(old)).abs() > 1. - 1e-15 {
                        return Ok(());
                    }
                    if motion
                        .as_ref()
                        .is_some_and(|m| m.layer.entries[0].mode == Mode::SpatialRotation)
                    {
                        Change::Rotate(q * quaternion(old).conjugate())
                    } else {
                        Change::Offset(nearest(q, old) - old)
                    }
                } else {
                    Change::Offset(wanted - old)
                }
            }
            ParamValue::Float(scale) if *scale > 0. => Change::Scale(scale / scalar(local, id)?),
            _ => return Err("Invalid spatial value".into()),
        };
        let mut update = |field| -> Result<ParamValue, String> {
            let old = read(engine, field).ok_or("Missing spatial parameter")?;
            let next = change.apply(&old)?;
            let node = engine.nodes.get(field).ok_or("Missing spatial parameter")?;
            if node.engine_prepare_param_value(next.clone())? != next {
                return Err("The edit exceeds a parameter limit".into());
            }
            if next != old {
                updates.push((field, next.clone()));
            }
            Ok(next)
        };
        self.base.insert(id, update(id)?);
        if let Some(motion) = motion {
            for track in &motion.layer.entries {
                if track.additive && !matches!(change, Change::Scale(_)) {
                    continue;
                }
                let segment = motion.segments.get_mut(&track.row).ok_or("Missing track segment")?;
                for (field, lanes) in track.endpoints.into_iter().zip([&mut segment.from, &mut segment.to]) {
                    let value = update(field)?;
                    *lanes = super::super::Lanes::from_value(&value)
                        .ok_or("Invalid endpoint")?
                        .values;
                }
            }
        }
        Ok(())
    }
}
