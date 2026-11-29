use super::{
    pixels::{Colorizer, Samples},
    *,
};

#[cfg(kinect_runtime)]
#[test]
#[ignore = "requires a Kinect v2 sensor and Windows Runtime 2.0"]
fn live_kinect_v2_supplies_all_four_streams() {
    use std::time::{Duration, Instant};
    let mut device = super::sdk::Sensor::open().expect("open the installed Kinect runtime");
    let mut waiting = vec![
        KinectMode::Rgb,
        KinectMode::Depth,
        KinectMode::Ir,
        KinectMode::UserMasks,
    ];
    let deadline = Instant::now() + Duration::from_secs(12);
    while !waiting.is_empty() && Instant::now() < deadline {
        waiting.retain(|&mode| {
            let Some(frame) = device.frame(mode).expect("acquire Kinect frame") else {
                return true;
            };
            let extent = mode.extent();
            let colors = Colorizer::new(KinectSettings {
                mode,
                ..Default::default()
            });
            assert_eq!(
                colors.rgba(frame).len(),
                (extent.width() * extent.height() * 4) as usize
            );
            false
        });
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(waiting.is_empty(), "Kinect provided no frames for {waiting:?}");
}

#[test]
fn depth_clips_invalid_and_out_of_range_samples_for_every_gradient() {
    let raw = Samples::Depth(vec![0, 499, 500, 2500, 4500, 4501, u16::MAX]);
    for (gradient, near, mid, far) in [
        (
            KinectGradient::BlackToWhite,
            [0, 0, 0, 255],
            [128, 128, 128, 255],
            [255; 4],
        ),
        (
            KinectGradient::WhiteToBlack,
            [255; 4],
            [127, 127, 127, 255],
            [0, 0, 0, 255],
        ),
        (
            KinectGradient::WhiteToTransparent,
            [255; 4],
            [255, 255, 255, 127],
            [255, 255, 255, 0],
        ),
        (
            KinectGradient::Rainbow,
            [0, 0, 255, 255],
            [0, 255, 0, 255],
            [255, 0, 0, 255],
        ),
        (KinectGradient::Heat, [0, 0, 0, 255], [255, 128, 0, 255], [255; 4]),
    ] {
        let colors = Colorizer::new(KinectSettings {
            mode: KinectMode::Depth,
            gradient,
            ..Default::default()
        });
        assert_eq!(
            colors.rgba(&raw),
            [[0; 4], [0; 4], near, mid, far, [0; 4], [0; 4]].concat()
        );
    }
}

#[test]
fn color_grading_preserves_neutral_rgb_and_clamps_adjustments() {
    let raw = Samples::Rgb(vec![20, 40, 60, 0, 255, 0, 0, 0]);
    let grade = |brightness, contrast, saturation| {
        Colorizer::new(KinectSettings {
            brightness,
            contrast,
            saturation,
            ..Default::default()
        })
        .rgba(&raw)
    };
    assert_eq!(grade(0, 100, 100), [20, 40, 60, 255, 255, 0, 0, 255]);
    assert_eq!(grade(0, 100, 0), [37, 37, 37, 255, 54, 54, 54, 255]);
    assert_eq!(grade(0, 0, 100), [128, 128, 128, 255, 128, 128, 128, 255]);
    assert_eq!(grade(100, 100, 100), [255; 8]);
    assert_eq!(grade(-100, 100, 100), [0, 0, 0, 255, 0, 0, 0, 255]);
}

#[test]
fn infrared_and_body_index_map_to_grayscale_and_transparent_background() {
    let ir = Colorizer::new(KinectSettings {
        mode: KinectMode::Ir,
        ..Default::default()
    });
    assert_eq!(
        ir.rgba(&Samples::Ir(vec![0, 32768, 65535])),
        [0, 0, 0, 255, 128, 128, 128, 255, 255, 255, 255, 255]
    );
    let indices = Samples::BodyIndex(vec![0, 1, 2, 3, 4, 5, 6, 255]);
    for mask in [KinectMask::White, KinectMask::Colored] {
        let colors = Colorizer::new(KinectSettings {
            mode: KinectMode::UserMasks,
            mask,
            ..Default::default()
        });
        let rgba = colors.rgba(&indices);
        assert_eq!(&rgba[24..], &[0; 8]);
        assert!(rgba[..24].chunks_exact(4).all(|p| p[3] == 255));
        match mask {
            KinectMask::White => assert_eq!(&rgba[..24], &[255; 24]),
            KinectMask::Colored => assert_eq!(
                rgba[..24]
                    .chunks_exact(4)
                    .collect::<std::collections::HashSet<_>>()
                    .len(),
                6
            ),
        }
    }
}
