//! Preview-only checkerboard. Neither the backing nor its opaque composite is an authored output.
use golden_video::{
    Extent2D, LinearColor, Opacity, PassId, TextureDescriptor, TextureId,
    plan::{
        BlendMode, CanvasPattern, CanvasPrimitive, Layer, LayerSource, Pattern, RenderOperation, RenderPass,
        RenderPlan, SampleFilter, UnitRect,
    },
};

const CELLS: u32 = 24;
const SHADES: [u8; 2] = [46, 60];
const BACKDROP_SIZE: u32 = CELLS * 8;
const FIRST_TARGET: u64 = 6;
const ATLAS: u64 = FIRST_TARGET + 64;
#[cfg(browser_preview)]
pub(super) const BROWSER_TARGET_COUNT: usize = golden_core::transport::BrowserPreviews::SOURCE_LIMIT;
#[cfg(browser_preview)]
const FIRST_BROWSER_TARGET: u64 = ATLAS + 1;
#[cfg(browser_preview)]
pub(super) const LAST_RESERVED_TEXTURE: u64 = ATLAS + BROWSER_TARGET_COUNT as u64;
#[cfg(not(browser_preview))]
pub(super) const LAST_RESERVED_TEXTURE: u64 = ATLAS;

pub(super) fn source_extent(plan: &RenderPlan, source: TextureId) -> Option<Extent2D> {
    plan.passes
        .iter()
        .find(|pass| pass.output == source)
        .map(|pass| pass.descriptor.extent)
}

fn fit(extent: Extent2D, bounds: Extent2D) -> Extent2D {
    let (w, h) = (u64::from(extent.width()), u64::from(extent.height()));
    let (bw, bh) = (u64::from(bounds.width()), u64::from(bounds.height()));
    let (w, h) = if bw * h <= bh * w {
        (bw, (bw * h / w).max(1))
    } else {
        ((bh * w / h).max(1), bh)
    };
    Extent2D::new(w as u32, h as u32).unwrap()
}

fn grid(extent: Extent2D) -> [f32; 2] {
    let scale = CELLS as f32 / extent.width().max(extent.height()) as f32;
    [extent.width() as f32 * scale, extent.height() as f32 * scale]
}

fn layer(source: LayerSource, filter: SampleFilter) -> Layer {
    Layer {
        source,
        opacity: Opacity::OPAQUE,
        opacity_envelope: None,
        blend: BlendMode::Normal,
        filter,
        mapping: None,
    }
}

fn pattern(extent: Extent2D) -> Layer {
    let colors = SHADES.map(|shade| LinearColor::from_srgba8([shade, shade, shade, 255]));
    let checker = CanvasPrimitive::checkerboard(UnitRect::FULL, grid(extent), colors).unwrap();
    layer(
        LayerSource::Pattern(Pattern::Canvas(CanvasPattern::new(vec![checker]).unwrap())),
        SampleFilter::Nearest,
    )
}

fn append(plan: &mut RenderPlan, id: u64, descriptor: TextureDescriptor, layers: Vec<Layer>) -> TextureId {
    let output = TextureId::new(id).unwrap();
    plan.passes.push(RenderPass {
        id: PassId::new(output.get()).unwrap(),
        output,
        descriptor,
        operation: RenderOperation::Composite { layers },
    });
    output
}

pub(super) fn backdrop(
    plan: &mut RenderPlan,
    slot: usize,
    descriptor: TextureDescriptor,
    content: Extent2D,
) -> TextureId {
    // Keep an inexpensive backing separate from the native source image and its live placement.
    let extent = fit(content, Extent2D::new(BACKDROP_SIZE, BACKDROP_SIZE).unwrap());
    assert!(slot < (ATLAS - FIRST_TARGET) as usize);
    append(
        plan,
        FIRST_TARGET + slot as u64,
        TextureDescriptor { extent, ..descriptor },
        vec![pattern(extent)],
    )
}

#[cfg(browser_preview)]
pub(super) fn frame(
    plan: &mut RenderPlan,
    slot: usize,
    descriptor: TextureDescriptor,
    source: TextureId,
) -> Result<TextureId, String> {
    if slot >= BROWSER_TARGET_COUNT {
        return Err("browser transparency routes exceed admitted source count".into());
    }
    let content = source_extent(plan, source).unwrap_or(descriptor.extent);
    let extent = fit(content, descriptor.extent);
    #[cfg(not(portable_preview))]
    let checker = pattern(extent);
    #[cfg(portable_preview)]
    let checker = portable_pattern(plan, extent);
    // Composite before the opaque browser readback. Only this preview route samples the result.
    Ok(append(
        plan,
        FIRST_BROWSER_TARGET + slot as u64,
        TextureDescriptor { extent, ..descriptor },
        vec![checker, layer(source.into(), SampleFilter::Linear)],
    ))
}

#[cfg(portable_preview)]
fn portable_pattern(plan: &mut RenderPlan, extent: Extent2D) -> Layer {
    use golden_video::{
        AlphaMode, ColorEncoding, PixelFormat,
        image::{ImageData, ImageStream},
        plan::{ExternalSource, ExternalTexture, ProjectiveMapping, Quad},
    };
    use std::sync::OnceLock;

    // Portable composition samples ordinary textures. All checked browser routes share this
    // small immutable upload and crop it to the fitted image to keep the cells square.
    static CHECKER: OnceLock<ImageStream> = OnceLock::new();
    let id = TextureId::new(ATLAS).unwrap();
    if !plan.external_textures.iter().any(|texture| texture.id == id) {
        let stream = CHECKER.get_or_init(|| {
            let descriptor = TextureDescriptor {
                extent: Extent2D::new(BACKDROP_SIZE, BACKDROP_SIZE).unwrap(),
                format: PixelFormat::Rgba8Unorm,
                color_encoding: ColorEncoding::Srgb,
                alpha_mode: AlphaMode::Straight,
            };
            let mut pixels = Vec::with_capacity((BACKDROP_SIZE * BACKDROP_SIZE * 4) as usize);
            for y in 0..BACKDROP_SIZE {
                for x in 0..BACKDROP_SIZE {
                    let shade = SHADES[((x / 8 + y / 8) % 2) as usize];
                    pixels.extend_from_slice(&[shade, shade, shade, 255]);
                }
            }
            let stream = ImageStream::new(descriptor);
            stream
                .publish(Some(ImageData::new(descriptor, pixels).unwrap()))
                .unwrap();
            stream
        });
        plan.external_textures.push(ExternalTexture {
            id,
            descriptor: stream.descriptor(),
            source: Some(ExternalSource::Frames(stream.clone())),
        });
    }
    let [width, height] = grid(extent).map(|count| (count / CELLS as f32).min(1.0));
    let mut checker = layer(id.into(), SampleFilter::Nearest);
    checker.mapping = Some(
        ProjectiveMapping::new(
            UnitRect {
                width,
                height,
                ..UnitRect::FULL
            },
            Quad::default(),
        )
        .unwrap(),
    );
    checker
}
