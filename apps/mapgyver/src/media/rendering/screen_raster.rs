//! Screen quality policy over reusable, pixel-aligned native raster tiles.
use super::{ScreenEntry, plan::allocate};
use crate::{
    app::render_quality::Precision,
    screens::rendering::{CapturedScreen, LayerGroup},
};
use golden_video::plan::{
    BlendMode, BlitRegion, Layer, RasterTile, RenderOperation, RenderPass, RenderPlan, SampleFilter, UnitRect,
};
use golden_video::{Extent2D, PassId, TextureDescriptor, TextureId};
use std::collections::HashMap;

/// A raw Screen may reuse a rendered target only for exactly the same resolved texture layers.
#[derive(Default)]
pub(super) struct RawTargets(HashMap<(Extent2D, Vec<TextureLayer>), TextureId>);

#[derive(PartialEq, Eq, Hash)]
struct TextureLayer {
    source: TextureId,
    opacity: u32,
    crop: [u32; 4],
    mapping: [[u32; 4]; 3],
}

impl RawTargets {
    pub(super) fn resolve(&mut self, extent: Extent2D, layers: &[Layer], target: TextureId) -> TextureId {
        let key = layers
            .iter()
            .map(|layer| {
                if layer.opacity_envelope.is_some()
                    || layer.blend != BlendMode::Normal
                    || layer.filter != SampleFilter::Linear
                {
                    return None;
                }
                let mapping = layer.mapping.as_ref()?;
                if mapping.mesh().is_some() {
                    return None;
                }
                let crop = mapping.crop();
                Some(TextureLayer {
                    source: layer.source.texture()?,
                    opacity: layer.opacity.get().to_bits(),
                    crop: [crop.x, crop.y, crop.width, crop.height].map(f32::to_bits),
                    mapping: mapping.inverse_rows().map(|row| row.map(f32::to_bits)),
                })
            })
            .collect::<Option<Vec<_>>>();
        key.map_or(target, |key| *self.0.entry((extent, key)).or_insert(target))
    }
}

pub(super) struct Inputs<'a> {
    pub screen: &'a CapturedScreen,
    pub extent: Extent2D,
    pub tiles: &'a [RasterTile],
    pub groups: Vec<RasterGroup>,
    pub precision: Precision,
}

pub(super) fn append(
    plan: &mut RenderPlan,
    entry: &mut ScreenEntry,
    next: &mut u64,
    inputs: Inputs<'_>,
) -> Result<(), String> {
    let Inputs {
        screen,
        extent,
        tiles,
        groups,
        precision,
    } = inputs;
    while entry.smooth4.len() < tiles.len() {
        entry.smooth4.push([allocate(next)?, allocate(next)?, allocate(next)?]);
    }
    let mut regions = Vec::new();
    let mut mask_slot = 0;
    for (index, tile) in tiles.iter().enumerate() {
        let viewport = tile.viewport(extent);
        let [raster, half, resolved] = entry.smooth4[index];
        let raster_extent = tile.raster_extent(4).ok_or("4× Screen raster overflows")?;
        let layers = raster_layers(
            plan,
            entry,
            next,
            &mut mask_slot,
            groups.clone(),
            Raster {
                screen,
                extent,
                viewport,
                raster_extent,
                precision,
            },
        )?;
        push(
            plan,
            raster,
            precision.target(raster_extent),
            RenderOperation::Composite { layers },
        );
        push(
            plan,
            half,
            precision.target(tile.raster_extent(2).ok_or("2× Screen resolve overflows")?),
            RenderOperation::Sample {
                source: raster,
                filter: SampleFilter::Linear,
            },
        );
        // A 4:1 bilinear sample would omit twelve subpixels. Two 2:1 stages average all sixteen.
        let output = if tiles.len() == 1 { entry.target } else { resolved };
        push(
            plan,
            output,
            precision.target(tile.extent),
            RenderOperation::Sample {
                source: half,
                filter: SampleFilter::Linear,
            },
        );
        if tiles.len() > 1 {
            regions.push(BlitRegion {
                source: output,
                destination: viewport,
                source_rect: UnitRect::FULL,
                filter: SampleFilter::Nearest,
                visibility: None,
                placement: None,
            });
        }
    }
    if !regions.is_empty() {
        push(
            plan,
            entry.target,
            precision.target(extent),
            RenderOperation::Regions {
                regions,
                visibility: None,
            },
        );
    }
    #[cfg(all(windows, feature = "native-video"))]
    entry.masks.truncate(mask_slot);
    Ok(())
}

#[derive(Clone)]
pub(super) struct RasterGroup {
    layers: Vec<Layer>,
    masks_above: usize,
}

/// Render coverage in full source coordinates once per Surface, before crop/warp and raster tiling.
pub(super) fn prepare_surfaces(
    _plan: &mut RenderPlan,
    _entry: &mut ScreenEntry,
    _next: &mut u64,
    groups: Vec<LayerGroup>,
    _source_extents: &HashMap<TextureId, Extent2D>,
    _extent: Extent2D,
    _precision: Precision,
) -> Result<Vec<RasterGroup>, String> {
    #[cfg(all(windows, feature = "native-video"))]
    let mut slot = 0;
    let mut result = Vec::with_capacity(groups.len());
    for group in groups {
        let mut layers = Vec::with_capacity(group.layers.len());
        for surface in group.layers {
            #[allow(unused_mut)]
            let mut layer = surface.layer;
            if !surface.masks.is_empty() {
                #[cfg(not(all(windows, feature = "native-video")))]
                return Err("Surface masks require the native Screen renderer".into());
                #[cfg(all(windows, feature = "native-video"))]
                {
                    use golden_video::Opacity;
                    if _entry.surface_masks.len() == slot {
                        _entry.surface_masks.push(super::screen_masks::MaskPass::new(_next)?);
                    }
                    let pass = &mut _entry.surface_masks[slot];
                    slot += 1;
                    let (source, extent) = if let Some(texture) = layer.source.texture() {
                        (
                            texture,
                            *_source_extents
                                .get(&texture)
                                .ok_or("Surface source extent is missing")?,
                        )
                    } else {
                        push(
                            _plan,
                            pass.source,
                            _precision.target(_extent),
                            RenderOperation::Composite {
                                layers: vec![Layer {
                                    source: layer.source.clone(),
                                    opacity: Opacity::new(1.0).unwrap(),
                                    mapping: None,
                                    ..layer.clone()
                                }],
                            },
                        );
                        (pass.source, _extent)
                    };
                    let program = pass.program(&surface.masks, extent, UnitRect::FULL)?;
                    // Upscaled sources still need enough samples to resolve a mask contour.
                    let raster = Extent2D::new(
                        extent.width().max(_extent.width()),
                        extent.height().max(_extent.height()),
                    )
                    .unwrap();
                    push_mask(_plan, source, pass.target, _precision.target(raster), program);
                    layer.source = pass.target.into();
                }
            }
            layers.push(layer);
        }
        result.push(RasterGroup {
            layers,
            masks_above: group.masks_above,
        });
    }
    #[cfg(all(windows, feature = "native-video"))]
    _entry.surface_masks.truncate(slot);
    Ok(result)
}

pub(super) struct Raster<'a> {
    pub screen: &'a CapturedScreen,
    pub extent: Extent2D,
    pub viewport: UnitRect,
    pub raster_extent: Extent2D,
    pub precision: Precision,
}

pub(super) fn raster_layers(
    _plan: &mut RenderPlan,
    _entry: &mut ScreenEntry,
    _next: &mut u64,
    _mask_slot: &mut usize,
    groups: Vec<RasterGroup>,
    raster: Raster<'_>,
) -> Result<Vec<Layer>, String> {
    let viewport = raster.viewport;
    let mut result = Vec::new();
    for mut group in groups {
        if viewport != UnitRect::FULL {
            for layer in &mut group.layers {
                layer.mapping = layer
                    .mapping
                    .as_ref()
                    .map(|mapping| mapping.in_viewport(viewport))
                    .transpose()
                    .map_err(|error| error.to_string())?;
            }
        }
        if group.masks_above == 0 {
            result.extend(group.layers);
            continue;
        }
        #[cfg(not(all(windows, feature = "native-video")))]
        return Err("Screen masks require the native Screen renderer".into());
        #[cfg(all(windows, feature = "native-video"))]
        {
            use golden_video::Opacity;
            if _entry.masks.len() == *_mask_slot {
                _entry.masks.push(super::screen_masks::MaskPass::new(_next)?);
            }
            let pass = &mut _entry.masks[*_mask_slot];
            *_mask_slot += 1;
            let program = pass.program(raster.screen.masks_for(group.masks_above), raster.extent, viewport)?;
            push(
                _plan,
                pass.source,
                raster.precision.target(raster.raster_extent),
                RenderOperation::Composite { layers: group.layers },
            );
            push_mask(
                _plan,
                pass.source,
                pass.target,
                raster.precision.target(raster.raster_extent),
                program,
            );
            result.push(Layer {
                source: pass.target.into(),
                opacity: Opacity::new(1.0).unwrap(),
                opacity_envelope: None,
                blend: BlendMode::Normal,
                filter: SampleFilter::Nearest,
                mapping: None,
            });
        }
    }
    Ok(result)
}

#[cfg(all(windows, feature = "native-video"))]
fn push_mask(
    plan: &mut RenderPlan,
    source: TextureId,
    target: TextureId,
    descriptor: TextureDescriptor,
    program: golden_video::shader::FragmentProgram,
) {
    use golden_video::{plan::ShaderTexture, shader::TEXTURE_BINDINGS};
    let mut inputs = [None; TEXTURE_BINDINGS];
    inputs[0] = Some(ShaderTexture::Current(source));
    push(
        plan,
        target,
        descriptor,
        RenderOperation::Shader {
            program,
            inputs,
            clock: PassId::new(target.get()).unwrap(),
            show_position: None,
            index: 0,
        },
    );
}

fn push(plan: &mut RenderPlan, output: TextureId, descriptor: TextureDescriptor, operation: RenderOperation) {
    plan.passes.push(RenderPass {
        id: PassId::new(output.get()).unwrap(),
        output,
        descriptor,
        operation,
    });
}
