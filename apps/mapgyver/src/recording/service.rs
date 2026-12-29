pub(crate) use super::audio::AudioHub;
use super::{
    Controller, LogLevel, NAMESPACE, RecorderPhase, Spec, TakeStatus,
    audio::{AudioInput, Wave},
    encode, log_message,
    output::{AUDIO_FILE, Staging},
    recorder,
};
use crate::app::AppNode;
use crate::preview::{
    browser::live_recorder::Renderer as LiveRenderer, layout::RecordingPixels, recording::RecordedFrameSource,
};
use golden_core::{
    application::{ProductionRuntime, ProjectTransactions},
    ui_sync::UiEditIntent,
};
use golden_io::WorkerNotifier;
use golden_io::{BoundedWorker, RetirementPool, WorkerContext, WorkerLimits};
use serde_json::json;
use std::{
    collections::VecDeque,
    io,
    num::NonZeroUsize,
    path::{Path, PathBuf},
    sync::OnceLock,
    time::{Duration, Instant},
};
use uuid::Uuid;

const ARM_TIMEOUT: Duration = Duration::from_secs(15);
const OFFLINE_RENDER_ARM_TIMEOUT: Duration = Duration::from_secs(180);
const READBACK_TIMEOUT: Duration = Duration::from_secs(3);
const MAX_ENCODING_LAG: Duration = Duration::from_secs(12);
const FRAME_PERFECT_TIMEOUT: Duration = Duration::from_secs(20);
const VIDEO_QUEUE_BYTES: usize = 128 * 1024 * 1024;
const ENCODING_BUFFER_BYTES: usize = 256 * 1024 * 1024;
const REPEAT_BATCH: u32 = 4;
const MAX_FRAME_TRACE_SPANS: usize = 128 * 1024;

pub(crate) fn start(
    runtime: ProductionRuntime<AppNode>,
    audio: AudioHub,
    recording_demand: crate::preview::recording::RecordingDemand,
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
                        notifier: notifier.clone(),
                        recording_demand: &recording_demand,
                        context: &context,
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
                            let message = if spec.export.is_some() {
                                "Media export cancelled"
                            } else {
                                "Recording cancelled before the take started"
                            };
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

enum Renderer {
    Live(LiveRenderer),
    FramePerfect(Box<crate::preview::browser::recorder::Renderer>),
}

impl Renderer {
    fn begin(&mut self, reset_time: bool, show_action: bool) -> Result<(), String> {
        match self {
            Self::Live(renderer) => renderer.begin(reset_time, show_action),
            Self::FramePerfect(renderer) => renderer.begin(),
        }
    }

    fn service(&mut self, runtime: &ProductionRuntime<AppNode>, root: &Path) -> Result<Option<VideoFrame>, String> {
        Ok(match self {
            Self::Live(renderer) => renderer.service(runtime)?.map(|(tracks, source)| VideoFrame {
                tracks,
                source: Some(source),
            }),
            Self::FramePerfect(renderer) => renderer
                .service(runtime, root)?
                .map(|tracks| VideoFrame { tracks, source: None }),
        })
    }

    fn advance(&mut self) -> Result<(), String> {
        match self {
            Self::Live(_) => Err("A live renderer uses the presentation clock".into()),
            Self::FramePerfect(renderer) => renderer.advance(),
        }
    }
}

struct TakeOwner<'a> {
    runtime: &'a ProductionRuntime<AppNode>,
    generation: u64,
    project: Uuid,
    controller: &'a Controller,
    spec: &'a Spec,
    audio: &'a AudioHub,
    notifier: WorkerNotifier,
    recording_demand: &'a crate::preview::recording::RecordingDemand,
    context: &'a WorkerContext<(), ()>,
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
        let mut staging = Staging::create(&root, spec)?;
        match self.record(&root, &mut staging) {
            Err(_) if !staging.preserve && self.arming_cancelled() => Ok(None),
            result => result,
        }
    }

    fn record(&self, root: &Path, staging: &mut Staging) -> Result<Option<(PathBuf, RecordedTake)>, String> {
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
            let renderer = if spec.realtime {
                Renderer::Live(LiveRenderer::new(
                    self.generation,
                    spec.extent,
                    sources,
                    self.recording_demand,
                    self.notifier.clone(),
                    #[cfg(native_d3d11)]
                    spec.fps,
                )?)
            } else {
                Renderer::FramePerfect(Box::new(crate::preview::browser::recorder::Renderer::new(
                    self.runtime,
                    self.generation,
                    spec.extent,
                    spec.fps,
                    spec.export.map(|_| spec.id),
                    sources,
                    self.notifier.clone(),
                )?))
            };
            Some(renderer)
        };
        let mut audio = if spec.audio.is_empty() {
            None
        } else {
            Some((
                self.audio.subscribe(spec.id, self.project, &spec.audio),
                Wave::open(&staging.path.join(AUDIO_FILE), spec.audio.len()).map_err(|error| error.to_string())?,
            ))
        };
        let mut frames = Frames::new(files.len());
        let started = Instant::now();
        let audio_deadline = started + ARM_TIMEOUT;
        // The offline renderer can spend longer compiling shaders for the first frame.
        let render_deadline = if renderer.is_some() && !spec.realtime {
            started + OFFLINE_RENDER_ARM_TIMEOUT
        } else {
            audio_deadline
        };
        let mut heard = audio.is_none();
        while Instant::now() < render_deadline {
            let wake = self.context.wake_checkpoint();
            if self.arming_cancelled() {
                return Ok(None);
            }
            frames.read(self.runtime, root, &mut renderer)?;
            if let Some((input, _)) = &audio {
                heard |= input.packets.try_iter().count() > 0;
            }
            if (frames.ready() && heard) || (!heard && Instant::now() >= audio_deadline) {
                break;
            }
            self.context.wait_until(wake, Instant::now() + Duration::from_millis(3));
        }
        if !heard {
            return Err("No audio blocks arrived. Check the numbered virtual outputs in Audio Preferences.".into());
        }
        if !frames.ready() {
            let waiting = spec.tracks.iter().map(|track| track.label.as_str()).collect::<Vec<_>>();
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
            if !spec.realtime || spec.reset_time || show_action {
                frames.clear();
            }
        }
        let frame_bytes = spec.extent.width() as usize * spec.extent.height() as usize * 4 * files.len();
        let video_delay = frames.begin(spec.realtime, spec.fps, frame_bytes);
        let mut realtime = (spec.realtime && !files.is_empty()).then(|| RealtimeFrames::new(frame_bytes, files.len()));
        let mut frame_timeline = (spec.realtime
            && !files.is_empty()
            && std::env::var_os("MAPGYVER_NATIVE_DIAGNOSTICS").is_some_and(|path| !path.is_empty()))
        .then(FrameTimeline::default);
        staging.preserve = true;
        {
            let mut state = self.controller.0.lock().unwrap();
            state.status.phase = RecorderPhase::Recording;
            state.status.folder = Some(staging.path.to_string_lossy().into_owned());
        }
        self.log(
            LogLevel::Info,
            if spec.export.is_some() {
                "Media export started"
            } else {
                "Recording started"
            },
        );
        let mut written = 0u32;
        let mut interrupted = None;
        let mut frame_deadline = Instant::now() + FRAME_PERFECT_TIMEOUT;
        let mut stop = None;
        let mut encoder_stall = None;
        let captured = (|| -> Result<Duration, String> {
            loop {
                let wake = self.context.wake_checkpoint();
                let now = Instant::now();
                let mut advanced = false;
                if stop.is_none() {
                    stop = self.stop_time().or_else(|| {
                        self.interrupted().then(|| {
                            interrupted = Some("The host or project changed. The take was stopped.".into());
                            now
                        })
                    });
                    if stop.is_some() {
                        if spec.export.is_some() {
                            return Err("Media export cancelled".into());
                        }
                        self.log(
                            LogLevel::Info,
                            interrupted.as_deref().unwrap_or("Recording stopped. Finalizing take"),
                        );
                        // Keep the accepted frames while freeing the live output during encoder drain.
                        if spec.realtime {
                            renderer = None;
                            drain_audio(&mut audio, epoch)?;
                            self.controller.0.lock().unwrap().status.phase = RecorderPhase::Finalizing;
                        }
                    }
                }
                if stop.is_none() {
                    frames.read(self.runtime, root, &mut renderer)?;
                    if realtime.is_some() && frames.stalled(epoch, now) {
                        return Err("A recording source stopped delivering frames".into());
                    }
                }
                let mut finished = stop.is_some();
                if spec.realtime {
                    if stop.is_none() {
                        drain_audio(&mut audio, epoch)?;
                    }
                    let elapsed = stop.unwrap_or(now).saturating_duration_since(epoch);
                    let due = realtime_due(elapsed, spec.fps, video_delay, stop.is_some());
                    if let Some(realtime) = &mut realtime {
                        realtime.sample(&mut frames, due);
                        let lag = due.saturating_sub(written);
                        if duration(lag, spec.fps) > MAX_ENCODING_LAG {
                            return Err("Video encoding stayed behind the take clock. Reduce the recording resolution or frame rate.".into());
                        }
                        let queued = realtime.write(&mut encoders, written, frame_timeline.as_mut())?;
                        written += queued;
                        if queued > 0 || realtime.sampled == written {
                            encoder_stall = None;
                        } else {
                            let stalled = *encoder_stall.get_or_insert(now);
                            if now.saturating_duration_since(stalled) >= READBACK_TIMEOUT {
                                return Err("A video encoder stopped accepting frames".into());
                            }
                        }
                        finished = finished && (written == due || realtime.sampled == 0);
                    } else {
                        written = due;
                    }
                } else if frames.ready() {
                    frames.write_frame_perfect(&mut encoders, || {
                        self.interrupted() || spec.export.is_some() && self.stop_time().is_some()
                    })?;
                    written = written.checked_add(1).ok_or("The take reached its frame limit")?;
                    frames.clear();
                    if stop.is_none() && !spec.export.is_some_and(|export| written == export.frames) {
                        renderer.as_mut().expect("frame-perfect video renderer").advance()?;
                        frame_deadline = Instant::now() + FRAME_PERFECT_TIMEOUT;
                        advanced = true;
                    }
                } else if stop.is_none() && now >= frame_deadline {
                    return Err("Timed out waiting for the next frame in frame-perfect recording".into());
                }
                {
                    let mut state = self.controller.0.lock().unwrap();
                    state.status.frames = written;
                    state.status.repeated_frames = realtime.as_ref().map_or(0, |timeline| timeline.repeats);
                }
                if spec.export.is_some_and(|export| written == export.frames) {
                    return Ok(duration(written, spec.fps));
                }
                if finished {
                    if written == 0 {
                        return Err("Stopped before the first post-action frame was ready".into());
                    }
                    return Ok(duration(written, spec.fps));
                }
                if advanced {
                    continue;
                }
                self.context.wait_until(wake, Instant::now() + Duration::from_millis(2));
            }
        })();
        drop(renderer);
        self.controller.0.lock().unwrap().status.phase = RecorderPhase::Finalizing;
        for encoder in &mut encoders {
            encoder.end();
        }
        let closed = encode::await_all(&mut encoders, Duration::from_secs(25), || false);
        if spec.export.is_some() && self.arming_cancelled() {
            staging.preserve = false;
            return Ok(None);
        }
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
        let output = staging.publish_media(&files, !spec.audio.is_empty(), spec.video_collision)?;
        let mut manifest = json!({
            "version": 1, "id": spec.id,
            "realtime": spec.realtime,
            "frameRate": spec.fps, "frameCount": written, "durationNs": take_duration.as_nanos() as u64,
            "resolution": [spec.extent.width(), spec.extent.height()],
            "codec": spec.codec,
            "tracks": spec.tracks.iter().zip(&output.videos).map(|(track, file)| json!({
                "file": file, "label": track.label, "source": track.source,
            })).collect::<Vec<_>>(),
            "repeatedVideoFrames": realtime.as_ref().map_or(0, |timeline| timeline.repeats),
            "receivedVideoFrames": frames.received * files.len() as u64,
            "discardedQueuedVideoFrames": (frames.discarded + realtime.as_ref().map_or(0, |timeline| timeline.discarded)) * files.len() as u64,
            "audio": output.audio.as_ref().map(|file| json!({
                "file": file, "virtualOutputs": spec.audio.iter().map(|lane| lane + 1).collect::<Vec<_>>(),
                "capturedSamplesPerChannel": audio_frames, "embeddedInVideos": embedded_audio,
            })),
        });
        if let Some(export) = spec.export {
            manifest["exportDurationNs"] = json!(export.length.as_nanos() as u64);
        }
        let take = RecordedTake {
            first_video: output.videos.into_iter().next(),
            note: interrupted,
        };
        if let Some(timeline) = frame_timeline {
            manifest["frameTimeline"] = serde_json::to_value(timeline).map_err(|error| error.to_string())?;
        }
        let manifest = serde_json::to_vec_pretty(&manifest).map_err(|error| error.to_string())?;
        let folder = staging.publish_manifest(&manifest)?;
        Ok(Some((folder, take)))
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

fn drain_audio(audio: &mut Option<(AudioInput, Wave)>, epoch: Instant) -> Result<(), String> {
    if let Some((input, wave)) = audio {
        for packet in input.packets.try_iter().take(64) {
            wave.packet(epoch, packet).map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}

struct VideoFrame {
    tracks: Vec<RecordingPixels>,
    source: Option<RecordedFrameSource>,
}

#[derive(Default, serde::Serialize)]
struct FrameTimeline {
    spans: Vec<FrameTraceSpan>,
    incomplete: bool,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct FrameTraceSpan {
    track: usize,
    first_frame: u32,
    copies: u32,
    repeated: bool,
    source: RecordedFrameSource,
}

impl FrameTimeline {
    fn push(&mut self, track: usize, first_frame: u32, copies: u32, repeated: bool, frame: &VideoFrame) {
        if let Some(source) = frame.source
            && self.spans.len() < MAX_FRAME_TRACE_SPANS
        {
            self.spans.push(FrameTraceSpan {
                track,
                first_frame,
                copies,
                repeated,
                source,
            });
        } else {
            self.incomplete = true;
        }
    }
}

struct Frames {
    tracks: usize,
    pending: VecDeque<VideoFrame>,
    refreshed: Option<Instant>,
    received: u64,
    discarded: u64,
    capacity: usize,
}

impl Frames {
    fn new(tracks: usize) -> Self {
        Self {
            tracks,
            pending: VecDeque::new(),
            refreshed: None,
            received: 0,
            discarded: 0,
            capacity: 1,
        }
    }

    fn push(&mut self, frame: VideoFrame, now: Instant) {
        debug_assert_eq!(frame.tracks.len(), self.tracks);
        if self.pending.len() == self.capacity {
            self.pending.pop_front();
            self.discarded += 1;
        }
        self.pending.push_back(frame);
        self.refreshed = Some(now);
        self.received += 1;
    }

    fn ready(&self) -> bool {
        self.tracks == 0 || !self.pending.is_empty()
    }

    fn begin(&mut self, realtime: bool, fps: u32, frame_bytes: usize) -> Duration {
        self.received = self.pending.len() as u64;
        self.discarded = 0;
        if !realtime || frame_bytes == 0 {
            return Duration::ZERO;
        }
        self.capacity = (VIDEO_QUEUE_BYTES / frame_bytes).clamp(1, 4);
        duration(self.capacity.saturating_sub(1).min(2) as u32, fps).min(Duration::from_millis(48))
    }

    fn clear(&mut self) {
        self.pending.clear();
        self.refreshed = None;
    }

    fn stalled(&self, epoch: Instant, now: Instant) -> bool {
        self.tracks > 0 && now.saturating_duration_since(self.refreshed.unwrap_or(epoch)) >= READBACK_TIMEOUT
    }

    fn read(
        &mut self,
        runtime: &ProductionRuntime<AppNode>,
        root: &Path,
        renderer: &mut Option<Renderer>,
    ) -> Result<(), String> {
        if let Some(renderer) = renderer
            && let Some(frame) = renderer.service(runtime, root)?
        {
            self.push(frame, Instant::now());
        }
        Ok(())
    }

    fn write_frame_perfect(
        &self,
        encoders: &mut [encode::Encoder],
        interrupted: impl Fn() -> bool,
    ) -> Result<(), String> {
        let frame = self.pending.front().expect("the frame set is ready");
        for (pixels, encoder) in frame.tracks.iter().zip(encoders) {
            encoder.frame_perfect(pixels.clone(), &interrupted)?;
        }
        Ok(())
    }
}

/// Separate the take clock from pipe admission. Accepted visuals keep their
/// original output frame index even when the encoders finish after Stop.
struct RealtimeFrames {
    pending: VecDeque<(u32, VideoFrame)>,
    held: Option<VideoFrame>,
    sampled: u32,
    capacity: usize,
    tracks: u32,
    repeats: u32,
    discarded: u64,
}

impl RealtimeFrames {
    fn new(frame_bytes: usize, tracks: usize) -> Self {
        Self {
            pending: VecDeque::new(),
            held: None,
            sampled: 0,
            capacity: (ENCODING_BUFFER_BYTES / frame_bytes).clamp(2, 8),
            tracks: tracks as u32,
            repeats: 0,
            discarded: 0,
        }
    }

    fn sample(&mut self, frames: &mut Frames, due: u32) {
        while self.sampled < due {
            let Some(frame) = frames.pending.pop_front() else {
                if self.sampled > 0 {
                    self.sampled = due;
                }
                break;
            };
            self.pending.push_back((self.sampled, frame));
            self.sampled += 1;
            if self.pending.len() > self.capacity {
                // Preserve both ends of the queue. Discard a sample where the
                // neighbouring frames already cover the shortest interval.
                let remove = (1..self.pending.len() - 1)
                    .min_by_key(|&index| self.pending[index + 1].0 - self.pending[index - 1].0)
                    .unwrap();
                self.pending.remove(remove);
                self.discarded += 1;
            }
        }
    }

    fn emit(
        &mut self,
        first: u32,
        mut send: impl FnMut(&VideoFrame, u32, u32, bool) -> Result<bool, String>,
    ) -> Result<u32, String> {
        let mut index = first;
        while index < self.sampled {
            let next = self.pending.front().map_or(self.sampled, |(slot, _)| *slot);
            if next == index {
                let (_, frame) = self.pending.front().unwrap();
                if !send(frame, index, 1, false)? {
                    break;
                }
                self.held = self.pending.pop_front().map(|(_, frame)| frame);
                index += 1;
            } else {
                let frame = self.held.as_ref().expect("the first sampled frame starts at zero");
                let copies = (next - index).min(REPEAT_BATCH);
                if !send(frame, index, copies, true)? {
                    break;
                }
                self.repeats = self.repeats.saturating_add(copies.saturating_mul(self.tracks));
                index += copies;
            }
        }
        Ok(index - first)
    }

    fn write(
        &mut self,
        encoders: &mut [encode::Encoder],
        first: u32,
        mut timeline: Option<&mut FrameTimeline>,
    ) -> Result<u32, String> {
        self.emit(first, |frame, index, count, repeated| {
            // Admit complete frame sets so a busy encoder cannot advance the other tracks alone.
            let mut ready = true;
            for encoder in encoders.iter_mut() {
                ready &= encoder.can_accept()?;
            }
            if !ready {
                return Ok(false);
            }
            for (track, (pixels, encoder)) in frame.tracks.iter().zip(encoders.iter_mut()).enumerate() {
                encoder.frame(pixels.clone(), count)?;
                if let Some(timeline) = timeline.as_deref_mut() {
                    timeline.push(track, index, count, repeated, frame);
                }
            }
            Ok(true)
        })
    }
}

#[cfg(test)]
#[path = "../../tests/recording/cadence.rs"]
mod cadence_tests;

fn realtime_due(elapsed: Duration, fps: u32, video_delay: Duration, stopped: bool) -> u32 {
    if stopped {
        return ticks(elapsed, fps).max(1);
    }
    ticks(elapsed.saturating_sub(video_delay), fps)
}

/// Number of CFR sample points in [0, time), using integer math to avoid long-take drift.
pub(super) fn ticks(time: Duration, fps: u32) -> u32 {
    u32::try_from((time.as_nanos() * u128::from(fps)).div_ceil(1_000_000_000)).unwrap_or(u32::MAX)
}

pub(super) fn duration(ticks: u32, fps: u32) -> Duration {
    Duration::from_nanos(u64::from(ticks) * 1_000_000_000 / u64::from(fps))
}
