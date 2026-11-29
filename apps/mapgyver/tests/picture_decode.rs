use std::num::NonZeroUsize;
use std::time::{Duration, Instant};

use golden_assets::{AssetBinding, AssetId, AssetLocator, AssetPreparer, AssetRecord, AssetScope, PreparationLimits};
use golden_video::{AlphaMode, ColorEncoding, Extent2D};
use image::{ExtendedColorType, ImageEncoder};
use mapgyver::media::picture::PictureDecoder;

#[test]
fn profiled_png_and_photo_sized_jpeg_prepare_for_picture_media() {
    let profile = include_bytes!("fixtures/picture-srgb.icc");
    let extent = Extent2D::new(2428, 1696).unwrap();
    let count = (extent.width() * extent.height()) as usize;
    let project = tempfile::tempdir().unwrap();

    let mut info = png::Info::with_size(extent.width(), extent.height());
    info.color_type = png::ColorType::Rgba;
    info.icc_profile = Some(profile.as_slice().into());
    let png_file = std::fs::File::create(project.path().join("picture.png")).unwrap();
    let mut writer = png::Encoder::with_info(png_file, info).unwrap().write_header().unwrap();
    writer.write_image_data(&[30, 100, 220, 123].repeat(count)).unwrap();
    writer.finish().unwrap();

    let jpeg_file = std::fs::File::create(project.path().join("picture.jpg")).unwrap();
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(jpeg_file, 100);
    encoder.set_icc_profile(profile.to_vec()).unwrap();
    encoder
        .write_image(
            &[30, 100, 220].repeat(count),
            extent.width(),
            extent.height(),
            ExtendedColorType::Rgb8,
        )
        .unwrap();

    let scope = AssetScope::new(project.path()).unwrap();
    let mut worker = AssetPreparer::new(
        PictureDecoder,
        PreparationLimits {
            max_decode_bytes: NonZeroUsize::new(128 * 1024 * 1024).unwrap(),
            ..Default::default()
        },
    )
    .unwrap();
    for (name, expected_alpha, tolerance) in [("picture.png", 123, 1), ("picture.jpg", 255, 4)] {
        let binding = AssetBinding::new(AssetRecord {
            id: AssetId::new(),
            locator: AssetLocator::ProjectRelative {
                path: name.to_owned().try_into().unwrap(),
            },
        });
        worker.submit(scope.capture(&binding)).unwrap();
        let mut outcomes = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(10);
        while outcomes.is_empty() {
            worker.drain(&mut outcomes, NonZeroUsize::MIN);
            assert!(Instant::now() < deadline, "{name} produced no preparation result");
            std::thread::sleep(Duration::from_millis(2));
        }
        let prepared = outcomes
            .pop()
            .unwrap()
            .result
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        let image = prepared.value();
        assert_eq!(image.descriptor().extent, extent);
        assert_eq!(image.descriptor().color_encoding, ColorEncoding::Srgb);
        assert_eq!(image.descriptor().alpha_mode, AlphaMode::Straight);
        let pixel = &image.pixels()[count / 2 * 4..][..4];
        assert_eq!(pixel[3], expected_alpha);
        for (actual, expected) in pixel.iter().zip([30, 100, 220]) {
            assert!(actual.abs_diff(expected) <= tolerance, "{name}: {pixel:?}");
        }
    }
}
