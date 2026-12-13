use std::sync::mpsc::Receiver;

#[cfg(portable_preview)]
use crate::media::rendering::{portable_channels, portable_screen};
use golden_io::WorkerNotifier;
#[cfg(portable_preview)]
use golden_video::readback::PlanReadback;
use golden_video::{
    AlphaMode, ColorEncoding, OutputId, PixelFormat, TextureDescriptor,
    readback::{ReadbackFrame, readback_channel},
    runtime::{OutcomeKind, PlanIdentity, RequestId, RuntimeOutcome},
};
#[cfg(native_d3d11)]
use golden_video::{
    Extent2D,
    native::{OutputAttachment, OutputBinding},
    readback::ReadbackSink,
};

use crate::{
    media::{rendering::ChannelRenderer, resolution::ChannelAvailability},
    preview::{
        capture::CapturedPreview,
        layout::RecordingOutput,
        protocol::PreviewSource,
        recording::{RecordingDemand, RecordingKey, RecordingRequest},
    },
};

// Output IDs for browser frames are 1 through OUTPUT_SLOTS. Desktop allocation starts
// above the permanent recording slot, which is admitted only by a plan that uses it.
#[cfg(portable_preview)]
pub(super) const OUTPUT_INDEX: u64 = golden_core::transport::BrowserPreviews::SOURCE_LIMIT as u64 + 1;

#[cfg(native_d3d11)]
#[derive(Clone, Copy)]
struct Binding {
    id: OutputId,
    extent: Extent2D,
    rate: golden_time::RationalRate,
}

#[cfg(native_d3d11)]
struct NativeOutput {
    sink: ReadbackSink,
    next_id: u64,
    active: Option<Binding>,
    pending: Option<NativeUpdate>,
}

#[cfg(native_d3d11)]
struct NativeUpdate {
    binding: Option<Binding>,
    key: Option<RecordingKey>,
    receipt: Receiver<Result<(), String>>,
}

pub(super) struct LiveRecording {
    pub demand: RecordingDemand,
    pub planned: Option<RecordingKey>,
    frames: Receiver<ReadbackFrame>,
    resetting: Option<(RequestId, RecordingKey)>,
    reset: Option<RecordingKey>,
    installed: Option<(PlanIdentity, RecordingKey)>,
    #[cfg(native_d3d11)]
    native: NativeOutput,
}

impl LiveRecording {
    #[cfg(portable_preview)]
    pub fn portable(demand: RecordingDemand, wake: WorkerNotifier) -> (PlanReadback, Self) {
        let (sink, frames) = readback_channel();
        let sink = sink.with_notifier(wake);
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
                installed: None,
            },
        )
    }

    #[cfg(native_d3d11)]
    pub fn native(demand: RecordingDemand, wake: WorkerNotifier) -> Self {
        let (sink, frames) = readback_channel();
        Self {
            demand,
            planned: None,
            frames,
            resetting: None,
            reset: None,
            installed: None,
            native: NativeOutput {
                sink: sink.with_notifier(wake),
                next_id: 1 << 33,
                active: None,
                pending: None,
            },
        }
    }

    #[cfg(native_d3d11)]
    pub fn reconcile(&mut self, request: Option<&RecordingRequest>, renderer: &ChannelRenderer) -> bool {
        let mut next = self.native.next_id;
        let ready = self.reconcile_with(request, renderer, std::iter::empty(), || {
            let id = next
                .checked_add(1)
                .and_then(OutputId::new)
                .ok_or("Native Recorder output identity exhausted")?;
            next = id.get();
            Ok(id)
        });
        self.native.next_id = next;
        ready
    }

    #[cfg(native_d3d11)]
    pub fn poll_attachment(&mut self) -> bool {
        use std::sync::mpsc::TryRecvError;
        if let Some(update) = &self.native.pending {
            let result = match update.receipt.try_recv() {
                Ok(result) => result,
                Err(TryRecvError::Empty) => return false,
                Err(TryRecvError::Disconnected) => Err("The native rendering worker stopped".into()),
            };
            let update = self.native.pending.take().unwrap();
            if let Err(error) = result {
                if let Some(key) = update.key {
                    self.demand.fail(key, error);
                }
                return false;
            }
            self.native.active = update.binding;
        }
        true
    }

    #[cfg(native_d3d11)]
    pub fn active_attachment(&self) -> Option<OutputAttachment> {
        self.native.active.map(|binding| self.attachment(binding))
    }

    #[cfg(native_d3d11)]
    fn attachment(&self, binding: Binding) -> OutputAttachment {
        OutputAttachment::new(
            OutputBinding::Readback {
                id: binding.id,
                extent: binding.extent,
                frames: self.native.sink.clone(),
            },
            binding.rate,
        )
    }

    #[cfg(native_d3d11)]
    pub fn reconcile_with(
        &mut self,
        request: Option<&RecordingRequest>,
        renderer: &ChannelRenderer,
        peers: impl IntoIterator<Item = OutputAttachment>,
        next_id: impl FnOnce() -> Result<OutputId, String>,
    ) -> bool {
        if !self.poll_attachment() {
            return false;
        }
        let desired = request.map(|request| (request.atlas.extent, request.rate));
        if self.native.active.map(|active| (active.extent, active.rate)) == desired {
            return true;
        }
        let next = if let Some((extent, rate)) = desired {
            match next_id() {
                Ok(id) => Some(Binding { id, extent, rate }),
                Err(error) => {
                    if let Some(request) = request {
                        self.demand.fail(request.key, error);
                    }
                    return false;
                }
            }
        } else {
            None
        };
        let attachments = peers
            .into_iter()
            .chain(next.map(|binding| self.attachment(binding)))
            .collect();
        match renderer.replace_native_outputs(attachments) {
            Ok(receipt) => {
                self.native.pending = Some(NativeUpdate {
                    binding: next,
                    key: request.map(|request| request.key),
                    receipt,
                })
            }
            Err(error) => {
                if let Some(request) = request {
                    self.demand.fail(request.key, error);
                }
            }
        }
        false
    }

    pub fn confirm(&mut self, plan: PlanIdentity) {
        self.installed = self.planned.map(|key| (plan, key));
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
        #[cfg(portable_preview)]
        let supported = portable_channels(&capture.channels);
        if !request.atlas.sources.iter().all(|source| match source {
            #[cfg(portable_preview)]
            PreviewSource::Channel { reference } => supported.contains(reference),
            #[cfg(native_d3d11)]
            PreviewSource::Channel { reference } => capture.channels.diagnostic_source(*reference).is_some(),
            PreviewSource::Screen { screen } => capture.screens.iter().any(|route| {
                let matches = route.screen.id() == *screen;
                #[cfg(portable_preview)]
                let matches = matches && portable_screen(route, &supported);
                matches
            }),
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
            #[cfg(portable_preview)]
            output: OutputId::new(OUTPUT_INDEX).unwrap(),
            #[cfg(native_d3d11)]
            output: self.native.active?.id,
            descriptor: TextureDescriptor {
                extent: request.atlas.extent,
                format: PixelFormat::Rgba16Float,
                color_encoding: ColorEncoding::Linear,
                alpha_mode: AlphaMode::Premultiplied,
            },
        })
    }

    pub fn deliver(&self, request: Option<&RecordingRequest>, renderer: &ChannelRenderer) {
        let Ok(frame) = self.frames.try_recv() else { return };
        let Some(request) = request.filter(|request| Some(request.key) == self.planned) else {
            return;
        };
        if self.installed == Some((frame.plan, request.key))
            && renderer
                .snapshot()
                .resources
                .is_some_and(|resources| resources.last_completed.device == frame.submission.device)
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
            #[cfg(native_d3d11)]
            let Some(output) = self.native.active.map(|binding| binding.id) else {
                return;
            };
            #[cfg(portable_preview)]
            let output = OutputId::new(OUTPUT_INDEX).unwrap();
            self.demand.publish(request.key, output, frame);
        }
    }
}
