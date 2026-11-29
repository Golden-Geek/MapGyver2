//! Authored Kinect v2 channel settings. The default sensor exposes four fixed-size streams.
use golden_video::Extent2D;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

macro_rules! choices {
    ($name:ident { $($variant:ident => $label:literal),+ }) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
        pub enum $name { $($variant),+ }

        impl $name {
            pub(crate) const LABELS: &[&str] = &[$($label),+];
            pub(crate) fn label(self) -> &'static str {
                match self { $(Self::$variant => $label),+ }
            }
            pub(crate) fn parse(label: &str) -> Result<Self, String> {
                match label {
                    $($label => Ok(Self::$variant),)+
                    _ => Err(format!("Unknown Kinect v2 {}: {label}", stringify!($name))),
                }
            }
        }
    }
}

choices!(KinectMode { Rgb => "RGB", Depth => "Depth", Ir => "IR", UserMasks => "User Masks" });
choices!(KinectGradient {
    BlackToWhite => "Black to White", WhiteToBlack => "White to Black",
    WhiteToTransparent => "White to Transparent", Rainbow => "Rainbow", Heat => "Heat"
});
choices!(KinectMask { Colored => "Colored", White => "White" });

impl KinectMode {
    pub(crate) fn extent(self) -> Extent2D {
        let (width, height) = match self {
            Self::Rgb => (1920, 1080),
            _ => (512, 424),
        };
        Extent2D::new(width, height).unwrap()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(default, deny_unknown_fields)]
pub struct KinectSettings {
    pub mode: KinectMode,
    pub brightness: i32,
    pub contrast: i32,
    pub saturation: i32,
    pub min_depth_mm: i32,
    pub max_depth_mm: i32,
    pub gradient: KinectGradient,
    pub mask: KinectMask,
}

impl Default for KinectSettings {
    fn default() -> Self {
        Self {
            mode: KinectMode::Rgb,
            brightness: 0,
            contrast: 100,
            saturation: 100,
            min_depth_mm: 500,
            max_depth_mm: 4500,
            gradient: KinectGradient::BlackToWhite,
            mask: KinectMask::Colored,
        }
    }
}

impl KinectSettings {
    pub(crate) fn validate(self) -> Result<(), String> {
        if self.min_depth_mm < 0 || self.min_depth_mm >= self.max_depth_mm || self.max_depth_mm > 8000 {
            return Err("Kinect depth requires 0 ≤ Min < Max ≤ 8000 mm".into());
        }
        if !(-100..=100).contains(&self.brightness)
            || !(0..=200).contains(&self.contrast)
            || !(0..=200).contains(&self.saturation)
        {
            return Err("Kinect brightness must be in -100..100%, contrast and saturation in 0..200%".into());
        }
        Ok(())
    }
}

/// The channel owns this binding so pixel changes leave the active render plan current.
#[derive(Default)]
pub(super) struct LiveSettings(std::sync::Mutex<KinectSettings>);

impl LiveSettings {
    pub fn set(&self, settings: KinectSettings) {
        *self.0.lock().unwrap() = settings;
    }

    #[cfg(kinect_runtime)]
    pub(super) fn get(&self) -> KinectSettings {
        *self.0.lock().unwrap()
    }
}

#[cfg(kinect_runtime)]
pub(super) mod capture;
#[cfg(any(kinect_runtime, test))]
mod pixels;
#[cfg(kinect_runtime)]
mod sdk;
#[cfg(test)]
mod tests;
