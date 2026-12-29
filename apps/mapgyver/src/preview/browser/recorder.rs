//! A transient uncompressed render consumer. It never uses browser JPEGs or native window pixels.
use super::*;
use crate::media::{ExportSample, resolution::ChannelAvailability};
use crate::preview::capture::capture_media_export;
use crate::preview::layout::{RecordingAtlas, RecordingPixels};
use golden_time::{Clock, MonotonicTime, RationalRate, Rounding, TimeError};
use golden_video::runtime::{FailureCode, RequestId};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

#[derive(Default)]
struct RecordingClock(AtomicU64);

impl Clock for RecordingClock {
    fn now(&self) -> Result<MonotonicTime, TimeError> {
        Ok(MonotonicTime::from_nanos(self.0.load(Ordering::Acquire)))
    }
}

struct FrameStepper {
    clock: Arc<RecordingClock>,
    rate: RationalRate,
    index: u64,
    steps_per_frame: u32,
    steps_until_capture: u32,
}

impl FrameStepper {
    fn position(&self, index: u64) -> Result<u64, String> {
        let time = self
            .rate
            .duration_for(index, Rounding::Ceil)
            .map_err(|error| error.to_string())?;
        u64::try_from(time.as_nanos()).map_err(|error| error.to_string())
    }

    fn advance(&mut self, renderer: &ChannelRenderer) -> Result<(), String> {
        self.index += 1;
        let time = self.position(self.index)?;
        self.clock.0.store(time, Ordering::Release);
        renderer.wake_recording_clock();
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Capture,
    Prepare,
    Readback,
}

pub(crate) struct Renderer {
    owner: Owner,
    atlas: RecordingAtlas,
    capture: Option<CapturedPreview>,
    installed: Option<(RequestId, PlanIdentity)>,
    reset: Option<RequestId>,
    generation: u64,
    stepper: FrameStepper,
    export: Option<uuid::Uuid>,
    step: Option<Step>,
    warming_start: bool,
    live_interval: Duration,
    live_inputs: bool,
    last_sample: Option<Instant>,
    recording: bool,
}

impl Renderer {
    pub(crate) fn new(
        runtime: &ProductionRuntime<AppNode>,
        generation: u64,
        extent: Extent2D,
        fps: u32,
        export: Option<uuid::Uuid>,
        sources: Vec<PreviewSource>,
        notifier: WorkerNotifier,
    ) -> Result<Self, String> {
        let atlas = RecordingAtlas::new(extent, sources.into())?;
        // Golden bounds a particle integration step to 100 ms. At low output rates,
        // integrate intermediate samples so every encoded frame still spans 1/fps.
        let steps_per_frame = 10u32.div_ceil(fps);
        let rate = RationalRate::new(fps * steps_per_frame, 1).map_err(|error| error.to_string())?;
        let mut owner = Owner::new(
            runtime,
            [atlas.extent].into_iter(),
            Some(rate),
            #[cfg(native_d3d11)]
            preferred_adapter(runtime)?,
            #[cfg(not(native_d3d11))]
            None,
            #[cfg(portable_web)]
            WebAdapter::new(Some(notifier.clone())),
            notifier,
            None,
        )?;
        let stepper = FrameStepper {
            clock: Arc::default(),
            rate,
            index: 0,
            steps_per_frame,
            steps_until_capture: 0,
        };
        let reset = Some(owner.renderer.use_recording_clock(stepper.clock.clone())?);
        Ok(Self {
            owner,
            atlas,
            capture: None,
            installed: None,
            reset,
            generation,
            stepper,
            export,
            step: None,
            warming_start: false,
            live_interval: Duration::from_secs(1) / fps,
            live_inputs: false,
            last_sample: None,
            recording: false,
        })
    }

    pub(crate) fn begin(&mut self) -> Result<(), String> {
        self.recording = true;
        let _ = self.owner.frames[0].try_recv();
        if self.export.is_some() {
            self.reset_to_start()?;
            self.step = Some(Step::Readback);
        } else {
            self.warming_start = true;
            self.step = Some(Step::Capture);
        }
        Ok(())
    }

    fn reset_to_start(&mut self) -> Result<(), String> {
        self.stepper.clock = Arc::default();
        self.stepper.index = 0;
        self.reset = Some(self.owner.renderer.use_recording_clock(self.stepper.clock.clone())?);
        Ok(())
    }

    pub(crate) fn advance(&mut self) -> Result<(), String> {
        self.stepper.steps_until_capture = self.stepper.steps_per_frame - 1;
        self.step = Some(Step::Capture);
        Ok(())
    }

    fn render_step(&mut self) -> Result<(), String> {
        self.step = Some(Step::Readback);
        self.stepper.advance(&self.owner.renderer)
    }

    pub(crate) fn service(
        &mut self,
        runtime: &ProductionRuntime<AppNode>,
        root: &Path,
    ) -> Result<Option<Vec<RecordingPixels>>, String> {
        let renderer = &mut self.owner.renderer;
        if runtime.current_project_generation().get() != self.generation {
            return Err("The project changed while recording".into());
        }
        let mut outcomes = Vec::new();
        renderer.drain_outcomes(&mut outcomes, NonZeroUsize::new(8).unwrap());
        for outcome in outcomes {
            if self.reset == Some(outcome.request) {
                if let OutcomeKind::Rejected(error) = outcome.result {
                    return Err(format!("Set recorder clock: {error}"));
                }
                self.reset = None;
                continue;
            }
            if self.reset.is_some() || self.capture.is_none() || Some(outcome.request) != renderer.latest_request() {
                continue;
            }
            match outcome.result {
                OutcomeKind::Installed { generation, .. } => {
                    self.installed = Some((outcome.request, generation.identity));
                }
                OutcomeKind::Rejected(error) if error.code() == FailureCode::StaleSource => {
                    self.capture = None;
                    if self.recording {
                        if self.export.is_some() {
                            return Err("A recording source changed during frame-perfect capture".into());
                        }
                        // The installed plan can still supply an already
                        // requested clock step. Recapture before advancing again.
                        if self.step != Some(Step::Readback) || self.installed.is_none() {
                            self.step = Some(Step::Capture);
                        }
                    }
                }
                OutcomeKind::Rejected(error) => return Err(format!("Recorder render plan: {error}")),
                _ => {}
            }
        }
        let state = renderer.snapshot();
        if state.state == RuntimeState::Stopped
            || self.recording
                && state
                    .failure
                    .as_ref()
                    .is_some_and(|error| error.code() != FailureCode::StaleSource)
        {
            return Err(state
                .failure
                .map_or_else(|| "The recorder renderer stopped".into(), |error| error.to_string()));
        }
        if self.reset.is_some() {
            return Ok(None);
        }
        let current = |capture: &CapturedPreview| capture.is_current_at(runtime.extension_registry().epoch());
        let changed = renderer.set_file_root(root)? || !self.capture.as_ref().is_some_and(current);
        let step = self.step;
        if step == Some(Step::Capture)
            && self.live_inputs
            && self
                .last_sample
                .is_some_and(|sample| sample.elapsed() < self.live_interval)
        {
            return Ok(None);
        }
        let sample_due = step == Some(Step::Capture)
            && self.capture.as_ref().is_some_and(|capture| {
                if self.export.is_some() {
                    capture.channels.export_timed
                } else {
                    self.warming_start || capture.channels.needs_recording_sample()
                }
            });
        if step != Some(Step::Readback) && (changed || sample_due) {
            if changed && self.recording && self.export.is_some() {
                return Err("A recording source changed during frame-perfect capture".into());
            }
            let sources = self.atlas.sources.clone();
            let time = renderer.read_time().map_err(|error| error.to_string())?;
            let sample = self
                .export
                .map(|take| {
                    let index = if self.recording { self.stepper.index + 1 } else { 0 };
                    Ok::<_, String>(ExportSample {
                        take,
                        position: self.stepper.position(index)?,
                    })
                })
                .transpose()?;
            let capture = runtime
                .capture_app(move |engine| {
                    if let Some(sample) = sample {
                        let reference = sources[0].reference().ok_or("Export Media needs a media channel")?;
                        capture_media_export(engine, reference, config::MAX_CAPTURE_CHANNELS, sample)
                    } else {
                        capture_preview_with_time(
                            engine,
                            &sources,
                            config::MAX_CAPTURE_CHANNELS,
                            128,
                            crate::media::CaptureTime::Recording(time),
                        )
                    }
                })
                .map_err(|error| error.to_string())??;
            if runtime.current_project_generation().get() != self.generation {
                return Err("The project changed while preparing recording sources".into());
            }
            if self.export.is_some() {
                capture.channels.validate_export_sources()?;
            }
            for source in self.atlas.sources.iter() {
                if let PreviewSource::Screen { screen } = source
                    && !capture.screens.iter().any(|route| route.screen.id() == *screen)
                {
                    return Err("A recording Screen is no longer available".into());
                }
            }
            #[cfg(portable_preview)]
            {
                let supported = crate::media::rendering::portable_channels(&capture.channels);
                for source in self.atlas.sources.iter() {
                    let available = match source {
                        PreviewSource::Channel { reference } => supported.contains(reference),
                        PreviewSource::Screen { screen } => capture.screens.iter().any(|route| {
                            route.screen.id() == *screen && crate::media::rendering::portable_screen(route, &supported)
                        }),
                        _ => false,
                    };
                    if !available {
                        return Err("A requested recording source is not supported by this renderer".into());
                    }
                }
            }
            let published = renderer.publish_recording(
                capture.clone(),
                self.atlas.clone(),
                output(0),
                TextureDescriptor {
                    extent: self.owner.extent,
                    format: PixelFormat::Rgba16Float,
                    color_encoding: ColorEncoding::Linear,
                    alpha_mode: AlphaMode::Premultiplied,
                },
            );
            if let Err(error) = published {
                return if current(&capture) { Err(error) } else { Ok(None) };
            }
            self.live_inputs = self.export.is_none() && capture.channels.recording_uses_live_inputs();
            self.capture = Some(capture);
            if self.recording {
                self.step = Some(Step::Prepare);
                return Ok(None);
            }
        } else if step != Some(Step::Readback) {
            match renderer.refresh() {
                Ok(Some(_)) if self.recording => {
                    self.step = Some(Step::Prepare);
                    return Ok(None);
                }
                Err(error) if self.capture.as_ref().is_some_and(current) => return Err(error),
                _ => {}
            }
        }
        if step == Some(Step::Prepare) {
            // Hold the previous tick until the next sample's exact plan and decoded inputs
            // have finished preparing. Only then give the GPU a new content deadline.
            let _ = self.owner.frames[0].try_recv();
            let latest_installed = self
                .installed
                .is_some_and(|(request, _)| Some(request) == renderer.latest_request());
            if (state.prepared || latest_installed)
                && !state.latest_desired
                && !state.preparing
                && !state.waiting_for_resources
                && (self.export.is_none() || renderer.export_sources_ready()?)
                && renderer.recording_particles_ready()?
            {
                self.render_step()?;
            }
            return Ok(None);
        }
        if step == Some(Step::Capture) {
            self.render_step()?;
            return Ok(None);
        }
        if let Ok(frame) = self.owner.frames[0].try_recv() {
            let installed = self.installed.is_some_and(|(request, plan)| {
                plan == frame.plan
                    && (Some(request) == renderer.latest_request()
                        || self.recording && self.export.is_none() && self.capture.is_none())
            });
            let ready = installed
            && state.state == RuntimeState::Running
            && renderer.recording_particles_ready()?
            && (self.export.is_none() || renderer.export_sources_ready()?)
            // Require a direct input before arming. While recording, a live
            // source can change or disappear and the atlas can still deliver.
            && (self.recording && self.export.is_none()
            || self.atlas.sources.iter().filter_map(|source| source.reference()).all(|reference| {
                renderer.channels().iter().any(|channel| {
                    channel.reference == reference
                        && channel.resolution.availability == ChannelAvailability::Ready
                        && !channel.preview_waiting
                })
            }));
            if ready && self.warming_start {
                // Install the post-action plan before replacing the clock.
                // A reset fences pending activations while retaining the installed plan.
                self.warming_start = false;
                self.reset_to_start()?;
            } else if ready && self.stepper.steps_until_capture > 0 {
                self.stepper.steps_until_capture -= 1;
                self.step = Some(Step::Capture);
            } else if ready {
                self.step = None;
                if self.recording {
                    self.last_sample = Some(Instant::now());
                }
                return self.atlas.unpack(frame.pixels).map(Some);
            } else {
                if self.recording {
                    if !installed {
                        return Ok(None);
                    }
                    return Err("The recorder lost its prepared frame-perfect source".into());
                }
                // Let a replacement for an arming placeholder activate on the next tick.
                self.stepper.advance(renderer)?;
            }
        }
        Ok(None)
    }
}
