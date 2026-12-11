//! Bounded camera metadata shared by the portable desktop control and browser-frame renderer.
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use golden_core::transport::BrowserPreviews;
use golden_video::plan::RasterParameters;

use crate::{media::protocol::ChannelReference, preview::protocol::PortableParticleRequest};

#[cfg(test)]
mod tests;

const MAX_CAMERAS: usize = BrowserPreviews::SOURCE_LIMIT * 2;
const LEASE: Duration = Duration::from_secs(8);
type Key = (ChannelReference, uuid::Uuid);

#[derive(Clone, Default)]
pub(super) struct Views(Arc<Mutex<State>>);

#[derive(Default)]
struct State {
    generation: u64,
    views: HashMap<Key, Entry>,
}

struct Entry {
    camera: RasterParameters,
    last_seen: Instant,
    status: Option<String>,
}

impl State {
    fn focus(&mut self, generation: u64, now: Instant) -> bool {
        if generation < self.generation {
            return false;
        }
        if self.generation != generation {
            self.views.clear();
            self.generation = generation;
        }
        self.views
            .retain(|_, entry| now.saturating_duration_since(entry.last_seen) < LEASE);
        true
    }

    fn binding(&mut self, key: Key, now: Instant) -> Option<&mut Entry> {
        if !self.views.contains_key(&key) && self.views.len() == MAX_CAMERAS {
            return None;
        }
        let entry = self.views.entry(key).or_insert_with(|| Entry {
            last_seen: now,
            camera: RasterParameters::new(&home()).expect("fixed camera parameters"),
            status: None,
        });
        entry.last_seen = now;
        Some(entry)
    }
}

impl Views {
    pub fn camera(&self, generation: u64, reference: ChannelReference, view: uuid::Uuid) -> Option<RasterParameters> {
        let now = Instant::now();
        let mut state = self.0.lock().unwrap_or_else(|error| error.into_inner());
        if !state.focus(generation, now) {
            return None;
        }
        Some(state.binding((reference, view), now)?.camera.clone())
    }

    pub fn report(&self, generation: u64, reference: ChannelReference, view: uuid::Uuid, status: Option<String>) {
        let now = Instant::now();
        let mut state = self.0.lock().unwrap_or_else(|error| error.into_inner());
        if state.focus(generation, now)
            && let Some(entry) = state.binding((reference, view), now)
        {
            entry.status = status;
        }
    }

    pub fn control(&self, generation: u64, input: &str) -> Result<String, String> {
        if input.len() > 1024 {
            return Err("oversized portable particle camera request".into());
        }
        let input: PortableParticleRequest = serde_json::from_str(input).map_err(|error| error.to_string())?;
        let (expected, reference, view, parameters) = match input {
            PortableParticleRequest::Camera {
                project_generation,
                reference,
                view,
                parameters,
            } => (project_generation, reference, view, Some(parameters)),
            PortableParticleRequest::Status {
                project_generation,
                reference,
                view,
            } => (project_generation, reference, view, None),
        };
        if expected != generation || view.is_nil() {
            return Ok("null".into());
        }
        let now = Instant::now();
        let mut state = self.0.lock().unwrap_or_else(|error| error.into_inner());
        if !state.focus(generation, now) {
            return Ok("null".into());
        }
        let key = (reference, view);
        if let Some(parameters) = parameters {
            if !parameters
                .iter()
                .flatten()
                .all(|value| value.is_finite() && value.abs() <= 100_000.0)
                || !(0.0..=5.0).contains(&parameters[0][3])
                || (parameters[0][3] == 0.0 && parameters[1][3] == 0.0)
                || (parameters[2][3] < 0.0 && parameters[3][3] <= 0.0)
            {
                return Err("invalid portable particle camera values".into());
            }
            let entry = state
                .binding(key, now)
                .ok_or("portable particle camera limit reached")?;
            if !entry.camera.replace(&parameters) {
                return Err("invalid portable particle camera layout".into());
            }
        }
        let status = state.views.get_mut(&key).and_then(|entry| {
            entry.last_seen = now;
            entry.status.as_deref()
        });
        serde_json::to_string(&status).map_err(|error| error.to_string())
    }
}

// Matches the authored workbench's Home camera (geometry.ts), also used by headless previews.
fn home() -> [[f32; 4]; 4] {
    let extent = crate::preview::layout::particle_extent();
    let (sy, cy) = (std::f32::consts::PI - 0.34).sin_cos();
    let (sp, cp) = 0.29f32.sin_cos();
    let [x, y, z] = [sy * cp, sp, cy * cp];
    [
        [8.0 * x, 0.45 + 8.0 * y, 8.0 * z, 24.0f32.to_radians().tan()],
        [-cy, 0.0, sy, 0.0],
        // A negative width selects the independent editor camera in the particle shader.
        [-sy * sp, cp, -cy * sp, -(extent.width() as f32)],
        [-x, -y, -z, extent.height() as f32],
    ]
}
