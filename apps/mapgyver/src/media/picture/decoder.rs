use std::io::{BufReader, Read, Seek};

use golden_assets::{AssetDecoder, AssetInput, PreparationFailure};
use golden_video::image::ImageData;
use golden_video::{AlphaMode, ColorEncoding, Extent2D, PixelFormat, TextureDescriptor};
use image::{ColorType, ImageDecoder, ImageFormat, metadata::Orientation};

mod webp;

const MAX_DIMENSION: u32 = 16_384;
const FIXED_WORKSPACE: usize = 64 * 1024;
const MAX_ICC_BYTES: usize = 512 * 1024;
const ICC_WORKSPACE: usize = 1024 * 1024;

/// Static SDR Picture preparation. Untagged input uses the app's sRGB convention; explicit
/// unsupported color descriptions fail rather than being silently relabelled. CPU codec work
/// runs only inside the admitted asset worker, never on the engine/UI owner.
#[derive(Clone, Copy, Debug, Default)]
pub struct PictureDecoder;

/// Same bounded image worker serves raster pictures and LUT atlases. Their consumers
/// discriminate by descriptor, so a .cube atlas cannot appear as a Picture Media.
pub(super) struct TextureDecoder;

impl AssetDecoder for TextureDecoder {
    type Output = ImageData;

    fn decode(&mut self, input: &mut AssetInput, maximum_bytes: usize) -> Result<Self::Output, PreparationFailure> {
        #[cfg(native_d3d11)]
        {
            let mut signature = [0; 16];
            let count = input.read(&mut signature)?;
            input.rewind()?;
            if image::guess_format(&signature[..count]).is_err() {
                if input.length() > crate::media::fx::lut::MAX_SOURCE_BYTES {
                    return Err(PreparationFailure::SourceTooLarge);
                }
                return crate::media::fx::lut::decode(BufReader::new(input), maximum_bytes);
            }
        }
        PictureDecoder.decode(input, maximum_bytes)
    }

    fn retained_bytes(&self, value: &Self::Output) -> usize {
        value.retained_bytes()
    }
}

impl AssetDecoder for PictureDecoder {
    type Output = ImageData;

    fn decode(&mut self, input: &mut AssetInput, maximum_bytes: usize) -> Result<Self::Output, PreparationFailure> {
        input.check()?;
        if maximum_bytes <= FIXED_WORKSPACE {
            return Err(PreparationFailure::ResourcePressure);
        }
        let mut signature = [0; 16];
        let count = input.read(&mut signature).map_err(PreparationFailure::from)?;
        input.rewind().map_err(PreparationFailure::from)?;
        let format = image::guess_format(&signature[..count]).map_err(image_failure)?;
        let (width, height, pixels, orientation) = match format {
            ImageFormat::Png => decode_png(input, maximum_bytes)?,
            ImageFormat::Jpeg => decode_jpeg(input, maximum_bytes)?,
            ImageFormat::WebP => webp::decode(input, maximum_bytes)?,
            _ => return Err(PreparationFailure::Decode),
        };
        input.check()?;
        let rgba = image::RgbaImage::from_raw(width, height, pixels).ok_or(PreparationFailure::Decode)?;
        let mut oriented = image::DynamicImage::ImageRgba8(rgba);
        oriented.apply_orientation(orientation);
        input.check()?;
        let descriptor = TextureDescriptor {
            extent: Extent2D::new(oriented.width(), oriented.height()).map_err(|_| PreparationFailure::Decode)?,
            format: PixelFormat::Rgba8Unorm,
            color_encoding: ColorEncoding::Srgb,
            alpha_mode: AlphaMode::Straight,
        };
        ImageData::new(descriptor, oriented.into_rgba8().into_raw()).map_err(|_| PreparationFailure::Decode)
    }

    fn retained_bytes(&self, value: &Self::Output) -> usize {
        value.retained_bytes()
    }
}

type Decoded = (u32, u32, Vec<u8>, Orientation);

fn pixel_count(width: u32, height: u32) -> Result<usize, PreparationFailure> {
    if width == 0 || height == 0 || width > MAX_DIMENSION || height > MAX_DIMENSION {
        return Err(PreparationFailure::Decode);
    }
    usize::try_from(u64::from(width) * u64::from(height)).map_err(|_| PreparationFailure::ResourcePressure)
}

fn allocate(bytes: usize) -> Result<Vec<u8>, PreparationFailure> {
    let mut buffer = Vec::new();
    buffer
        .try_reserve_exact(bytes)
        .map_err(|_| PreparationFailure::ResourcePressure)?;
    buffer.resize(bytes, 0);
    Ok(buffer)
}

fn image_failure(error: image::ImageError) -> PreparationFailure {
    match error {
        image::ImageError::Limits(_) => PreparationFailure::ResourcePressure,
        _ => PreparationFailure::Decode,
    }
}

fn png_failure(error: png::DecodingError) -> PreparationFailure {
    match error {
        png::DecodingError::LimitsExceeded => PreparationFailure::ResourcePressure,
        _ => PreparationFailure::Decode,
    }
}

fn decode_png(input: &mut AssetInput, maximum_bytes: usize) -> Result<Decoded, PreparationFailure> {
    let available = maximum_bytes - FIXED_WORKSPACE;
    // The decoder's own quota and our raw/RGBA/orientation buffers share the reservation.
    let codec_bytes = available / 2;
    let mut decoder = png::Decoder::new_with_limits(BufReader::new(&mut *input), png::Limits { bytes: codec_bytes });
    decoder.set_ignore_text_chunk(true);
    decoder.set_transformations(png::Transformations::EXPAND);
    let header = decoder.read_header_info().map_err(png_failure)?;
    let pixels = pixel_count(header.width, header.height)?;
    if header.bit_depth == png::BitDepth::Sixteen {
        return Err(PreparationFailure::Decode);
    }
    // The reader/codec is dropped before conversion; conversion's raw buffer is dropped
    // before orientation. Charge the peak live phase, rather than adding disjoint buffers.
    let raw_work = pixels.checked_mul(4).ok_or(PreparationFailure::ResourcePressure)?;
    let conversion_work = pixels.checked_mul(8).ok_or(PreparationFailure::ResourcePressure)?;
    if raw_work > available - codec_bytes || conversion_work > available {
        return Err(PreparationFailure::ResourcePressure);
    }
    let mut reader = decoder.read_info().map_err(png_failure)?;
    let info = reader.info();
    // gAMA and cHRM can accompany an ICC profile as fallback metadata for other readers.
    if info.animation_control.is_some()
        || info.coding_independent_code_points.is_some()
        || info.mastering_display_color_volume.is_some()
        || info.content_light_level.is_some()
        || (info.icc_profile.is_none()
            && info.srgb.is_none()
            && (info.gamma().is_some() || info.chromaticities().is_some()))
    {
        return Err(PreparationFailure::Decode);
    }
    let orientation = info
        .exif_metadata
        .as_ref()
        .and_then(|bytes| Orientation::from_exif_chunk(bytes))
        .unwrap_or(Orientation::NoTransforms);
    let (width, height) = (info.width, info.height);
    let profile = info.icc_profile.as_deref();
    if let Some(profile) = profile {
        if profile.len() > MAX_ICC_BYTES {
            return Err(PreparationFailure::Decode);
        }
        if raw_work + profile.len() > available - codec_bytes || conversion_work + profile.len() > available {
            return Err(PreparationFailure::ResourcePressure);
        }
    }
    let profile = profile.map(<[u8]>::to_vec);
    let raw_bytes = reader
        .output_buffer_size()
        .ok_or(PreparationFailure::ResourcePressure)?;
    if raw_bytes > pixels.checked_mul(4).ok_or(PreparationFailure::ResourcePressure)? {
        return Err(PreparationFailure::Decode);
    }
    let mut raw = allocate(raw_bytes)?;
    let output = reader.next_frame(&mut raw).map_err(png_failure)?;
    if output.bit_depth != png::BitDepth::Eight || output.width != width || output.height != height {
        return Err(PreparationFailure::Decode);
    }
    let color = match output.color_type {
        png::ColorType::Grayscale => ColorType::L8,
        png::ColorType::GrayscaleAlpha => ColorType::La8,
        png::ColorType::Rgb => ColorType::Rgb8,
        png::ColorType::Rgba => ColorType::Rgba8,
        png::ColorType::Indexed => return Err(PreparationFailure::Decode),
    };
    drop(reader);
    input.check()?;
    let mut rgba = rgba(raw, color, pixels, input)?;
    apply_profile(&mut rgba, color, profile.as_deref(), maximum_bytes, input)?;
    Ok((width, height, rgba, orientation))
}

fn decode_jpeg(input: &mut AssetInput, maximum_bytes: usize) -> Result<Decoded, PreparationFailure> {
    // image's JPEG adapter copies the encoded source before reading headers. Charge that copy,
    // metadata and capacity headroom before construction, separately from asset source staging.
    let encoded = usize::try_from(input.length()).map_err(|_| PreparationFailure::ResourcePressure)?;
    let source_work = encoded
        .checked_mul(4)
        .and_then(|bytes| bytes.checked_add(FIXED_WORKSPACE))
        .ok_or(PreparationFailure::ResourcePressure)?;
    if source_work >= maximum_bytes {
        return Err(PreparationFailure::ResourcePressure);
    }
    let mut decoder = image::codecs::jpeg::JpegDecoder::new(BufReader::new(&mut *input)).map_err(image_failure)?;
    let (width, height) = decoder.dimensions();
    let pixels = pixel_count(width, height)?;
    // Zune can retain full-frame i16 coefficients for four components in progressive or
    // split-scan images. Its sampling factors are at most four 8x8 blocks per axis, so
    // up to three extra blocks may be needed beyond the ordinary 8-pixel padding.
    let padded_width = width.next_multiple_of(8) as usize + 24;
    let padded_height = height.next_multiple_of(8) as usize + 24;
    let padded_pixels = padded_width
        .checked_mul(padded_height)
        .ok_or(PreparationFailure::ResourcePressure)?;
    // Charge coefficients, up to RGBA output, and per-MCU-row scratch. This also exceeds
    // the separate raw-to-RGBA and orientation peaks (at most eight bytes per pixel).
    let pixel_work = padded_pixels
        .checked_mul(12)
        .and_then(|bytes| bytes.checked_add(padded_width * 2048))
        .ok_or(PreparationFailure::ResourcePressure)?;
    if pixel_work > maximum_bytes - source_work {
        return Err(PreparationFailure::ResourcePressure);
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_DIMENSION);
    limits.max_image_height = Some(MAX_DIMENSION);
    limits.max_alloc = Some((maximum_bytes - source_work) as u64);
    decoder.set_limits(limits).map_err(image_failure)?;
    let profile = decoder.icc_profile().map_err(image_failure)?;
    let orientation = decoder.orientation().map_err(image_failure)?;
    let color = decoder.color_type();
    if !matches!(
        color,
        ColorType::L8 | ColorType::La8 | ColorType::Rgb8 | ColorType::Rgba8
    ) {
        return Err(PreparationFailure::Decode);
    }
    let raw_bytes = usize::try_from(decoder.total_bytes()).map_err(|_| PreparationFailure::ResourcePressure)?;
    if raw_bytes > pixels.checked_mul(4).ok_or(PreparationFailure::ResourcePressure)? {
        return Err(PreparationFailure::Decode);
    }
    let mut raw = allocate(raw_bytes)?;
    decoder.read_image(&mut raw).map_err(image_failure)?;
    input.check()?;
    let mut rgba = rgba(raw, color, pixels, input)?;
    apply_profile(&mut rgba, color, profile.as_deref(), maximum_bytes, input)?;
    Ok((width, height, rgba, orientation))
}

fn apply_profile(
    rgba: &mut [u8],
    color: ColorType,
    profile: Option<&[u8]>,
    maximum_bytes: usize,
    input: &AssetInput,
) -> Result<(), PreparationFailure> {
    let Some(profile) = profile else {
        return Ok(());
    };
    if !matches!(color, ColorType::Rgb8 | ColorType::Rgba8)
        || profile.len() > MAX_ICC_BYTES
        || profile.get(16..24) != Some(b"RGB XYZ ")
    {
        return Err(PreparationFailure::Decode);
    }
    if rgba.len().saturating_add(ICC_WORKSPACE) > maximum_bytes {
        return Err(PreparationFailure::ResourcePressure);
    }
    // Restrict preparation to matrix and tone curves, which have bounded lookup storage.
    let profile = qcms::Profile::new_from_slice(profile, true).ok_or(PreparationFailure::Decode)?;
    let destination = qcms::Profile::new_sRGB();
    let transform = qcms::Transform::new(
        &profile,
        &destination,
        qcms::DataType::RGBA8,
        qcms::Intent::RelativeColorimetric,
    )
    .ok_or(PreparationFailure::Decode)?;
    for block in rgba.chunks_mut(4096 * 4) {
        input.check()?;
        transform.apply(block);
    }
    Ok(())
}

fn rgba(raw: Vec<u8>, color: ColorType, pixels: usize, input: &AssetInput) -> Result<Vec<u8>, PreparationFailure> {
    let channels = usize::from(color.channel_count());
    if raw.len()
        != pixels
            .checked_mul(channels)
            .ok_or(PreparationFailure::ResourcePressure)?
    {
        return Err(PreparationFailure::Decode);
    }
    if color == ColorType::Rgba8 {
        return Ok(raw);
    }
    let mut output = allocate(pixels.checked_mul(4).ok_or(PreparationFailure::ResourcePressure)?)?;
    for (index, (source, target)) in raw.chunks_exact(channels).zip(output.chunks_exact_mut(4)).enumerate() {
        if index % 4096 == 0 {
            input.check()?;
        }
        match color {
            ColorType::L8 => target.copy_from_slice(&[source[0], source[0], source[0], 255]),
            ColorType::La8 => target.copy_from_slice(&[source[0], source[0], source[0], source[1]]),
            ColorType::Rgb8 => target.copy_from_slice(&[source[0], source[1], source[2], 255]),
            _ => return Err(PreparationFailure::Decode),
        }
    }
    Ok(output)
}
