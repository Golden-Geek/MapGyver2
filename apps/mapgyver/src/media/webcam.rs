//! Authored webcam settings and a read-only snapshot of host camera capabilities.
use super::protocol::{ChannelReference, ChannelSource, MediaEditResult};
use crate::app::AppEngine;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use ts_rs::TS;

#[cfg(webcam_runtime)]
pub(super) mod capture;
#[cfg(webcam_runtime)]
mod windows;

#[derive(Clone, Debug, PartialEq, Eq, Hash, Deserialize, Serialize, TS)]
#[serde(default)]
pub struct WebcamSettings {
    pub device: Option<String>,
    pub mode: Option<WebcamMode>,
    pub controls: BTreeMap<WebcamControl, WebcamControlValue>,
    pub flip: bool,
}

impl Default for WebcamSettings {
    fn default() -> Self {
        Self {
            device: None,
            mode: None,
            controls: BTreeMap::new(),
            flip: true,
        }
    }
}

impl WebcamSettings {
    #[cfg(webcam_runtime)]
    pub(crate) fn same_capture(&self, other: &Self) -> bool {
        self.device == other.device && self.mode == other.mode && self.controls == other.controls
    }

    pub(super) fn parse(value: &str) -> Result<Self, String> {
        if value.is_empty() {
            return Ok(Self::default());
        }
        let settings: Self =
            serde_json::from_str(value).map_err(|error| format!("Invalid Webcam settings: {error}"))?;
        settings.validate()?;
        Ok(settings)
    }

    pub(super) fn validate(&self) -> Result<(), String> {
        if let Some(device) = &self.device {
            if device.trim().is_empty() || device.len() > 4096 || device.contains('\0') {
                return Err("Invalid Webcam device identifier".into());
            }
        } else if self.mode.is_some() || !self.controls.is_empty() {
            return Err("Select a Webcam device before setting its mode or controls".into());
        }
        if self.mode.as_ref().is_some_and(|mode| !mode.is_valid()) {
            return Err("Invalid Webcam capture mode".into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Deserialize, Serialize, TS)]
pub struct WebcamMode {
    pub width: u32,
    pub height: u32,
    pub fps_numerator: u32,
    pub fps_denominator: u32,
    pub format: String,
}

impl WebcamMode {
    pub(super) fn key(&self) -> String {
        format!(
            "{}:{}:{}:{}:{}",
            self.width, self.height, self.fps_numerator, self.fps_denominator, self.format
        )
    }

    pub(super) fn from_key(key: &str) -> Option<Self> {
        let mut parts = key.splitn(5, ':');
        let mode = Self {
            width: parts.next()?.parse().ok()?,
            height: parts.next()?.parse().ok()?,
            fps_numerator: parts.next()?.parse().ok()?,
            fps_denominator: parts.next()?.parse().ok()?,
            format: parts.next()?.into(),
        };
        mode.is_valid().then_some(mode)
    }

    #[cfg(webcam_runtime)]
    pub(super) fn label(&self) -> String {
        format!(
            "{} × {} · {:.2} fps · {}",
            self.width,
            self.height,
            f64::from(self.fps_numerator) / f64::from(self.fps_denominator),
            self.format
        )
    }

    fn is_valid(&self) -> bool {
        (1..=super::resolution::MAX_CHANNEL_DIMENSION).contains(&self.width)
            && (1..=super::resolution::MAX_CHANNEL_DIMENSION).contains(&self.height)
            && self.fps_numerator > 0
            && self.fps_denominator > 0
            && !self.format.is_empty()
            && self.format.len() <= 64
            && !self.format.contains('\0')
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize, Serialize, TS)]
pub enum WebcamControl {
    Brightness,
    Contrast,
    Hue,
    Saturation,
    Sharpness,
    Gamma,
    WhiteBalance,
    BacklightCompensation,
    Gain,
    Exposure,
    Focus,
    Zoom,
    Pan,
    Tilt,
    Roll,
    Iris,
}

impl WebcamControl {
    pub(super) const fn label(self) -> &'static str {
        match self {
            Self::Brightness => "Brightness",
            Self::Contrast => "Contrast",
            Self::Hue => "Hue",
            Self::Saturation => "Saturation",
            Self::Sharpness => "Sharpness",
            Self::Gamma => "Gamma",
            Self::WhiteBalance => "White Balance",
            Self::BacklightCompensation => "Backlight Compensation",
            Self::Gain => "Gain",
            Self::Exposure => "Exposure",
            Self::Focus => "Focus",
            Self::Zoom => "Zoom",
            Self::Pan => "Pan",
            Self::Tilt => "Tilt",
            Self::Roll => "Roll",
            Self::Iris => "Iris",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize, Serialize, TS)]
#[serde(tag = "kind")]
pub enum WebcamControlValue {
    Auto,
    Manual { value: i32 },
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct WebcamControlInfo {
    pub control: WebcamControl,
    pub label: String,
    pub minimum: i32,
    pub maximum: i32,
    pub step: u32,
    pub current: WebcamControlValue,
    pub value: i32,
    pub supports_auto: bool,
    pub supports_manual: bool,
}

#[cfg(webcam_runtime)]
impl WebcamControlInfo {
    pub(super) fn normalize_manual(&self, value: i32) -> i32 {
        let min = i64::from(self.minimum);
        let step = i64::from(self.step.max(1));
        let max_steps = (i64::from(self.maximum) - min) / step;
        let steps = ((i64::from(value) - min + step / 2) / step).clamp(0, max_steps);
        (min + steps * step) as i32
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct WebcamDevice {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, TS)]
pub struct WebcamCatalog {
    pub supported: bool,
    pub loading: bool,
    pub devices: Vec<WebcamDevice>,
    pub modes: Vec<WebcamMode>,
    pub controls: Vec<WebcamControlInfo>,
    pub active_mode: Option<WebcamMode>,
    pub message: Option<String>,
}

pub(super) fn inspect(
    engine: &AppEngine,
    reference: ChannelReference,
    refresh: bool,
) -> Result<MediaEditResult, String> {
    let channel = super::queries::inspect_channel(engine, reference)?.ok_or("Webcam channel is unavailable")?;
    let ChannelSource::Webcam { settings } = channel.definition.source else {
        return Err("Expected a Webcam channel".into());
    };
    #[cfg(webcam_runtime)]
    let catalog = capture::catalog(&settings, refresh);
    #[cfg(not(webcam_runtime))]
    let catalog = {
        let _ = (settings, refresh);
        WebcamCatalog {
            message: Some("Webcam capture requires MapGyver's Windows native video runtime.".into()),
            ..Default::default()
        }
    };
    Ok(MediaEditResult::WebcamCatalog { catalog })
}
