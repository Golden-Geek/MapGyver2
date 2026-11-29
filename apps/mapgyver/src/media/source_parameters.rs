use golden_core::{
    edit::Edit,
    node::{Node, NodeId, NodeUuid},
};

use crate::app::{AppEngine, AppNode};

use super::protocol::{ChannelReference, MediaKind};

pub(super) fn children(engine: &AppEngine, parent: NodeId) -> impl Iterator<Item = &AppNode> {
    std::iter::successors(
        engine.nodes.get(parent).and_then(|node| node.node_data().first_child),
        |&id| engine.nodes.get(id).and_then(|node| node.node_data().next_sibling),
    )
    .filter_map(|id| engine.nodes.get(id))
}

pub(super) fn parameters(engine: &AppEngine, channel: NodeId) -> Option<NodeId> {
    children(engine, channel)
        .find(|node| crate::parameters::is_parameter_folder(*node))
        .map(|node| node.id())
}

pub(super) fn remove(
    engine: &mut AppEngine,
    reference: ChannelReference,
    parameter: Option<NodeUuid>,
) -> Result<(), String> {
    let id = super::authoring::channel_id(engine, reference)?;
    let Some(AppNode::MediaChannel(channel)) = engine.nodes.get(id) else {
        return Err("Channel is missing".into());
    };
    let parent = parameters(engine, id).ok_or("Channel Parameters are missing")?;
    let (folder, is_exposed): (_, fn(&str) -> bool) = match channel.kind() {
        MediaKind::Shader => (
            super::shader::uniforms::folder(engine, parent),
            super::shader::uniforms::is_uniform,
        ),
        MediaKind::Web => (None, super::web::is_control),
        _ => return Err("Choose a Shader or Web Channel".into()),
    };
    let nodes = children(engine, folder.unwrap_or(parent))
        .filter(|node| matches!(node, AppNode::Parameter(_)) && is_exposed(&node.node_data().meta.decl_id.0))
        .map(Node::node_data)
        .collect::<Vec<_>>();
    let removals = if let Some(parameter) = parameter {
        let node = nodes
            .iter()
            .find(|node| node.meta.uuid == parameter)
            .ok_or("The exposed parameter is no longer on this Channel")?;
        vec![folder.filter(|_| nodes.len() == 1).unwrap_or(node.id)]
    } else if let Some(folder) = folder {
        vec![folder]
    } else {
        nodes.iter().map(|node| node.id).collect()
    };
    for node in removals {
        engine.edits.push(Edit::RemoveNode { node });
    }
    Ok(())
}
