//! One bounded particle behavior compiler for the channel renderer, regardless of backend.
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use golden_io::WorkerNotifier;

use crate::media::{
    capture::CapturedChannels,
    particle::{
        behavior::compiler::{Linked, Programs, prepared_default},
        gpu::TextureInput,
        mesh::{Prepared, Request, preparation::Meshes},
    },
    protocol::ChannelReference,
};

pub(super) struct Preparation {
    notify: WorkerNotifier,
    builtin_scenes: HashSet<ChannelReference>,
    programs: Option<Programs>,
    meshes: Option<Meshes>,
    requests: HashMap<ChannelReference, Vec<Arc<Request>>>,
}

impl Preparation {
    pub fn new(notify: WorkerNotifier) -> Self {
        Self {
            notify,
            builtin_scenes: HashSet::new(),
            programs: None,
            meshes: None,
            requests: HashMap::new(),
        }
    }

    pub fn sync(&mut self, capture: &CapturedChannels, references: &[ChannelReference]) -> Result<(), String> {
        let wanted = references.iter().copied().collect::<HashSet<_>>();
        let scenes = || {
            capture
                .channels
                .iter()
                .filter(|channel| channel.enabled && wanted.contains(&channel.reference))
                .filter_map(|channel| Some((channel.reference, channel.particle.as_ref()?)))
        };
        // Extension drafts share the raster view, but prepare their own shaders.
        self.builtin_scenes.clear();
        self.builtin_scenes.extend(scenes().map(|(reference, _)| reference));
        if self.programs.is_none()
            && scenes().any(|(_, scene)| prepared_default().is_none() || scene.behaviors.has_definitions())
        {
            self.programs = Some(Programs::new(self.notify.clone())?);
        }
        if let Some(programs) = &mut self.programs {
            programs.sync(
                capture.project,
                scenes().map(|(channel, scene)| (channel, &scene.behaviors)),
            );
        }
        self.requests.clear();
        for (reference, scene) in scenes() {
            let requests = scene
                .inputs
                .iter()
                .filter_map(|input| match input {
                    Some(TextureInput::Mesh(request)) => Some(request.clone()),
                    _ => None,
                })
                .collect::<Vec<_>>();
            if !requests.is_empty() {
                self.requests.insert(reference, requests);
            }
        }
        if self.meshes.is_none() && !self.requests.is_empty() {
            self.meshes = Some(Meshes::new(self.notify.clone())?);
        }
        if let Some(meshes) = &mut self.meshes {
            meshes.sync(capture.project, self.requests.values().flatten().cloned());
        }
        Ok(())
    }

    pub fn service(&mut self) -> bool {
        let programs_changed = self.programs.as_mut().is_some_and(Programs::service);
        let meshes_changed = self.meshes.as_mut().is_some_and(Meshes::service);
        programs_changed || meshes_changed
    }

    pub fn program(&self, reference: ChannelReference) -> Option<&Linked> {
        self.programs
            .as_ref()
            .and_then(|programs| programs.active(reference))
            .or_else(|| prepared_default()?.as_ref().ok())
    }

    pub fn status(&self, reference: ChannelReference) -> Option<String> {
        if !self.builtin_scenes.contains(&reference) {
            return None;
        }
        if self.program(reference).is_none() {
            match prepared_default() {
                None => return Some("Preparing built-in particle shaders".into()),
                Some(Err(error)) => {
                    return Some(format!(
                        "Built-in particle shader failed\n{}",
                        error.chars().take(4096).collect::<String>()
                    ));
                }
                Some(Ok(_)) => {} // The shared program finished during this observation.
            }
        }
        let mesh_status = self.requests.get(&reference).and_then(|requests| {
            requests
                .iter()
                .find_map(|request| self.meshes.as_ref()?.status(request))
        });
        mesh_status.or_else(|| self.programs.as_ref()?.status(reference))
    }

    pub fn mesh(&self, request: &Request) -> Option<&Prepared> {
        self.meshes.as_ref()?.prepared(request)
    }
}
