use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::Receiver,
};

use golden_core::transport::BrowserPreviews;
use golden_io::WorkerNotifier;
use golden_time::RationalRate;
use golden_video::{
    AlphaMode, ColorEncoding, OutputId, PixelFormat, TextureDescriptor,
    native::OutputBinding,
    readback::{ReadbackFrame, readback_channel},
    runtime::PlanIdentity,
};

use super::{Installed, LiveStills, Route, browser_capture_extent, readback_extent, readback_slots, routes};
use crate::{
    media::rendering::ChannelRenderer,
    preview::{
        capture::CapturedPreview,
        layout::{PreviewFrameRoute, PreviewOutputs},
        protocol::PreviewSource,
    },
};

/// A desktop host owns live browser routes. Headless keeps the browser worker as their owner.
#[derive(Clone, Default)]
pub(crate) struct DesktopRoutes {
    claimed: Arc<AtomicBool>,
    live_stills: LiveStills,
}

impl DesktopRoutes {
    pub(crate) fn claim(&self) {
        self.claimed.store(true, Ordering::Release);
    }

    pub(super) fn claimed(&self) -> bool {
        self.claimed.load(Ordering::Acquire)
    }

    pub(super) fn live_stills(&self) -> LiveStills {
        self.live_stills.clone()
    }
}

pub(in crate::preview) const SLOTS: usize = super::SHARED_OUTPUT_SLOTS;

// Screen IDs grow from the bottom of the range. Fixed desktop readbacks are reserved above them.
fn output(slot: usize) -> OutputId {
    OutputId::new((1 << 32) + slot as u64).unwrap()
}

pub(in crate::preview) fn rates() -> impl Iterator<Item = (OutputId, RationalRate)> {
    let rate = RationalRate::new(15, 1).unwrap();
    (0..SLOTS).map(move |slot| (output(slot), rate))
}

pub(in crate::preview) fn live_routes(
    previews: &BrowserPreviews,
    generation: u64,
    desktop: &DesktopRoutes,
) -> Vec<Route> {
    routes(previews.active(generation), &desktop.live_stills)
        .into_iter()
        .filter(|route| !route.is_isolated())
        .collect()
}

pub(in crate::preview) fn sources(routes: &[Route]) -> impl Iterator<Item = PreviewSource> + '_ {
    routes.iter().map(|route| route.source)
}

pub(in crate::preview) fn plan(outputs: PreviewOutputs, routes: &[Route]) -> PreviewOutputs {
    let frames = readback_slots(routes)
        .map(|(slot, route)| PreviewFrameRoute {
            output: output(slot),
            source: route.source,
        })
        .collect();
    outputs.with_frames(
        frames,
        TextureDescriptor {
            extent: browser_capture_extent(),
            format: PixelFormat::Rgba16Float,
            color_encoding: ColorEncoding::Linear,
            alpha_mode: AlphaMode::Premultiplied,
        },
    )
}

pub(in crate::preview) struct Frames {
    routes: Vec<Route>,
    frames: Vec<Receiver<ReadbackFrame>>,
    installed: Option<Installed>,
}

impl Frames {
    pub fn new(wake: &WorkerNotifier) -> (Vec<OutputBinding>, Self) {
        let (bindings, frames) = (0..SLOTS)
            .map(|slot| {
                let (frames, receiver) = readback_channel();
                (
                    OutputBinding::Readback {
                        id: output(slot),
                        extent: readback_extent(slot),
                        frames: frames.with_notifier(wake.clone()),
                    },
                    receiver,
                )
            })
            .unzip();
        (
            bindings,
            Self {
                routes: Vec::new(),
                frames,
                installed: None,
            },
        )
    }

    pub fn changed(&self, routes: &[Route]) -> bool {
        !self
            .routes
            .iter()
            .map(Route::identity)
            .eq(routes.iter().map(Route::identity))
    }

    pub fn submitted(&mut self, routes: Vec<Route>) {
        if self.changed(&routes) {
            self.installed = None;
        }
        self.routes = routes;
    }

    pub fn installed(&mut self, plan: PlanIdentity, capture: Option<&CapturedPreview>, renderer: &ChannelRenderer) {
        self.installed = Some(Installed::new(plan, &self.routes, capture, renderer));
    }

    pub fn deliver(&self) -> Result<(), String> {
        if let Some(installed) = &self.installed {
            installed.deliver(&self.routes, &self.frames)?;
        }
        Ok(())
    }
}
