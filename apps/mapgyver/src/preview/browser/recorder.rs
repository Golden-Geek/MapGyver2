//! A transient uncompressed render consumer. It never uses browser JPEGs or native window pixels.
use super::*;
use crate::media::resolution::ChannelAvailability;
use crate::preview::layout::RecordingAtlas;

pub(crate) struct Renderer {
    owner: Owner,
    atlas: RecordingAtlas,
    capture: Option<CapturedPreview>,
    installed: Option<PlanIdentity>,
    reset: Option<golden_video::runtime::RequestId>,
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
            1,
            atlas.extent,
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
            if self.reset.is_some() || self.capture.is_none() || Some(outcome.request) != renderer.latest_request() {
                continue;
            }
            match outcome.result {
                OutcomeKind::Installed { generation, .. } => self.installed = Some(generation.identity),
                OutcomeKind::Rejected(error) => return Err(format!("Recorder render plan: {error}")),
                _ => {}
            }
        }
        if self.reset.is_some() {
            return Ok(());
        }
        let state = renderer.snapshot();
        if state.state == RuntimeState::Stopped {
            return Err("The recorder renderer stopped".into());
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
            renderer.publish_recording(
                capture.clone(),
                self.atlas.clone(),
                output(0),
                TextureDescriptor {
                    extent: self.owner.extent,
                    format: PixelFormat::Rgba16Float,
                    color_encoding: ColorEncoding::Linear,
                    alpha_mode: AlphaMode::Premultiplied,
                },
            )?;
            self.capture = Some(capture);
        } else {
            renderer.refresh()?;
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
