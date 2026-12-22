//! Vector correction curves attached to a clip. Reference the typed source
//! parameter so editing the track selector or reordering rows keeps its keys.
use super::{
    AnimationLane, AppEngine, CurveKeyNode, CurveNode, Edit, MAX_KEYS, MAX_LANES, Node, NodeId, NodeReference,
    NodeTree, NodeUuid, ParamValue, ParameterHandle, ProcessTreeSnapshot, curve_from_snapshot, lanes,
    source_parameters,
};
use std::cell::OnceCell;
use std::sync::Arc;

fn lane(engine: &AppEngine, clip: NodeId, source: NodeUuid) -> Option<&AnimationLane> {
    lanes(engine, clip).find(|lane| lane.target() == Some(source))
}
fn axes(engine: &AppEngine, lane: NodeId) -> impl Iterator<Item = NodeId> + '_ {
    source_parameters::children(engine, lane)
        .filter(|child| child.as_any().is::<CurveNode>())
        .map(Node::id)
}
pub(in crate::media) fn sample(
    engine: &AppEngine,
    clip: NodeId,
    source: NodeUuid,
    at: f64,
    cache: &OnceCell<Arc<ProcessTreeSnapshot>>,
) -> Option<[f64; 3]> {
    Some(curves(engine, clip, source, cache)?.map(|axis| axis.and_then(|c| c.sample(at)).unwrap_or(0.)))
}

pub(in crate::media) fn curves(
    engine: &AppEngine,
    clip: NodeId,
    source: NodeUuid,
    cache: &OnceCell<Arc<ProcessTreeSnapshot>>,
) -> Option<[Option<golden_core::node::curve::Curve>; 3]> {
    let lane = lane(engine, clip, source).filter(|n| n.node_data().effective_enabled)?;
    let tree = cache.get_or_init(|| engine.process_tree_snapshot());
    let mut result = [None, None, None];
    for (out, id) in result.iter_mut().zip(axes(engine, lane.id())) {
        *out = curve_from_snapshot(tree, id);
    }
    Some(result)
}

fn field(engine: &AppEngine, key: NodeId, name: &str) -> Result<(NodeId, f64), String> {
    let param = source_parameters::children(engine, key)
        .find(|c| c.node_data().meta.decl_id.0.as_str() == name)
        .ok_or("Missing curve key field")?;
    let Some(ParamValue::Float(value)) = param.engine_param_snapshot().map(|p| p.value) else {
        return Err("Invalid curve key field".into());
    };
    Ok((param.id(), value))
}
fn key(at: f64, value: f64) -> NodeTree {
    NodeTree::new(CurveKeyNode::new_with_values(at, value)).as_user_item()
}

pub(in crate::media) fn prepare(
    engine: &AppEngine,
    clip: NodeId,
    source: NodeUuid,
    label: &str,
    at: f64,
    values: [f64; 3],
    edits: &mut Vec<Edit>,
    updates: &mut Vec<(NodeId, ParamValue)>,
) -> Result<(), String> {
    if !values.iter().all(|v| v.is_finite()) || !(0.0..=1.0).contains(&at) {
        return Err("Invalid correction key".into());
    }
    let Some(existing) = lane(engine, clip, source) else {
        if lanes(engine, clip).count() >= MAX_LANES {
            return Err("Too many animation lanes".into());
        }
        let mut lane = AnimationLane::new();
        lane.node_data_mut().meta.decl_id = super::DeclId(format!("offset_{}", source.0));
        lane.node_data_mut().meta.label = format!("{label} offset");
        lane.target = ParameterHandle::new(NodeReference::new(source));
        let mut tree = NodeTree::new(lane);
        for (axis, value) in ["X", "Y", "Z"].into_iter().zip(values) {
            let mut curve = NodeTree::new(CurveNode::new_with_label(axis));
            curve.node.node_data_mut().meta.decl_id = super::DeclId(axis.to_ascii_lowercase());
            if at > 1e-8 {
                curve.push_child(key(0., 0.));
            }
            curve.push_child(key(at, value));
            if at < 1. - 1e-8 {
                curve.push_child(key(1., 0.));
            }
            tree.push_child(curve);
        }
        edits.push(Edit::AddNodeTree {
            parent: clip,
            prev_sibling: engine.nodes.get(clip).and_then(|n| n.node_data().last_child),
            tree,
        });
        return Ok(());
    };
    if !existing.node_data().effective_enabled {
        return Err("Enable the correction lane before keying".into());
    }
    let axes: Vec<_> = axes(engine, existing.id()).collect();
    if axes.len() != 3 {
        return Err("A vector adjustment requires three curves".into());
    }
    for (axis, value) in axes.into_iter().zip(values) {
        let mut found = None;
        let mut count = 0;
        for node in source_parameters::children(engine, axis).filter(|n| n.as_any().is::<CurveKeyNode>()) {
            count += 1;
            if (field(engine, node.id(), "position")?.1 - at).abs() < 1e-8 {
                if found.is_some() {
                    return Err("Resolve duplicate keys before editing".into());
                }
                found = Some(field(engine, node.id(), "value")?.0);
            }
        }
        if let Some(id) = found {
            let value = engine
                .nodes
                .get(id)
                .ok_or("Missing curve value")?
                .engine_prepare_param_value(ParamValue::Float(value))?;
            updates.push((id, value));
        } else {
            if count >= MAX_KEYS {
                return Err("Too many animation keys".into());
            }
            edits.push(Edit::AddUserItemTree {
                parent: axis,
                prev_sibling: engine.nodes.get(axis).and_then(|n| n.node_data().last_child),
                tree: key(at, value),
            });
        }
    }
    Ok(())
}
