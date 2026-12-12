pub(crate) use super::audio::AudioHub;
use super::{
    Controller, LogLevel, NAMESPACE, RecorderPhase, Spec, TakeStatus,
    audio::{AudioInput, Wave},
    encode, log_message, recorder,
};
use crate::app::AppNode;
#[cfg(portable_preview)]
use crate::preview::browser::portable_recorder::Renderer;
#[cfg(native_d3d11)]
use crate::preview::browser::recorder::Renderer;
use golden_core::{
    application::{ProductionRuntime, ProjectTransactions},
    ui_sync::UiEditIntent,
};
#[cfg(native_d3d11)]
use golden_io::WorkerNotifier;
use golden_io::{BoundedWorker, RetirementPool, WorkerLimits};
use serde_json::json;
use std::{
    fs, io,
    num::NonZeroUsize,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
    thread,
    time::{Duration, Instant},
};
use uuid::Uuid;

const ARM_TIMEOUT: Duration = Duration::from_secs(15);
const READBACK_TIMEOUT: Duration = Duration::from_secs(3);

pub(crate) fn start(
    runtime: ProductionRuntime<AppNode>,
    audio: AudioHub,
    #[cfg(portable_preview)] recording_demand: crate::preview::recording::RecordingDemand,
) -> io::Result<BoundedWorker<(), ()>> {
    static POOL: OnceLock<RetirementPool> = OnceLock::new();
    let pool = POOL.get_or_init(|| RetirementPool::new(NonZeroUsize::new(2).unwrap()));
    BoundedWorker::spawn(
        "mapgyver-recorder",
        pool,
        WorkerLimits {
            command_items: 1,
            command_weight: 1,
            event_items: 1,
            event_weight: 1,
        },
        move |context| {
            #[cfg(native_d3d11)]
            let notifier = context.wake_notifier();
            let cancelled = || context.cancellation().is_cancelled();
            while !cancelled() {
                let checkpoint = context.wake_checkpoint();
                let generation = runtime.current_project_generation().get();
                let claimed = runtime
                    .capture_app(|engine| {
                        let node = recorder(engine)?;
                        let controller = node.controller.clone();
                        let mut state = controller.0.lock().unwrap();
                        if state.claimed {
                            return None;
                        }
                        let spec = state.spec.clone()?;
                        let project = crate::media::authoring::project_instance(engine).ok()?;
                        state.claimed = true;
                        drop(state);
                        Some((controller, spec, project))
                    })
                    .ok()
                    .flatten();
                if let Some((controller, spec, project)) = claimed {
                    let owner = TakeOwner {
                        runtime: &runtime,
                        generation,
                        project,
                        controller: &controller,
                        spec: &spec,
                        audio: &audio,
                        #[cfg(native_d3d11)]
                        notifier: notifier.clone(),
                        #[cfg(portable_preview)]
                        recording_demand: &recording_demand,
                        cancelled: &cancelled,
                    };
                    let result = if runtime.current_project_generation().get() == generation {
                        owner.run()
                    } else {
                        Err("The project changed before the take could start".into())
                    };
                    let mut state = controller.0.lock().unwrap();
                    match result {
                        Ok(Some((folder, take))) => {
                            if let Some(video) = take.first_video {
                                state.last_video = Some(folder.join(video));
                            }
                            state.status.phase = RecorderPhase::Saved;
                            state.status.folder = Some(folder.to_string_lossy().into_owned());
                            state.status.message = take.note;
                            owner.log(LogLevel::Success, format_args!("Saved to {}", folder.display()));
                        }
                        Ok(None) => {
                            let message = "Recording cancelled before the take started";
                            state.status = TakeStatus {
                                message: Some(message.into()),
                                ..Default::default()
                            };
                            owner.log(LogLevel::Info, message);
                        }
                        Err(message) => {
                            owner.log(LogLevel::Error, format_args!("Recording failed: {message}"));
                            state.status.phase = RecorderPhase::Failed;
                            state.status.message = Some(message);
                        }
                    }
                    state.spec = None;
                } else {
                    context.wait_until(checkpoint, Instant::now() + Duration::from_millis(100));
                }
            }
        },
    )
    .map_err(io::Error::other)
}

struct TakeOwner<'a> {
    runtime: &'a ProductionRuntime<AppNode>,
    generation: u64,
    project: Uuid,
    controller: &'a Controller,
    spec: &'a Spec,
    audio: &'a AudioHub,
    #[cfg(native_d3d11)]
    notifier: WorkerNotifier,
    #[cfg(portable_preview)]
    recording_demand: &'a crate::preview::recording::RecordingDemand,
    cancelled: &'a dyn Fn() -> bool,
}

struct RecordedTake {
    first_video: Option<String>,
    note: Option<String>,
}

impl TakeOwner<'_> {
    fn log(&self, level: LogLevel, message: impl std::fmt::Display) {
        log_message(
            level,
            NAMESPACE.into(),
            None,
            format!("Take {}: {message}", self.spec.id),
        );
    }

    fn interrupted(&self) -> bool {
        (self.cancelled)() || self.runtime.current_project_generation().get() != self.generation
    }

    fn stop_time(&self) -> Option<Instant> {
        self.controller.0.lock().unwrap().stopped_at
    }

    fn arming_cancelled(&self) -> bool {
        self.interrupted() || self.stop_time().is_some()
    }

    fn run(&self) -> Result<Option<(PathBuf, RecordedTake)>, String> {
        let spec = self.spec;
        if self.arming_cancelled() {
            return Ok(None);
        }
        let root = self
            .runtime
            .read_model()
            .current_project_file()
            .current_path
            .as_deref()
            .and_then(|path| Path::new(path).parent())
            .map(Path::to_path_buf)
            .map_or_else(std::env::current_dir, Ok)
            .map_err(|error| error.to_string())?;
        let directory = root.join(&spec.directory);
        fs::create_dir_all(&directory).map_err(|error| format!("Could not create {}: {error}", directory.display()))?;
        let folder_name = format!("Take-{}", spec.id);
        let working = directory.join(format!("{folder_name}.partial"));
        let finished = directory.join(folder_name);
        fs::create_dir(&working).map_err(|error| format!("Could not create {}: {error}", working.display()))?;
        let mut staging = Staging {
            path: working,
            preserve: false,
        };
        let take = match self.record(&root, &mut staging) {
            Ok(Some(take)) => take,
            Ok(None) => return Ok(None),
            Err(_) if !staging.preserve && self.arming_cancelled() => return Ok(None),
            Err(error) => return Err(error),
        };
        fs::rename(&staging.path, &finished).map_err(|error| format!("Could not finalize the take folder: {error}"))?;
        Ok(Some((finished, take)))
    }

    fn record(&self, root: &Path, staging: &mut Staging) -> Result<Option<RecordedTake>, String> {
        let spec = self.spec;
        let files: Vec<_> = spec
            .tracks
            .iter()
            .enumerate()
            .map(|(index, track)| encode::track_name(index, &track.label, spec.codec))
            .collect();
        let ffmpeg = if files.is_empty() {
            None
        } else {
            let executable = encode::ffmpeg()?;
            encode::probe(&executable, spec, &staging.path, || self.arming_cancelled())?;
            Some(executable)
        };
        if self.arming_cancelled() {
            return Ok(None);
        }
        let mut encoders = files
            .iter()
            .map(|file| {
                encode::launch(
                    ffmpeg.as_deref().expect("video track needs encoder"),
                    spec,
                    &staging.path.join(file),
                )
            })
            .collect::<Result<Vec<_>, _>>()?;
        let mut renderer = if files.is_empty() {
            None
        } else {
            let sources = spec.tracks.iter().map(|track| track.source).collect();
            #[cfg(native_d3d11)]
            let renderer = Renderer::new(
                self.runtime,
                self.generation,
                spec.extent,
                spec.fps,
                sources,
                self.notifier.clone(),
            )?;
            #[cfg(portable_preview)]
            let renderer = Renderer::new(self.generation, spec.extent, sources, self.recording_demand)?;
            Some(renderer)
        };
        let mut audio = if spec.audio.is_empty() {
            None
        } else {
            Some((
                self.audio.subscribe(spec.id, self.project, &spec.audio),
                Wave::open(&staging.path.join("Audio.wav"), spec.audio.len()).map_err(|error| error.to_string())?,
            ))
        };
        let mut frames = Frames::new(files.len());
        let deadline = Instant::now() + ARM_TIMEOUT;
        let mut heard = audio.is_none();
        while Instant::now() < deadline {
            if self.arming_cancelled() {
                return Ok(None);
            }
            frames.read(self.runtime, root, &mut renderer)?;
            if let Some((input, _)) = &audio {
                heard |= input.packets.try_iter().count() > 0;
            }
            if frames.ready() && heard {
                break;
            }
            thread::sleep(Duration::from_millis(3));
        }
        if !heard {
            return Err("No audio blocks arrived. Check the numbered virtual outputs in Audio Preferences.".into());
        }
        if !frames.ready() {
            let waiting = spec
                .tracks
                .iter()
                .zip(&frames.slots)
                .filter_map(|(track, frame)| frame.is_none().then_some(track.label.as_str()))
                .collect::<Vec<_>>();
            return Err(format!(
                "Timed out waiting for a rendered frame from {}",
                waiting.join(", ")
            ));
        }
        if self.arming_cancelled() {
            return Ok(None);
        }

        self.begin()?;
        let epoch = Instant::now();
        let show_action = spec.sequence.is_some() || spec.column.is_some();
        if let Some(renderer) = &mut renderer {
            renderer.begin(spec.reset_time, show_action)?;
            // Hold no pre-action frame. When another plan is needed the first post-action
            // readback fills any startup ticks consumed by the GPU's publication latency.
            if spec.reset_time || show_action {
                frames.clear();
            }
        }
        staging.preserve = true;
        {
            let mut state = self.controller.0.lock().unwrap();
            state.status.phase = RecorderPhase::Recording;
            state.status.folder = Some(staging.path.to_string_lossy().into_owned());
        }
        self.log(LogLevel::Info, "Recording started");
        let mut written = 0u32;
        let mut interrupted = None;
        let captured = (|| -> Result<Duration, String> {
            loop {
                let now = Instant::now();
                let stop = self.stop_time().or_else(|| {
                    self.interrupted().then(|| {
                        interrupted = Some("The host or project changed. The take was stopped.".into());
                        now
                    })
                });
                if stop.is_some() {
                    self.log(
                        LogLevel::Info,
                        interrupted.as_deref().unwrap_or("Recording stopped. Finalizing take"),
                    );
                } else {
                    frames.read(self.runtime, root, &mut renderer)?;
                    if frames.stalled(epoch, now) {
                        return Err("A recording source stopped delivering frames".into());
                    }
                }
                drain_audio(&mut audio, epoch)?;
                let elapsed = stop.unwrap_or(now).saturating_duration_since(epoch);
                let due = ticks(elapsed, spec.fps).max(1);
                if frames.ready() && due > written {
                    let copies = due - written;
                    if copies > spec.fps.saturating_mul(READBACK_TIMEOUT.as_secs() as u32) {
                        return Err("Recording fell too far behind its take clock".into());
                    }
                    frames.write(&mut encoders, copies)?;
                    written = due;
                    let mut state = self.controller.0.lock().unwrap();
                    state.status.frames = written;
                    state.status.repeated_frames = frames.repeats;
                }
                if stop.is_some() {
                    if written == 0 {
                        return Err("Stopped before the first post-action frame was ready".into());
                    }
                    return Ok(duration(written, spec.fps));
                }
                thread::sleep(Duration::from_millis(2));
            }
        })();
        drop(renderer);
        self.controller.0.lock().unwrap().status.phase = RecorderPhase::Finalizing;
        for encoder in &mut encoders {
            encoder.end();
        }
        let closed = encode::await_all(&mut encoders, Duration::from_secs(25), || false);
        let take_duration = captured
            .as_ref()
            .copied()
            .unwrap_or_else(|_| duration(written, spec.fps));
        let audio_frames = if let Some((_, wave)) = audio {
            wave.finish(take_duration).map_err(|error| error.to_string())?
        } else {
            0
        };
        captured?;
        closed?;
        if !spec.audio.is_empty() && audio_frames == 0 {
            return Err("No audio samples arrived during the take".into());
        }
        let embedded_audio = spec.embed_audio && audio_frames > 0 && !files.is_empty();
        if embedded_audio {
            encode::embed_audio(
                ffmpeg.as_deref().expect("video track needs encoder"),
                spec.codec,
                &staging.path,
                &files,
            )?;
        }
        let manifest = json!({
            "version": 1, "id": spec.id,
            "frameRate": spec.fps, "frameCount": written, "durationNs": take_duration.as_nanos() as u64,
            "resolution": [spec.extent.width(), spec.extent.height()],
            "codec": spec.codec,
            "tracks": spec.tracks.iter().zip(&files).map(|(track, file)| json!({
                "file": file, "label": track.label, "source": track.source,
            })).collect::<Vec<_>>(),
            "repeatedVideoFrames": frames.repeats,
            "audio": (!spec.audio.is_empty()).then(|| json!({
                "file": "Audio.wav", "virtualOutputs": spec.audio.iter().map(|lane| lane + 1).collect::<Vec<_>>(),
                "capturedSamplesPerChannel": audio_frames, "embeddedInVideos": embedded_audio,
            })),
        });
        fs::write(
            staging.path.join("take.json"),
            serde_json::to_vec_pretty(&manifest).map_err(|error| error.to_string())?,
        )
        .map_err(|error| error.to_string())?;
        Ok(Some(RecordedTake {
            first_video: files.into_iter().next(),
            note: interrupted,
        }))
    }

    fn begin(&self) -> Result<(), String> {
        let reply = self
            .runtime
            .apply_transaction(UiEditIntent::InvokeAppOperation {
                namespace: NAMESPACE.into(),
                operation: "begin-take".into(),
                payload: json!(self.spec.id),
            })
            .map_err(|error| error.to_string())?;
        if reply.success {
            Ok(())
        } else {
            Err(reply.error_message.unwrap_or_else(|| "Take activation rejected".into()))
        }
    }
}

struct Staging {
    path: PathBuf,
    preserve: bool,
}

impl Drop for Staging {
    fn drop(&mut self) {
        if !self.preserve
            && let Ok(entries) = fs::read_dir(&self.path)
        {
            // This folder was exclusively created by this take. Never recurse into an unknown
            // child if a user or another process happened to write to the folder meanwhile.
            for entry in entries.flatten() {
                if entry.file_type().is_ok_and(|kind| kind.is_file()) {
                    let _ = fs::remove_file(entry.path());
                }
            }
            let _ = fs::remove_dir(&self.path);
        }
    }
}

fn drain_audio(audio: &mut Option<(AudioInput, Wave)>, epoch: Instant) -> Result<(), String> {
    if let Some((input, wave)) = audio {
        for packet in input.packets.try_iter().take(64) {
            wave.packet(epoch, packet).map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}

struct Frames {
    slots: Vec<Option<(Arc<Vec<u8>>, Instant, bool)>>,
    repeats: u32,
}

impl Frames {
    fn new(count: usize) -> Self {
        Self {
            slots: vec![None; count],
            repeats: 0,
        }
    }
    fn clear(&mut self) {
        self.slots.fill(None);
    }
    fn ready(&self) -> bool {
        self.slots.iter().all(Option::is_some)
    }
    fn stalled(&self, epoch: Instant, now: Instant) -> bool {
        self.slots.iter().any(|slot| {
            let refreshed = slot.as_ref().map_or(epoch, |(_, updated, _)| *updated);
            now.saturating_duration_since(refreshed) >= READBACK_TIMEOUT
        })
    }
    fn read(
        &mut self,
        runtime: &ProductionRuntime<AppNode>,
        root: &Path,
        renderer: &mut Option<Renderer>,
    ) -> Result<(), String> {
        if let Some(renderer) = renderer {
            renderer.service(runtime, root, |slot, pixels| {
                self.slots[slot] = Some((Arc::new(pixels), Instant::now(), true));
            })?;
        }
        Ok(())
    }
    fn write(&mut self, encoders: &mut [encode::Encoder], copies: u32) -> Result<(), String> {
        for (frame, encoder) in self.slots.iter_mut().zip(encoders) {
            let (pixels, _, fresh) = frame.as_mut().expect("every track has a frame");
            encoder.frame(pixels.clone(), copies)?;
            self.repeats = self.repeats.saturating_add(copies.saturating_sub(u32::from(*fresh)));
            *fresh = false;
        }
        Ok(())
    }
}

/// Number of CFR sample points in [0, time), using integer math to avoid long-take drift.
pub(super) fn ticks(time: Duration, fps: u32) -> u32 {
    u32::try_from((time.as_nanos() * u128::from(fps)).div_ceil(1_000_000_000)).unwrap_or(u32::MAX)
}

pub(super) fn duration(ticks: u32, fps: u32) -> Duration {
    Duration::from_nanos(u64::from(ticks) * 1_000_000_000 / u64::from(fps))
}
