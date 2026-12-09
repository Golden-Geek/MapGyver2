//! A stalled project actor must not starve the PCM producer. Publish only the latest
//! completed authoring snapshot and let the producer keep rendering while we wait.
use super::Output;
use crate::{
    app::AppNode,
    media::{sequence::audio, video::registry},
};
use golden_core::application::ProductionRuntime;
use golden_io::{BoundedWorker, RetirementPool, WorkerLimits};
use std::{
    io,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

pub(super) struct Snapshot {
    pub project: Arc<registry::Source>,
    pub root: PathBuf,
    pub sequences: audio::Capture,
    #[cfg(all(windows, target_arch = "x86_64"))]
    pub ndi: Option<Vec<super::ndi::Selected>>,
}

#[derive(Clone, Default)]
pub(super) struct Mailbox(Arc<Mutex<Option<Snapshot>>>);

impl Mailbox {
    pub fn take(&self) -> Option<Snapshot> {
        self.0.try_lock().ok()?.take()
    }
}

pub(super) fn start(
    runtime: ProductionRuntime<AppNode>,
    output: Output,
    mailbox: Mailbox,
    pool: &RetirementPool,
) -> io::Result<BoundedWorker<(), ()>> {
    BoundedWorker::spawn(
        "mapgyver-audio-projection",
        pool,
        WorkerLimits {
            command_items: 1,
            command_weight: 1,
            event_items: 1,
            event_weight: 1,
        },
        move |context| {
            let fallback = std::env::current_dir().unwrap_or_default();
            let mut project: Option<Arc<registry::Source>> = None;
            let mut last_error = None;
            while !context.cancellation().is_cancelled() {
                let checkpoint = context.wake_checkpoint();
                let due = Instant::now() + Duration::from_millis(40);
                if project.as_ref().is_none_or(|source| !source.guard.is_current()) {
                    project = runtime
                        .capture_app(registry::Source::capture)
                        .ok()
                        .and_then(Result::ok)
                        .map(Arc::new);
                }
                if let Some(project) = &project {
                    let owners = project.registry.sequences();
                    let root = runtime
                        .read_model()
                        .current_project_file()
                        .current_path
                        .as_deref()
                        .and_then(|path| std::path::Path::new(path).parent())
                        .unwrap_or(&fallback)
                        .to_owned();
                    let sequences = if owners.is_empty() {
                        Some(Ok(audio::Capture::default()))
                    } else {
                        runtime.capture_app(move |engine| audio::capture(engine, &owners)).ok()
                    };
                    if let Some(sequences) = sequences {
                        let sequences = match sequences {
                            Ok(sequences) => {
                                last_error = None;
                                sequences
                            }
                            Err(error) => {
                                if last_error.as_ref() != Some(&error) {
                                    eprintln!("[mapgyver-audio] Sequence capture: {error}");
                                    last_error = Some(error);
                                }
                                audio::Capture::default()
                            }
                        };
                        #[cfg(all(windows, target_arch = "x86_64"))]
                        let ndi = {
                            let (layout, options) = {
                                let state = output.0.lock().unwrap();
                                (state.layout.clone(), state.options.clone())
                            };
                            layout.and_then(|layout| {
                                super::ndi::capture(&runtime, &project.ndi_inputs, &layout, &options)
                            })
                        };
                        #[cfg(not(all(windows, target_arch = "x86_64")))]
                        let _ = &output;
                        let snapshot = Snapshot {
                            project: project.clone(),
                            root,
                            sequences,
                            #[cfg(all(windows, target_arch = "x86_64"))]
                            ndi,
                        };
                        // Retire the superseded snapshot outside the producer's publication lock.
                        let previous = mailbox.0.lock().unwrap().replace(snapshot);
                        drop(previous);
                    }
                }
                context.wait_until(checkpoint, due);
            }
        },
    )
    .map_err(io::Error::other)
}
