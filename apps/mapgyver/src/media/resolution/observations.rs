//! Bounded CPU metadata only; revisions fence source changes, Weak ownership fences renderer stop.
use super::{ChannelAvailability, ChannelResolution};
use crate::media::protocol::{ChannelReference, ChannelSource};
use golden_io::RevisionGuard;
use golden_video::Extent2D;
use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, Mutex, Weak},
};

pub(crate) struct ResolutionSnapshot {
    guards: Arc<[RevisionGuard]>,
    owner: Weak<()>,
    channels: HashMap<ChannelReference, ChannelResolution>,
}
impl ResolutionSnapshot {
    pub fn new(
        channels: impl Iterator<Item = (ChannelReference, ChannelResolution)>,
        guards: Arc<[RevisionGuard]>,
        owner: Weak<()>,
    ) -> Result<Self, String> {
        let mut result = HashMap::new();
        for (reference, resolution) in channels {
            if result.len() == 4096 {
                return Err("source resolution metadata exceeds 4096 channels".into());
            }
            result.insert(reference, resolution);
        }
        Ok(Self {
            guards,
            owner,
            channels: result,
        })
    }
}

#[derive(Default)]
pub(crate) struct RuntimeResolutions {
    snapshots: Mutex<Vec<ResolutionSnapshot>>,
    files: super::files::FileResolutions,
}
impl RuntimeResolutions {
    pub fn publish(&self, snapshot: ResolutionSnapshot) {
        let mut current = self.snapshots.lock().expect("source resolution lock poisoned");
        current.retain(|previous| previous.owner.strong_count() != 0 && !previous.owner.ptr_eq(&snapshot.owner));
        current.push(snapshot);
    }
    pub fn extent(&self, reference: ChannelReference) -> Option<Extent2D> {
        self.read(reference, |resolution| resolution.extent)
    }

    pub fn source_extent(&self, reference: ChannelReference) -> Option<Extent2D> {
        self.read(reference, |resolution| {
            if resolution.availability == ChannelAvailability::Ready {
                resolution.source_extent
            } else {
                None
            }
        })
    }

    pub fn file_extent(&self, source: &ChannelSource, root: Option<&Path>) -> Option<Extent2D> {
        self.files.read(source, root)
    }

    fn read(
        &self,
        reference: ChannelReference,
        extent: impl Fn(&ChannelResolution) -> Option<Extent2D>,
    ) -> Option<Extent2D> {
        let current = self.snapshots.lock().expect("source resolution lock poisoned");
        current.iter().rev().find_map(|snapshot| {
            let _owner = snapshot.owner.upgrade()?;
            let resolution = snapshot.channels.get(&reference)?;
            let value = extent(resolution)?;
            snapshot.guards.iter().all(RevisionGuard::is_current).then_some(value)
        })
    }
}
