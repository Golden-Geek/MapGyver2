//! One atlas per rendered tick preserves same-frame identity across all recording tracks.
use super::{PreviewSource, resolve_texture};
use crate::{media::protocol::ChannelReference, screens::protocol::ScreenId};
use golden_video::{
    Extent2D, Opacity, OutputId, PassId, TextureDescriptor, TextureId,
    plan::{
        BlendMode, Layer, PlanOutput, Point, ProjectiveMapping, Quad, RenderOperation, RenderPass, SampleFilter,
        UnitRect,
    },
};
use std::{collections::HashMap, ops::Range, sync::Arc};

pub(super) const TARGET: u64 = super::transparency::LAST_RESERVED_TEXTURE + 1;

#[derive(Clone)]
pub(crate) struct RecordingAtlas {
    pub(crate) sources: Arc<[PreviewSource]>,
    tile: Extent2D,
    pub(crate) extent: Extent2D,
    columns: usize,
    rows: usize,
}

/// One contiguous track in an owned readback. A vertical atlas can share the
/// original allocation across all tracks and their encoder queues.
#[derive(Clone)]
pub(crate) struct RecordingPixels {
    pixels: Arc<Vec<u8>>,
    range: Range<usize>,
}

impl From<Vec<u8>> for RecordingPixels {
    fn from(pixels: Vec<u8>) -> Self {
        let range = 0..pixels.len();
        Self {
            pixels: Arc::new(pixels),
            range,
        }
    }
}

impl AsRef<[u8]> for RecordingPixels {
    fn as_ref(&self) -> &[u8] {
        &self.pixels[self.range.clone()]
    }
}

impl RecordingAtlas {
    pub(crate) fn new(tile: Extent2D, sources: Arc<[PreviewSource]>) -> Result<Self, String> {
        let count = sources.len();
        let (columns, rows, width, height) = (1..=count)
            .filter_map(|columns| {
                let rows = count.div_ceil(columns);
                let width = tile.width() * columns as u32;
                let height = tile.height() * rows as u32;
                (width <= 8192 && height <= 8192).then_some((columns, rows, width, height))
            })
            .min_by_key(|&(columns, _, width, height)| (width * height, columns != 1, width.max(height)))
            .ok_or("The selected video tracks cannot fit within the recorder's GPU texture limits")?;
        let extent = Extent2D::new(width, height).map_err(|error| error.to_string())?;
        Ok(Self {
            sources,
            tile,
            extent,
            columns,
            rows,
        })
    }

    pub(crate) fn append(
        &self,
        plan: &mut golden_video::plan::RenderPlan,
        output: OutputId,
        descriptor: TextureDescriptor,
        channels: &HashMap<ChannelReference, TextureId>,
        screens: &HashMap<ScreenId, TextureId>,
    ) -> Result<(), String> {
        let mut layers = Vec::new();
        let empty = HashMap::new();
        for (index, &source) in self.sources.iter().enumerate() {
            let Some(source) = resolve_texture(source, channels, screens, &empty) else {
                continue;
            };
            let column = index % self.columns;
            let row = index / self.columns;
            let point = |x: usize, y: usize| Point {
                x: x as f32 / self.columns as f32,
                y: y as f32 / self.rows as f32,
            };
            let quad = Quad {
                corners: [
                    point(column, row),
                    point(column + 1, row),
                    point(column + 1, row + 1),
                    point(column, row + 1),
                ],
            };
            // A native-size tile is a pixel copy. Linear filtering here can
            // mix neighbours when the atlas offset rounds a UV between texels.
            let native_size = plan
                .passes
                .iter()
                .any(|pass| pass.output == source && pass.descriptor.extent == self.tile);
            layers.push(Layer {
                source: source.into(),
                opacity: Opacity::OPAQUE,
                opacity_envelope: None,
                blend: BlendMode::Normal,
                filter: if native_size {
                    SampleFilter::Nearest
                } else {
                    SampleFilter::Linear
                },
                mapping: Some(ProjectiveMapping::new(UnitRect::FULL, quad).map_err(|error| error.to_string())?),
            });
        }
        let texture = TextureId::new(TARGET).unwrap();
        plan.passes.push(RenderPass {
            id: PassId::new(texture.get()).unwrap(),
            output: texture,
            descriptor,
            operation: RenderOperation::Composite { layers },
        });
        plan.outputs.push(PlanOutput {
            id: output,
            source: texture,
        });
        Ok(())
    }

    pub(crate) fn unpack(&self, pixels: Vec<u8>) -> Result<Vec<RecordingPixels>, String> {
        let width = self.tile.width() as usize * 4;
        let height = self.tile.height() as usize;
        let stride = width * self.columns;
        if pixels.len() != stride * height * self.rows {
            return Err("Recorder readback returned an unexpected pixel extent".into());
        }
        if self.columns == 1 {
            let pixels = Arc::new(pixels);
            return Ok((0..self.sources.len())
                .map(|slot| RecordingPixels {
                    pixels: pixels.clone(),
                    range: slot * width * height..(slot + 1) * width * height,
                })
                .collect());
        }
        let mut tracks = Vec::with_capacity(self.sources.len());
        for slot in 0..self.sources.len() {
            let offset = slot / self.columns * height * stride + slot % self.columns * width;
            let mut tile = Vec::with_capacity(width * height);
            for row in 0..height {
                let start = offset + row * stride;
                tile.extend_from_slice(&pixels[start..start + width]);
            }
            tracks.push(tile.into());
        }
        Ok(tracks)
    }
}
