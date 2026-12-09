//! Read-only, bounded waveform previews. Decoding never runs on the engine or audio thread.
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, OnceLock, mpsc::TrySendError},
};

use golden_audio::{AudioFilePeaks, AudioSourceFingerprint, audio_file_peaks};
use golden_io::WorkerTask;

use crate::app::{AppEngine, AppNode};
use golden_core::node::NodeUuid;

use super::MediaEditResult;

type Reply = Arc<OnceLock<Option<AudioFilePeaks>>>;
type Job = (AudioSourceFingerprint, Reply);

struct Cache {
    worker: WorkerTask<Job>,
    entries: VecDeque<Job>,
}

impl Cache {
    fn new() -> std::io::Result<Self> {
        let worker = WorkerTask::<Job>::spawn_with_capacity("sequence-waveforms", 8, |jobs| {
            for (file, reply) in jobs {
                let _ = reply.set(audio_file_peaks(&file.canonical_path).ok());
            }
        })?;
        Ok(Self {
            worker,
            entries: VecDeque::new(),
        })
    }

    fn inspect(&mut self, file: AudioSourceFingerprint) -> MediaEditResult {
        if let Some(i) = self.entries.iter().position(|(key, _)| *key == file) {
            let entry = self.entries.remove(i).unwrap();
            let result = match entry.1.get() {
                Some(peaks) => waveform(false, peaks.as_ref()),
                None => waveform(true, None),
            };
            self.entries.push_back(entry);
            return result;
        }
        if self.entries.len() >= 48 {
            let Some(i) = self.entries.iter().position(|(_, reply)| reply.get().is_some()) else {
                return waveform(true, None);
            };
            self.entries.remove(i);
        }
        let reply = Reply::default();
        match self.worker.send((file.clone(), reply.clone())) {
            Ok(()) => self.entries.push_back((file, reply)),
            Err(TrySendError::Full(_)) => {}
            Err(TrySendError::Disconnected(_)) => return waveform(false, None),
        }
        waveform(true, None)
    }
}

fn waveform(pending: bool, result: Option<&AudioFilePeaks>) -> MediaEditResult {
    MediaEditResult::SequenceWaveform {
        pending,
        bin_ms: result.map_or(0.0, |peaks| peaks.bin_seconds * 1000.0),
        peaks: result.map_or_else(Vec::new, |peaks| peaks.bins.clone()),
    }
}

pub(in crate::media) fn inspect(engine: &AppEngine, id: NodeUuid) -> MediaEditResult {
    static CACHE: OnceLock<Option<Mutex<Cache>>> = OnceLock::new();
    let Some(AppNode::SequenceAudioBlock(block)) = engine.node_id_by_uuid(id).and_then(|id| engine.nodes.get(id))
    else {
        return waveform(false, None);
    };
    let Some(path) = block.source_path(engine) else {
        return waveform(false, None);
    };
    let Ok(file) = AudioSourceFingerprint::from_path(path) else {
        return waveform(false, None);
    };
    CACHE
        .get_or_init(|| Cache::new().ok().map(Mutex::new))
        .as_ref()
        .map_or_else(|| waveform(false, None), |cache| cache.lock().unwrap().inspect(file))
}
