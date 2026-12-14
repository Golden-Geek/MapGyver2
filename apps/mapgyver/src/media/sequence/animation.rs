//! Clip-local parameter tracks. Golden owns the editable nodes and their history.
#[cfg(native_d3d11)]
use super::super::fx;
use super::super::{
    MediaSource, channels, composition, extensions,
    protocol::{ChannelReference, MediaId, MediaKind},
    reference::Resolver,
    source_parameters,
};
use crate::app::{AppEngine, AppNode};
use golden_core::{
    edit::{Edit, NodeTree},
    engine::{ProjectNodeMeta, ProjectNodeRecord, SubtreeRevision},
    events::Event,
    node,
    node::{
        DeclId, Node, NodeCreationContext, NodeId, NodeReference, NodeUserPermissions, NodeUuid, ParameterHandle,
        UserContainerRules, UserNodeRole,
        curve::{Curve, CurveKeyNode, CurveNode, CurveRangeConstraint, CurveRangeNode, curve_from_snapshot},
        gradient::{Gradient, GradientInterpolation, GradientNode, GradientStopNode, gradient_from_snapshot},
    },
    parameter::{Color, ParamValue, Parameter, ParameterChangeCheck, ParameterValueType, RangeConstraint},
    process_ctx::{ProcessCtx, ProcessTreeSnapshot},
};
use serde::{Deserialize, Serialize};
use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    sync::Arc,
};
use ts_rs::TS;

pub(super) const LANE: &str = "mapgyver.sequence.animation";
const KEY: &str = "mapgyver.sequence.animation_key";
const MAX_LANES: usize = 256;
const MAX_KEYS: usize = 4096;
const MAX_TARGETS: usize = 2048;
const MAX_PATH_DEPTH: usize = 24;
const GAIN: &str = "Gain Envelope";

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct AnimationTarget {
    #[ts(type = "string | null")]
    pub parameter: Option<NodeUuid>,
    pub path: Vec<String>,
    pub label: String,
    #[ts(type = "string | null")]
    pub lane: Option<NodeUuid>,
}

fn permissions() -> NodeUserPermissions {
    NodeUserPermissions {
        can_remove_and_duplicate: true,
        ..NodeUserPermissions::none()
    }
}

#[node("mapgyver.sequence.animation", label = "Animation", user_permissions = permissions())]
#[children(
    target: NodeReference = NodeReference::empty() (label = "Animated Parameter", read_only = true,
        persist_read_only_value = true);
)]
pub struct AnimationLane {
    #[state(default = None)]
    compiled: Option<(SubtreeRevision, ClipTrack)>,
    #[state(default = golden_io::RevisionSource::default())]
    revision: golden_io::RevisionSource,
}

#[node("mapgyver.sequence.animation", from_struct)]
impl Node for AnimationLane {
    fn needs_update(&self) -> bool {
        false
    }
    fn execution_rule(&self) -> golden_core::engine::NodeExecutionRule {
        golden_core::engine::NodeExecutionRule::passive()
    }
    fn destroy(&mut self, _: &mut ProcessCtx) {
        self.revision.advance();
    }
    fn user_container_rules(&self) -> Option<UserContainerRules> {
        Some(UserContainerRules::new(&[KEY]))
    }
    fn child_event_interest_depth(&self, _: &Event) -> u32 {
        // Curve / Key / Easing / Parameter.
        4
    }
    fn on_node_ready(&mut self, ctx: &mut ProcessCtx, _: NodeCreationContext) {
        self.refresh(ctx);
    }
    fn on_inbox(&mut self, ctx: &mut ProcessCtx) {
        self.dispatch_inbox(ctx);
        self.refresh(ctx);
    }
}

#[node("mapgyver.sequence.animation_key", label = "Key", user_permissions = permissions())]
#[children(position: f64 = 0.0 [0.0..1.0] (label = "Position", constraint_policy = "reject");)]
pub struct StepKey {}

#[node("mapgyver.sequence.animation_key", from_struct)]
impl Node for StepKey {}

enum ClipTrack {
    Curves(Vec<Arc<Curve>>),
    Colors(Gradient),
    Steps(Vec<(f64, ParamValue)>),
}

impl ClipTrack {
    fn compile(tree: &ProcessTreeSnapshot, lane: NodeId) -> Self {
        let mut curves = Vec::new();
        let mut steps = Vec::new();
        for &id in tree.child_ids_slice(lane).iter().take(MAX_KEYS + 4) {
            let Some(child) = tree.node(id).filter(|child| child.enabled) else {
                continue;
            };
            match child.node_type.as_str() {
                "animation_curve" if curves.len() < 3 => {
                    if let Some(curve) = curve_from_snapshot(tree, id) {
                        curves.push(Arc::new(curve));
                    }
                }
                "gradient" => {
                    if let Some(gradient) = gradient_from_snapshot(tree, id) {
                        return Self::Colors(gradient);
                    }
                }
                KEY if steps.len() < MAX_KEYS => {
                    let mut position = None;
                    let mut value = None;
                    for child in tree.child_ids_slice(id).iter().filter_map(|&id| tree.node(id)) {
                        match (child.decl_id.as_str(), child.param_value.as_ref()) {
                            ("position", Some(ParamValue::Float(x))) if x.is_finite() => position = Some(*x),
                            ("value", Some(choice @ (ParamValue::Bool(_) | ParamValue::Enum(_)))) => {
                                value = Some(choice.clone())
                            }
                            _ => {}
                        }
                    }
                    if let (Some(position), Some(value)) = (position, value) {
                        steps.push((position, value));
                    }
                }
                _ => {}
            }
        }
        if !curves.is_empty() {
            Self::Curves(curves)
        } else {
            steps.sort_by(|a, b| a.0.total_cmp(&b.0));
            Self::Steps(steps)
        }
    }

    fn sample(&self, position: f64, base: &ParamValue) -> Option<ParamValue> {
        let value = match self {
            Self::Curves(curves) => {
                let at = |i: usize, fallback| {
                    curves
                        .get(i)
                        .and_then(|c| c.sample(position))
                        .filter(|value| value.is_finite())
                        .unwrap_or(fallback)
                };
                match *base {
                    ParamValue::Float(x) => ParamValue::Float(at(0, x)),
                    ParamValue::Int(x) => ParamValue::Int(at(0, f64::from(x)).round() as i32),
                    ParamValue::Vec2(x, y) => ParamValue::Vec2(at(0, x), at(1, y)),
                    ParamValue::Vec3(x, y, z) => ParamValue::Vec3(at(0, x), at(1, y), at(2, z)),
                    _ => return None,
                }
            }
            Self::Colors(gradient) if matches!(base, ParamValue::Color(..)) => {
                let c = gradient.sample(position)?;
                ParamValue::Color(c.red, c.green, c.blue, c.alpha)
            }
            Self::Steps(keys) => keys
                .get(keys.partition_point(|(x, _)| *x <= position).saturating_sub(1))?
                .1
                .clone(),
            _ => return None,
        };
        (std::mem::discriminant(&value) == std::mem::discriminant(base)).then_some(value)
    }
}

impl AnimationLane {
    fn refresh(&mut self, ctx: &ProcessCtx) {
        if let Some(tree) = ctx.tree_snapshot()
            && let Some(revision) = tree.subtree_revision(self.id())
            && self.compiled.as_ref().is_none_or(|(old, _)| *old != revision)
        {
            self.compiled = Some((revision, ClipTrack::compile(tree, self.id())));
            self.revision.advance();
        }
    }
    fn target(&self) -> Option<NodeUuid> {
        let target = self.target.get_ref();
        (!target.is_empty()).then_some(target.uuid)
    }
}

pub(in crate::media) type Samples = HashMap<NodeId, ParamValue>;

pub(in crate::media) fn read<T: ParameterValueType + PartialEq>(values: &Samples, handle: &ParameterHandle<T>) -> T {
    values
        .get(&handle.id())
        .and_then(T::from_param_value)
        .unwrap_or_else(|| handle.get_ref().clone())
}

fn lanes(engine: &AppEngine, block: NodeId) -> impl Iterator<Item = &AnimationLane> {
    source_parameters::children(engine, block)
        .filter_map(|child| match child {
            AppNode::SequenceAnimationLane(lane) => Some(lane.as_ref()),
            _ => None,
        })
        .take(MAX_LANES)
}

pub(super) fn samples(
    engine: &AppEngine,
    block: NodeId,
    position: f64,
    out: &mut Samples,
    guards: &mut Vec<golden_io::RevisionGuard>,
) {
    for lane in lanes(engine, block).filter(|lane| lane.node_data().effective_enabled) {
        let reader = lane.revision.reader();
        guards.push(reader.guard_at(reader.current()));
        if let Some((_, track)) = &lane.compiled
            && let Some(AppNode::Parameter(parameter)) = lane
                .target()
                .and_then(|uuid| engine.node_id_by_uuid(uuid))
                .and_then(|id| engine.nodes.get(id))
            && let Some(value) = track.sample(position, parameter.get())
            && let Ok(value) = parameter.engine_prepare_param_value(value)
        {
            out.insert(parameter.id(), value);
        }
    }
}

#[cfg(feature = "video-files")]
pub(super) fn envelope(engine: &AppEngine, block: NodeId) -> Option<Arc<Curve>> {
    lanes(engine, block).find_map(|lane| {
        if lane.target().is_none()
            && lane.node_data().effective_enabled
            && let Some((_, ClipTrack::Curves(curves))) = &lane.compiled
        {
            curves.first().cloned()
        } else {
            None
        }
    })
}

fn block(engine: &AppEngine, uuid: NodeUuid) -> Result<&AppNode, String> {
    let node = engine.node_id_by_uuid(uuid).and_then(|id| engine.nodes.get(id));
    node.filter(|node| matches!(node, AppNode::SequenceMediaBlock(_) | AppNode::SequenceAudioBlock(_)))
        .ok_or_else(|| "Select a Media or Audio Block".into())
}

fn push_parameter(rows: &mut Vec<AnimationTarget>, path: &[String], parameter: &Parameter) {
    if rows.len() >= MAX_TARGETS
        || parameter.read_only
        || parameter.transient_value
        || !matches!(
            parameter.get(),
            ParamValue::Float(_)
                | ParamValue::Int(_)
                | ParamValue::Vec2(..)
                | ParamValue::Vec3(..)
                | ParamValue::Color(..)
                | ParamValue::Bool(_)
                | ParamValue::Enum(_)
        )
    {
        return;
    }
    let meta = &parameter.node_data().meta;
    rows.push(AnimationTarget {
        parameter: Some(meta.uuid),
        path: path.to_vec(),
        label: meta.label.clone(),
        lane: None,
    });
}

fn collect(
    engine: &AppEngine,
    root: NodeId,
    path: &mut Vec<String>,
    rows: &mut Vec<AnimationTarget>,
    pick: impl Fn(&Parameter) -> bool + Copy,
) {
    if path.len() > MAX_PATH_DEPTH || rows.len() >= MAX_TARGETS {
        return;
    }
    for child in source_parameters::children(engine, root) {
        if rows.len() >= MAX_TARGETS {
            break;
        }
        if let AppNode::Parameter(parameter) = child {
            if pick(parameter) {
                push_parameter(rows, path, parameter);
            }
        } else if child.get_type() == "folder" {
            path.push(child.node_data().meta.label.clone());
            collect(engine, child.id(), path, rows, pick);
            path.pop();
        }
    }
}

#[cfg(all(windows, feature = "native-video"))]
fn collect_shader(engine: &AppEngine, channel: &dyn Node, path: &[String], rows: &mut Vec<AnimationTarget>) {
    for parameter in super::super::shader::uniforms::parameters(engine, channel.id()) {
        push_parameter(rows, path, parameter);
    }
}

fn collect_source(
    engine: &AppEngine,
    output: ChannelReference,
    path: &mut Vec<String>,
    rows: &mut Vec<AnimationTarget>,
    seen: &mut HashSet<ChannelReference>,
) -> Result<(), String> {
    if path.len() > MAX_PATH_DEPTH || rows.len() >= MAX_TARGETS || seen.len() >= MAX_TARGETS || !seen.insert(output) {
        return Ok(());
    }
    let Some(media) = engine
        .node_id_by_uuid(output.media.0)
        .and_then(|id| engine.nodes.get(id))
    else {
        return Ok(());
    };
    let label = &media.node_data().meta.label;
    let mut parameters = path.clone();
    parameters.push("Media Parameters".into());
    let fit_mode = match media {
        AppNode::Media(media) => media.fit_mode_parameter(),
        AppNode::ReferenceMedia(reference) => {
            parameters.push(label.clone());
            Some(reference.fit_mode_parameter())
        }
        _ => None,
    };
    if let Some(AppNode::Parameter(parameter)) = fit_mode.and_then(|id| engine.nodes.get(id)) {
        push_parameter(rows, &parameters, parameter);
    }
    match media {
        AppNode::ReferenceMedia(_) => {
            let target = Resolver::new(engine).canonical(output)?;
            if target != output {
                collect_source(engine, target, path, rows, seen)?;
            }
        }
        AppNode::Media(node) => {
            if let Some(AppNode::MediaChannel(channel)) = engine
                .node_id_by_uuid(output.channel.0)
                .and_then(|id| engine.nodes.get(id))
                .filter(|channel| channels::owner(engine, *channel) == Some(node.id()))
            {
                match channel.kind() {
                    kind @ (MediaKind::SolidColor | MediaKind::Text) => {
                        if let Some(folder) = source_parameters::parameters(engine, channel.id()) {
                            collect(engine, folder, &mut parameters, rows, |parameter| {
                                let field = parameter.node_data().meta.decl_id.0.as_str();
                                field == "parameters/rgba"
                                    || (kind == MediaKind::Text
                                        && matches!(
                                            field,
                                            "parameters/text_size"
                                                | "parameters/text_h_anchor"
                                                | "parameters/text_v_anchor"
                                                | "parameters/text_position_offset"
                                        ))
                            });
                        }
                        if let Some(container) = channel.text_effects() {
                            parameters.push("Text Effects".into());
                            for effect in source_parameters::children(engine, container) {
                                parameters.push(effect.node_data().meta.label.clone());
                                collect(engine, effect.id(), &mut parameters, rows, |_| true);
                                parameters.pop();
                            }
                            parameters.pop();
                        }
                    }
                    #[cfg(all(windows, feature = "native-video"))]
                    MediaKind::Shader => {
                        let depth = path.len();
                        // A block plays one selected output. Name it when the media offers variants.
                        if Resolver::new(engine).channels(output.media)?.nth(1).is_some() {
                            path.push(channels::label(engine, channel.as_ref()).into());
                        }
                        collect_shader(engine, channel.as_ref(), path, rows);
                        path.truncate(depth);
                    }
                    _ => {}
                }
            }
            if node.kind() == MediaKind::Extension
                && let Some((settings, ids)) = extensions::animation_parameters(engine, node)
            {
                collect(engine, settings, &mut parameters, rows, |parameter| {
                    ids.contains(&parameter.id())
                });
            }
            if node.kind() == MediaKind::Composition {
                let depth = path.len();
                if depth == 0 {
                    path.push(label.clone());
                }
                for child in source_parameters::children(engine, node.id())
                    .filter(|child| matches!(child, AppNode::Media(_) | AppNode::ReferenceMedia(_)))
                {
                    let Ok(placement) = composition::children::placement(engine, child.id()) else {
                        continue;
                    };
                    path.push(child.node_data().meta.label.clone());
                    path.push(placement.node_data().meta.label.clone());
                    collect(engine, placement.id(), path, rows, |_| true);
                    path.pop();
                    let selection = MediaSource {
                        media: MediaId(child.node_data().meta.uuid),
                        channel: placement.output(),
                    };
                    if let Some(output) = selection.output(engine)? {
                        collect_source(engine, output, path, rows, seen)?;
                    }
                    path.pop();
                }
                path.truncate(depth);
            }
        }
        _ => {}
    }

    #[cfg(native_d3d11)]
    if let Some(fx) = fx::manager_id(media).and_then(|id| engine.nodes.get(id)) {
        let depth = path.len();
        if depth == 0 {
            path.push(label.clone());
        }
        path.push(fx.node_data().meta.label.clone());
        for effect in source_parameters::children(engine, fx.id()) {
            path.push(effect.node_data().meta.label.clone());
            if fx::is_builtin(effect) {
                collect(engine, effect.id(), path, rows, |_| true);
            } else if let Some(shader) = Resolver::new(engine)
                .channels(MediaId(effect.node_data().meta.uuid))?
                .next()
            {
                collect_shader(engine, shader, path, rows);
            }
            path.pop();
        }
        path.truncate(depth);
    }
    Ok(())
}

fn available_targets(engine: &AppEngine, block: &AppNode) -> Result<Vec<AnimationTarget>, String> {
    let mut rows = Vec::new();
    if let AppNode::SequenceMediaBlock(block) = block {
        collect(engine, block.id(), &mut Vec::new(), &mut rows, |parameter| {
            parameter.id() == block.opacity.id()
        });
        if let Some(positioning) = block.positioning.current_id() {
            collect(
                engine,
                positioning,
                &mut vec!["Parameters".into(), "Positioning".into()],
                &mut rows,
                |_| true,
            );
        }
        if let Some(selection) = block.selection(engine)?
            && let Some(output) = selection.output(engine)?
        {
            collect_source(engine, output, &mut Vec::new(), &mut rows, &mut HashSet::new())?;
        }
    } else {
        rows.push(AnimationTarget {
            parameter: None,
            path: Vec::new(),
            label: GAIN.into(),
            lane: None,
        });
    }
    let mut seen = HashSet::new();
    rows.retain(|row| seen.insert(row.parameter));
    Ok(rows)
}

pub(crate) fn inspect(engine: &AppEngine, uuid: NodeUuid) -> Result<Vec<AnimationTarget>, String> {
    let block = block(engine, uuid)?;
    let mut rows = available_targets(engine, block)?;
    for lane in lanes(engine, block.id()) {
        let uuid = lane.node_data().meta.uuid;
        if let Some(row) = rows
            .iter_mut()
            .find(|row| row.parameter == lane.target() && row.lane.is_none())
        {
            row.lane = Some(uuid);
        } else {
            rows.push(AnimationTarget {
                parameter: lane.target(),
                path: vec!["Unavailable".into()],
                label: lane.node_data().meta.label.clone(),
                lane: Some(uuid),
            });
        }
    }
    Ok(rows)
}

fn add_tree(engine: &mut AppEngine, parent: NodeId, tree: NodeTree) -> NodeUuid {
    let uuid = tree.node.node_data().meta.uuid;
    engine.edits.push(Edit::AddUserItemTree {
        parent,
        prev_sibling: engine.nodes.get(parent).and_then(|node| node.node_data().last_child),
        tree,
    });
    uuid
}

fn limit(parameter: &Parameter, i: usize, value: f64) -> (f64, f64) {
    let range = parameter.constraints.range.as_ref();
    let (low, high) = match range {
        Some(RangeConstraint::Uniform { min, max }) => (*min, *max),
        Some(RangeConstraint::Components { min, max }) => (
            min.as_ref().and_then(|v| v.get(i).copied()),
            max.as_ref().and_then(|v| v.get(i).copied()),
        ),
        _ => (None, None),
    };
    let pad = match parameter.node_data().meta.decl_id.0.as_str() {
        "rotation" | "rotation_degrees" => 360.0,
        "position" => 1920.0,
        _ => 1.0,
    };
    let padding = (value.abs() * 0.25).max(pad);
    (low.unwrap_or(value - padding), high.unwrap_or(value + padding))
}

fn initial_value(engine: &AppEngine, block: NodeId, parameter: &Parameter) -> ParamValue {
    use super::super::protocol::SizePolicy;
    if let Some(AppNode::SequencePositioning(positioning)) =
        parameter.node_data().parent.and_then(|id| engine.nodes.get(id))
        && let Some(layer) = engine.nodes.get(block).and_then(|block| block.node_data().parent)
        && let Some(timeline) =
            super::block_layers::sequence(layer, |id| engine.nodes.get(id).map(|node| node as &dyn Node))
        && let Some(AppNode::Media(owner)) = timeline.node_data().parent.and_then(|id| engine.nodes.get(id))
    {
        let canvas = match owner.size_policy(engine) {
            SizePolicy::Fixed { extent } => extent,
            SizePolicy::Automatic => super::super::resolution::default_canvas(),
        };
        if let Ok(placement) = positioning.placement_with_samples(engine, canvas, &Default::default()) {
            match parameter.node_data().meta.decl_id.0.as_str() {
                "position" => return ParamValue::Vec2(placement.position[0].into(), placement.position[1].into()),
                "size" => return ParamValue::Vec2(placement.size.width().into(), placement.size.height().into()),
                _ => {}
            }
        }
    }
    parameter.get().clone()
}

fn curve(label: &str, value: f64, y: (f64, f64)) -> NodeTree {
    let range = CurveRangeConstraint {
        x_min: 0.0,
        x_max: 1.0,
        y_min: y.0,
        y_max: y.1,
    };
    let mut tree = NodeTree::new(CurveNode::new_with_label(label))
        .with_child(NodeTree::new(CurveRangeNode::new(Some(range), true)));
    for x in [0.0, 1.0] {
        tree.push_child(NodeTree::new(CurveKeyNode::new_with_values_and_range(x, value, Some(range))).as_user_item());
    }
    tree
}

fn step_key(position: f64, value: ParamValue, parameter: &Parameter) -> NodeTree {
    let mut key = StepKey::new();
    key.position = ParameterHandle::new(position);
    let mut node = Parameter::new("Value", value, ParameterChangeCheck::ValueChange);
    node.node_data_mut().meta.decl_id = DeclId("value".into());
    node.constraints = parameter.constraints.clone();
    node.control_modes_enabled = false;
    NodeTree::new(key).with_child(NodeTree::new(node))
}

pub(crate) fn add(engine: &mut AppEngine, uuid: NodeUuid, parameter: Option<NodeUuid>) -> Result<NodeUuid, String> {
    let block = block(engine, uuid)?;
    let id = block.id();
    let target = available_targets(engine, block)?
        .into_iter()
        .find(|row| row.parameter == parameter)
        .ok_or("This parameter cannot be animated by the block")?;
    if let Some(lane) = lanes(engine, id).find(|lane| lane.target() == parameter) {
        return Ok(lane.node_data().meta.uuid);
    }
    if lanes(engine, id).count() >= MAX_LANES {
        return Err("The block has too many animations".into());
    }
    let mut lane = AnimationLane::new();
    lane.node_data_mut().meta.label = target.label;
    let mut tree = if let Some(uuid) = parameter {
        let Some(AppNode::Parameter(parameter)) = engine.node_id_by_uuid(uuid).and_then(|id| engine.nodes.get(id))
        else {
            return Err("Animated parameter is missing".into());
        };
        lane.target = ParameterHandle::new(NodeReference::new(uuid));
        let mut tree = NodeTree::new(lane);
        let initial = initial_value(engine, id, parameter);
        let numeric: &[(&str, f64)] = match initial {
            ParamValue::Float(value) => &[("Value", value)],
            ParamValue::Int(value) => &[("Value", f64::from(value))],
            ParamValue::Vec2(x, y) => &[("X", x), ("Y", y)],
            ParamValue::Vec3(x, y, z) => &[("X", x), ("Y", y), ("Z", z)],
            ParamValue::Color(r, g, b, a) => {
                let mut gradient = NodeTree::new(GradientNode::new());
                for x in [0.0, 1.0] {
                    gradient.push_child(
                        NodeTree::new(GradientStopNode::new_with_values(
                            x,
                            Color::new(r, g, b, a),
                            GradientInterpolation::Linear,
                        ))
                        .as_user_item(),
                    );
                }
                tree.push_child(gradient);
                &[]
            }
            ref choice @ (ParamValue::Bool(_) | ParamValue::Enum(_)) => {
                tree.push_child(step_key(0.0, choice.clone(), parameter).as_user_item());
                &[]
            }
            _ => return Err("Unsupported parameter type".into()),
        };
        for (i, &(label, value)) in numeric.iter().enumerate() {
            tree.push_child(curve(label, value, limit(parameter, i, value)));
        }
        tree
    } else {
        NodeTree::new(lane).with_child(curve(GAIN, 0.0, (-1.0, 0.0)))
    };
    tree.node.node_data_mut().meta.can_be_disabled = false;
    Ok(add_tree(engine, id, tree))
}

pub(crate) fn remove(engine: &mut AppEngine, uuid: NodeUuid, lane: NodeUuid) -> Result<(), String> {
    let parent = block(engine, uuid)?.id();
    let node = lanes(engine, parent)
        .find(|node| node.node_data().meta.uuid == lane)
        .ok_or("Animation is missing")?
        .id();
    engine.edits.push(Edit::RemoveNode { node });
    Ok(())
}

pub(crate) fn insert_key(engine: &mut AppEngine, uuid: NodeUuid, lane: NodeUuid, position: f64) -> Result<(), String> {
    if !position.is_finite() || !(0.0..=1.0).contains(&position) {
        return Err("Invalid animation key position".into());
    }
    let parent = block(engine, uuid)?.id();
    let lane = lanes(engine, parent)
        .find(|node| node.node_data().meta.uuid == lane)
        .ok_or("Animation is missing")?;
    let Some((_, track @ ClipTrack::Steps(keys))) = &lane.compiled else {
        return Err("Expected a step animation".into());
    };
    if keys.len() >= MAX_KEYS {
        return Err("The animation has too many keys".into());
    }
    if keys.iter().any(|(x, _)| (*x - position).abs() < 1e-8) {
        return Ok(());
    }
    let Some(AppNode::Parameter(target)) = lane
        .target()
        .and_then(|uuid| engine.node_id_by_uuid(uuid))
        .and_then(|id| engine.nodes.get(id))
    else {
        return Err("Animated parameter is missing".into());
    };
    let base = target.get();
    if !matches!(base, ParamValue::Bool(_) | ParamValue::Enum(_)) {
        return Err("Expected a Boolean or choice parameter".into());
    }
    let tree = step_key(
        position,
        track.sample(position, base).unwrap_or_else(|| base.clone()),
        target,
    );
    add_tree(engine, lane.id(), tree);
    Ok(())
}

pub(super) fn migrate_audio(records: &[ProjectNodeRecord]) -> Cow<'_, [ProjectNodeRecord]> {
    use golden_core::node::{
        PARAMETER_ANIMATION_RANGE_DECL_ID, PARAMETER_ANIMATION_RANGE_NODE_TYPE, PARAMETER_ANIMATION_RANGE_X_DECL_ID,
        PARAMETER_ANIMATION_RANGE_Y_DECL_ID,
    };
    let key = |record: &ProjectNodeRecord, expected| record.meta.decl_id.as_ref().is_some_and(|id| id.0 == expected);
    let Some(folder) = records.iter().position(|record| key(record, "parameters")) else {
        return Cow::Borrowed(records);
    };
    let Some(envelope) = records[folder]
        .children
        .iter()
        .position(|record| key(record, "parameters/envelope"))
    else {
        return Cow::Borrowed(records);
    };
    let mut records = records.to_vec();
    let mut curve = records[folder].children.remove(envelope);
    curve.meta.decl_id = Some(DeclId("gain_curve".into()));
    if !curve
        .children
        .iter()
        .any(|child| key(child, PARAMETER_ANIMATION_RANGE_DECL_ID))
    {
        let axis = |decl: &str, value| {
            let param = Parameter::new(&decl.to_uppercase(), value, ParameterChangeCheck::ValueChange);
            ProjectNodeRecord {
                uuid: NodeUuid(uuid::Uuid::new_v4()),
                node_type: param.get_type().into(),
                user_role: UserNodeRole::Regular,
                meta: ProjectNodeMeta {
                    decl_id: Some(DeclId(decl.into())),
                    ..Default::default()
                },
                data: param.project_encode_data().ok(),
                children: Vec::new(),
            }
        };
        curve.children.push(ProjectNodeRecord {
            uuid: NodeUuid(uuid::Uuid::new_v4()),
            node_type: PARAMETER_ANIMATION_RANGE_NODE_TYPE.into(),
            user_role: UserNodeRole::Regular,
            meta: ProjectNodeMeta {
                decl_id: Some(DeclId(PARAMETER_ANIMATION_RANGE_DECL_ID.into())),
                enabled: Some(true),
                ..Default::default()
            },
            data: None,
            children: vec![
                axis(PARAMETER_ANIMATION_RANGE_X_DECL_ID, ParamValue::Vec2(0.0, 1.0)),
                axis(PARAMETER_ANIMATION_RANGE_Y_DECL_ID, ParamValue::Vec2(-1.0, 0.0)),
            ],
        });
    }
    records.push(ProjectNodeRecord {
        uuid: NodeUuid(uuid::Uuid::new_v4()),
        node_type: LANE.into(),
        user_role: UserNodeRole::ItemRoot,
        meta: ProjectNodeMeta {
            label: Some(GAIN.into()),
            ..Default::default()
        },
        data: None,
        children: vec![curve],
    });
    Cow::Owned(records)
}
