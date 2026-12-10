//! Stable, opt-in visual channels anchored to their timeline rows.
use super::{MEDIA_LAYER, MediaLayerNode};
use crate::{
    app::{AppEngine, AppNode},
    media::{ChannelNode, protocol::MediaKind},
};
use golden_core::{
    edit::Edit,
    node::{DeclId, Node, NodeId, NodeUserPermissions},
    parameter::{ParamValue, Parameter, ParameterChangeCheck},
    process_ctx::ProcessCtx,
};
use golden_timeline::nodes::{GroupNode, SequenceNode};

pub(super) const GROUP: &str = "golden.timeline.group";
const EXPOSE: &str = "expose_channel";
const OUTPUT: &str = "channel_output";

pub(super) fn channel() -> ChannelNode {
    let mut channel = ChannelNode::from_definition(
        "Output".into(),
        crate::media::protocol::ChannelDefinition::for_media(MediaKind::Sequence),
    );
    let meta = &mut channel.node_data_mut().meta;
    meta.decl_id = DeclId(OUTPUT.into());
    meta.user_permissions = NodeUserPermissions::none();
    meta.can_be_disabled = false;
    channel
}

fn expose_parameter() -> Parameter {
    let mut parameter = Parameter::new(
        "Expose Channel",
        ParamValue::Bool(false),
        ParameterChangeCheck::ValueChange,
    );
    let meta = &mut parameter.node_data_mut().meta;
    meta.decl_id = DeclId(EXPOSE.into());
    meta.user_permissions = NodeUserPermissions::none();
    parameter
}

// Keep Golden's Group type and factory, including their transport and nesting behavior.
// Add MapGyver's fixed slots when a Group is created in this media's own Timeline.
pub(in crate::media) fn group_added(ctx: &mut ProcessCtx, media: NodeId, group: NodeId) {
    let Some(tree) = ctx.tree_snapshot() else { return };
    let Some(node) = tree.node(group).filter(|node| node.node_type == GROUP) else {
        return;
    };
    let mut parent = node.parent;
    while let Some(node) = parent.and_then(|id| tree.node(id)) {
        match node.node_type.as_str() {
            GROUP => parent = node.parent,
            "golden.timeline.sequence" if node.parent == Some(media) => {
                let expose = tree.find_child_by_decl_id(group, EXPOSE).is_none();
                let output = tree.find_child_by_decl_id(group, OUTPUT).is_none();
                if expose {
                    ctx.add_child(group, expose_parameter(), None);
                }
                if output {
                    ctx.add_child(group, channel(), None);
                }
                return;
            }
            _ => return,
        }
    }
}

/// Older projects already have Golden Groups but no app-owned output slots.
pub(crate) fn prepare_project(engine: &mut AppEngine) -> Result<(), String> {
    let lookup = |id| engine.nodes.get(id).map(|node| node as &dyn Node);
    for (id, node) in engine.nodes.iter() {
        if matches!(node, AppNode::SequenceGroup(_)) && row_owner(id, lookup).is_some() {
            for (slot, make) in [
                (
                    EXPOSE,
                    (|| Box::new(expose_parameter()) as Box<dyn Node>) as fn() -> Box<dyn Node>,
                ),
                (OUTPUT, || Box::new(channel()) as Box<dyn Node>),
            ] {
                if super::block_layers::field(id, slot, lookup).is_none() {
                    engine.edits.push(Edit::AddNode {
                        parent: id,
                        prev_sibling: None,
                        node: make(),
                    });
                }
            }
        }
    }
    engine
        .settle_edit_notifications(64)
        .map_err(|error| error.to_string())?;
    Ok(())
}

pub(in crate::media) fn row(node: &dyn Node) -> Option<NodeId> {
    let channel = node.as_any().downcast_ref::<ChannelNode>()?;
    (channel.kind() == MediaKind::Sequence && node.node_data().meta.decl_id.0 == OUTPUT)
        .then_some(node.node_data().parent)
        .flatten()
}

pub(in crate::media) fn row_owner<'a>(row: NodeId, lookup: impl Fn(NodeId) -> Option<&'a dyn Node>) -> Option<NodeId> {
    let node = lookup(row)?;
    if !(node.as_any().is::<MediaLayerNode>() || node.as_any().is::<GroupNode>()) {
        return None;
    }
    let mut next = node.node_data().parent;
    while let Some(id) = next {
        let node = lookup(id)?;
        next = node.node_data().parent;
        if node.as_any().is::<SequenceNode>() {
            let media = lookup(next?)?.as_any().downcast_ref::<crate::media::MediaNode>()?;
            return (media.kind() == MediaKind::Sequence).then_some(media.id());
        }
        if !node.as_any().is::<GroupNode>() {
            return None;
        }
    }
    None
}

pub(in crate::media) fn exposed(engine: &AppEngine, row: NodeId) -> bool {
    let lookup = |id| engine.nodes.get(id).map(|node| node as &dyn Node);
    super::block_layers::field(row, EXPOSE, lookup)
        .and_then(lookup)
        .and_then(Node::engine_param_snapshot)
        .is_some_and(|parameter| parameter.value == ParamValue::Bool(true))
}

/// Walk only visual rows, not their blocks or the independently owned media within those blocks.
#[derive(Default)]
pub(in crate::media) struct Rows {
    next: Vec<NodeId>,
}

impl Rows {
    pub fn new(engine: &AppEngine, owner: NodeId) -> Self {
        Self {
            next: super::sequence_node(engine, owner)
                .ok()
                .and_then(|node| node.node_data().first_child)
                .into_iter()
                .collect(),
        }
    }

    pub fn next<'a>(&mut self, engine: &'a AppEngine) -> Option<&'a dyn Node> {
        while let Some(id) = self.next.pop() {
            let node = engine.nodes.get(id)?;
            if let Some(sibling) = node.node_data().next_sibling {
                self.next.push(sibling);
            }
            match node.get_type() {
                GROUP => self.next.extend(node.node_data().first_child),
                MEDIA_LAYER => {}
                _ => continue,
            }
            if let Some(output) =
                super::block_layers::field(id, OUTPUT, |id| engine.nodes.get(id).map(|node| node as &dyn Node))
                    .and_then(|id| engine.nodes.get(id))
                && row(output) == Some(id)
            {
                return Some(output);
            }
        }
        None
    }
}
