//! Public channel admission, including virtual Reference identities, never changes internal IDs.
use super::{ChannelNode, protocol::ChannelReference, sequence::outputs};
use crate::app::{AppEngine, AppNode};
use golden_io::RevisionGuard;

pub(super) fn exposed(engine: &AppEngine, reference: ChannelReference) -> bool {
    match engine
        .node_id_by_uuid(reference.channel.0)
        .and_then(|id| engine.nodes.get(id))
    {
        Some(AppNode::MediaChannel(channel)) => channel_exposed(engine, channel),
        _ => true,
    }
}
pub(super) fn channel_exposed(engine: &AppEngine, channel: &ChannelNode) -> bool {
    if let Some(row) = outputs::row(channel) {
        return outputs::exposed(engine, row);
    }
    crate::matrix::outputs::exposed(engine, channel)
}

pub(super) fn guard(engine: &AppEngine, reference: ChannelReference) -> Option<RevisionGuard> {
    match engine
        .node_id_by_uuid(reference.channel.0)
        .and_then(|id| engine.nodes.get(id))
    {
        Some(AppNode::MediaChannel(channel)) => {
            if outputs::row(channel.as_ref()).is_some() {
                let AppNode::Media(owner) = engine.nodes.get(super::channels::owner(engine, channel.as_ref())?)? else {
                    return None;
                };
                return Some(owner.guard());
            }
            crate::matrix::outputs::guard(engine, channel)
        }
        _ => None,
    }
}
