//! A block path identifies a playback instance across captures and through nested sequences.
use super::super::{
    protocol::{ChannelReference, MediaId, MediaKind},
    reference::Resolver,
};
use crate::app::{AppEngine, AppNode};
use golden_core::node::NodeUuid;
use sha2::{Digest, Sha256};
use std::{collections::HashMap, time::Instant};
use uuid::Uuid;

#[derive(Clone, Copy)]
pub(in crate::media) struct BlockTime {
    path: Uuid,
    pub position: u64,
    #[cfg(all(windows, feature = "native-video"))]
    pub sequence_position: u64,
}

impl BlockTime {
    pub(super) fn new(parent: Option<Self>, block: Uuid, position: u64, _sequence_position: u64) -> Self {
        let path = parent.map_or(block, |parent| {
            let hash = Sha256::new()
                .chain_update(parent.path.as_bytes())
                .chain_update(block.as_bytes())
                .finalize();
            Uuid::from_bytes(hash[..16].try_into().unwrap())
        });
        Self {
            path,
            position,
            #[cfg(all(windows, feature = "native-video"))]
            sequence_position: _sequence_position,
        }
    }
}

pub(in crate::media) struct PlaybackChannels<'a> {
    engine: &'a AppEngine,
    resolver: Resolver<'a>,
    pub observed: Instant,
    aliases: HashMap<ChannelReference, (ChannelReference, BlockTime)>,
    layers: HashMap<ChannelReference, (golden_video::Extent2D, super::VisualInstances)>,
}

impl<'a> PlaybackChannels<'a> {
    pub fn new(engine: &'a AppEngine) -> Self {
        Self {
            engine,
            resolver: Resolver::new(engine),
            observed: Instant::now(),
            aliases: HashMap::new(),
            layers: HashMap::new(),
        }
    }

    pub fn resolve(&self, output: ChannelReference) -> (ChannelReference, Option<BlockTime>) {
        self.aliases
            .get(&output)
            .map_or((output, None), |&(source, time)| (source, Some(time)))
    }

    pub fn take_layer(&mut self, output: ChannelReference) -> Option<(golden_video::Extent2D, super::VisualInstances)> {
        self.layers.remove(&output)
    }

    pub(super) fn layer(
        &mut self,
        parent: Option<BlockTime>,
        layer: NodeUuid,
        canvas: golden_video::Extent2D,
        content: super::VisualInstances,
    ) -> ChannelReference {
        let output = ChannelReference {
            media: MediaId(NodeUuid(BlockTime::new(parent, layer.0, 0, 0).path)),
            channel: super::ChannelId(layer),
        };
        self.layers.insert(output, (canvas, content));
        output
    }

    pub fn source(&mut self, source: ChannelReference, time: BlockTime) -> Result<ChannelReference, String> {
        let media = self
            .resolver
            .leaf(source.media)?
            .and_then(|leaf| self.engine.node_id_by_uuid(leaf.0))
            .and_then(|id| self.engine.nodes.get(id));
        let Some(AppNode::Media(media)) = media else {
            return Ok(source);
        };
        if !matches!(
            media.kind(),
            MediaKind::Sequence | MediaKind::Video | MediaKind::Composition | MediaKind::Shader
        ) {
            return Ok(source);
        }
        let output = ChannelReference {
            media: MediaId(NodeUuid(time.path)),
            channel: source.channel,
        };
        self.aliases.insert(output, (source, time));
        Ok(output)
    }
}
