//! Default accents for MapGyver's settings and organizational folders.
use golden_core::color::Color;

const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::new(r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0, 1.0)
}

pub(crate) const MEDIA: Color = rgb(103, 197, 145);
pub(crate) const MATRIX: Color = rgb(185, 165, 240);
pub(crate) const SCREEN: Color = rgb(119, 175, 233);
pub(crate) const AUTOMATION: Color = rgb(234, 174, 105);
pub(crate) const AUDIO: Color = rgb(88, 199, 196);
pub(crate) const ORGANIZATION: Color = rgb(147, 165, 187);
