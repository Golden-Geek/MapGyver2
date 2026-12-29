//! A block path identifies a playback instance across captures and through nested sequences.
use super::super::{
    protocol::{ChannelReference, MediaId, MediaKind},
    reference::Resolver,
};
use crate::app::{AppEngine, AppNode};
use golden_core::node::{Node, NodeUuid};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, time::Instant};
use uuid::Uuid;

#[cfg(particle_gpu)]
mod clock;
#[cfg(particle_gpu)]
pub(in crate::media) use clock::{LiveBlock, LiveSequence};

/// An upcoming file claims the same block path as the visible instance, but does not
/// join the render graph until the playhead actually enters the clip.
#[cfg(feature = "video-files")]
#[derive(Clone)]
pub(in crate::media) struct VideoWarmup {
    pub delay: u64,
    pub reference: ChannelReference,
    pub file: super::super::protocol::AssetLocator,
    pub control: std::sync::Arc<super::super::video::VideoControl>,
}

#[derive(Clone, Copy)]
pub(in crate::media) struct BlockTime {
    path: Uuid,
    pub position: u64,
    #[cfg(all(windows, feature = "native-video"))]
    pub elapsed: u64,
}

impl BlockTime {
    pub(super) fn new(parent: Option<Self>, block: Uuid, position: u64, _elapsed: u64) -> Self {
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
            elapsed: _elapsed,
        }
    }
}

pub(in crate::media) struct PlaybackChannels<'a> {
    engine: &'a AppEngine,
    resolver: Resolver<'a>,
    pub observed: Instant,
    pub export: Option<super::super::capture::ExportSample>,
    #[cfg(particle_gpu)]
    pub live: bool,
    #[cfg(particle_gpu)]
    clocks: HashMap<Uuid, std::sync::Arc<LiveBlock>>,
    aliases: HashMap<ChannelReference, (ChannelReference, BlockTime)>,
    settings: HashMap<Uuid, super::preset_track::SampledSettings>,
    empty: super::preset_track::SampledSettings,
    layers: HashMap<ChannelReference, (golden_video::Extent2D, super::VisualInstances)>,
}

impl<'a> PlaybackChannels<'a> {
    pub fn new(engine: &'a AppEngine) -> Self {
        Self {
            engine,
            resolver: Resolver::new(engine),
            observed: Instant::now(),
            export: None,
            #[cfg(particle_gpu)]
            live: false,
            #[cfg(particle_gpu)]
            clocks: HashMap::new(),
            aliases: HashMap::new(),
            settings: HashMap::new(),
            empty: Default::default(),
            layers: HashMap::new(),
        }
    }

    pub fn values(&self, time: Option<BlockTime>) -> &super::animation::Samples {
        &self.settings(time).values
    }

    pub fn settings(&self, time: Option<BlockTime>) -> &super::preset_track::SampledSettings {
        time.and_then(|time| self.settings.get(&time.path))
            .unwrap_or(&self.empty)
    }

    pub fn position(&self, time: Option<BlockTime>) -> Option<u64> {
        time.map(|time| time.position)
            .or_else(|| self.export.map(|sample| sample.position))
    }

    #[cfg(particle_gpu)]
    pub fn live_block(&self, time: BlockTime) -> Option<std::sync::Arc<LiveBlock>> {
        self.clocks.get(&time.path).cloned()
    }

    #[cfg(particle_gpu)]
    pub(super) fn set_live_block(&mut self, time: BlockTime, clock: std::sync::Arc<LiveBlock>) {
        self.clocks.insert(time.path, clock);
    }

    pub fn video_key(&self, mut reference: ChannelReference) -> ChannelReference {
        if let Some(sample) = self.export {
            let hash = Sha256::new()
                .chain_update(sample.take.as_bytes())
                .chain_update(reference.media.0.0.as_bytes())
                .finalize();
            reference.media = MediaId(NodeUuid(Uuid::from_bytes(hash[..16].try_into().unwrap())));
        }
        reference
    }

    pub(super) fn set_settings(&mut self, time: BlockTime, settings: super::preset_track::SampledSettings) {
        if !settings.is_empty() {
            self.settings.insert(time.path, settings);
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
        if self.settings(Some(time)).is_empty()
            && !(media.kind() == MediaKind::Extension && super::sequence_node(self.engine, media.id()).is_ok())
            && !matches!(
                media.kind(),
                MediaKind::Sequence | MediaKind::Video | MediaKind::Composition | MediaKind::Shader
            )
        {
            return Ok(source);
        }
        let output = ChannelReference {
            media: MediaId(NodeUuid(time.path)),
            channel: source.channel,
        };
        self.aliases.insert(output, (source, time));
        Ok(output)
    }

    #[cfg(feature = "video-files")]
    pub(super) fn warm_video(
        &mut self,
        selection: super::super::MediaSource,
        time: BlockTime,
        delay: u64,
        guards: &mut Vec<golden_io::RevisionGuard>,
    ) -> Option<VideoWarmup> {
        use super::super::{authoring, protocol::ChannelSource, routing_enabled};
        use golden_core::node::Node;
        let engine = self.engine;
        let mut source_guards = Vec::new();
        let source = selection.capture(engine, &mut source_guards).ok()??;
        let source = self.resolver.canonical(source).ok()?;
        let AppNode::Media(media) = engine.nodes.get(engine.node_id_by_uuid(source.media.0)?)? else {
            return None;
        };
        let AppNode::MediaChannel(channel) = engine.nodes.get(engine.node_id_by_uuid(source.channel.0)?)? else {
            return None;
        };
        if channel.kind() != MediaKind::Video
            || channel.node_data().parent != media.channels_node()
            || !routing_enabled(engine, channel.as_ref())
        {
            return None;
        }
        let ChannelSource::Video { file: Some(file) } =
            authoring::effective_definition(engine, channel.as_ref()).ok()?.source
        else {
            return None;
        };
        let reference = ChannelReference {
            media: MediaId(NodeUuid(time.path)),
            channel: source.channel,
        };
        let (control, guard) = media
            .video_control()?
            .block_control(self.video_key(reference), &file, time.position)
            .ok()?;
        guards.extend(source_guards);
        guards.extend([media.guard(), channel.guard(), guard]);
        Some(VideoWarmup {
            delay,
            reference,
            file,
            control,
        })
    }
}
