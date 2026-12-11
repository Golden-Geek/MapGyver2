//! The fixed Channels container owns source variants and Matrix exports.
use super::{ChannelNode, MediaNode, protocol::MediaKind};
use crate::app::{AppEngine, AppNode};
use golden_core::{
    edit::NodeTree,
    node,
    node::{Node, NodeId, UserContainerRules, UserCreatableItem, UserItemCreationContext},
    parameter::ParamValue,
    process_ctx::ProcessTreeSnapshot,
};

const CHANNEL: &str = "mapgyver.media.channel";

#[node(
    "mapgyver.media.channels",
    label = "Channels",
    collapsed = false,
    can_be_disabled = false
)]
pub struct ChannelsNode {}

#[node("mapgyver.media.channels", from_struct)]
impl Node for ChannelsNode {
    fn needs_update(&self) -> bool {
        false
    }

    fn execution_rule(&self) -> golden_core::engine::NodeExecutionRule {
        golden_core::engine::NodeExecutionRule::passive()
    }

    fn inbox_requires_tree_snapshot(&self, _: &golden_core::events::EventFrame) -> bool {
        false
    }

    fn lifecycle_requires_tree_snapshot(&self) -> bool {
        false
    }

    fn user_container_rules(&self) -> Option<UserContainerRules> {
        Some(UserContainerRules::new(&[CHANNEL]))
    }

    fn create_user_item(&self, node_type: &str) -> Option<Box<dyn Node>> {
        (node_type == CHANNEL).then(|| Box::new(ChannelNode::new()) as Box<dyn Node>)
    }

    fn create_user_item_tree_with_context(
        &self,
        node_type: &str,
        context: &UserItemCreationContext<'_>,
    ) -> Option<NodeTree> {
        let media = context.node(self.node_data().parent?)?;
        let kind = media.as_any().downcast_ref::<MediaNode>()?.kind();
        let in_fx = media
            .node_data()
            .parent
            .and_then(|id| context.node(id))
            .is_some_and(|node| node.get_type() == super::fx::NODE_TYPE);
        (node_type == CHANNEL && kind.has_authored_channel_variants() && !in_fx)
            .then(|| NodeTree::new(super::creation::live_channel(context, kind, "Channel".into())))
    }

    fn user_creatable_items_require_tree_snapshot(&self) -> bool {
        true
    }

    fn user_creatable_items_with_context(
        &self,
        snapshot: &ProcessTreeSnapshot,
        _: NodeId,
        _: &dyn Fn(NodeId) -> Vec<UserCreatableItem>,
    ) -> Vec<UserCreatableItem> {
        let kind = (|| {
            let media = snapshot.node(self.node_data().parent?)?;
            if media
                .parent
                .and_then(|id| snapshot.node(id))
                .is_some_and(|node| node.node_type == super::fx::NODE_TYPE)
            {
                return None;
            }
            let parameters = snapshot.find_child_by_decl_id(media.id, "parameters")?;
            let parameter = snapshot.find_child_by_decl_id(parameters, "parameters/media_kind")?;
            match &snapshot.node(parameter)?.param_value {
                Some(ParamValue::Enum(kind)) => Some(super::media_node::parse_kind(kind)),
                _ => None,
            }
        })();
        if kind.is_some_and(MediaKind::has_authored_channel_variants) {
            vec![UserCreatableItem::new(CHANNEL, CHANNEL, "Channel").with_select_when_created(false)]
        } else {
            Vec::new()
        }
    }
}

pub(crate) fn container(engine: &AppEngine, media: NodeId) -> Result<NodeId, String> {
    match engine.nodes.get(media) {
        Some(AppNode::Media(media)) => media.channels_node().ok_or_else(|| "Channels is missing".into()),
        _ => Err("not source media".into()),
    }
}

pub(crate) fn output_container(engine: &AppEngine, media: NodeId) -> Result<NodeId, String> {
    match engine.nodes.get(media) {
        Some(AppNode::ReferenceMedia(reference)) => reference
            .output_node()
            .and_then(|id| engine.nodes.get(id))
            .and_then(|node| node.node_data().parent)
            .ok_or_else(|| "Reference Channels is missing".into()),
        _ => container(engine, media),
    }
}

pub(crate) fn output_owner<'a>(node: &dyn Node, lookup: impl Fn(NodeId) -> Option<&'a dyn Node>) -> Option<NodeId> {
    if let Some(row) = super::sequence::outputs::row(node) {
        return super::sequence::outputs::row_owner(row, lookup);
    }
    if node.node_data().meta.decl_id.0.starts_with("room/") {
        return super::particle::projection::owner(node, lookup);
    }
    let parent = lookup(node.node_data().parent?)?;
    let owner = lookup(parent.node_data().parent?)?;
    if node.as_any().is::<super::ReferenceOutputNode>() {
        let reference = owner.as_any().downcast_ref::<super::ReferenceNode>()?;
        return (reference.output_node() == Some(node.id())).then_some(owner.id());
    }
    let media = owner.as_any().downcast_ref::<MediaNode>()?;
    (parent.as_any().is::<ChannelsNode>() && media.channels_node() == Some(parent.id())).then_some(owner.id())
}
pub(crate) fn owner(engine: &AppEngine, node: &dyn Node) -> Option<NodeId> {
    output_owner(node, |id| engine.nodes.get(id).map(|node| node as &dyn Node))
}

pub(crate) fn label<'a>(engine: &'a AppEngine, channel: &'a dyn Node) -> &'a str {
    super::sequence::outputs::row(channel)
        .and_then(|id| engine.nodes.get(id))
        .map_or_else(
            || crate::matrix::outputs::label(engine, channel),
            |row| row.node_data().meta.label.as_str(),
        )
}
