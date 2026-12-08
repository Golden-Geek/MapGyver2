//! Publish composed Screen readbacks without calling the codec on the render thread.
use crate::omt::Sender;
use golden_time::RationalRate;
use golden_video::{
    Extent2D,
    native::{OutputSnapshot, OutputState},
    readback::{ReadbackFrame, ReadbackSink, readback_channel},
};
use std::{
    io,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, RecvTimeoutError},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

#[derive(Default)]
struct State {
    ready: bool,
    error: Option<Arc<str>>,
    accepted: u64,
}

pub(super) struct Publisher {
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
    state: Arc<Mutex<State>>,
}

impl Publisher {
    pub fn spawn(name: String, extent: Extent2D, rate: RationalRate) -> io::Result<(Self, ReadbackSink)> {
        let (sink, frames) = readback_channel();
        let stop = Arc::new(AtomicBool::new(false));
        let state = Arc::new(Mutex::new(State::default()));
        let cancel = stop.clone();
        let report = state.clone();
        let worker = thread::Builder::new()
            .name("mapgyver-omt-sender".into())
            .spawn(move || run(&name, extent, rate, frames, &cancel, &report))?;
        Ok((
            Self {
                stop,
                worker: Some(worker),
                state,
            },
            sink,
        ))
    }

    pub fn decorate(&self, output: &mut OutputSnapshot) {
        let state = self.state.lock().unwrap();
        // Readback acknowledgement is not network delivery.
        output.accepted_frames = state.accepted;
        if let Some(error) = &state.error {
            output.error = Some(error.clone());
            output.state = if state.ready {
                OutputState::Recovering
            } else {
                OutputState::Unavailable
            };
        } else if !state.ready && output.state == OutputState::Ready {
            output.state = OutputState::Starting;
        }
    }
}

impl Drop for Publisher {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            // Release the SDK sender before a replacement renderer binds the same name.
            let _ = worker.join();
        }
    }
}

fn run(
    name: &str,
    extent: Extent2D,
    rate: RationalRate,
    frames: Receiver<ReadbackFrame>,
    stop: &AtomicBool,
    state: &Mutex<State>,
) {
    let origin = Instant::now();
    let mut next_retry = origin;
    let mut sender = None;
    while !stop.load(Ordering::Acquire) {
        if sender.is_none() && Instant::now() >= next_retry {
            let mut error = None;
            match Sender::new(name) {
                Ok(endpoint) => sender = Some(endpoint),
                Err(failure) => {
                    next_retry = Instant::now() + Duration::from_secs(2);
                    error = Some(Arc::from(failure));
                }
            }
            let mut state = state.lock().unwrap();
            state.ready = sender.is_some();
            state.error = error;
        }
        let mut frame = match frames.recv_timeout(Duration::from_millis(100)) {
            Ok(frame) => frame,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        if stop.load(Ordering::Acquire) {
            break;
        }
        if let Some(endpoint) = &mut sender {
            let result = endpoint.send(extent, rate, origin.elapsed(), &mut frame.pixels);
            let mut state = state.lock().unwrap();
            match result {
                Ok(accepted) => {
                    state.error = None;
                    if accepted {
                        state.accepted = state.accepted.saturating_add(1);
                    }
                }
                Err(error) => state.error = Some(Arc::from(error)),
            }
        }
    }
}
