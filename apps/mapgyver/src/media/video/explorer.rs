use golden_video::{
    Extent2D,
    decode::{DecodeLimits, Decoder},
};
use std::{
    io::Cursor,
    path::Path,
    time::{Duration, Instant},
};

use super::reader::Reader;

pub(in crate::media) fn frame(path: &Path, fraction: f64) -> Result<Vec<u8>, String> {
    let deadline = Instant::now() + Duration::from_secs(2);
    let decoder = Decoder::open_software_with_interrupt(
        path,
        DecodeLimits {
            max_pixels: 4096 * 2160,
            max_cpu_frame_bytes: 192 * 1024 * 1024,
            max_packet_bytes: 32 * 1024 * 1024,
            max_packets_per_frame: 2048,
            software_threads: Default::default(),
        },
        move || Instant::now() >= deadline,
    )
    .map_err(|error| error.to_string())?;
    let info = decoder.info();
    let factor = (320.0 / f64::from(info.width.max(info.height))).min(1.0);
    let extent = Extent2D::new(
        (f64::from(info.width) * factor).round().max(1.0) as u32,
        (f64::from(info.height) * factor).round().max(1.0) as u32,
    )
    .map_err(|error| error.to_string())?;
    let mut reader = Reader::new(decoder)
        .and_then(|reader| reader.with_output_extent(extent, 8 * 1024 * 1024))
        .map_err(|error| error.0.message)?;
    let position = reader.duration.mul_f64(fraction);
    while Instant::now() < deadline {
        if let Some(frame) = reader.poll(position, None).map_err(|error| error.0.message)? {
            let mut png = Cursor::new(Vec::new());
            image::write_buffer_with_format(
                &mut png,
                frame.pixels(),
                extent.width(),
                extent.height(),
                image::ColorType::Rgba8,
                image::ImageFormat::Png,
            )
            .map_err(|error| error.to_string())?;
            return Ok(png.into_inner());
        }
    }
    Err("Video preview seek timed out".into())
}
