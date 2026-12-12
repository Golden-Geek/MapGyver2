use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::Receiver,
};

use golden_core::{transport::BrowserPreviews, ui_sync::UiBrowserPreviewDependency};
use golden_io::WorkerNotifier;
use golden_time::RationalRate;
use golden_video::{
    AlphaMode, ColorEncoding, Extent2D, OutputId, PixelFormat, TextureDescriptor,
    native::OutputBinding,
    readback::{ReadbackFrame, readback_channel},
    runtime::PlanIdentity,
};

use super::{Route, browser_capture_extent, publish_frame, routes, source_dependencies, source_extents};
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
pub(crate) struct DesktopRoutes(Arc<AtomicBool>);

impl DesktopRoutes {
    pub(crate) fn claim(&self) {
        self.0.store(true, Ordering::Release);
    }

    pub(super) fn claimed(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

pub(in crate::preview) const SLOTS: usize = super::OUTPUT_SLOTS;

// Screen IDs grow from the bottom of the range. Fixed desktop readbacks are reserved above them.
fn output(slot: usize) -> OutputId {
    OutputId::new((1 << 32) + slot as u64).unwrap()
}

pub(in crate::preview) fn rates() -> impl Iterator<Item = (OutputId, RationalRate)> {
    let rate = RationalRate::new(15, 1).unwrap();
    (0..SLOTS).map(move |slot| (output(slot), rate))
}

pub(in crate::preview) fn live_routes(previews: &BrowserPreviews, generation: u64) -> Vec<Route> {
    routes(previews, generation)
        .into_iter()
        .filter(|route| !route.thumbnail)
        .collect()
}

pub(in crate::preview) fn sources(routes: &[Route]) -> impl Iterator<Item = PreviewSource> + '_ {
    routes.iter().map(|route| route.source)
}

pub(in crate::preview) fn plan(outputs: PreviewOutputs, routes: &[Route]) -> PreviewOutputs {
    let frames = sources(routes)
        .enumerate()
        .map(|(slot, source)| PreviewFrameRoute {
            output: output(slot),
            source,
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

struct Installed {
    plan: PlanIdentity,
    extents: Vec<Extent2D>,
    dependencies: Arc<[UiBrowserPreviewDependency]>,
}

impl Frames {
    pub fn new(wake: &WorkerNotifier) -> (Vec<OutputBinding>, Self) {
        let extent = browser_capture_extent();
        let (bindings, frames) = (0..SLOTS)
            .map(|slot| {
                let (frames, receiver) = readback_channel();
                (
                    OutputBinding::Readback {
                        id: output(slot),
                        extent,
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
        self.installed = Some(Installed {
            plan,
            extents: source_extents(&self.routes, capture, renderer, browser_capture_extent()),
            dependencies: source_dependencies(renderer),
        });
    }

    pub fn deliver(&self) -> Result<(), String> {
        let Some(installed) = &self.installed else {
            return Ok(());
        };
        for ((route, &extent), frames) in self.routes.iter().zip(&installed.extents).zip(&self.frames) {
            let Ok(frame) = frames.try_recv() else { continue };
            if frame.plan == installed.plan
                && let Some(stream) = route.stream()
            {
                publish_frame(
                    stream,
                    &frame,
                    browser_capture_extent(),
                    extent,
                    &installed.dependencies,
                )?;
            }
        }
        Ok(())
    }
}
