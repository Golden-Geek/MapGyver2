use std::sync::mpsc::Receiver;

use golden_video::{
    AlphaMode, ColorEncoding, OutputId, PixelFormat, TextureDescriptor,
    readback::{PlanReadback, ReadbackFrame, readback_channel},
    runtime::{OutcomeKind, RequestId, RuntimeOutcome},
};

use crate::{
    media::{
        rendering::{ChannelRenderer, portable_channels, portable_screen},
        resolution::ChannelAvailability,
    },
    preview::{
        capture::CapturedPreview,
        layout::RecordingOutput,
        protocol::PreviewSource,
        recording::{RecordingDemand, RecordingKey, RecordingRequest},
    },
};

use super::Installed;

// Output IDs for browser frames are 1 through OUTPUT_SLOTS. Desktop allocation starts
// above the permanent recording slot, which is admitted only by a plan that uses it.
pub(super) const OUTPUT_INDEX: u64 = super::OUTPUT_SLOTS as u64 + 1;

pub(super) struct LiveRecording {
    pub demand: RecordingDemand,
    pub planned: Option<RecordingKey>,
    frames: Receiver<ReadbackFrame>,
    resetting: Option<(RequestId, RecordingKey)>,
    reset: Option<RecordingKey>,
}

impl LiveRecording {
    pub fn new(demand: RecordingDemand) -> (PlanReadback, Self) {
        let (sink, frames) = readback_channel();
        (
            PlanReadback {
                id: OutputId::new(OUTPUT_INDEX).unwrap(),
                frames: sink,
            },
            Self {
                demand,
                planned: None,
                frames,
                resetting: None,
                reset: None,
            },
        )
    }

    pub fn observe_reset(&mut self, outcome: &RuntimeOutcome) -> bool {
        let Some((request, key)) = self.resetting else {
            return false;
        };
        if outcome.request != request {
            return false;
        }
        self.resetting = None;
        self.reset = Some(key);
        if let OutcomeKind::Rejected(error) = &outcome.result {
            self.demand.fail(key, format!("Reset render time: {error}"));
        }
        true
    }

    pub fn ready_to_submit(
        &mut self,
        request: &RecordingRequest,
        renderer: &mut ChannelRenderer,
    ) -> Result<bool, String> {
        if self.resetting.is_some() {
            return Ok(false);
        }
        if !request.reset_time || self.reset == Some(request.key) {
            return Ok(true);
        }
        let reset = renderer.reset_recording_time()?;
        self.resetting = Some((reset, request.key));
        Ok(false)
    }

    pub fn output(&self, request: &RecordingRequest, capture: &CapturedPreview) -> Option<RecordingOutput> {
        let supported = portable_channels(&capture.channels);
        if !request.atlas.sources.iter().all(|source| match source {
            PreviewSource::Channel { reference } => supported.contains(reference),
            PreviewSource::Screen { screen } => capture
                .screens
                .iter()
                .any(|route| route.screen.id() == *screen && portable_screen(route, &supported)),
            _ => false,
        }) {
            self.demand.fail(
                request.key,
                "A requested recording source is unavailable on the live renderer".into(),
            );
            return None;
        }
        Some(RecordingOutput {
            atlas: request.atlas.clone(),
            output: OutputId::new(OUTPUT_INDEX).unwrap(),
            descriptor: TextureDescriptor {
                extent: request.atlas.extent,
                format: PixelFormat::Rgba16Float,
                color_encoding: ColorEncoding::Linear,
                alpha_mode: AlphaMode::Premultiplied,
            },
        })
    }

    pub fn deliver(
        &self,
        request: Option<&RecordingRequest>,
        installed: Option<&Installed>,
        renderer: &ChannelRenderer,
    ) {
        let Ok(frame) = self.frames.try_recv() else { return };
        let Some(request) = request.filter(|request| Some(request.key) == self.planned) else {
            return;
        };
        if installed.is_some_and(|installed| installed.plan == frame.plan && installed.recording == Some(request.key))
            && request
                .atlas
                .sources
                .iter()
                .filter_map(|source| source.reference())
                .all(|reference| {
                    renderer.channels().iter().any(|channel| {
                        channel.reference == reference
                            && channel.resolution.availability == ChannelAvailability::Ready
                            && !channel.preview_waiting
                    })
                })
        {
            self.demand.publish(request.key, frame);
        }
    }
}
