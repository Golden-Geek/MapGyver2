use super::*;
use crate::media::{
    resolution::ChannelAvailability,
    webcam::{WebcamSettings, capture::Observation},
};
use golden_video::{
    AlphaMode, ColorEncoding, PixelFormat, TextureDescriptor,
    image::ImageStream,
    plan::{Point, RenderOperation},
};

#[test]
fn webcam_flip_changes_horizontal_sampling_without_replacing_the_capture_stream() {
    let mut engine = engine();
    let reference = create(&mut engine, MediaKind::Webcam);
    let settings = WebcamSettings {
        device: Some("test-camera".into()),
        ..Default::default()
    };
    let descriptor = TextureDescriptor {
        extent: Extent2D::new(4, 2).unwrap(),
        format: PixelFormat::Rgba8Unorm,
        alpha_mode: AlphaMode::Straight,
        color_encoding: ColorEncoding::Srgb,
    };
    let stream = ImageStream::new(descriptor);
    let owner = renderer();
    let mut observations = owner.source_observations();
    close(owner);
    observations.webcam.insert(
        reference,
        Observation {
            settings: std::sync::Arc::new(settings.clone()),
            stream: stream.clone(),
        },
    );
    let routes = routes(reference);
    let mut next = 0;
    let build = |engine: &AppEngine, previous: Option<&plan::Prepared>, next: &mut u64| {
        let empty = HashMap::new();
        plan::build(
            &capture_channels(engine, &[reference], 16).unwrap(),
            plan::Targets {
                routes: &routes,
                screens: &[],
                preview: None,
            },
            plan::Previous {
                channels: previous.map_or(&empty, |plan| &plan.entries),
                screens: &HashMap::new(),
                preview_images: &Default::default(),
            },
            next,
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
        .unwrap()
    };
    edit(
        &mut engine,
        MediaEdit::ConfigureChannel {
            reference,
            source: ChannelSource::Webcam {
                settings: settings.clone(),
            },
        },
    );
    let flipped = build(&engine, None, &mut next);
    let RenderOperation::Composite { layers } = &flipped.submission.plan.passes[0].operation else {
        panic!("flipped webcam must use a mapped layer")
    };
    let mapping = layers[0].mapping.as_ref().unwrap();
    assert_eq!(
        mapping.source_coordinate(Point { x: 0.125, y: 0.25 }),
        Some([0.875, 0.25])
    );
    assert_eq!(
        mapping.source_coordinate(Point { x: 0.875, y: 0.75 }),
        Some([0.125, 0.75])
    );

    edit(
        &mut engine,
        MediaEdit::ConfigureChannel {
            reference,
            source: ChannelSource::Webcam {
                settings: WebcamSettings {
                    flip: false,
                    ..settings
                },
            },
        },
    );
    let normal = build(&engine, Some(&flipped), &mut next);
    assert_eq!(normal.channels[0].resolution.availability, ChannelAvailability::Ready);
    let external = &normal.submission.plan.external_textures[0];
    assert_eq!(
        external.descriptor, descriptor,
        "leave the camera's transport format alone"
    );
    let working = normal.submission.plan.passes[0].descriptor;
    assert_eq!(working.format, PixelFormat::Rgba16Float);
    assert_eq!(working.color_encoding, ColorEncoding::Linear);
    assert_eq!(external.id, flipped.submission.plan.external_textures[0].id);
    assert!(
        matches!(&normal.submission.plan.passes[0].operation, RenderOperation::Sample { source, .. } if *source == external.id)
    );
}
