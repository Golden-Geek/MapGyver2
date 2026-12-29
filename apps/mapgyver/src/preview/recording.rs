//! One bounded recording request and readback handoff for a live render owner.
use std::sync::{Arc, Mutex};

use golden_io::WorkerNotifier;
use golden_video::{
    OutputId,
    readback::ReadbackFrame,
    runtime::{CompletionToken, PlanIdentity},
};

use super::layout::RecordingAtlas;

#[derive(Clone, Default)]
pub(crate) struct RecordingDemand(Arc<Mutex<State>>);

#[derive(Default)]
struct State {
    next_take: u64,
    wake: Option<WorkerNotifier>,
    take: Option<Take>,
}

struct Take {
    request: RecordingRequest,
    consumer: WorkerNotifier,
    frame: Option<RecordingReadback>,
    error: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct RecordingKey {
    take: u64,
    revision: u64,
}

#[derive(Clone)]
pub(super) struct RecordingRequest {
    pub key: RecordingKey,
    project: u64,
    pub atlas: RecordingAtlas,
    pub reset_time: bool,
    #[cfg(native_d3d11)]
    pub rate: golden_time::RationalRate,
}

#[derive(Clone, Copy, serde::Serialize)]
pub(crate) struct RecordedFrameSource {
    pub output: OutputId,
    pub submission: CompletionToken,
    pub plan: PlanIdentity,
}

pub(crate) struct RecordingReadback {
    pub source: RecordedFrameSource,
    pub pixels: Vec<u8>,
}

pub(crate) struct RecordingLease {
    demand: RecordingDemand,
    take: u64,
}

impl RecordingDemand {
    pub(crate) fn attach(
        &self,
        project: u64,
        atlas: RecordingAtlas,
        consumer: WorkerNotifier,
        #[cfg(native_d3d11)] rate: golden_time::RationalRate,
    ) -> Result<RecordingLease, String> {
        let mut state = self.0.lock().unwrap();
        if state.take.is_some() {
            return Err("The live renderer already has a recording consumer".into());
        }
        let take = state.next_take.checked_add(1).ok_or("Recording identity exhausted")?;
        state.next_take = take;
        state.take = Some(Take {
            request: RecordingRequest {
                key: RecordingKey { take, revision: 0 },
                project,
                atlas,
                reset_time: false,
                #[cfg(native_d3d11)]
                rate,
            },
            consumer,
            frame: None,
            error: None,
        });
        let wake = state.wake.clone();
        drop(state);
        if let Some(wake) = wake {
            wake.notify();
        }
        Ok(RecordingLease {
            demand: self.clone(),
            take,
        })
    }

    pub(super) fn set_notifier(&self, wake: WorkerNotifier) {
        self.0.lock().unwrap().wake = Some(wake);
    }

    pub(super) fn request(&self, project: u64) -> Option<RecordingRequest> {
        let state = self.0.lock().unwrap();
        let take = state.take.as_ref()?;
        (take.request.project == project && take.error.is_none()).then(|| take.request.clone())
    }

    pub(super) fn publish(&self, key: RecordingKey, output: OutputId, frame: ReadbackFrame) {
        let mut state = self.0.lock().unwrap();
        let Some(take) = state
            .take
            .as_mut()
            .filter(|take| take.request.key == key && take.error.is_none())
        else {
            return;
        };
        let previous = take.frame.replace(RecordingReadback {
            source: RecordedFrameSource {
                output,
                submission: frame.submission,
                plan: frame.plan,
            },
            pixels: frame.pixels,
        });
        let consumer = take.consumer.clone();
        drop(state);
        consumer.notify();
        drop(previous);
    }

    pub(super) fn fail(&self, key: RecordingKey, error: String) {
        if let Some(take) = self.0.lock().unwrap().take.as_mut()
            && take.request.key == key
        {
            take.error = Some(error);
            take.frame = None;
            take.consumer.notify();
        }
    }
}

impl RecordingLease {
    pub(crate) fn begin(&self, reset_time: bool, show_action: bool) -> Result<(), String> {
        if !reset_time && !show_action {
            return Ok(());
        }
        let mut state = self.demand.0.lock().unwrap();
        let take = state
            .take
            .as_mut()
            .filter(|take| take.request.key.take == self.take)
            .ok_or("The live recording request ended")?;
        if let Some(error) = &take.error {
            return Err(error.clone());
        }
        take.request.key.revision = take
            .request
            .key
            .revision
            .checked_add(1)
            .ok_or("Recording revision exhausted")?;
        take.request.reset_time = reset_time;
        take.frame = None;
        let wake = state.wake.clone();
        drop(state);
        if let Some(wake) = wake {
            wake.notify();
        }
        Ok(())
    }

    pub(crate) fn frame(&self) -> Result<Option<RecordingReadback>, String> {
        let mut state = self.demand.0.lock().unwrap();
        let take = state
            .take
            .as_mut()
            .filter(|take| take.request.key.take == self.take)
            .ok_or("The live recording request ended")?;
        if let Some(error) = &take.error {
            return Err(error.clone());
        }
        Ok(take.frame.take())
    }
}

impl Drop for RecordingLease {
    fn drop(&mut self) {
        let mut state = self.demand.0.lock().unwrap();
        if state
            .take
            .as_ref()
            .is_some_and(|take| take.request.key.take == self.take)
        {
            state.take = None;
            let wake = state.wake.clone();
            drop(state);
            if let Some(wake) = wake {
                wake.notify();
            }
        }
    }
}
