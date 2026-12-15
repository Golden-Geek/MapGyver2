//! Shared authoring and source bounds for MapGyver's file-backed block layers.
use crate::app::{AppEngine, AppNode};
use golden_core::{
    node::{Node, NodeId, NodeUserPermissions, ParameterValidationContext},
    parameter::{ParamValue, RangeConstraint},
};
use golden_timeline::{
    Block,
    nodes::{BlockNode, SequenceNode},
};

pub(super) fn create_timing() -> BlockNode {
    let mut node = BlockNode::new();
    node.node_data_mut().meta.user_permissions = NodeUserPermissions::none();
    node.node_data_mut().meta.can_be_disabled = false;
    node
}

pub(super) fn bound(mut block: Block, duration: Option<f64>) -> Block {
    if let Some(duration) = duration {
        let end = (duration * 1_000_000.0).round() as u64;
        block.source_offset = block.source_offset.min(end.saturating_sub(1));
        block.length = block.length.min(end.saturating_sub(block.source_offset)).max(1);
    }
    block
}

pub(super) fn timing_id(engine: &AppEngine, block: NodeId) -> Option<NodeId> {
    match engine.nodes.get(block)? {
        AppNode::SequenceMediaBlock(node) => node.timing.current_id(),
        AppNode::SequenceAudioBlock(node) => node.timing_id(),
        AppNode::SequencePresetBlock(node) => node.timing_id(),
        AppNode::SequenceGoldenPresetBlock(node) => node.timing_id(),
        _ => None,
    }
}

pub(super) fn sequence<'a>(
    mut parent: NodeId,
    lookup: impl Fn(NodeId) -> Option<&'a dyn Node>,
) -> Option<&'a SequenceNode> {
    loop {
        let node = lookup(parent)?;
        if let Some(sequence) = node.as_any().downcast_ref::<SequenceNode>() {
            return Some(sequence);
        }
        parent = node.node_data().parent?;
    }
}

pub(super) fn source_bound(ms: f64, fps: f64) -> f64 {
    (ms.max(0.0) * fps / 1000.0 + 1e-8).floor() * 1000.0 / fps
}

pub(super) fn fit_source(duration: f64, offset: f64, fps: f64) -> (f64, f64) {
    let frame = 1000.0 / fps;
    let offset = offset.min(source_bound(duration - frame, fps));
    (offset, source_bound(duration - offset, fps).max(frame))
}

pub(super) fn duration_extension(
    engine: &AppEngine,
    sequence: &SequenceNode,
    start_ms: f64,
    length_ms: f64,
) -> Option<(NodeId, f64)> {
    let id = field(sequence.id(), "duration_ms", |id| {
        engine.nodes.get(id).map(|node| node as &dyn Node)
    })?;
    let duration = engine.nodes.get(id)?.engine_param_snapshot()?;
    let ParamValue::Float(current) = duration.value else {
        return None;
    };
    let fps = f64::from(sequence.fps());
    // Audio creation proposes the start and length together, before Golden snaps them.
    let frames = |ms: f64| (ms * fps / 1000.0).round();
    let mut end = (frames(start_ms) + frames(length_ms)) * 1000.0 / fps;
    if let Some(RangeConstraint::Uniform { max: Some(max), .. }) = duration.constraints.range {
        end = end.min(source_bound(max, fps));
    }
    (end > current).then_some((id, end))
}

pub(super) fn field<'a>(parent: NodeId, key: &str, lookup: impl Fn(NodeId) -> Option<&'a dyn Node>) -> Option<NodeId> {
    let mut child = lookup(parent)?.node_data().first_child;
    while let Some(id) = child {
        let node = lookup(id)?;
        if node.node_data().meta.decl_id.0 == key {
            return Some(id);
        }
        child = node.node_data().next_sibling;
    }
    None
}

pub(super) fn normalize_timing(
    parent: Option<NodeId>,
    timing: Option<NodeId>,
    duration: Option<f64>,
    change: &ParameterValidationContext<'_>,
) -> Option<ParamValue> {
    let duration = duration?;
    let ParamValue::Float(value) = *change.value else {
        return None;
    };
    let timing = timing?;
    let parameter = change.node(change.parameter)?.node_data();
    if parameter.parent != Some(timing) {
        return None;
    }
    let fps = f64::from(sequence(parent?, |id| change.node(id))?.fps());
    let maximum = match parameter.meta.decl_id.0.as_str() {
        "length_ms" => {
            let id = field(timing, "offset_ms", |id| change.node(id))?;
            let ParamValue::Float(offset) = change.parameter_value(id)? else {
                return None;
            };
            fit_source(duration, offset, fps).1
        }
        "offset_ms" => source_bound(duration - 1000.0 / fps, fps),
        _ => return None,
    };
    Some(ParamValue::Float(value.min(maximum)))
}
