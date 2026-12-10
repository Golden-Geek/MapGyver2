//! Project-scoped weak media registrations; authored nodes retain the actual transport owners.
use super::VideoControl;
use crate::{
    app::{AppEngine, AppNode},
    media::protocol::{ChannelId, MediaId},
};
use golden_core::node::NodeUuid;
use golden_io::RevisionGuard;
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, Weak},
};

#[derive(Default)]
pub(crate) struct Registry {
    videos: Mutex<HashMap<MediaId, Weak<VideoControl>>>,
    sequences: Mutex<HashMap<MediaId, golden_io::RevisionReader>>,
    sequence_lengths: Mutex<SequenceLengths>,
}

#[derive(Default)]
struct SequenceLengths {
    blocks: HashMap<NodeUuid, Weak<()>>,
    new_blocks: HashSet<NodeUuid>,
    changed_channels: HashSet<ChannelId>,
}

pub(crate) struct SequenceLengthWork {
    pub blocks: Vec<NodeUuid>,
    pub new_blocks: HashSet<NodeUuid>,
    pub changed_channels: HashSet<ChannelId>,
}
impl Registry {
    pub(crate) fn register_sequence_block(&self, block: NodeUuid, lifetime: Weak<()>) {
        let mut lengths = self.sequence_lengths.lock().unwrap();
        lengths.blocks.insert(block, lifetime);
        lengths.new_blocks.insert(block);
    }

    pub(crate) fn video_duration_changed(&self, channel: ChannelId) {
        self.sequence_lengths.lock().unwrap().changed_channels.insert(channel);
    }

    pub(crate) fn take_sequence_length_work(&self) -> Option<SequenceLengthWork> {
        let mut lengths = self.sequence_lengths.lock().unwrap();
        if lengths.new_blocks.is_empty() && lengths.changed_channels.is_empty() {
            return None;
        }
        lengths.blocks.retain(|_, lifetime| lifetime.strong_count() > 0);
        let new_blocks = std::mem::take(&mut lengths.new_blocks);
        let changed_channels = std::mem::take(&mut lengths.changed_channels);
        let blocks = if changed_channels.is_empty() {
            new_blocks.iter().copied().collect()
        } else {
            lengths.blocks.keys().copied().collect()
        };
        Some(SequenceLengthWork {
            blocks,
            new_blocks,
            changed_channels,
        })
    }

    pub fn register_sequence(&self, media: MediaId, lifetime: golden_io::RevisionReader) {
        self.sequences.lock().unwrap().insert(media, lifetime);
    }

    pub(crate) fn sequences(&self) -> Vec<MediaId> {
        let mut owners = self.sequences.lock().unwrap();
        owners.retain(|_, reader| reader.guard_at(reader.current()).is_current());
        let mut ids = owners.keys().copied().collect::<Vec<_>>();
        ids.sort_unstable_by_key(|media| media.0.0);
        ids
    }

    pub fn register(&self, media: MediaId, control: Weak<VideoControl>) -> Result<(), String> {
        let mut owners = self.videos.lock().map_err(|_| "Video registry poisoned")?;
        if !owners.contains_key(&media) && owners.len() >= 4096 {
            owners.retain(|_, owner| owner.strong_count() != 0);
            if owners.len() >= 4096 {
                return Err("Video metadata exceeds 4096 media owners".into());
            }
        }
        owners.insert(media, control);
        Ok(())
    }
    pub(crate) fn controls(&self) -> Vec<Arc<VideoControl>> {
        let mut owners = self.videos.lock().unwrap();
        owners.retain(|_, owner| owner.strong_count() != 0);
        owners
            .values()
            .filter_map(Weak::upgrade)
            .filter(|control| control.needs_metadata())
            .collect()
    }
}
pub(crate) struct Source {
    #[cfg(browser_preview)]
    pub instance: uuid::Uuid,
    pub registry: Arc<Registry>,
    pub matrix_audio: Arc<crate::matrix::audio::Registry>,
    #[cfg(all(windows, target_arch = "x86_64"))]
    pub ndi_inputs: Arc<crate::media::rendering::ndi::Inputs>,
    #[cfg(all(windows, target_arch = "x86_64", feature = "video-files"))]
    pub ndi_outputs: Option<Arc<crate::screens::NdiAudioRegistry>>,
    pub guard: RevisionGuard,
}
impl Source {
    pub fn capture(engine: &AppEngine) -> Result<Self, String> {
        let id = crate::media::authoring::manager(engine)?;
        let Some(AppNode::MediaManager(manager)) = engine.nodes.get(id) else {
            unreachable!()
        };
        Ok(Self {
            #[cfg(browser_preview)]
            instance: manager.instance,
            registry: manager.videos.clone(),
            matrix_audio: manager.matrix_audio.clone(),
            #[cfg(all(windows, target_arch = "x86_64"))]
            ndi_inputs: manager.ndi_inputs.clone(),
            #[cfg(all(windows, target_arch = "x86_64", feature = "video-files"))]
            ndi_outputs: crate::screens::NdiAudioRegistry::capture(engine),
            guard: manager.project_guard(),
        })
    }
}
