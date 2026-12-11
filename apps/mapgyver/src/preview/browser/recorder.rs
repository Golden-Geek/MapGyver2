//! A transient uncompressed render consumer. It never uses browser JPEGs or native window pixels.
use super::*;
use crate::media::resolution::ChannelAvailability;
use crate::preview::layout::RecordingAtlas;
use golden_video::runtime::{FailureCode, RequestId};

const HANDOFF_OUTPUT: usize = 1;

enum Handoff {
    Installing(RequestId),
    Retrying,
}

pub(crate) struct Renderer {
    owner: Owner,
    atlas: RecordingAtlas,
    capture: Option<CapturedPreview>,
    installed: Option<PlanIdentity>,
    reset: Option<RequestId>,
    handoff: Option<Handoff>,
    generation: u64,
}

impl Renderer {
    pub(crate) fn new(
        runtime: &ProductionRuntime<AppNode>,
        generation: u64,
        extent: Extent2D,
        fps: u32,
        sources: Vec<PreviewSource>,
        notifier: WorkerNotifier,
    ) -> Result<Self, String> {
        #[cfg(not(native_d3d11))]
        let _ = runtime;
        let atlas = RecordingAtlas::new(extent, sources.into())?;
        let owner = Owner::new(
            [atlas.extent, Extent2D::new(1, 1).unwrap()].into_iter(),
            Some(golden_time::RationalRate::new(fps, 1).map_err(|error| error.to_string())?),
            #[cfg(native_d3d11)]
            preferred_adapter(runtime)?,
            #[cfg(not(native_d3d11))]
            None,
            #[cfg(portable_web)]
            WebAdapter::new(Some(notifier.clone())),
            notifier,
        )?;
        Ok(Self {
            owner,
            atlas,
            capture: None,
            installed: None,
            reset: None,
            handoff: None,
            generation,
        })
    }

    pub(crate) fn begin(&mut self, reset_time: bool, show_action: bool) -> Result<(), String> {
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
                    return Err(format!("Reset render time: {error}"));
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
        if state.state == RuntimeState::Stopped {
            return Err("The recorder renderer stopped".into());
        }
        if self.reset.is_some() || matches!(self.handoff, Some(Handoff::Installing(_))) {
            return Ok(());
        }
        if renderer.set_file_root(root)? || !self.capture.as_ref().is_some_and(CapturedPreview::is_current) {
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
                return if capture.is_current() { Err(error) } else { Ok(()) };
            }
            self.capture = Some(capture);
        } else if let Err(error) = renderer.refresh()
            && self.capture.as_ref().is_some_and(CapturedPreview::is_current)
        {
            return Err(error);
        }
        if let Ok(frame) = self.owner.frames[0].try_recv()
            && self.installed == Some(frame.plan)
            && state.state == RuntimeState::Running
            // Do not arm a direct file/live track on an unavailable source placeholder.
            && self.atlas.sources.iter().filter_map(|source| source.reference()).all(|reference| {
                renderer.channels().iter().any(|channel| {
                    channel.reference == reference
                        && channel.resolution.availability == ChannelAvailability::Ready
                        && !channel.preview_waiting
                })
            })
        {
            self.atlas.unpack(frame.pixels, collect)?;
        }
        Ok(())
    }
}
