use std::path::PathBuf;

use golden_video::TextureDescriptor;
use golden_video::plan::ExternalSource;
use golden_video::web::{Connection, FrameTransport};
use golden_video::wgpu_backend::IoSurfaceStatus;

pub(crate) use golden_video::web::io_surface::{Frame, FrameStream as Stream};
pub(crate) use golden_video::wgpu_backend::{IoSurfaceAdapter as Device, IoSurfaceDevice as Adapter};

pub(crate) type Publisher = Stream;

pub(crate) fn device(adapter: &Adapter) -> Option<Device> {
    match adapter.status() {
        IoSurfaceStatus::Ready(binding) => Some(binding),
        _ => None,
    }
}

pub(crate) fn report_unavailable(adapter: &Adapter) {
    if adapter.status() == IoSurfaceStatus::Unavailable {
        crate::media::web::provisioning::gpu_unavailable("Web playback requires a Metal adapter with IOSurface import");
    }
}

pub(crate) fn accepts(adapter: &Adapter, stream: &Stream) -> bool {
    device(adapter).is_some_and(|device| device.generation == stream.generation())
}

pub(crate) fn source(stream: Stream) -> ExternalSource {
    ExternalSource::IoSurfaceFrames(stream)
}

pub(crate) fn data_home() -> std::io::Result<PathBuf> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .map(|home| home.join("Library/Application Support"))
        .ok_or_else(|| std::io::Error::other("macOS Application Support directory is unavailable"))
}

pub(crate) fn frame_transport(device: Device) -> FrameTransport {
    FrameTransport::IoSurface {
        registry_id: device.registry_id,
    }
}

pub(crate) fn receive(pipe: &Connection) -> std::io::Result<Option<Frame>> {
    pipe.receive_io_surface()
}

pub(crate) fn descriptor(frame: &Frame) -> TextureDescriptor {
    frame.descriptor
}
