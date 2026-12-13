use std::path::Path;

use golden_core::application::ProductionRuntime;
use golden_video::Extent2D;

use crate::{
    app::AppNode,
    preview::{
        layout::RecordingAtlas,
        protocol::PreviewSource,
        recording::{RecordedFrameSource, RecordingDemand, RecordingLease},
    },
};

/// Recorder's CPU-side consumer of the live presentation renderer's recording atlas.
pub(crate) struct Renderer {
    generation: u64,
    atlas: RecordingAtlas,
    lease: RecordingLease,
}

impl Renderer {
    pub(crate) fn new(
        generation: u64,
        extent: Extent2D,
        sources: Vec<PreviewSource>,
        demand: &RecordingDemand,
        #[cfg(native_d3d11)] fps: u32,
    ) -> Result<Self, String> {
        let atlas = RecordingAtlas::new(extent, sources.into())?;
        #[cfg(native_d3d11)]
        let rate = golden_time::RationalRate::new(fps, 1).map_err(|error| error.to_string())?;
        let lease = demand.attach(
            generation,
            atlas.clone(),
            #[cfg(native_d3d11)]
            rate,
        )?;
        Ok(Self {
            generation,
            atlas,
            lease,
        })
    }

    pub(crate) fn begin(&mut self, reset_time: bool, show_action: bool) -> Result<(), String> {
        self.lease.begin(reset_time, show_action)
    }

    pub(crate) fn service(
        &mut self,
        runtime: &ProductionRuntime<AppNode>,
        _root: &Path,
        mut collect: impl FnMut(usize, Vec<u8>, RecordedFrameSource),
    ) -> Result<(), String> {
        if runtime.current_project_generation().get() != self.generation {
            return Err("The project changed while recording".into());
        }
        if let Some(frame) = self.lease.frame()? {
            self.atlas
                .unpack(frame.pixels, |track, pixels| collect(track, pixels, frame.source))?;
        }
        Ok(())
    }
}
