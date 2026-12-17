//! A field's latest transient pointer sample and its owning gesture.

use golden_core::{
    application::UiClientLease,
    extensions::{ExtensionViewportPointer, ExtensionViewportSample},
};
use golden_io::RevisionGuard;
use golden_video::compute::LiveUniform;
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use uuid::Uuid;

const POINTER_BYTES: usize = 16;
const SAMPLE_LIFETIME: Duration = Duration::from_millis(750);

#[derive(Clone)]
pub(in crate::media) struct Stream(Arc<State>);

struct State {
    capture: Mutex<Option<Capture>>,
    uniform: LiveUniform,
}

struct Capture {
    gesture: Uuid,
    client: UiClientLease,
    media: RevisionGuard,
    package: RevisionGuard,
}

impl PartialEq for Stream {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Default for Stream {
    fn default() -> Self {
        Self(Arc::new(State {
            capture: Mutex::new(None),
            uniform: LiveUniform::new(POINTER_BYTES).expect("fixed pointer uniform size"),
        }))
    }
}

impl Stream {
    pub(super) fn uniform(&self) -> LiveUniform {
        self.0.uniform.clone()
    }

    pub(super) fn send(
        &self,
        gesture: Uuid,
        client: &UiClientLease,
        media: RevisionGuard,
        package: RevisionGuard,
        input: ExtensionViewportPointer,
    ) -> Result<(), String> {
        use ExtensionViewportPointer::{Begin, Cancel, End, Move};
        let mut active = self.0.capture.lock().map_err(|_| "The field pointer is unavailable")?;
        if let Begin { sample } = input {
            let capture = Capture {
                gesture,
                client: client.clone(),
                media,
                package,
            };
            self.publish(&capture, sample)?;
            *active = Some(capture);
        } else if let Some(capture) = active
            .as_ref()
            .filter(|capture| capture.gesture == gesture && capture.client.same_connection(client))
        {
            match input {
                Move { sample } => self.publish(capture, sample)?,
                End | Cancel => {
                    self.0
                        .uniform
                        .publish(vec![0; POINTER_BYTES])
                        .map_err(|error| error.to_string())?;
                    *active = None;
                }
                Begin { .. } => unreachable!("begin handled above"),
            }
        }
        Ok(())
    }

    fn publish(&self, capture: &Capture, sample: ExtensionViewportSample) -> Result<(), String> {
        let client = capture.client.clone();
        let media = capture.media.clone();
        let package = capture.package.clone();
        let deadline = Instant::now() + SAMPLE_LIFETIME;
        let bytes = [sample.x as f32, sample.y as f32, sample.pressure as f32, 1.0]
            .into_iter()
            .flat_map(f32::to_le_bytes)
            .collect();
        self.0
            .uniform
            .publish_while(bytes, move || {
                !client.is_closed() && media.is_current() && package.is_current() && Instant::now() < deadline
            })
            .map_err(|error| error.to_string())
    }
}
