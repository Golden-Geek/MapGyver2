//! A compiled source-2 pose belongs to one immutable media capture. No
//! project, package callback or field-path traversal is needed at sample time.
use super::{AppEngine, Node, NodeId, NodeUuid, ParamValue, frame::TimedValues, spatial_quat};
use crate::media::extensions::source_contract::Geometry;
use glam::{DMat3, DQuat, DVec3};
use golden_core::extensions::LocalId;
use golden_timeline::extensions::PreparedBlockFade;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

pub(in crate::media::extensions) mod assembly;
mod bind;
mod draw;
mod edit;
pub use draw::Draw;
pub(in crate::media::extensions) use edit::Action;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform {
    /// Origin after pivot compensation, in metres.
    pub origin: DVec3,
    pub rotation: DQuat,
    pub scale: f64,
}

impl Transform {
    pub const IDENTITY: Self = Self {
        origin: DVec3::ZERO,
        rotation: DQuat::IDENTITY,
        scale: 1.,
    };

    pub fn point(self, local: DVec3) -> DVec3 {
        self.origin + self.rotation * (local * self.scale)
    }

    pub fn local_point(self, world: DVec3) -> DVec3 {
        (self.rotation.conjugate() * (world - self.origin)) / self.scale
    }

    fn compose(self, local: Self) -> Result<Self, String> {
        let world = Self {
            origin: self.point(local.origin),
            rotation: (self.rotation * local.rotation).normalize(),
            scale: self.scale * local.scale,
        };
        if !world.origin.is_finite() || !world.rotation.is_finite() || !world.scale.is_finite() || world.scale <= 0. {
            return Err("Invalid accumulated transform".into());
        }
        Ok(world)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub min: DVec3,
    pub max: DVec3,
}
impl Bounds {
    pub fn center(self) -> DVec3 {
        self.min * 0.5 + self.max * 0.5
    }
    fn transformed(center: DVec3, size: DVec3, world: Transform) -> Result<Self, String> {
        if size.min_element() < 0. {
            return Err("Negative local bounds size".into());
        }
        let center = world.point(center);
        // Absolute basis lengths project the local box onto each world axis.
        let basis = DMat3::from_quat(world.rotation);
        let half = (basis.x_axis.abs() * size.x + basis.y_axis.abs() * size.y + basis.z_axis.abs() * size.z)
            * (0.5 * world.scale);
        let bounds = Self {
            min: center - half,
            max: center + half,
        };
        if !bounds.min.is_finite() || !bounds.max.is_finite() {
            return Err("Non-finite world bounds".into());
        }
        Ok(bounds)
    }
    fn include(&mut self, other: Self) {
        self.min = self.min.min(other.min);
        self.max = self.max.max(other.max);
    }
}

#[derive(Debug)]
pub struct SpatialFields {
    pub position: NodeId,
    pub rotation: NodeId,
    pub scale: NodeId,
    pub pivot: Option<NodeId>,
    pub parent: Option<NodeId>,
    pub center: NodeId,
    pub size: NodeId,
    pub drawable: NodeId,
}

impl SpatialFields {
    fn local(&self, fields: &Values) -> Result<Transform, String> {
        let position = vector(fields, self.position)?;
        let pivot = self.pivot.map(|p| vector(fields, p)).transpose()?.unwrap_or_default();
        let scale = scalar(fields, self.scale)?;
        if scale <= 0. {
            return Err("Spatial scale must be positive".into());
        }
        let angles = vector(fields, self.rotation)?;
        let rotation = spatial_quat([angles.x, angles.y, angles.z, 0.]);
        Ok(Transform {
            origin: position - rotation * (pivot * scale),
            rotation,
            scale,
        })
    }
}

#[derive(Debug)]
pub struct Row {
    pub uuid: NodeUuid,
    pub node: NodeId,
    pub parent: Option<usize>,
    pub spatial: Option<SpatialFields>,
    columns: Vec<BoundColumn>,
    surface_ready: bool,
    enabled: bool,
    children: std::ops::Range<usize>,
}

#[derive(Debug)]
enum BoundColumn {
    Computed,
    Field(NodeId),
    Scalar(f32),
}

struct Camera {
    eye: NodeId,
    target: NodeId,
    eye_parent: Option<usize>,
    target_parent: Option<usize>,
    target_bounds: Option<NodeId>,
    fov: Option<NodeId>,
    focus: Option<Focus>,
}

#[derive(Clone, Copy)]
enum Focus {
    Field(NodeId),
    Fallback(f32),
}

impl Focus {
    fn value(self, pose: &Pose) -> Result<f64, String> {
        let value = match self {
            Self::Field(id) => scalar(&pose.fields, id)?,
            Self::Fallback(value) => f64::from(value),
        };
        if !value.is_finite() || value <= 0. {
            return Err("Invalid camera focus distance".into());
        }
        Ok(value)
    }
}

pub type Values = HashMap<NodeId, ParamValue>;

fn vector(values: &Values, id: NodeId) -> Result<DVec3, String> {
    match values.get(&id) {
        Some(ParamValue::Vec3(x, y, z)) => Ok(DVec3::new(*x, *y, *z)),
        _ => Err("Expected Vec3 pose field".into()),
    }
}
fn scalar(values: &Values, id: NodeId) -> Result<f64, String> {
    match values.get(&id) {
        Some(ParamValue::Float(n)) => Ok(*n),
        _ => Err("Expected Float pose field".into()),
    }
}
fn flag(values: &Values, id: NodeId) -> Result<bool, String> {
    match values.get(&id) {
        Some(ParamValue::Bool(b)) => Ok(*b),
        _ => Err("Expected Boolean pose field".into()),
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Clock {
    Playback,
    Paused,
    Nested,
    Draft,
    Recording,
    Export,
}

/// One local timeline position in nanoseconds. Leave view unset when only
/// the raster selector changes, so compatible passes can share one sample.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sample {
    pub clock: Clock,
    pub at_ns: u64,
    pub view: Option<u32>,
}

#[derive(Debug)]
pub struct Pose {
    pub fields: Values,
    pub world: Vec<Transform>,
    pub active: Vec<bool>,
    pub drawable: Vec<bool>,
    /// Draw indices map back to dense authored row indices.
    pub draw_rows: Vec<usize>,
    pub surface_bounds: Vec<Option<Bounds>>,
    pub aggregate: Vec<Option<Bounds>>,
}

struct Cached {
    key: Sample,
    inputs: Values,
    overrides: Values,
    pose: Arc<Pose>,
}

pub struct Compiled {
    columns: Vec<crate::media::extensions::source_contract::Column>,
    node_hierarchy: Option<NodeId>,
    rows: Vec<Row>,
    indices: HashMap<NodeUuid, usize>,
    children: Vec<usize>,
    order: Vec<usize>,
    uniforms: Vec<NodeId>,
    uniform_choices: Vec<(NodeId, Vec<LocalId>)>,
    optional_uniforms: Vec<(Option<NodeId>, [f32; 4])>,
    camera: Option<Camera>,
    base: Values,
    tracks: Vec<(NodeId, TimedValues)>,
    fade: Option<PreparedBlockFade>,
    last: Mutex<Option<Cached>>,
}

impl Compiled {
    pub fn node_hierarchy(&self) -> Option<NodeId> {
        self.node_hierarchy
    }
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }
    pub fn uniforms(&self) -> &[NodeId] {
        &self.uniforms
    }
    pub(in crate::media::extensions) fn focus(&self, pose: &Pose) -> Result<Option<f64>, String> {
        self.camera
            .as_ref()
            .and_then(|camera| camera.focus)
            .map(|focus| focus.value(pose))
            .transpose()
    }
    pub fn index(&self, id: NodeUuid) -> Option<usize> {
        self.indices.get(&id).copied()
    }
    pub fn children(&self, row: usize) -> &[usize] {
        &self.children[self.rows[row].children.clone()]
    }

    /// Inputs are already-sampled Golden parameters. Editor overrides apply
    /// after typed tracks, before hierarchy evaluation. Neither mutates the base.
    pub fn sample(&self, key: Sample, inputs: &Values, overrides: &Values) -> Result<Arc<Pose>, String> {
        let mut last = self.last.lock().map_err(|_| "Pose cache unavailable")?;
        if let Some(hit) = last.as_ref()
            && hit.key == key
            && &hit.inputs == inputs
            && &hit.overrides == overrides
        {
            return Ok(hit.pose.clone());
        }
        let mut fields = self.local_fields(key.at_ns, inputs)?;
        for (&id, value) in overrides {
            assign(&mut fields, id, value)?;
        }
        let pose = Arc::new(self.evaluate(fields)?);
        *last = Some(Cached {
            key,
            inputs: inputs.clone(),
            overrides: overrides.clone(),
            pose: pose.clone(),
        });
        Ok(pose)
    }

    fn local_fields(&self, at_ns: u64, inputs: &Values) -> Result<Values, String> {
        let mut fields = self.base.clone();
        for (&id, value) in inputs {
            // Sequence samples can include unrelated media and controls.
            if fields.contains_key(&id) {
                assign(&mut fields, id, value)?;
            }
        }
        let mut active = Vec::new();
        for (id, motion) in &self.tracks {
            if let Some(value) = motion.sample(at_ns, &fields[id], self.fade.as_ref(), &mut active)? {
                fields.insert(*id, value);
            }
        }
        Ok(fields)
    }

    fn evaluate(&self, fields: Values) -> Result<Pose, String> {
        let n = self.rows.len();
        let mut pose = Pose {
            fields,
            world: vec![Transform::IDENTITY; n],
            active: vec![false; n],
            drawable: vec![false; n],
            draw_rows: Vec::with_capacity(n),
            surface_bounds: vec![None; n],
            aggregate: vec![None; n],
        };
        for &i in &self.order {
            let row = &self.rows[i];
            let active = row.enabled && row.parent.is_none_or(|p| pose.active[p]);
            pose.active[i] = active;
            pose.drawable[i] = active;
            if let Some(s) = &row.spatial {
                let parent = row.parent.map_or(Transform::IDENTITY, |p| pose.world[p]);
                let world = parent.compose(s.local(&pose.fields)?)?;
                pose.world[i] = world;
                let bounds =
                    Bounds::transformed(vector(&pose.fields, s.center)?, vector(&pose.fields, s.size)?, world)?;
                pose.drawable[i] = flag(&pose.fields, s.drawable)? && row.surface_ready && active;
                if pose.drawable[i] {
                    pose.surface_bounds[i] = Some(bounds);
                    pose.aggregate[i] = Some(bounds);
                }
            }
        }
        for &i in self.order.iter().rev() {
            if let (Some(p), Some(bounds)) = (self.rows[i].parent, pose.aggregate[i]) {
                match &mut pose.aggregate[p] {
                    Some(parent) => parent.include(bounds),
                    slot => *slot = Some(bounds),
                }
            }
        }
        pose.draw_rows.extend((0..n).filter(|&i| pose.drawable[i]));
        if let Some(camera) = &self.camera {
            camera.resolve(&mut pose)?;
        }
        Ok(pose)
    }
}

fn assign(fields: &mut Values, id: NodeId, value: &ParamValue) -> Result<(), String> {
    let field = fields.get_mut(&id).ok_or("Unknown pose field")?;
    if std::mem::discriminant(value) != std::mem::discriminant(field) || super::Lanes::from_value(value).is_none() {
        return Err("Incompatible or non-finite pose value".into());
    }
    *field = value.clone();
    Ok(())
}

impl Camera {
    fn frames(&self, pose: &Pose) -> Result<[(NodeId, Transform); 2], String> {
        let bounds = self
            .target_bounds
            .map(|id| flag(&pose.fields, id))
            .transpose()?
            .unwrap_or(false);
        if bounds && self.target_parent.is_none() {
            return Err("Missing camera bounds target".into());
        }
        let mut frames = [(self.eye, Transform::IDENTITY), (self.target, Transform::IDENTITY)];
        for ((_, transform), (index, frame)) in frames
            .iter_mut()
            .zip([(self.eye_parent, false), (self.target_parent, bounds)])
        {
            if let Some(index) = index {
                if !pose.active[index] {
                    return Err("Inactive camera attachment".into());
                }
                let mut world = pose.world[index];
                if frame {
                    world.origin = pose.aggregate[index].ok_or("Empty camera bounds target")?.center();
                }
                *transform = world;
            }
        }
        Ok(frames)
    }

    fn resolve(&self, pose: &mut Pose) -> Result<(), String> {
        for (id, world) in self.frames(pose)? {
            let point = world.point(vector(&pose.fields, id)?);
            if !point.is_finite() {
                return Err("Invalid camera attachment".into());
            }
            pose.fields.insert(id, ParamValue::Vec3(point.x, point.y, point.z));
        }
        if let Some(fov) = self.fov {
            let degrees = scalar(&pose.fields, fov)?;
            if degrees <= 0. || degrees >= 180. {
                return Err("Invalid camera field of view".into());
            }
        }
        if let Some(focus) = self.focus {
            focus.value(pose)?;
        }
        Ok(())
    }
}
