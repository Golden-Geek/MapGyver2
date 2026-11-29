use std::path::PathBuf;

use golden_video::TextureDescriptor;
use golden_video::plan::ExternalSource;
use golden_video::web::{Connection, FrameTransport};
use golden_video::wgpu_backend::DmaBufStatus;

pub(crate) use golden_video::web::dma_buf::{Frame, FrameStream as Stream};
pub(crate) use golden_video::wgpu_backend::{DmaBufAdapter as Device, DmaBufDevice as Adapter};

pub(crate) type Publisher = Stream;

pub(crate) fn device(adapter: &Adapter) -> Option<Device> {
    match adapter.status() {
        DmaBufStatus::Ready(binding) => Some(binding),
        _ => None,
    }
}

pub(crate) fn report_unavailable(adapter: &Adapter) {
    if adapter.status() == DmaBufStatus::Unavailable {
        crate::media::web::provisioning::gpu_unavailable(
            "Web playback requires a Vulkan adapter with DRM DMA-BUF import",
        );
    }
}

pub(crate) fn accepts(adapter: &Adapter, stream: &Stream) -> bool {
    device(adapter).is_some_and(|device| device.generation == stream.generation())
}

pub(crate) fn source(stream: Stream) -> ExternalSource {
    ExternalSource::DmaBufFrames(stream)
}

pub(crate) fn data_home() -> std::io::Result<PathBuf> {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
                .map(|home| home.join(".local/share"))
        })
        .ok_or_else(|| std::io::Error::other("Linux user data directory is unavailable"))
}

pub(crate) fn frame_transport(device: Device) -> FrameTransport {
    FrameTransport::DmaBuf {
        render_node: device.render_node,
    }
}

pub(crate) fn receive(pipe: &Connection) -> std::io::Result<Option<Frame>> {
    pipe.receive_dma_buf()
}

pub(crate) fn descriptor(frame: &Frame) -> TextureDescriptor {
    frame.image.descriptor()
}
