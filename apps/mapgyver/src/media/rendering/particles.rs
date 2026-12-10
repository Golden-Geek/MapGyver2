//! One bounded particle behavior compiler for the channel renderer, regardless of backend.
use std::collections::HashSet;

use golden_io::WorkerNotifier;

use crate::media::{
    capture::CapturedChannels,
    particle::behavior::compiler::{Linked, Programs},
    protocol::ChannelReference,
};

pub(super) struct Preparation {
    notify: WorkerNotifier,
    programs: Option<Programs>,
}

impl Preparation {
    pub fn new(notify: WorkerNotifier) -> Self {
        Self { notify, programs: None }
    }

    pub fn sync(&mut self, capture: &CapturedChannels, references: &[ChannelReference]) -> Result<(), String> {
        let wanted = references.iter().copied().collect::<HashSet<_>>();
        let scenes = || {
            capture
                .channels
                .iter()
                .filter(|channel| channel.enabled && wanted.contains(&channel.reference))
                .filter_map(|channel| Some((channel.reference, &channel.particle.as_ref()?.behaviors)))
        };
        if self.programs.is_none() && scenes().any(|(_, scene)| scene.has_definitions()) {
            self.programs = Some(Programs::new(self.notify.clone())?);
        }
        if let Some(programs) = &mut self.programs {
            programs.sync(capture.project, scenes());
        }
        Ok(())
    }

    pub fn service(&mut self) -> bool {
        self.programs.as_mut().is_some_and(Programs::service)
    }

    pub fn active(&self, reference: ChannelReference) -> Option<&Linked> {
        self.programs.as_ref()?.active(reference)
    }

    pub fn status(&self, reference: ChannelReference) -> Option<String> {
        self.programs.as_ref()?.status(reference)
    }
}
