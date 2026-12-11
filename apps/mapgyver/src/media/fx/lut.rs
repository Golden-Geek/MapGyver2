//! Strict, bounded 3D .cube decode for the image preparation worker.
use golden_assets::PreparationFailure;
use golden_video::{AlphaMode, ColorEncoding, Extent2D, PixelFormat, TextureDescriptor, image::ImageData};
use std::io::{BufRead, Read};

const TEXEL_BYTES: usize = 16;
const MAX_LINE: u64 = 1024;
pub(in crate::media) const MAX_SOURCE_BYTES: u64 = 16 * 1024 * 1024;

pub(in crate::media) fn decode(mut reader: impl BufRead, budget: usize) -> Result<ImageData, PreparationFailure> {
    use PreparationFailure::{Decode, ResourcePressure};
    let mut line = Vec::with_capacity(MAX_LINE as usize + 1);
    let mut cube = None;
    let mut min = None;
    let mut max = None;
    loop {
        line.clear();
        let count = reader.by_ref().take(MAX_LINE + 1).read_until(b'\n', &mut line)?;
        if count == 0 {
            break;
        }
        if count as u64 > MAX_LINE {
            return Err(Decode);
        }
        let text = std::str::from_utf8(&line)
            .map_err(|_| Decode)?
            .trim_start_matches('\u{feff}');
        let mut words = text.split('#').next().unwrap_or("").split_ascii_whitespace();
        match words.next() {
            None | Some("TITLE") => {}
            Some("LUT_3D_SIZE") if cube.is_none() => {
                let size = words.next().and_then(|word| word.parse::<usize>().ok()).ok_or(Decode)?;
                if !(2..=65).contains(&size) || words.next().is_some() {
                    return Err(Decode);
                }
                cube = Some(Cube::new(size, budget).ok_or(ResourcePressure)?);
            }
            Some("DOMAIN_MIN") if min.is_none() => min = Some(triple(words.next(), words)?),
            Some("DOMAIN_MAX") if max.is_none() => max = Some(triple(words.next(), words)?),
            Some("LUT_3D_INPUT_RANGE") if min.is_none() && max.is_none() => {
                min = Some([scalar(words.next())?; 3]);
                max = Some([scalar(words.next())?; 3]);
                if words.next().is_some() {
                    return Err(Decode);
                }
            }
            first => {
                cube.as_mut().ok_or(Decode)?.append(triple(first, words)?)?;
            }
        }
    }
    cube.ok_or(Decode)?
        .finish(min.unwrap_or([0.0; 3]), max.unwrap_or([1.0; 3]))
}

fn scalar(value: Option<&str>) -> Result<f32, PreparationFailure> {
    value
        .and_then(|number| number.parse::<f32>().ok())
        .filter(|value| value.abs() <= 65504.0)
        .ok_or(PreparationFailure::Decode)
}

fn triple<'a>(first: Option<&'a str>, mut tail: impl Iterator<Item = &'a str>) -> Result<[f32; 3], PreparationFailure> {
    let rgb = [scalar(first)?, scalar(tail.next())?, scalar(tail.next())?];
    if tail.next().is_some() {
        return Err(PreparationFailure::Decode);
    }
    Ok(rgb)
}

struct Cube {
    n: usize,
    tiles_x: usize,
    width: usize,
    height: usize,
    entries: usize,
    bytes: Vec<u8>,
}

impl Cube {
    fn new(n: usize, budget: usize) -> Option<Self> {
        let tiles_x = n.min(8);
        let width = n * tiles_x;
        let height = 1 + n * n.div_ceil(tiles_x);
        let len = width * height * TEXEL_BYTES;
        // Charge the packed image and the reader/line workspace together.
        if len + 16 * 1024 > budget {
            return None;
        }
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(len).ok()?;
        bytes.resize(len, 0);
        Some(Self {
            n,
            tiles_x,
            width,
            height,
            entries: 0,
            bytes,
        })
    }

    fn texel(&mut self, x: usize, y: usize, rgb: [f32; 3]) {
        let start = (y * self.width + x) * TEXEL_BYTES;
        for (out, value) in self.bytes[start..start + TEXEL_BYTES]
            .chunks_exact_mut(4)
            .zip([rgb[0], rgb[1], rgb[2], 1.0])
        {
            out.copy_from_slice(&value.to_le_bytes());
        }
    }

    fn append(&mut self, rgb: [f32; 3]) -> Result<(), PreparationFailure> {
        if self.entries == self.n.pow(3) {
            return Err(PreparationFailure::Decode);
        }
        // .cube lists red fastest, then green, then blue. Each blue slice is one tile.
        let r = self.entries % self.n;
        let g = self.entries / self.n % self.n;
        let b = self.entries / (self.n * self.n);
        self.texel(
            (b % self.tiles_x) * self.n + r,
            1 + (b / self.tiles_x) * self.n + g,
            rgb,
        );
        self.entries += 1;
        Ok(())
    }

    fn finish(mut self, min: [f32; 3], max: [f32; 3]) -> Result<ImageData, PreparationFailure> {
        if self.entries != self.n.pow(3) || min.into_iter().zip(max).any(|(low, high)| high <= low) {
            return Err(PreparationFailure::Decode);
        }
        self.texel(0, 0, [self.n as f32, self.tiles_x as f32, 0.0]);
        self.texel(1, 0, min);
        self.texel(2, 0, max);
        ImageData::new(
            TextureDescriptor {
                extent: Extent2D::new(self.width as u32, self.height as u32).expect("bounded LUT atlas"),
                format: PixelFormat::Rgba32Float,
                color_encoding: ColorEncoding::Linear,
                // Every populated texel has alpha 1, but Golden shader inputs still
                // require the linear premultiplied texture contract.
                alpha_mode: AlphaMode::Premultiplied,
            },
            self.bytes,
        )
        .map_err(|_| PreparationFailure::Decode)
    }
}
