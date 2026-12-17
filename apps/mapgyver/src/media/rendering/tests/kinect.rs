use super::*;
use crate::media::{kinect::capture::Observation, resolution::ChannelAvailability};
use golden_video::{AlphaMode, ColorEncoding, PixelFormat, TextureDescriptor, image::ImageStream};

#[test]
fn kinect_plan_rejects_a_previous_stream_mode_and_admits_native_depth_extent() {
    let mut engine = engine();
    let source = create(&mut engine, MediaKind::KinectV2);
    let settings = KinectSettings {
        mode: KinectMode::Depth,
        ..Default::default()
    };
    edit(
        &mut engine,
        MediaEdit::ConfigureChannel {
            reference: source,
            source: ChannelSource::KinectV2 { settings },
        },
    );
    let capture = capture_channels(&engine, &[source], 16).unwrap();
    let stream = ImageStream::new(TextureDescriptor {
        extent: settings.mode.extent(),
        format: PixelFormat::Rgba8Unorm,
        alpha_mode: AlphaMode::Straight,
        color_encoding: ColorEncoding::Srgb,
    });
    let owner = renderer();
    let baseline = owner.source_observations();
    close(owner);
    for (mode, expected) in [
        (KinectMode::Rgb, ChannelAvailability::Unavailable),
        (KinectMode::Depth, ChannelAvailability::Ready),
    ] {
        let mut observations = baseline.clone();
        observations.kinect.insert(
            source,
            Observation {
                mode,
                stream: stream.clone(),
            },
        );
        let prepared = plan::build(
            &capture,
            plan::Targets {
                routes: &routes(source),
                screens: &[],
                preview: None,
            },
            plan::Previous {
                channels: &HashMap::new(),
                screens: &HashMap::new(),
                preview_images: &Default::default(),
            },
            &mut 0,
            config().plan_limits,
            plan::Sources {
                observations: &observations,
                colors: &Default::default(),
                pictures: None,
                #[cfg(particle_gpu)]
                particles: None,
                shaders: None,
                #[cfg(feature = "video-files")]
                videos: None,
                calibration: &mut Default::default(),
            },
        )
        .unwrap();
        let result = &prepared.channels[0];
        assert_eq!(result.resolution.availability, expected);
        assert_eq!(result.resolution.extent, Some(settings.mode.extent()));
        assert_eq!(result.source.is_some(), expected == ChannelAvailability::Ready);
    }
}
