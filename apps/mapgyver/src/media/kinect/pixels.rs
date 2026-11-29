use super::{KinectGradient, KinectMask, KinectMode, KinectSettings};

pub(super) enum Samples {
    Rgb(Vec<u8>),
    Depth(Vec<u16>),
    Ir(Vec<u16>),
    BodyIndex(Vec<u8>),
}

impl Samples {
    #[cfg(kinect_runtime)]
    pub fn new(mode: KinectMode) -> Self {
        let extent = mode.extent();
        let count = (extent.width() * extent.height()) as usize;
        match mode {
            KinectMode::Rgb => Self::Rgb(vec![0; count * 4]),
            KinectMode::Depth => Self::Depth(vec![0; count]),
            KinectMode::Ir => Self::Ir(vec![0; count]),
            KinectMode::UserMasks => Self::BodyIndex(vec![0; count]),
        }
    }
}

pub(super) struct Colorizer {
    settings: KinectSettings,
    depth: Vec<[u8; 4]>,
}

impl Colorizer {
    pub fn new(settings: KinectSettings) -> Self {
        let depth = if settings.mode == KinectMode::Depth {
            (0..=settings.max_depth_mm)
                .map(|mm| {
                    if mm == 0 || mm < settings.min_depth_mm {
                        return [0; 4];
                    }
                    let t =
                        (mm - settings.min_depth_mm) as f32 / (settings.max_depth_mm - settings.min_depth_mm) as f32;
                    depth_color(settings.gradient, t)
                })
                .collect()
        } else {
            Vec::new()
        };
        Self { settings, depth }
    }

    pub fn rgba(&self, samples: &Samples) -> Vec<u8> {
        match samples {
            Samples::Rgb(raw) => {
                let mut rgba = raw.clone();
                let settings = self.settings;
                if (settings.brightness, settings.contrast, settings.saturation) == (0, 100, 100) {
                    for pixel in rgba.chunks_exact_mut(4) {
                        pixel[3] = 255;
                    }
                } else {
                    let saturation = settings.saturation as f32 / 100.0;
                    let contrast = settings.contrast as f32 / 100.0;
                    let offset = 127.5 * (1.0 - contrast) + 2.55 * settings.brightness as f32;
                    for pixel in rgba.chunks_exact_mut(4) {
                        let luma = 0.2126 * pixel[0] as f32 + 0.7152 * pixel[1] as f32 + 0.0722 * pixel[2] as f32;
                        for value in &mut pixel[..3] {
                            *value = ((luma + (*value as f32 - luma) * saturation) * contrast + offset).round() as u8;
                        }
                        pixel[3] = 255;
                    }
                }
                rgba
            }
            Samples::Depth(raw) => raw
                .iter()
                .flat_map(|&mm| self.depth.get(mm as usize).copied().unwrap_or([0; 4]))
                .collect(),
            Samples::Ir(raw) => raw
                .iter()
                .flat_map(|&sample| {
                    let gray = (sample >> 8) as u8;
                    [gray, gray, gray, 255]
                })
                .collect(),
            Samples::BodyIndex(raw) => raw
                .iter()
                .flat_map(|&index| match BODY_COLORS.get(index as usize) {
                    Some(_) if self.settings.mask == KinectMask::White => [255; 4],
                    Some(&color) => color,
                    None => [0; 4],
                })
                .collect(),
        }
    }
}

const BODY_COLORS: [[u8; 4]; 6] = [
    [255, 65, 65, 255],
    [64, 220, 96, 255],
    [64, 128, 255, 255],
    [255, 208, 48, 255],
    [208, 80, 255, 255],
    [32, 224, 224, 255],
];

fn depth_color(gradient: KinectGradient, t: f32) -> [u8; 4] {
    let intensity = (255.0 * t).round() as u8;
    match gradient {
        KinectGradient::BlackToWhite => [intensity, intensity, intensity, 255],
        KinectGradient::WhiteToBlack => [255 - intensity, 255 - intensity, 255 - intensity, 255],
        KinectGradient::WhiteToTransparent => [255, 255, 255, 255 - intensity],
        KinectGradient::Rainbow => ramp(
            t,
            &[[0, 0, 255], [0, 255, 255], [0, 255, 0], [255, 255, 0], [255, 0, 0]],
        ),
        KinectGradient::Heat => ramp(t, &[[0, 0, 0], [255, 0, 0], [255, 255, 0], [255, 255, 255]]),
    }
}

fn ramp(t: f32, colors: &[[u8; 3]]) -> [u8; 4] {
    let position = t * (colors.len() - 1) as f32;
    let index = (position as usize).min(colors.len() - 2);
    let blend = position - index as f32;
    let mut pixel = [255; 4];
    for (component, output) in pixel[..3].iter_mut().enumerate() {
        let start = colors[index][component] as f32;
        let end = colors[index + 1][component] as f32;
        *output = (start + blend * (end - start)).round() as u8;
    }
    pixel
}
