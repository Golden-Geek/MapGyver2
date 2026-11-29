use std::os::windows::io::AsHandle;
use std::path::PathBuf;
use std::time::Duration;

use golden_io::WorkerNotifier;
use golden_video::native::{GpuFrameBudget, SharedTexturePublisher};
use golden_video::plan::ExternalSource;
use golden_video::web::{Connection, FrameOffer, FrameTransport, duplicate_frame_handle};

pub(crate) use golden_video::native::{AdapterId as Adapter, GpuFrameStream as Stream};

pub(crate) type Device = Adapter;
pub(crate) type Publisher = SharedTexturePublisher;

// A 60 Hz renderer can use a previous frame across a phase change. Slower renderers use the latest.
const RECENT_FRAME_MAX_AGE: Duration = Duration::from_millis(35);
const RECENT_FRAME_MAX_SAMPLE_GAP: Duration = Duration::from_millis(25);

pub(crate) fn device(adapter: &Adapter) -> Option<Device> {
    Some(*adapter)
}

pub(crate) fn report_unavailable(_: &Adapter) {}

pub(crate) fn accepts(adapter: &Adapter, stream: &Stream) -> bool {
    stream.adapter() == *adapter
}

pub(crate) fn source(stream: Stream) -> ExternalSource {
    ExternalSource::GpuFrames(stream)
}

pub(crate) fn data_home() -> std::io::Result<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .ok_or_else(|| std::io::Error::other("Windows local app data is unavailable"))
}

pub(crate) fn frame_transport(device: Device) -> FrameTransport {
    FrameTransport::D3d11 {
        low: device.low,
        high: device.high,
    }
}

pub(crate) struct Frames(GpuFrameBudget);

impl Frames {
    pub fn new(_: WorkerNotifier) -> Self {
        Self(GpuFrameBudget::new(512 * 1024 * 1024))
    }

    // Retired D3D11 plan textures still count against the project budget after a helper restart.
    pub fn reset(&mut self, _: WorkerNotifier) {}

    pub fn receive(
        &self,
        pipe: &Connection,
        device: Device,
        publisher: &mut Option<Publisher>,
        frame: FrameOffer,
    ) -> Result<Option<Stream>, String> {
        let handle = duplicate_frame_handle(pipe.child().as_handle(), frame).map_err(|error| error.to_string())?;
        if publisher
            .as_ref()
            .is_none_or(|old| old.stream().descriptor() != frame.descriptor)
        {
            *publisher = None;
            *publisher = Some(
                Publisher::with_recent_frame(
                    device,
                    frame.descriptor,
                    &self.0,
                    RECENT_FRAME_MAX_AGE,
                    RECENT_FRAME_MAX_SAMPLE_GAP,
                )
                .map_err(|error| error.to_string())?,
            );
        }
        let publisher = publisher.as_mut().unwrap();
        Ok(publisher
            .copy_keyed(handle.as_handle(), [0, 0], 1, 0)
            .map_err(|error| error.to_string())?
            .then(|| publisher.stream()))
    }
}
