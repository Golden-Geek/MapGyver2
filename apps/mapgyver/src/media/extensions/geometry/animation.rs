//! Bind typed package tracks to existing geometry inputs without evaluating
//! package code during rendering. The document remains the editable base pose.
pub(in crate::media) mod authoring;
pub(in crate::media) mod editor;
pub(super) mod frame;
#[cfg(test)]
#[path = "animation/tests/mod.rs"]
mod tests;
use super::{
    AppEngine, AuthoredDefinition, AuthoredField, Binding as Layout, Field, Lanes, Node, NodeId, Path, Samples, Schema,
    children, declared_field, field, live_field, string,
};
use crate::media::sequence::animation::adjustments;
use crate::media::{extensions::keys, sequence};
use glam::{DQuat, EulerRot};
use golden_core::node::NodeUuid;
use golden_core::{
    extensions::ExtensionCatalogContext,
    node::curve::{CurveKeyNode, curve_from_snapshot},
    parameter::ParamValue,
    process_ctx::ProcessTreeSnapshot,
};
use golden_timeline::{
    Block, BlockLayer,
    extensions::{TimelineBinding, prepare_block_fade},
    nodes::{BlockNode, CLIP, ClipLayerNode, ClipNode, GroupNode},
};
use serde::Deserialize;
use std::{
    cell::OnceCell,
    collections::{HashMap, HashSet},
    time::Instant,
};

pub(in crate::media) enum FrameClock {
    Live(std::sync::OnceLock<(Instant, u64)>),
    #[cfg(browser_preview)]
    Recording,
}

pub(in crate::media) struct Playback<'a> {
    pub owner: NodeId,
    pub parent: Option<u64>,
    pub export: bool,
    pub observed: Instant,
    pub clock: Option<std::sync::Arc<FrameClock>>,
    pub curves: &'a OnceCell<std::sync::Arc<ProcessTreeSnapshot>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Binding {
    target: Path,
    property: Path,
    from: Path,
    to: Path,
    progress: Option<Path>,
    row_key: Option<Path>,
    blend: Option<Path>,
    outputs: Vec<Output>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Output {
    /// An omitted target routes to a matching row key instead of a uniform.
    target: Option<String>,
    property: String,
    path: Path,
    mode: Mode,
    endpoints: Option<[Path; 2]>,
    #[serde(default)]
    relative_to_first: bool,
}

#[derive(Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
enum Mode {
    Linear,
    Rotation,
    Step,
}

pub(super) fn schema(path: impl Fn() -> Schema) -> Schema {
    let output = Schema::Record {
        fields: vec![
            Field {
                required: false,
                ..field("target", string(96))
            },
            field("property", string(96)),
            field("path", path()),
            field("mode", keys(&["linear", "rotation", "step"])),
            Field {
                required: false,
                ..field(
                    "endpoints",
                    Schema::List {
                        min_items: 2,
                        max_items: 2,
                        item: Box::new(path()),
                    },
                )
            },
            Field {
                required: false,
                ..field("relativeToFirst", Schema::Boolean)
            },
        ],
    };
    Schema::Record {
        fields: vec![
            field("target", path()),
            field("property", path()),
            field("from", path()),
            field("to", path()),
            Field {
                required: false,
                ..field("progress", path())
            },
            Field {
                required: false,
                ..field("rowKey", path())
            },
            Field {
                required: false,
                ..field("blend", path())
            },
            field(
                "outputs",
                Schema::List {
                    min_items: 1,
                    max_items: 128,
                    item: Box::new(output),
                },
            ),
        ],
    }
}

fn parameter<'a>(fields: &'a [AuthoredField], path: &Path) -> Result<&'a ParamValue, &'static str> {
    match declared_field(fields, path) {
        Some(AuthoredDefinition::Parameter { default, .. }) => Ok(default),
        _ => Err("Animation paths must name required parameters"),
    }
}

impl Binding {
    pub(super) fn validate(
        &self,
        layout: &Layout,
        fields: &[AuthoredField],
        context: &ExtensionCatalogContext<'_>,
        timeline: Option<&TimelineBinding>,
    ) -> Result<(), &'static str> {
        let binding = timeline.ok_or("Geometry animation requires a timeline")?;
        let clip = binding
            .identity_for(CLIP)
            .and_then(|id| context.authored_type(&id.id))
            .ok_or("Missing clip schema")?;
        let Some(AuthoredDefinition::Collection { fields: track, .. }) = declared_field(
            &clip.declaration().fields,
            std::slice::from_ref(binding.track_collection()),
        ) else {
            return Err("Missing clip track schema");
        };
        for path in [&self.target, &self.property] {
            if !matches!(parameter(track, path)?, ParamValue::Str(_) | ParamValue::Enum(_)) {
                return Err("Animation target and property must be text or enum parameters");
            }
        }
        let count = |path| {
            Lanes::from_value(parameter(track, path)?)
                .map(|lanes| lanes.count)
                .ok_or("Animation endpoints must be numeric")
        };
        let lanes = count(&self.from)?;
        if count(&self.to)? != lanes {
            return Err("Animation endpoints must have equal dimensions");
        }
        if let Some(path) = &self.progress
            && !matches!(declared_field(track, path), Some(AuthoredDefinition::Curve { .. }))
        {
            return Err("Animation progress must name a curve");
        }
        if let Some(path) = &self.blend
            && !matches!(authoring::optional_parameter(track, path), Some(ParamValue::Enum(mode)) if mode == "Override")
        {
            return Err("Animation blend requires an optional Enum parameter defaulting to Override");
        }
        let rows = if let Some(key) = &self.row_key {
            let Some(AuthoredDefinition::Collection { fields: row, .. }) =
                layout.collection.as_ref().and_then(|p| declared_field(fields, p))
            else {
                return Err("Animation row keys require geometry rows");
            };
            if !matches!(parameter(row, key)?, ParamValue::Str(_) | ParamValue::Enum(_)) {
                return Err("Geometry row keys must be text or enum parameters");
            }
            Some(row)
        } else {
            None
        };
        let mut selectors = HashSet::new();
        let mut destinations = HashSet::new();
        for output in &self.outputs {
            let (scope, inputs) = if output.target.is_some() {
                (fields, &layout.uniforms)
            } else {
                (
                    rows.ok_or("Collection animation requires a row key")?.as_slice(),
                    &layout.fields,
                )
            };
            if output.target.as_ref().is_some_and(|s| s.trim().is_empty())
                || output.property.trim().is_empty()
                || !selectors.insert((&output.target, &output.property))
                || !destinations.insert((output.target.is_some(), &output.path))
                || !inputs.contains(&output.path)
            {
                return Err("Animation outputs need distinct selectors and unique bound geometry inputs");
            }
            let default = parameter(scope, &output.path)?;
            if let Some(endpoints) = &output.endpoints
                && (endpoints[0] == endpoints[1]
                    || endpoints.iter().any(|path| {
                        !authoring::optional_parameter(track, path)
                            .is_some_and(|value| std::mem::discriminant(value) == std::mem::discriminant(default))
                    }))
            {
                return Err("Typed endpoints must name distinct optional parameters of the destination type");
            }
            let n = Lanes::from_value(default)
                .ok_or("Animation output must be numeric")?
                .count;
            if n > lanes && !(lanes == 3 && matches!(default, ParamValue::Color(..))) {
                return Err("Too few endpoint components for the animation output");
            }
            if output.mode == Mode::Rotation && !matches!(default, ParamValue::Vec3(..)) {
                return Err("Rotation requires XYZ angles in degrees");
            }
            if matches!(default, ParamValue::Bool(_) | ParamValue::Int(_)) && output.mode != Mode::Step {
                return Err("Discrete parameters require step interpolation");
            }
            if self.blend.is_some() && (output.mode == Mode::Step || output.relative_to_first) {
                return Err("Editable blending requires continuous, nonrelative outputs");
            }
            if output.relative_to_first && (output.mode != Mode::Linear || !matches!(default, ParamValue::Float(_))) {
                return Err("Relative tracks require a linear Float output");
            }
        }
        Ok(())
    }

    pub(super) fn sample(
        &self,
        engine: &AppEngine,
        layout: &Layout,
        root: NodeId,
        playback: Playback<'_>,
        samples: &mut Samples,
    ) -> Result<(), String> {
        let timeline = sequence::sequence_node(engine, playback.owner)?;
        if !timeline.node_data().effective_enabled {
            return Ok(());
        }
        let tracks = self.tracks(engine, layout, root, timeline, false)?;
        self.sample_tracks(engine, tracks, playback, samples)
    }

    fn tracks(
        &self,
        engine: &AppEngine,
        layout: &Layout,
        root: NodeId,
        timeline: &golden_timeline::nodes::SequenceNode,
        include_disabled: bool,
    ) -> Result<HashMap<NodeId, Vec<Track>>, String> {
        let binding = timeline
            .timeline_binding()
            .ok_or("Missing animation timeline binding")?;

        let mut rows = HashMap::new();
        if let (Some(key), Some(collection)) = (&self.row_key, &layout.collection) {
            let owner = live_field(engine, root, collection).ok_or("Missing geometry collection")?;
            for row in engine.authored_collection_rows(owner) {
                let name = selector(engine, row.id(), key)?;
                // Never choose an arbitrary row when editing produces duplicate IDs.
                rows.entry(name).and_modify(|v| *v = None).or_insert(Some(row.id()));
            }
        }
        let mut tracks: HashMap<NodeId, Vec<Track>> = HashMap::new();
        let mut pending = vec![timeline.id()];
        let mut remaining = 32768usize;
        while let Some(parent) = pending.pop() {
            for layer in children(engine, parent).filter(|n| include_disabled || n.node_data().effective_enabled) {
                if layer.as_any().is::<GroupNode>() {
                    pending.push(layer.id());
                    continue;
                }
                if !layer.as_any().is::<ClipLayerNode>() {
                    continue;
                }
                for child in
                    children(engine, layer.id()).filter(|n| include_disabled || n.node_data().effective_enabled)
                {
                    let Some(clip) = child.as_any().downcast_ref::<ClipNode>() else {
                        continue;
                    };
                    let block = clip
                        .timing_id()
                        .and_then(|id| engine.nodes.get(id))
                        .and_then(|n| n.as_any().downcast_ref::<BlockNode>())
                        .ok_or("Missing clip timing")?
                        .block();
                    let collection = binding.tracks(engine, clip.id())?;
                    for row in
                        children(engine, collection).filter(|n| include_disabled || n.node_data().effective_enabled)
                    {
                        remaining = remaining.checked_sub(1).ok_or("Too many animation tracks")?;
                        let target = selector(engine, row.id(), &self.target)?;
                        let property = selector(engine, row.id(), &self.property)?;
                        let Some(output) = self.output(&target, &property) else {
                            continue;
                        };
                        let scope = if output.target.is_some() {
                            root
                        } else {
                            let Some(id) = rows.get(&target) else { continue };
                            id.ok_or_else(|| format!("Ambiguous animation target '{target}'"))?
                        };
                        let id = live_field(engine, scope, &output.path).ok_or("Missing animation destination")?;
                        let list = tracks.entry(id).or_default();
                        let from = live_field(engine, row.id(), &self.from).ok_or("Missing track origin")?;
                        let reference = if output.relative_to_first {
                            Some(
                                read(engine, from)
                                    .and_then(|value| Lanes::from_value(&value))
                                    .ok_or("Invalid relative track origin")?
                                    .values[0],
                            )
                        } else {
                            None
                        };
                        let track = Track {
                            clip: clip.id(),
                            source: engine
                                .nodes
                                .get(from)
                                .ok_or("Invalid track origin")?
                                .node_data()
                                .meta
                                .uuid,
                            row: row.id(),
                            block,
                            mode: output.mode,
                            reference,
                            endpoints: self.endpoint_ids(engine, row.id(), output)?,
                            additive: self
                                .blend
                                .as_ref()
                                .and_then(|path| live_field(engine, row.id(), path))
                                .and_then(|id| read(engine, id))
                                == Some(ParamValue::Enum("Add".into())),
                        };
                        // One block owns one contribution to a property. A later
                        // row with the same destination replaces that contribution.
                        if !include_disabled
                            && let Some(last) = list.last_mut().filter(|last| last.block.id == block.id)
                        {
                            *last = track;
                        } else {
                            list.push(track);
                        }
                    }
                }
            }
        }
        Ok(tracks)
    }

    fn sample_tracks(
        &self,
        engine: &AppEngine,
        tracks: HashMap<NodeId, Vec<Track>>,
        playback: Playback<'_>,
        samples: &mut Samples,
    ) -> Result<(), String> {
        let timeline = sequence::sequence_node(engine, playback.owner)?;
        let position = match playback.parent.filter(|_| playback.export) {
            Some(position) => sequence::bound_position(timeline, position)?,
            None => sequence::sample_position(timeline, playback.parent, playback.observed)?,
        };
        let fade = prepare_block_fade(engine).ok();
        let mut active = Vec::new();
        for (id, mut entries) in tracks {
            let base = samples
                .get(&id)
                .cloned()
                .or_else(|| read(engine, id))
                .ok_or("Missing animation base value")?;
            let base_lanes = Lanes::from_value(&base).ok_or("Invalid animation base")?;
            entries.sort_by_key(|t| t.block.start);
            let layer = BlockLayer::new(entries.iter().map(|t| t.block).collect())?;
            let Some(result) = contribute(
                position,
                &base,
                &entries,
                &layer,
                fade.as_ref(),
                &mut active,
                |track, t| Ok(self.segment(engine, track, &playback, &base_lanes)?.sample(t)),
            )?
            else {
                continue;
            };
            let field = engine.nodes.get(id).ok_or("Missing animation parameter")?;
            samples.insert(id, field.engine_prepare_param_value(result)?);
        }
        Ok(())
    }

    fn segment(
        &self,
        engine: &AppEngine,
        track: &Track,
        playback: &Playback<'_>,
        base: &Lanes,
    ) -> Result<Segment, String> {
        let progress = if let Some(curve) = self
            .progress
            .as_ref()
            .and_then(|path| live_field(engine, track.row, path))
            && engine.nodes.get(curve).is_some_and(|n| n.node_data().effective_enabled)
            && children(engine, curve).any(|n| n.as_any().is::<CurveKeyNode>())
        {
            curve_from_snapshot(playback.curves.get_or_init(|| engine.process_tree_snapshot()), curve)
        } else {
            None
        };
        let endpoint = |id| -> Result<[f64; 4], String> {
            let v = read(engine, id)
                .and_then(|value| Lanes::from_value(&value))
                .ok_or("Missing animation endpoint")?;
            let mut lanes = if track.additive { [0.; 4] } else { base.values };
            lanes[..v.count].copy_from_slice(&v.values[..v.count]);
            Ok(lanes)
        };
        Ok(Segment {
            mode: track.mode,
            fixed_endpoints: self.blend.is_some(),
            from: endpoint(track.endpoints[0])?,
            to: endpoint(track.endpoints[1])?,
            progress,
            adjustments: adjustments::curves(engine, track.clip, track.source, playback.curves),
        })
    }
}

struct Segment {
    mode: Mode,
    fixed_endpoints: bool,
    from: [f64; 4],
    to: [f64; 4],
    progress: Option<golden_core::node::curve::Curve>,
    adjustments: Option<[Option<golden_core::node::curve::Curve>; 3]>,
}
impl Segment {
    fn sample(&self, t: f64) -> [f64; 4] {
        let t = t.clamp(0., 1.);
        let progress = if self.fixed_endpoints && (t == 0. || t == 1.) {
            t
        } else {
            self.progress
                .as_ref()
                .and_then(|curve| curve.sample(t))
                .unwrap_or(t)
                .clamp(0., 1.)
        };
        let mut value = mix(self.mode, self.from, self.to, progress);
        if let Some(axes) = &self.adjustments {
            let delta = axes
                .each_ref()
                .map(|axis| axis.as_ref().and_then(|curve| curve.sample(t)).unwrap_or(0.));
            if self.mode == Mode::Rotation {
                value = angles(quat(value) * quat([delta[0], delta[1], delta[2], 0.]));
            } else {
                for i in 0..3 {
                    value[i] += delta[i];
                }
            }
        }
        value
    }
}

fn contribute(
    position: u64,
    base: &ParamValue,
    entries: &[Track],
    layer: &BlockLayer,
    fade: Option<&golden_timeline::extensions::PreparedBlockFade>,
    active: &mut Vec<golden_timeline::BlockSample>,
    mut sample_track: impl FnMut(&Track, f64) -> Result<[f64; 4], String>,
) -> Result<Option<ParamValue>, String> {
    let mode = entries[0].mode;
    let base_lanes = Lanes::from_value(base).ok_or("Invalid animation base")?;
    let offset = entries[0]
        .reference
        .map_or(0., |reference| base_lanes.values[0] - reference);
    let mut evaluate = |track: &Track, t| -> Result<[f64; 4], String> {
        let mut sample = sample_track(track, t)?;
        sample[0] += offset;
        Ok(if track.additive {
            add(mode, base_lanes.values, sample)
        } else {
            sample
        })
    };
    if let Some(fade) = fade {
        layer.sample_with_fade(position, active, fade);
    } else {
        layer.sample(position, active);
    }
    let mut value = base_lanes.values;
    if active.is_empty() {
        // Keep the final endpoint through gaps. A deliberate fade-out
        // releases the parameter back to its authored value.
        let Some(last) = entries
            .iter()
            .filter(|t| t.block.start <= position)
            .max_by_key(|t| t.block.start + t.block.length)
        else {
            return Ok(None);
        };
        if last.block.fade_out > 0 {
            return Ok(None);
        }
        value = evaluate(last, 1.)?;
    } else {
        let mut selected = 1. - active.iter().map(|s| s.weight).sum::<f64>();
        let mut cursor = entries.iter();
        for sample in active.iter() {
            let track = cursor
                .find(|t| t.block.id == sample.id)
                .ok_or("Unknown animation block")?;
            let t = sample.source_time as f64 / track.block.length as f64;
            let next = evaluate(track, t)?;
            if mode == Mode::Step {
                if sample.weight >= selected {
                    selected = sample.weight;
                    value = next;
                }
            } else {
                value = mix(mode, value, next, sample.opacity);
            }
        }
    }
    convert(base, value).map(Some)
}

#[derive(Clone, Copy)]
struct Track {
    clip: NodeId,
    source: NodeUuid,
    row: NodeId,
    block: Block,
    mode: Mode,
    reference: Option<f64>,
    endpoints: [NodeId; 2],
    additive: bool,
}

fn add(mode: Mode, base: [f64; 4], offset: [f64; 4]) -> [f64; 4] {
    if mode == Mode::Rotation {
        angles(quat(base) * quat(offset))
    } else {
        std::array::from_fn(|i| base[i] + offset[i])
    }
}

fn read(engine: &AppEngine, id: NodeId) -> Option<ParamValue> {
    engine.nodes.get(id)?.engine_param_snapshot().map(|p| p.value)
}
fn selector(engine: &AppEngine, root: NodeId, path: &Path) -> Result<String, String> {
    match live_field(engine, root, path).and_then(|id| read(engine, id)) {
        Some(ParamValue::Str(s)) | Some(ParamValue::Enum(s)) => Ok(s),
        _ => Err("Missing animation selector".into()),
    }
}

fn mix(mode: Mode, from: [f64; 4], to: [f64; 4], t: f64) -> [f64; 4] {
    if t <= 0. {
        return from;
    }
    if t >= 1. {
        return to;
    }
    match mode {
        Mode::Step => {
            if t < 0.5 {
                from
            } else {
                to
            }
        }
        Mode::Linear => std::array::from_fn(|i| from[i] * (1. - t) + to[i] * t),
        Mode::Rotation => angles(quat(from).slerp(quat(to), t)),
    }
}

// Golden 3D applies XYZ in degrees, X/Y clockwise and Z counterclockwise.
fn quat(v: [f64; 4]) -> DQuat {
    DQuat::from_euler(EulerRot::ZYX, v[2].to_radians(), -v[1].to_radians(), -v[0].to_radians())
}
fn angles(q: DQuat) -> [f64; 4] {
    let (z, y, x) = q.to_euler(EulerRot::ZYX);
    [-x.to_degrees(), -y.to_degrees(), z.to_degrees(), 0.]
}

fn convert(base: &ParamValue, v: [f64; 4]) -> Result<ParamValue, String> {
    if !v.iter().all(|n| n.is_finite()) {
        return Err("Non-finite animation result".into());
    }
    Ok(match base {
        ParamValue::Float(_) => ParamValue::Float(v[0]),
        ParamValue::Int(_) => ParamValue::Int(v[0].round() as i32),
        ParamValue::Bool(_) => ParamValue::Bool(v[0] >= 0.5),
        ParamValue::Vec2(..) => ParamValue::Vec2(v[0], v[1]),
        ParamValue::Vec3(..) => ParamValue::Vec3(v[0], v[1], v[2]),
        ParamValue::Color(..) => ParamValue::Color(v[0], v[1], v[2], v[3]),
        _ => return Err("Unsupported animation destination".into()),
    })
}
