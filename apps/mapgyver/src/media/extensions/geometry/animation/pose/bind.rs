use super::super::{Lanes, Mode, Track, live_field, read, selector, sequence, visit_tracks};
use super::*;
use crate::media::extensions::{
    input::choice_lane,
    settings_node,
    source_contract::{Animation, Column, Mode as Interpolation, Path, Role, TransformRows},
};
use golden_core::node::NodeReference;
use golden_timeline::{Block, extensions::prepare_block_fade};
use std::cell::OnceCell;

mod surfaces;
use surfaces::Surfaces;

impl Geometry {
    /// Bind one prepared declaration to the settings and timeline of the
    /// same media. Recompile on a source revision, never per output view.
    pub fn compile_pose(&self, engine: &AppEngine, media: NodeId, max_depth: usize) -> Result<Compiled, String> {
        let settings = settings_node(engine, media).ok_or("Missing source settings")?;
        let mut tracks = Vec::new();
        if self.animation.is_some() {
            let timeline = sequence::sequence_node(engine, media)?;
            visit_tracks(engine, timeline, true, |clip, block, row| {
                tracks.push((clip, block, row));
                Ok(())
            })?;
        }
        compile(self, engine, settings, max_depth, tracks)
    }
}

pub(super) fn field(engine: &AppEngine, root: NodeId, path: &Path) -> Result<NodeId, String> {
    live_field(engine, root, path).ok_or_else(|| format!("Missing field {path:?} on {root:?}"))
}

pub(super) fn reference(engine: &AppEngine, id: Option<NodeId>) -> Result<NodeReference, String> {
    let Some(id) = id else {
        return Ok(NodeReference::empty());
    };
    match read(engine, id) {
        Some(ParamValue::Reference(r)) => Ok(r),
        _ => Err("Expected direct reference".into()),
    }
}

fn numeric(engine: &AppEngine, values: &mut Values, root: NodeId, path: &Path) -> Result<NodeId, String> {
    bind_numeric(engine, values, field(engine, root, path)?)
}

fn bind_numeric(engine: &AppEngine, values: &mut Values, id: NodeId) -> Result<NodeId, String> {
    if let std::collections::hash_map::Entry::Vacant(slot) = values.entry(id) {
        let value = read(engine, id).ok_or("Missing pose parameter")?;
        Lanes::from_value(&value).ok_or("Invalid numeric pose field")?;
        slot.insert(value);
    }
    Ok(id)
}

pub(super) fn compile(
    geometry: &Geometry,
    engine: &AppEngine,
    settings: NodeId,
    max_depth: usize,
    tracks: Vec<(NodeId, Block, NodeId)>,
) -> Result<Compiled, String> {
    let mut base = Values::new();
    let mut rows = Vec::new();
    let mut node_hierarchy = None;
    if let Some(path) = &geometry.collection {
        let collection = field(engine, settings, path)?;
        if geometry.spatial.as_ref().is_some_and(|spatial| spatial.node_hierarchy) {
            node_hierarchy = Some(collection);
        }
        let surfaces = Surfaces::collect(geometry, engine, settings, collection)?;
        for row in engine.authored_collection_rows(collection) {
            let uuid = row.node_data().meta.uuid;
            let owned = surfaces.owner(uuid);
            let surface_node = owned.map(|(node, _)| node);
            let mut bind = |path: &Path| numeric(engine, &mut base, row.id(), path);
            let mut spatial = match &geometry.spatial {
                Some(s) => Some(SpatialFields {
                    parent: s.parent.as_ref().map(|p| field(engine, row.id(), p)).transpose()?,
                    pivot: s.pivot.as_ref().map(&mut bind).transpose()?,
                    position: bind(&s.position)?,
                    rotation: bind(&s.rotation)?,
                    scale: bind(&s.scale)?,
                    center: bind(&s.bounds_center)?,
                    size: bind(&s.bounds_size)?,
                    drawable: bind(&s.drawable)?,
                }),
                None => None,
            };
            let mut surface_ready = true;
            if let (Some(s), Some(surface), Some((node, enabled))) = (&mut spatial, &geometry.surface, owned) {
                let center = surfaces.resolve(engine, surface_node, &surface.bounds_center)?;
                let size = surfaces.resolve(engine, surface_node, &surface.bounds_size)?;
                surface_ready = enabled && center.is_some() && size.is_some();
                s.drawable = numeric(engine, &mut base, node, &surface.visible)?;
                if let (Some(center), Some(size)) = (center, size) {
                    s.center = bind_numeric(engine, &mut base, center)?;
                    s.size = bind_numeric(engine, &mut base, size)?;
                }
            }
            let columns = geometry
                .columns
                .iter()
                .map(|column| {
                    let mut row_field = |path| numeric(engine, &mut base, row.id(), path).map(BoundColumn::Field);
                    Ok(match column {
                        Column::Field { path } => row_field(path)?,
                        Column::BoundsCenter => {
                            BoundColumn::Field(spatial.as_ref().ok_or("Missing spatial bounds")?.center)
                        }
                        Column::BoundsSize => {
                            BoundColumn::Field(spatial.as_ref().ok_or("Missing spatial bounds")?.size)
                        }
                        Column::SurfaceField { field, fallback } => {
                            if let Some(id) = surfaces.resolve(engine, surface_node, field)? {
                                BoundColumn::Field(bind_numeric(engine, &mut base, id)?)
                            } else if let Some(path) = fallback {
                                row_field(path)?
                            } else {
                                BoundColumn::Scalar(0.)
                            }
                        }
                        Column::SurfaceChoice { field, keys } => {
                            let selected = match surfaces.resolve(engine, surface_node, field)? {
                                Some(id) => read(engine, id)
                                    .and_then(|value| choice_lane(&value, keys))
                                    .ok_or("Expected enum surface field")?,
                                None => 0.,
                            };
                            BoundColumn::Scalar(selected)
                        }
                        _ => BoundColumn::Computed,
                    })
                })
                .collect::<Result<_, String>>()?;
            rows.push(Row {
                uuid,
                node: row.id(),
                enabled: row.node_data().effective_enabled,
                spatial,
                columns,
                surface_ready,
                parent: None,
                children: 0..0,
            });
        }
    }
    let members = TransformRows::new(rows.iter().map(|row| row.uuid))?;
    let indices: HashMap<_, _> = rows.iter().enumerate().map(|(i, row)| (row.uuid, i)).collect();
    for row in &mut rows {
        if let Some(collection) = node_hierarchy {
            let parent = engine
                .nodes
                .get(row.node)
                .and_then(|node| node.node_data().parent)
                .ok_or("Missing spatial row parent")?;
            if parent != collection {
                let parent = engine.nodes.get(parent).ok_or("Missing spatial parent node")?;
                row.parent = Some(
                    *indices
                        .get(&parent.node_data().meta.uuid)
                        .ok_or("Spatial parent is outside the collection")?,
                );
            }
        } else if let Some(s) = &row.spatial {
            let parent = reference(engine, s.parent)?;
            row.parent = members.parent(row.uuid, &parent)?.map(|uuid| indices[&uuid]);
        }
    }
    let (children, order) = topology(&mut rows, max_depth)?;
    let mut bind = |path: &Path| numeric(engine, &mut base, settings, path);
    let uniforms = geometry.uniforms.iter().map(&mut bind).collect::<Result<_, _>>()?;
    // The camera is a sink. References can only point into this transform
    // graph, which cannot depend on the camera or any other media.
    let attachment = |path: &Option<Path>| -> Result<Option<usize>, String> {
        let id = path.as_ref().map(|p| field(engine, settings, p)).transpose()?;
        Ok(members.resolve(&reference(engine, id)?)?.map(|uuid| indices[&uuid]))
    };
    let focus = |path: &Path| {
        live_field(engine, settings, path)
            .map(Focus::Field)
            .or_else(|| {
                geometry
                    .optional_uniforms()
                    .find(|(uniform, _)| *uniform == path)
                    .map(|(_, fallback)| Focus::Fallback(fallback[0]))
            })
            .ok_or("Missing camera focus uniform")
    };
    let camera = match &geometry.camera {
        Some(c) => Some(Camera {
            eye: bind(&c.eye)?,
            target: bind(&c.target)?,
            eye_parent: attachment(&c.eye_parent)?,
            target_parent: attachment(&c.target_parent)?,
            target_bounds: c.target_bounds.as_ref().map(&mut bind).transpose()?,
            fov: c.fov.as_ref().map(&mut bind).transpose()?,
            focus: c.focus.as_ref().map(focus).transpose()?,
        }),
        None => None,
    };
    let uniform_choices = geometry
        .uniform_choices
        .iter()
        .map(|choice| {
            let id = field(engine, settings, &choice.path)?;
            let Some(value @ ParamValue::Enum(_)) = read(engine, id) else {
                return Err("Expected enum uniform parameter".into());
            };
            base.insert(id, value);
            Ok((id, choice.keys.clone()))
        })
        .collect::<Result<_, String>>()?;
    let optional_uniforms = geometry
        .optional_uniforms()
        .map(|(path, default)| {
            let id = live_field(engine, settings, path)
                .map(|id| bind_numeric(engine, &mut base, id))
                .transpose()?;
            Ok((id, default))
        })
        .collect::<Result<_, String>>()?;
    let mut result = Compiled {
        columns: geometry.columns.clone(),
        node_hierarchy,
        rows,
        indices,
        children,
        order,
        uniforms,
        uniform_choices,
        optional_uniforms,
        camera,
        base,
        tracks: Vec::new(),
        fade: prepare_block_fade(engine).ok(),
        last: Mutex::new(None),
    };
    // A track cannot hide an invalid authored base, even at time zero.
    result.evaluate(result.base.clone())?;
    if let Some(animation) = &geometry.animation {
        result.bind_tracks(engine, settings, animation, &members, tracks)?;
    }
    Ok(result)
}

// Prefix counts provide contiguous child ranges without recursive traversal.
// Queue roots in authored order and reject disconnected cycles after the walk.
pub(super) fn topology(rows: &mut [Row], max_depth: usize) -> Result<(Vec<usize>, Vec<usize>), String> {
    let mut counts = vec![0; rows.len()];
    let mut order = Vec::with_capacity(rows.len());
    for (i, row) in rows.iter().enumerate() {
        if let Some(parent) = row.parent {
            counts[parent] += 1;
        } else {
            order.push(i);
        }
    }
    let mut children = vec![0; rows.len() - order.len()];
    let mut next = 0;
    for (row, count) in rows.iter_mut().zip(counts) {
        row.children = next..next;
        next += count;
    }
    for i in 0..rows.len() {
        if let Some(p) = rows[i].parent {
            children[rows[p].children.end] = i;
            rows[p].children.end += 1;
        }
    }
    let mut first = 0;
    for _ in 0..max_depth {
        if first == order.len() {
            break;
        }
        let end = order.len();
        for cursor in first..end {
            order.extend_from_slice(&children[rows[order[cursor]].children.clone()]);
        }
        first = end;
    }
    if first < order.len() {
        return Err("Transform depth exceeds source limit".into());
    }
    if order.len() != rows.len() {
        return Err("Cycle in spatial parent references".into());
    }
    Ok((children, order))
}

impl Compiled {
    fn bind_tracks(
        &mut self,
        engine: &AppEngine,
        settings: NodeId,
        animation: &Animation,
        members: &TransformRows,
        tracks: Vec<(NodeId, Block, NodeId)>,
    ) -> Result<(), String> {
        let mut entries: HashMap<NodeId, Vec<Track>> = HashMap::new();
        for (clip, block, row) in tracks {
            let role = match selector(engine, row, &animation.role)?.as_str() {
                "row" => Role::Row,
                "camera" => Role::Camera,
                "global" => Role::Global,
                _ => return Err("Unknown animation role".into()),
            };
            let target = reference(
                engine,
                animation.target.as_ref().map(|p| field(engine, row, p)).transpose()?,
            )?;
            let property = selector(engine, row, &animation.property)?
                .parse()
                .map_err(|_| "Invalid track property")?;
            let (uuid, output) = members.track(animation, role, &target, &property)?;
            let scope = uuid.map_or(settings, |uuid| self.rows[self.indices[&uuid]].node);
            let id = field(engine, scope, &output.path)?;
            let base = self.base.get(&id).ok_or("Unbound animation destination")?;
            let endpoints = [field(engine, row, &output.from)?, field(engine, row, &output.to)?];
            let additive = match &animation.blend {
                None => false,
                Some(path) => match selector(engine, row, path)?.as_str() {
                    "override" => false,
                    "add" => true,
                    _ => return Err("Unexpected animation blend".into()),
                },
            };
            if additive && matches!(base, ParamValue::Bool(_) | ParamValue::Int(_)) {
                return Err("Discrete animation cannot be additive".into());
            }
            for endpoint in endpoints {
                let value = read(engine, endpoint).ok_or("Missing animation endpoint")?;
                if std::mem::discriminant(&value) != std::mem::discriminant(base) || Lanes::from_value(&value).is_none()
                {
                    return Err("Animation endpoint must match the property type and be finite".into());
                }
                if let Some(uuid) = uuid
                    && let Some(s) = &self.rows[self.indices[&uuid]].spatial
                {
                    if id == s.scale
                        && let ParamValue::Float(n) = value
                    {
                        let scale = n + if additive { scalar(&self.base, id)? } else { 0. };
                        if !scale.is_finite() || scale <= 0. {
                            return Err("Invalid scale endpoint".into());
                        }
                    }
                    if id == s.size
                        && let ParamValue::Vec3(x, y, z) = value
                    {
                        let size = DVec3::new(x, y, z) + if additive { vector(&self.base, id)? } else { DVec3::ZERO };
                        if !size.is_finite() || size.min_element() < 0. {
                            return Err("Invalid bounds endpoint".into());
                        }
                    }
                }
            }
            if !engine
                .nodes
                .get(row)
                .ok_or("Missing track")?
                .node_data()
                .effective_enabled
            {
                continue;
            }
            let mode = match output.mode {
                Interpolation::Rotation => Mode::SpatialRotation,
                // Angular tracks interpolate unwrapped signed degrees. They
                // convert to quaternions only after sampling and blending.
                Interpolation::Linear | Interpolation::Angular => Mode::Linear,
                Interpolation::Step => Mode::Step,
            };
            entries.entry(id).or_default().push(Track {
                row,
                clip,
                block,
                additive,
                mode,
                endpoints,
                source: engine
                    .nodes
                    .get(endpoints[0])
                    .ok_or("Missing endpoint")?
                    .node_data()
                    .meta
                    .uuid,
                reference: None,
            });
        }
        let curves = OnceCell::new();
        for (id, tracks) in entries {
            let motion = TimedValues::compile(
                engine,
                tracks,
                &self.base[&id],
                animation.progress.as_ref(),
                true,
                &curves,
            )?;
            self.tracks.push((id, motion));
        }
        Ok(())
    }
}
