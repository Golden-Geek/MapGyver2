//! A transient uncompressed render consumer. It never uses browser JPEGs or native window pixels.
use super::*;
use crate::media::resolution::ChannelAvailability;
use crate::preview::layout::RecordingAtlas;
use golden_time::{Clock, MonotonicTime, RationalRate, Rounding, TimeError};
use golden_video::runtime::{FailureCode, RequestId};
use std::sync::atomic::{AtomicU64, Ordering};

const HANDOFF_OUTPUT: usize = 1;

enum Handoff {
    Installing(RequestId),
    Retrying,
}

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
    fn advance(&mut self, renderer: &ChannelRenderer) -> Result<(), String> {
        self.index += 1;
        let time = self
            .rate
            .duration_for(self.index, Rounding::Ceil)
            .map_err(|error| error.to_string())?;
        let time = u64::try_from(time.as_nanos()).map_err(|error| error.to_string())?;
        self.clock.0.store(time, Ordering::Release);
        renderer.wake_recording_clock();
        Ok(())
    }
}

pub(crate) struct Renderer {
    owner: Owner,
    atlas: RecordingAtlas,
    capture: Option<CapturedPreview>,
    installed: Option<PlanIdentity>,
    reset: Option<RequestId>,
    handoff: Option<Handoff>,
    generation: u64,
    stepper: Option<FrameStepper>,
    recording: bool,
}

impl Renderer {
    pub(crate) fn new(
        runtime: &ProductionRuntime<AppNode>,
        generation: u64,
        extent: Extent2D,
        fps: u32,
        realtime: bool,
        sources: Vec<PreviewSource>,
        notifier: WorkerNotifier,
    ) -> Result<Self, String> {
        let atlas = RecordingAtlas::new(extent, sources.into())?;
        // Golden bounds a particle integration step to 100 ms. At low output rates,
        // integrate intermediate samples so every encoded frame still spans 1/fps.
        let steps_per_frame = if realtime { 1 } else { 10u32.div_ceil(fps) };
        let rate = RationalRate::new(fps * steps_per_frame, 1).map_err(|error| error.to_string())?;
        let mut owner = Owner::new(
            runtime,
            [atlas.extent, Extent2D::new(1, 1).unwrap()].into_iter(),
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
        let stepper = (!realtime).then(|| FrameStepper {
            clock: Arc::default(),
            rate,
            index: 0,
            steps_per_frame,
            steps_until_capture: 0,
        });
        let reset = stepper
            .as_ref()
            .map(|stepper| owner.renderer.use_recording_clock(stepper.clock.clone()))
            .transpose()?;
        Ok(Self {
            owner,
            atlas,
            capture: None,
            installed: None,
            reset,
            handoff: None,
            generation,
            stepper,
            recording: false,
        })
    }

    pub(crate) fn begin(&mut self, reset_time: bool, show_action: bool) -> Result<(), String> {
        self.recording = true;
        if let Some(stepper) = &mut self.stepper {
            stepper.clock = Arc::default();
            stepper.index = 0;
            self.reset = Some(self.owner.renderer.use_recording_clock(stepper.clock.clone())?);
            return Ok(());
        }
        // Discard the pre-roll. A show action requires a newly installed render plan before
        // the first frame can satisfy this take, even if the authored structure is identical.
        for receiver in &self.owner.frames {
            let _ = receiver.try_recv();
        }
        if reset_time {
            self.reset = Some(self.owner.renderer.reset_recording_time()?);
        }
        if reset_time || show_action {
            self.capture = None;
            self.installed = None;
        }
        Ok(())
    }

    pub(crate) fn advance(&mut self) -> Result<(), String> {
        if let Some(stepper) = &mut self.stepper {
            stepper.steps_until_capture = stepper.steps_per_frame - 1;
            stepper.advance(&self.owner.renderer)?;
        }
        Ok(())
    }

    pub(crate) fn service(
        &mut self,
        runtime: &ProductionRuntime<AppNode>,
        root: &Path,
        collect: impl FnMut(usize, Vec<u8>),
    ) -> Result<(), String> {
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
            if let Some(Handoff::Installing(request)) = self.handoff {
                if outcome.request == request {
                    match outcome.result {
                        OutcomeKind::Installed { .. } => {
                            self.handoff = Some(Handoff::Retrying);
                            self.capture = None;
                        }
                        OutcomeKind::Rejected(error) => return Err(format!("Recorder render handoff: {error}")),
                        _ => return Err("The recorder render handoff was interrupted".into()),
                    }
                }
                continue;
            }
            if self.reset.is_some() || self.capture.is_none() || Some(outcome.request) != renderer.latest_request() {
                continue;
            }
            match outcome.result {
                OutcomeKind::Installed { generation, .. } => {
                    self.installed = Some(generation.identity);
                    self.handoff = None;
                }
                OutcomeKind::Rejected(error) if error.code() == FailureCode::StaleSource => {
                    self.capture = None;
                }
                OutcomeKind::Rejected(error)
                    if error.code() == FailureCode::ResourcePressure
                        && self.stepper.is_none()
                        && self.handoff.is_none()
                        && renderer
                            .snapshot()
                            .resources
                            .is_some_and(|resources| resources.active.is_some()) =>
                {
                    let Some(request) =
                        renderer.hold_recording_particles(output(HANDOFF_OUTPUT), Extent2D::new(1, 1).unwrap())?
                    else {
                        return Err(format!("Recorder render plan: {error}"));
                    };
                    self.handoff = Some(Handoff::Installing(request));
                }
                OutcomeKind::Rejected(error) => return Err(format!("Recorder render plan: {error}")),
                _ => {}
            }
        }
        let state = renderer.snapshot();
        if state.state == RuntimeState::Stopped || self.stepper.is_some() && self.recording && state.failure.is_some() {
            return Err(state
                .failure
                .map_or_else(|| "The recorder renderer stopped".into(), |error| error.to_string()));
        }
        if self.reset.is_some() || matches!(self.handoff, Some(Handoff::Installing(_))) {
            return Ok(());
        }
        let current = |capture: &CapturedPreview| capture.is_current_at(runtime.extension_registry().epoch());
        if renderer.set_file_root(root)? || !self.capture.as_ref().is_some_and(current) {
            if self.stepper.is_some() && self.recording {
                return Err("A recording source changed during frame-perfect capture".into());
            }
            let sources = self.atlas.sources.clone();
            let time = renderer.read_time().map_err(|error| error.to_string())?;
            let capture = runtime
                .capture_app(move |engine| {
                    capture_preview_with_time(engine, &sources, config::MAX_CAPTURE_CHANNELS, 128, Some(time))
                })
                .map_err(|error| error.to_string())??;
            if runtime.current_project_generation().get() != self.generation {
                return Err("The project changed while preparing recording sources".into());
            }
            if self.stepper.is_some() {
                capture.channels.validate_frame_perfect()?;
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
                return if current(&capture) { Err(error) } else { Ok(()) };
            }
            self.capture = Some(capture);
        } else if let Err(error) = renderer.refresh()
            && self.capture.as_ref().is_some_and(current)
        {
            return Err(error);
        }
        if let Ok(frame) = self.owner.frames[0].try_recv() {
            let ready = self.installed == Some(frame.plan)
            && state.state == RuntimeState::Running
            && renderer.recording_particles_ready()?
            // Do not arm a direct file/live track on an unavailable source placeholder.
            && self.atlas.sources.iter().filter_map(|source| source.reference()).all(|reference| {
                renderer.channels().iter().any(|channel| {
                    channel.reference == reference
                        && channel.resolution.availability == ChannelAvailability::Ready
                        && !channel.preview_waiting
                })
            });
            if ready
                && let Some(stepper) = &mut self.stepper
                && stepper.steps_until_capture > 0
            {
                stepper.steps_until_capture -= 1;
                stepper.advance(renderer)?;
            } else if ready {
                self.atlas.unpack(frame.pixels, collect)?;
            } else if let Some(stepper) = &mut self.stepper {
                if self.recording {
                    return Err("The recorder lost its prepared frame-perfect source".into());
                }
                // Let a replacement for an arming placeholder activate on the next tick.
                stepper.advance(renderer)?;
            }
        }
        Ok(())
    }
}
