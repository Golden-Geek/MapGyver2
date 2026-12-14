//! Resolution-matched text layout using the bundled Noto Sans Mono outlines.
mod effects;
mod migration;
#[cfg(test)]
#[path = "../../tests/text/rendering.rs"]
mod tests;
pub(crate) use effects::{
    CharacterOffsetEffect, ColorEffect, Effect, EffectsNode, GradientEffect, OpacityEffect, PositionEffect,
    RotationEffect,
};
pub(super) use effects::{capture, is_effect, is_fixed_gradient};
pub(super) use migration::migrate_effects;

use effects::{Action, Unit};
use fontdue::{Font, FontSettings, Metrics};
use glam::{Mat2, Vec2};
use golden_video::{
    AlphaMode, ColorEncoding, Extent2D, LinearColor, Opacity, PixelFormat, TextureDescriptor,
    image::ImageData,
    plan::{BlendMode, CanvasPattern, CanvasPrimitive, Layer, LayerSource, Pattern, SampleFilter, UnitRect},
};
use std::{
    collections::HashMap,
    sync::{Arc, OnceLock},
};

pub(super) const DEFAULT_CONTENT: &str = "MapGyver";
pub(super) const DEFAULT_SIZE: f64 = 20.0;
const MAX_LINES: usize = 16;
const MAX_LINE_BYTES: usize = 64;

pub(super) fn validate_content(text: &str) -> Result<(), String> {
    for (index, line) in text.lines().enumerate() {
        if index >= MAX_LINES || line.len() > MAX_LINE_BYTES || !line.bytes().all(|byte| (b' '..=b'~').contains(&byte))
        {
            return Err(format!(
                "Text supports {MAX_LINES} lines of up to {MAX_LINE_BYTES} printable ASCII characters each"
            ));
        }
    }
    Ok(())
}

pub(super) fn validate(text: &str, size: f64, [r, g, b, a]: [f32; 4]) -> Result<(), String> {
    validate_content(text)?;
    if !(1.0..=100.0).contains(&size) {
        return Err("Text Size must be between 1 and 100 percent".into());
    }
    LinearColor::from_straight(r, g, b, a).map_err(|error| error.to_string())?;
    Ok(())
}

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Placement {
    pub anchor: [f32; 2],
    pub offset: [f32; 2],
}

impl Default for Placement {
    fn default() -> Self {
        Self {
            anchor: [0.5; 2],
            offset: [0.0; 2],
        }
    }
}

#[derive(Clone, Default, PartialEq)]
pub(super) struct Settings {
    pub placement: Placement,
    pub effects: Arc<[Effect]>,
}

/// The plan can be rebuilt for unrelated sources while reusing unchanged Text pixels.
#[derive(Clone)]
pub(super) struct Prepared {
    source: super::protocol::ChannelSource,
    settings: Settings,
    extent: Extent2D,
    pub layer: Option<Layer>,
    glyphs: GlyphCache,
}

impl Prepared {
    pub fn matches(&self, source: &super::protocol::ChannelSource, settings: &Settings, extent: Extent2D) -> bool {
        &self.source == source && &self.settings == settings && self.extent == extent
    }

    pub fn new(
        source: &super::protocol::ChannelSource,
        settings: Settings,
        extent: Extent2D,
        previous: Option<&Self>,
    ) -> Result<Self, String> {
        let super::protocol::ChannelSource::Text { text, size, rgba } = source else {
            unreachable!("only Text sources have text preparation")
        };
        let (layer, glyphs) = layer(text, *size, *rgba, &settings, extent, previous.map(|text| &text.glyphs))?;
        Ok(Self {
            layer,
            glyphs,
            source: source.clone(),
            settings,
            extent,
        })
    }
}

#[derive(Clone, Default)]
struct GlyphCache {
    scale: f32,
    glyphs: HashMap<u8, Arc<Glyph>>,
}

#[derive(Clone, Copy)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

impl Rect {
    fn intersect(self, other: Self) -> Self {
        Self {
            left: self.left.max(other.left),
            top: self.top.max(other.top),
            right: self.right.min(other.right),
            bottom: self.bottom.min(other.bottom),
        }
    }

    fn union(self, other: Self) -> Self {
        Self {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }

    fn is_empty(self) -> bool {
        self.left >= self.right || self.top >= self.bottom
    }
}

struct Glyph {
    metrics: Metrics,
    coverage: Vec<u8>,
}

impl Glyph {
    fn cover(&self, x: i32, y: i32) -> f32 {
        let width = self.metrics.width as i32;
        let height = self.metrics.height as i32;
        if x < 0 || y < 0 || x >= width || y >= height {
            return 0.0;
        }
        f32::from(self.coverage[y as usize * self.metrics.width + x as usize]) / 255.0
    }

    fn sample(&self, source: Vec2) -> f32 {
        let floor = source.floor();
        let [dx, dy] = (source - floor).to_array();
        let [x, y] = floor.as_ivec2().to_array();
        if dx == 0.0 && dy == 0.0 {
            return self.cover(x, y);
        }
        let top = self.cover(x, y) * (1.0 - dx) + self.cover(x + 1, y) * dx;
        let bottom = self.cover(x, y + 1) * (1.0 - dx) + self.cover(x + 1, y + 1) * dx;
        top * (1.0 - dy) + bottom * dy
    }
}

struct Draw {
    byte: u8,
    origin: Vec2,
    inverse_rotation: Mat2,
    bounds: Rect,
    color: [f32; 3],
    opacity: f32,
}

#[derive(Clone, Copy)]
struct UnitPosition {
    index: usize,
    count: usize,
}

impl UnitPosition {
    fn influence(self, effect: &Effect) -> Option<(f32, f64)> {
        let count = self.count as f64;
        let position = (self.index as f64 + 0.5) / count;
        if !(effect.start..effect.end).contains(&position) {
            return None;
        }
        let fade_width = (effect.end - effect.start) * effect.fade * 0.5;
        let weight = if fade_width > 0.0 {
            let distance = (position - effect.start).min(effect.end - position);
            (distance / fade_width).clamp(0.0, 1.0) as f32
        } else {
            1.0
        };
        let first = (effect.start * count - 0.5).ceil();
        let last = (effect.end * count - 0.5).ceil() - 1.0;
        let progress = if last > first {
            ((self.index as f64 - first) / (last - first)).clamp(0.0, 1.0)
        } else {
            0.5
        };
        Some((weight, progress))
    }
}

struct Appearance {
    color: [f32; 4],
    opacity: f32,
    shift: i32,
    offset: Vec2,
    character_angle: f32,
    word_angle: f32,
}

impl Appearance {
    fn for_glyph(color: [f32; 4], effects: &[Effect], character: UnitPosition, word: UnitPosition) -> Self {
        let mut appearance = Self {
            color,
            opacity: 1.0,
            shift: 0,
            offset: Vec2::ZERO,
            character_angle: 0.0,
            word_angle: 0.0,
        };
        for effect in effects {
            let position = match effect.unit {
                Unit::Character => character,
                Unit::Word => word,
            };
            let Some((weight, progress)) = position.influence(effect) else {
                continue;
            };
            match &effect.action {
                Action::Color(color) => appearance.blend_color(*color, weight),
                Action::Gradient(gradient) => {
                    if let Some(color) = gradient.sample(progress) {
                        appearance.blend_color(effects::rgba(color), weight);
                    }
                }
                Action::CharacterOffset(shift) => {
                    appearance.shift = appearance.shift.saturating_add((*shift as f32 * weight).round() as i32);
                }
                Action::Opacity(opacity) => appearance.opacity *= 1.0 + (opacity - 1.0) * weight,
                Action::Position(offset) => appearance.offset += Vec2::from_array(*offset) * weight,
                Action::Rotation(angle) => match effect.unit {
                    Unit::Character => appearance.character_angle += angle * weight,
                    Unit::Word => appearance.word_angle += angle * weight,
                },
            }
        }
        appearance
    }

    fn blend_color(&mut self, color: [f32; 4], weight: f32) {
        for (current, target) in self.color.iter_mut().zip(color) {
            *current += (target - *current) * weight;
        }
    }
}

fn shift(byte: u8, amount: i32) -> u8 {
    let (first, count) = match byte {
        b'A'..=b'Z' => (b'A', 26),
        b'a'..=b'z' => (b'a', 26),
        b'0'..=b'9' => (b'0', 10),
        _ => return byte,
    };
    first + (i32::from(byte - first) + amount.rem_euclid(count)).rem_euclid(count) as u8
}

fn srgb_byte(linear: f32) -> u8 {
    let value = if linear <= 0.003_130_8 {
        linear * 12.92
    } else {
        1.055 * linear.powf(1.0 / 2.4) - 0.055
    };
    (value * 255.0).round() as u8
}

fn from_srgb_byte(encoded: u8) -> f32 {
    let value = f32::from(encoded) / 255.0;
    if value <= 0.040_45 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

fn composite(pixel: &mut [u8], color: [f32; 3], rgb: [u8; 3], alpha: f32) {
    let behind = f32::from(pixel[3]) / 255.0 * (1.0 - alpha);
    let combined = alpha + behind;
    if behind == 0.0 {
        pixel[..3].copy_from_slice(&rgb);
    } else if pixel[..3] != rgb {
        for (destination, new) in pixel[..3].iter_mut().zip(color) {
            *destination = srgb_byte((new * alpha + from_srgb_byte(*destination) * behind) / combined);
        }
    }
    pixel[3] = (combined * 255.0).round() as u8;
}

fn layer(
    text: &str,
    size: f64,
    [red, green, blue, alpha]: [f32; 4],
    settings: &Settings,
    canvas: Extent2D,
    previous: Option<&GlyphCache>,
) -> Result<(Option<Layer>, GlyphCache), String> {
    if alpha == 0.0 || text.trim().is_empty() {
        return Ok((None, GlyphCache::default()));
    }
    let color = [red, green, blue, 1.0];
    static FONT: OnceLock<Result<Font, &'static str>> = OnceLock::new();
    let font = FONT
        .get_or_init(|| {
            // Flatten the font outlines for the renderer's largest canvas, even when the
            // current glyphs are small. Raster coverage is still evaluated at the actual size.
            Font::from_bytes(
                include_bytes!("../../assets/fonts/NotoSansMono-Regular.ttf").as_slice(),
                FontSettings {
                    scale: 8192.0,
                    load_substitutions: false,
                    ..Default::default()
                },
            )
        })
        .as_ref()
        .map_err(|error| (*error).to_owned())?;
    let [width, height] = [canvas.width() as f32, canvas.height() as f32];
    let metrics = font
        .horizontal_line_metrics(1.0)
        .ok_or("Text font has no horizontal metrics")?;
    let advance = font.metrics('M', 1.0).advance_width;
    let lines: Vec<_> = text.lines().collect();
    let longest = lines.iter().map(|line| line.len()).max().unwrap_or(1) as f32;
    let line_count = lines.len() as f32;
    let scale = ((size as f32 / 100.0) * height / metrics.new_line_size)
        .min(0.9 * height / (line_count * metrics.new_line_size))
        .min(0.9 * width / (longest * advance));
    let previous = previous.filter(|previous| previous.scale == scale);
    let line_height = metrics.new_line_size * scale;
    let cell_width = advance * scale;
    let Placement {
        anchor: [horizontal, vertical],
        offset: [position_x, position_y],
    } = settings.placement;
    let top = (height - line_count * line_height) * vertical;
    let baseline_offset = (metrics.ascent + metrics.line_gap * 0.5) * scale;
    let canvas_bounds = Rect {
        left: 0,
        top: 0,
        right: width as i32,
        bottom: height as i32,
    };
    let word_total = Unit::Word.count(text);
    let character_total = Unit::Character.count(text);

    let mut glyphs = HashMap::new();
    let mut draws = Vec::new();
    let mut bounds: Option<Rect> = None;
    let mut character_index = 0;
    let mut word_index = 0;
    for (line_index, line) in lines.into_iter().enumerate() {
        let row_top = top + line_index as f32 * line_height;
        let row_left = (width - line.len() as f32 * cell_width) * horizontal;
        let mut column = 0;
        for word in line.split(' ') {
            if !word.is_empty() {
                let center_y = row_top + line_height * 0.5;
                let word_center = Vec2::new(
                    row_left + (column as f32 + word.len() as f32 * 0.5) * cell_width,
                    center_y,
                );
                for (index, byte) in word.bytes().enumerate() {
                    let appearance = Appearance::for_glyph(
                        color,
                        &settings.effects,
                        UnitPosition {
                            index: character_index,
                            count: character_total,
                        },
                        UnitPosition {
                            index: word_index,
                            count: word_total,
                        },
                    );
                    character_index += 1;
                    let [r, g, b, alpha] = appearance.color;
                    let opacity = appearance.opacity * alpha;
                    if opacity == 0.0 {
                        continue;
                    }
                    let byte = shift(byte, appearance.shift);
                    let glyph = glyphs.entry(byte).or_insert_with(|| {
                        previous
                            .and_then(|cache| cache.glyphs.get(&byte))
                            .cloned()
                            .unwrap_or_else(|| {
                                let (metrics, coverage) = font.rasterize(char::from(byte), scale);
                                Arc::new(Glyph { metrics, coverage })
                            })
                    });
                    if glyph.coverage.is_empty() {
                        continue;
                    }
                    let pen_x = row_left + (column + index) as f32 * cell_width;
                    let origin = Vec2::new(
                        pen_x.round() + glyph.metrics.xmin as f32,
                        (row_top + baseline_offset).round() - (glyph.metrics.ymin + glyph.metrics.height as i32) as f32,
                    );
                    let size = Vec2::new(glyph.metrics.width as f32, glyph.metrics.height as f32);
                    let character_center = Vec2::new(pen_x + cell_width * 0.5, center_y);
                    let total_angle = (appearance.word_angle + appearance.character_angle) % 360.0;
                    let rotation = Mat2::from_angle(total_angle.to_radians());
                    let mut transformed = origin + Vec2::new(position_x, position_y) + appearance.offset;
                    if total_angle != 0.0 {
                        transformed += rotation * (origin - character_center) - (origin - character_center);
                    }
                    if appearance.word_angle % 360.0 != 0.0 {
                        let relative_center = character_center - word_center;
                        transformed += Mat2::from_angle((appearance.word_angle % 360.0).to_radians()) * relative_center
                            - relative_center;
                    }
                    let center = transformed + rotation * (size * 0.5);
                    let radius = (rotation.x_axis.abs() * size.x + rotation.y_axis.abs() * size.y) * 0.5;
                    let [left, top] = (center - radius).floor().as_ivec2().to_array();
                    let [right, bottom] = (center + radius).ceil().as_ivec2().to_array();
                    let visible = Rect {
                        left,
                        top,
                        right,
                        bottom,
                    }
                    .intersect(canvas_bounds);
                    if !visible.is_empty() {
                        bounds = Some(bounds.map_or(visible, |previous| previous.union(visible)));
                        draws.push(Draw {
                            byte,
                            origin: transformed,
                            inverse_rotation: rotation.transpose(),
                            bounds: visible,
                            color: [r, g, b],
                            opacity,
                        });
                    }
                }
                word_index += 1;
            }
            column += word.len() + 1;
        }
    }
    let Some(bounds) = bounds else {
        return Ok((None, GlyphCache { scale, glyphs }));
    };
    let image_extent = Extent2D::new((bounds.right - bounds.left) as u32, (bounds.bottom - bounds.top) as u32)
        .map_err(|error| error.to_string())?;
    let stride = image_extent.width() as usize * 4;
    let byte_count = stride * image_extent.height() as usize;
    let mut pixels = Vec::new();
    pixels
        .try_reserve_exact(byte_count)
        .map_err(|_| "Text image allocation failed")?;
    pixels.resize(byte_count, 0u8);
    for draw in draws {
        let glyph = &glyphs[&draw.byte];
        let rgb = draw.color.map(srgb_byte);
        let direct_origin = (draw.inverse_rotation == Mat2::IDENTITY && draw.origin == draw.origin.floor())
            .then(|| draw.origin.as_ivec2());
        for y in draw.bounds.top..draw.bounds.bottom {
            let row = (y - bounds.top) as usize * stride;
            for x in draw.bounds.left..draw.bounds.right {
                let coverage = if let Some(origin) = direct_origin {
                    glyph.cover(x - origin.x, y - origin.y)
                } else {
                    let center = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                    let source = draw.inverse_rotation * (center - draw.origin) - Vec2::splat(0.5);
                    glyph.sample(source)
                };
                let alpha = coverage * draw.opacity;
                if alpha > 0.0 {
                    let offset = row + (x - bounds.left) as usize * 4;
                    composite(&mut pixels[offset..offset + 4], draw.color, rgb, alpha);
                }
            }
        }
    }
    let image = ImageData::new(
        TextureDescriptor {
            extent: image_extent,
            format: PixelFormat::Rgba8Unorm,
            color_encoding: ColorEncoding::Srgb,
            alpha_mode: AlphaMode::Straight,
        },
        pixels,
    )
    .map_err(|error| error.to_string())?;
    let x = bounds.left as f32 / width;
    let y = bounds.top as f32 / height;
    let region = UnitRect {
        x,
        y,
        width: bounds.right as f32 / width - x,
        height: bounds.bottom as f32 / height - y,
    };
    let primitive =
        CanvasPrimitive::image_region(region, UnitRect::FULL, Opacity::OPAQUE).ok_or("Invalid Text placement")?;
    let pattern = CanvasPattern::with_image(vec![primitive], Arc::new(image)).ok_or("Invalid Text canvas")?;
    let layer = Layer {
        source: LayerSource::Pattern(Pattern::Canvas(pattern)),
        opacity: Opacity::new(alpha).map_err(|error| error.to_string())?,
        opacity_envelope: None,
        blend: BlendMode::Normal,
        filter: SampleFilter::Linear,
        mapping: None,
    };
    Ok((Some(layer), GlyphCache { scale, glyphs }))
}
