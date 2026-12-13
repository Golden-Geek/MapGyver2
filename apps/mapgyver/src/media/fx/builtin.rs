//! Built-in effects are authored independently of the GPU programs that implement them.
use crate::app::{AppEngine, AppNode};
use crate::media::channel_node::texture_targets;
use golden_core::{
    edit::NodeTree,
    node,
    node::{
        DeclId, Folder, Node, NodeUserPermissions, NodeUuid, ParameterHandle, ParameterValidationContext,
        UserCreatableItem,
        curve::{CurveNode, CurveRangeConstraint},
    },
    parameter::{
        Color, Enum, File, NodeReference, ParamValue, Parameter, ParameterChangeCheck, ParameterConstraintPolicy,
        RangeConstraint, ReferenceTargetKind, Vec2, Vec3,
    },
    process_ctx::ProcessCtx,
};
use golden_io::RevisionSource;

mod migration;
#[cfg(native_d3d11)]
mod render;
#[cfg(native_d3d11)]
pub(super) use render::{Settings, capture};

pub(super) const ITEM_KIND: &str = "mapgyver.media.fx.builtin";
const BLOOM_QUALITIES: &[&str] = &["Low", "Medium", "High"];
const BLUR_TYPES: &[&str] = &["Standard", "Directional", "Radial"];
const FLOW_TYPES: &[&str] = &["Motion Map", "Warp"];
const LUT_SPACES: &[&str] = &["sRGB", "Linear"];
const MAP_TYPES: &[&str] = &["Red / Green", "Luminance"];
const EDGES: &[&str] = &["Clamp", "Wrap", "Transparent"];
const FEEDBACK_EDGES: &[&str] = &["Transparent", "Clamp", "Wrap", "Mirror"];
const FEEDBACK_BLENDS: &[&str] = &["Lighten", "Add", "Difference", "Source Over", "Feedback Over"];
const AXES: &[&str] = &["Horizontal", "Vertical"];
const STROBE_TYPES: &[&str] = &["Blackout", "Transparent", "Color"];
const EDGE_COLORS: &[&str] = &["One Color", "Source Color"];
const EXTRACT_TYPES: &[&str] = &["Hue", "Saturation", "Brightness"];
const GRAIN_TYPES: &[&str] = &["Monochromatic", "Colored"];
const FLARE_STYLES: &[&str] = &["Cinematic", "Anamorphic", "Starburst"];
const SORT_TYPES: &[&str] = &["Mosh", "Sort"];
const LUT_LAYOUTS: &[&str] = &["Tiled or Strip", "Hald"];
const LUT_PRESETS: &[&str] = &[
    "Custom",
    "Neutral",
    "Clean Contrast",
    "Warm Print",
    "Cool Shadows",
    "Golden Hour",
    "Soft Fade",
    "Teal and Amber",
    "Bleach Bypass",
    "Punchy Slide",
    "Silver Screen",
    "Sepia Print",
];

fn editable() -> NodeUserPermissions {
    NodeUserPermissions {
        can_edit_name: true,
        can_edit_color: true,
        can_remove_and_duplicate: true,
        ..NodeUserPermissions::none()
    }
}

fn curve(label: &str) -> CurveNode {
    CurveNode::new_with_label(label)
        .with_user_editable_range(false)
        .with_range_constraint(Some(CurveRangeConstraint::DEFAULT))
}

macro_rules! effect {
    ($name:ident, $kind:literal, $label:literal, { $($children:tt)* } $(, ready = $ready:ident)? $(, file = $file:ident)? $(; $($items:item)*)?) => {
        #[node($kind, label = $label, can_be_disabled = true, user_permissions = editable())]
        #[children($($children)*)]
        pub struct $name {
            #[state(default = RevisionSource::default())]
            revision: RevisionSource,
        }

        #[node($kind, from_struct)]
        impl Node for $name {
            fn user_item_kind(&self) -> &str { ITEM_KIND }
            fn needs_update(&self) -> bool { false }
            fn execution_rule(&self) -> golden_core::engine::NodeExecutionRule {
                golden_core::engine::NodeExecutionRule::passive()
            }
            fn init(&mut self, ctx: &mut ProcessCtx) {
                ctx.add_event_listener_subtree(self.id(), self.id(), u32::MAX);
            }
            fn inbox_requires_tree_snapshot(&self, _: &golden_core::events::EventFrame) -> bool { false }
            fn on_inbox(&mut self, ctx: &mut ProcessCtx) {
                self.dispatch_inbox(ctx);
                self.revision.advance();
            }
            fn on_effective_enabled_changed(&mut self, _: &mut ProcessCtx, _: bool) {
                self.revision.advance();
            }
            fn destroy(&mut self, _: &mut ProcessCtx) { self.revision.advance(); }
            $(
                fn on_node_ready(&mut self, ctx: &mut ProcessCtx, creation: golden_core::node::NodeCreationContext) {
                    self.$ready(ctx, creation);
                }
            )?
            $($($items)*)?
            $(
                fn validate_parameter_change(&self, change: &ParameterValidationContext<'_>) -> Result<(), String> {
                    if change.parameter == self.$file.id() && let ParamValue::File(path) = change.value {
                        validate_lut_file(path)?;
                    }
                    Ok(())
                }
                fn engine_validate_project_candidate(&self) -> Result<(), String> {
                    validate_lut_file(self.$file.get_ref().as_str())
                }
            )?
        }
    };
}

effect!(Brightness, "mapgyver.media.fx.brightness", "Brightness and Contrast", {
    brightness: f64 = 0.0 [-1.0..1.0] (label = "Brightness", description = "Offset RGB in linear light. Negative values darken the image.", widget = "slider", constraint_policy = "reject");
    contrast: f64 = 1.0 [0.0..4.0] (label = "Contrast", description = "Scale contrast around middle gray. One leaves the contrast unchanged.", widget = "slider", constraint_policy = "reject");
});
effect!(Curves, "mapgyver.media.fx.curves", "Color Adjustment (Curves)", {
    node master: CurveNode = (curve("Master")) (label = "Master", description = "Remap all RGB channels before individual channel curves.", collapsed = false, can_be_disabled = true, enabled = true);
    node red: CurveNode = (curve("Red")) (label = "Red", description = "Remap the red channel after the master curve.", collapsed = true, can_be_disabled = true, enabled = false);
    node green: CurveNode = (curve("Green")) (label = "Green", description = "Remap the green channel after the master curve.", collapsed = true, can_be_disabled = true, enabled = false);
    node blue: CurveNode = (curve("Blue")) (label = "Blue", description = "Remap the blue channel after the master curve.", collapsed = true, can_be_disabled = true, enabled = false);
}, ready = restore_ranges);
effect!(Hsl, "mapgyver.media.fx.hsl", "HSL Adjustments", {
    hue: f64 = 0.0 [-180.0..180.0] (label = "Hue Shift", description = "Rotate all hues by this angle.", unit = "deg", widget = "slider", constraint_policy = "reject");
    saturation: f64 = 0.0 [-1.0..1.0] (label = "Saturation", description = "Increase or decrease color saturation.", widget = "slider", constraint_policy = "reject");
    lightness: f64 = 0.0 [-1.0..1.0] (label = "Lightness", description = "Lighten or darken the HSL lightness.", widget = "slider", constraint_policy = "reject");
});
effect!(Levels, "mapgyver.media.fx.levels", "Levels", {
    input_black: f64 = 0.0 [0.0..1.0] (label = "Input Black", description = "Input level mapped to the output black point.", widget = "slider", constraint_policy = "reject");
    input_white: f64 = 1.0 [0.0..1.0] (label = "Input White", description = "Input level mapped to the output white point.", widget = "slider", constraint_policy = "reject");
    gamma: f64 = 1.0 [0.1..5.0] (label = "Gamma", description = "Adjust midtones while retaining input endpoints.", widget = "slider", constraint_policy = "reject");
    output_black: f64 = 0.0 [0.0..1.0] (label = "Output Black", description = "Set the darkest output level.", widget = "slider", constraint_policy = "reject");
    output_white: f64 = 1.0 [0.0..1.0] (label = "Output White", description = "Set the brightest output level.", widget = "slider", constraint_policy = "reject");
});
effect!(Bloom, "mapgyver.media.fx.bloom", "Bloom", {
    threshold: f64 = 0.65 [0.0..4.0] (label = "Threshold", description = "Only highlights brighter than this feed the glow.", widget = "slider", constraint_policy = "reject");
    intensity: f64 = 0.75 [0.0..4.0] (label = "Intensity", description = "Amount of additive glow mixed over the input.", widget = "slider", constraint_policy = "reject");
    radius: f64 = 12.0 [0.0..80.0] (label = "Radius", description = "Size of the highlight halo in pixels.", unit = "px", widget = "slider", constraint_policy = "reject");
    quality: Enum = "Medium" (label = "Quality", description = "Higher quality uses larger glow buffers and more blur samples to retain small highlights and smooth the halo at a higher GPU cost.", enum_options = crate::parameters::enum_options(BLOOM_QUALITIES), constraint_policy = "reject");
});
effect!(LensFlare, "mapgyver.media.fx.lens_flare", "Lens Flare", {
    style: Enum = "Cinematic" (label = "Style", description = "Choose a long blue Anamorphic streak, colored Cinematic reflections, or a six-point Starburst.", enum_options = crate::parameters::enum_options(FLARE_STYLES), constraint_policy = "reject");
    threshold: f64 = 0.72 [0.0..4.0] (label = "Threshold", description = "Minimum linear RGB highlight level that generates a flare.", widget = "slider", constraint_policy = "reject");
    intensity: f64 = 0.8 [0.0..4.0] (label = "Intensity", description = "Amount of light added by the flares.", widget = "slider", constraint_policy = "reject");
    size: f64 = 1.0 [0.25..2.0] (label = "Size", description = "Adjust the Anamorphic streak length or the spread of the other styles.", widget = "slider", constraint_policy = "reject");
});
effect!(Blur, "mapgyver.media.fx.blur", "Blur", {
    blur_type: Enum = "Standard" (label = "Type", description = "Choose an even, directional, or radial blur.", enum_options = crate::parameters::enum_options(BLUR_TYPES), constraint_policy = "reject");
    radius: f64 = 8.0 [0.0..100.0] (label = "Radius", description = "Distance over which the source is blurred.", unit = "px", widget = "slider", constraint_policy = "reject");
    angle: f64 = 0.0 [-180.0..180.0] (label = "Angle", description = "Angle of directional blur in degrees.", unit = "deg", widget = "slider", constraint_policy = "reject",
        dependency = |node: &Self| node.blur_type.get_ref().as_str() == "Directional");
    center: Vec2 = Vec2::new(0.5, 0.5) [(0.0, 0.0)..(1.0, 1.0)] (label = "Center", description = "Normalized center of the radial blur.", constraint_policy = "reject",
        dependency = |node: &Self| node.blur_type.get_ref().as_str() == "Radial");
});
effect!(Chromatic, "mapgyver.media.fx.chromatic", "Chromatic Aberration", {
    amount: f64 = 3.0 [0.0..80.0] (label = "Amount", description = "Distance between the separated color channels.", unit = "px", widget = "slider", constraint_policy = "reject");
    radial_intensity: f64 = 0.0 [0.0..1.0] (label = "Radial Intensity", description = "Reduce color separation near the center while retaining it at the edges.", widget = "slider", constraint_policy = "reject");
    center: Vec2 = Vec2::new(0.5, 0.5) [(0.0, 0.0)..(1.0, 1.0)] (label = "Center", description = "Point where the color channels remain aligned.", constraint_policy = "reject");
});
effect!(Vignette, "mapgyver.media.fx.vignette", "Vignette", {
    intensity: f64 = 0.65 [0.0..1.0] (label = "Intensity", description = "Amount of edge darkening. Zero leaves the image unchanged.", widget = "slider", constraint_policy = "reject");
    radius: f64 = 0.35 [0.0..1.0] (label = "Radius", description = "Size of the clear center, relative to half the frame on each axis.", widget = "slider", constraint_policy = "reject");
    softness: f64 = 0.65 [0.0..1.0] (label = "Softness", description = "Width of the transition from the clear center to the darkened edges.", widget = "slider", constraint_policy = "reject");
    center: Vec2 = Vec2::new(0.5, 0.5) [(0.0, 0.0)..(1.0, 1.0)] (label = "Center", description = "Normalized position of the clear center.", constraint_policy = "reject");
});
effect!(Edge, "mapgyver.media.fx.edge", "Edge Detection", {
    strength: f64 = 1.0 [0.0..8.0] (label = "Strength", description = "Multiply the contrast of detected edges.", widget = "slider", constraint_policy = "reject");
    radius: f64 = 1.0 [0.5..12.0] (label = "Radius", description = "Pixel spacing used to estimate edges.", unit = "px", widget = "slider", constraint_policy = "reject");
    overlay: bool = false (label = "Overlay on Input", description = "Draw edges over the input instead of black. Source Color dims the background to keep the edges visible.");
    denoise: f64 = 1.5 [0.0..6.0] (label = "Denoise", unit = "px", widget = "slider", constraint_policy = "reject",
        description = "Smooth fine camera noise before detecting edges. Zero uses the original image.");
    color_mode: Enum = "One Color" (label = "Color Mode", enum_options = crate::parameters::enum_options(EDGE_COLORS),
        constraint_policy = "reject", description = "Draw edges in a single color or keep the source colors.");
    edge_color: Color = Color::new(1.0, 1.0, 1.0, 1.0) [0.0..1.0] (label = "Edge Color", constraint_policy = "reject",
        description = "Tint and opacity of the detected edges.", dependency = |node: &Self| node.color_mode.get_ref().as_str() == "One Color");
});
effect!(ChromaKey, "mapgyver.media.fx.chroma_key", "Chroma Key", {
    hue_low: f64 = 0.0 [0.0..360.0] (label = "Hue Low", unit = "deg", widget = "slider", constraint_policy = "reject", description = "Start of the hue range to keep. A start above the end keeps a range that wraps through red.");
    hue_high: f64 = 360.0 [0.0..360.0] (label = "Hue High", unit = "deg", widget = "slider", constraint_policy = "reject", description = "End of the hue range to keep.");
    sat_low: f64 = 0.0 [0.0..1.0] (label = "Saturation Low", widget = "slider", constraint_policy = "reject", description = "Minimum saturation to keep.");
    sat_high: f64 = 1.0 [0.0..1.0] (label = "Saturation High", widget = "slider", constraint_policy = "reject", description = "Maximum saturation to keep.");
    value_low: f64 = 0.0 [0.0..1.0] (label = "Value Low", widget = "slider", constraint_policy = "reject", description = "Minimum HSV value to keep.");
    value_high: f64 = 1.0 [0.0..1.0] (label = "Value High", widget = "slider", constraint_policy = "reject", description = "Maximum HSV value to keep.");
    softness: f64 = 0.1 [0.0..1.0] (label = "Softness", widget = "slider", constraint_policy = "reject", description = "Feather the matte outside the retained HSV ranges.");
    preview: bool = false (label = "Preview", description = "Highlight removed areas in magenta on the input without cutting its alpha.");
}; fn project_migrate_children<'a>(
    &self, children: &'a [golden_core::engine::ProjectNodeRecord],
) -> Result<std::borrow::Cow<'a, [golden_core::engine::ProjectNodeRecord]>, String> {
    Ok(migration::chroma_ranges(self.node_data().meta.uuid, children))
});
effect!(Extract, "mapgyver.media.fx.extract", "Extract", {
    mode: Enum = "Brightness" (label = "Component", enum_options = crate::parameters::enum_options(EXTRACT_TYPES), constraint_policy = "reject", description = "Keep pixels inside the hue, saturation or brightness interval.");
    low: f64 = 0.25 [0.0..1.0] (label = "Low", widget = "slider", constraint_policy = "reject", description = "Start of the kept interval. Hue is expressed as a fraction of a turn and can wrap.");
    high: f64 = 0.75 [0.0..1.0] (label = "High", widget = "slider", constraint_policy = "reject", description = "End of the kept interval.");
    softness: f64 = 0.08 [0.0..1.0] (label = "Softness", widget = "slider", constraint_policy = "reject", description = "Feather the cutoff outside the interval.");
    preview: bool = false (label = "Preview", description = "Highlight regions removed by the extract in magenta.");
});
const COLOR_PARAMETER: &str = "color";
const COLORS: &str = "colors";
const MAX_KEY_COLORS: usize = 8;

fn colors_folder() -> Folder {
    Folder::new_schema_owned("Colors")
}

pub(in crate::media) fn add_key_color(engine: &mut AppEngine, effect: NodeUuid) -> Result<(), String> {
    let Some(AppNode::FxColorKey(key)) = engine.node_id_by_uuid(effect).and_then(|id| engine.nodes.get(id)) else {
        return Err("Color Key effect is missing".into());
    };
    let colors = key.colors.current_id().ok_or("Colors folder is missing")?;
    if crate::parameters::domain_children(engine, colors)?.len() >= MAX_KEY_COLORS {
        return Err("Color Key supports up to eight swatches".into());
    }
    let label = crate::app::labels::unique(engine, colors, None, "Key Color", &[])?;
    engine.add_node(key_color(&label).into(), Some(colors));
    Ok(())
}

fn swatch_decl_id(uuid: NodeUuid) -> DeclId {
    // Keep distinct persistence identities even when users rename their swatches.
    DeclId(format!("key_color_{}", uuid.0.simple()))
}

fn key_color(label: &str) -> Parameter {
    let mut parameter = Parameter::new(
        label,
        ParamValue::Color(0.0, 1.0, 0.0, 1.0),
        ParameterChangeCheck::ValueChange,
    );
    parameter.constraints.range = RangeConstraint::uniform(Some(0.0), Some(1.0));
    parameter.constraints.policy = ParameterConstraintPolicy::Reject;
    let meta = &mut parameter.node_data_mut().meta;
    meta.decl_id = swatch_decl_id(meta.uuid);
    meta.can_be_disabled = true;
    meta.user_permissions = editable();
    meta.description = Some("sRGB swatch at the center of the color neighborhood to remove. Alpha is ignored.".into());
    parameter
}

effect!(ColorKey, "mapgyver.media.fx.color_key", "Color Key", {
    node colors: Folder = (colors_folder()) (label = "Colors", collapsed = false);
    tolerance: f64 = 0.16 [0.0..0.75] (label = "Tolerance", widget = "slider", constraint_policy = "reject", description = "Remove neighboring colors within this perceptual RGB distance. Up to eight enabled swatches are used.");
    softness: f64 = 0.10 [0.0..0.5] (label = "Softness", widget = "slider", constraint_policy = "reject", description = "Fade the matte smoothly beyond the tolerance radius.");
    preview: bool = false (label = "Preview", description = "Highlight removed areas in magenta on the input.");
};
    fn project_migrate_children<'a>(
        &self, children: &'a [golden_core::engine::ProjectNodeRecord],
    ) -> Result<std::borrow::Cow<'a, [golden_core::engine::ProjectNodeRecord]>, String> {
        migration::color_swatches(self.node_data().meta.uuid, children)
    }
);
effect!(NoiseReduction, "mapgyver.media.fx.noise_reduction", "Noise Reduction", {
    amount: f64 = 0.8 [0.0..1.0] (label = "Amount", widget = "slider", constraint_policy = "reject", description = "Blend the edge-preserving denoised image with the source.");
    radius: f64 = 1.5 [0.5..6.0] (label = "Radius", unit = "px", widget = "slider", constraint_policy = "reject", description = "Spatial reach of the denoiser.");
    detail: f64 = 0.7 [0.0..1.0] (label = "Preserve Detail", widget = "slider", constraint_policy = "reject", description = "Higher values avoid smoothing across even small color differences.");
});
effect!(FilmGrain, "mapgyver.media.fx.film_grain", "Film Grain", {
    mode: Enum = "Monochromatic" (label = "Type", enum_options = crate::parameters::enum_options(GRAIN_TYPES), constraint_policy = "reject", description = "Use one grain field for all channels or separate red, green and blue grains.");
    amount: f64 = 0.28 [0.0..1.0] (label = "Amount", widget = "slider", constraint_policy = "reject", description = "Strength of the grain in the midtones.");
    size: f64 = 1.3 [0.5..8.0] (label = "Size", unit = "px", widget = "slider", constraint_policy = "reject", description = "Approximate diameter of each grain.");
    rate: f64 = 24.0 [0.0..60.0] (label = "Rate", unit = "Hz", widget = "slider", constraint_policy = "reject", description = "How often the grain pattern changes. Zero freezes it.");
});
effect!(Threshold, "mapgyver.media.fx.threshold", "Threshold", {
    cutoff: f64 = 0.5 [0.0..1.0] (label = "Threshold", description = "Brightness at which pixels become visible.", widget = "slider", constraint_policy = "reject");
    softness: f64 = 0.0 [0.0..1.0] (label = "Softness", description = "Feather the transition around the threshold.", widget = "slider", constraint_policy = "reject");
    matte: bool = false (label = "Use as Alpha Matte", description = "Keep the source colors where the threshold mask is visible. Turn off to show the mask in white.");
});
effect!(Delay, "mapgyver.media.fx.delay", "Delay", {
    feedback: f64 = 0.78 [0.0..0.99] (label = "Feedback", description = "Fraction of the previous image retained on each frame.", widget = "slider", constraint_policy = "reject",
        dependency = |node: &Self| !node.separate_rgb.get());
    separate_rgb: bool = false (label = "Separate RGB", description = "Control feedback separately for the red, green and blue channels.");
    rgb_feedback: Vec3 = Vec3::new(0.84, 0.76, 0.68) [(0.0, 0.0, 0.0)..(0.99, 0.99, 0.99)] (
        label = "RGB Feedback", description = "Feedback for red (X), green (Y) and blue (Z).", constraint_policy = "reject",
        dependency = |node: &Self| node.separate_rgb.get());
    scale: f64 = 1.0 [0.8..1.25] (label = "Feedback Scale", description = "Scale the echoed image around the frame center.", widget = "slider", constraint_policy = "reject");
    rotation: f64 = 0.0 [-30.0..30.0] (label = "Feedback Rotation", description = "Rotate the feedback on each frame.", unit = "deg", widget = "slider", constraint_policy = "reject");
    offset: Vec2 = Vec2::new(0.0, 0.0) [(-0.2, -0.2)..(0.2, 0.2)] (label = "Feedback Offset", description = "Shift the feedback in normalized image coordinates.", constraint_policy = "reject");
});
effect!(FeedbackLoop, "mapgyver.media.fx.feedback_loop", "Feedback Loop", {
    feedback: f64 = 0.94 [0.0..0.999] (label = "Feedback", description = "Fraction of the last output kept on each rendered frame. Higher values leave longer trails.", widget = "slider", constraint_policy = "reject");
    source_opacity: f64 = 1.0 [0.0..1.0] (label = "Source Opacity", description = "How much fresh input enters the loop. At zero, the existing trail continues on its own.", widget = "slider", constraint_policy = "reject");
    blend: Enum = "Lighten" (label = "Blend Mode", description = "Combine the input and trail with Lighten, Add, or Difference, or place either one on top.", enum_options = crate::parameters::enum_options(FEEDBACK_BLENDS), constraint_policy = "reject");
    zoom: f64 = 1.0 [0.8..1.25] (label = "Zoom", description = "Scale the trail around the pivot each frame. Below one pulls inward and above one pushes outward.", widget = "slider", constraint_policy = "reject");
    rotation: f64 = 0.0 [-30.0..30.0] (label = "Rotation", description = "Rotate the trail each frame around the pivot. Positive values turn counterclockwise.", unit = "deg", widget = "slider", constraint_policy = "reject");
    offset: Vec2 = Vec2::new(0.0, 0.0) [(-0.2, -0.2)..(0.2, 0.2)] (label = "Offset", description = "Move the trail each frame by a fraction of the frame width and height. Positive values move right and down.", constraint_policy = "reject");
    pivot: Vec2 = Vec2::new(0.5, 0.5) [(0.0, 0.0)..(1.0, 1.0)] (label = "Pivot", description = "Center of zoom and rotation in normalized coordinates from the top left.", constraint_policy = "reject");
    edges: Enum = "Transparent" (label = "Edges", description = "Choose transparent, clamped, wrapped, or mirrored sampling beyond the frame.", enum_options = crate::parameters::enum_options(FEEDBACK_EDGES), constraint_policy = "reject");
    blur: f64 = 0.0 [0.0..16.0] (label = "Blur", description = "Soften the trail in pixels on every pass through the loop.", unit = "px", widget = "slider", constraint_policy = "reject");
    hue_shift: f64 = 0.0 [-30.0..30.0] (label = "Hue Shift", description = "Rotate the trail's hue each frame so older echoes take on different colors.", unit = "deg", widget = "slider", constraint_policy = "reject");
    saturation: f64 = 1.0 [0.0..2.0] (label = "Saturation", description = "Adjust the saturation of the trail each frame. One preserves saturation.", widget = "slider", constraint_policy = "reject");
});
effect!(OpticalFlow, "mapgyver.media.fx.optical_flow", "Optical Flow", {
    mode: Enum = "Motion Map" (label = "Mode", description = "Display motion direction and speed or warp the source along the motion field.", enum_options = crate::parameters::enum_options(FLOW_TYPES), constraint_policy = "reject");
    threshold: f64 = 0.021 [0.0..0.12] (label = "Threshold", description = "Raise to reject weak changes and camera noise. Lower to recover subtle motion.", widget = "slider", constraint_policy = "reject");
    blur: f64 = 1.25 [0.0..5.0] (label = "Blur", description = "Smooth the motion field where nearby vectors agree.", widget = "slider", constraint_policy = "reject");
    strength: f64 = 1.35 [0.0..6.0] (label = "Motion Force", description = "Scale motion map intensity and warp displacement.", widget = "slider", constraint_policy = "reject");
}; fn project_migrate_children<'a>(
    &self, children: &'a [golden_core::engine::ProjectNodeRecord],
) -> Result<std::borrow::Cow<'a, [golden_core::engine::ProjectNodeRecord]>, String> {
    Ok(migration::flow_threshold(children))
});
effect!(Kaleidoscope, "mapgyver.media.fx.kaleidoscope", "Kaleidoscope", {
    segments: i32 = 6 [2..32] (label = "Segments", description = "Number of repeated mirrored wedges.", widget = "slider", constraint_policy = "reject");
    rotation: f64 = 0.0 [-180.0..180.0] (label = "Rotation", description = "Rotate the wedge pattern in degrees.", unit = "deg", widget = "slider", constraint_policy = "reject");
    center: Vec2 = Vec2::new(0.5, 0.5) [(0.0, 0.0)..(1.0, 1.0)] (label = "Center", description = "Normalized center of the kaleidoscope.", constraint_policy = "reject");
});
effect!(Mirror, "mapgyver.media.fx.mirror", "Mirror", {
    horizontal: bool = true (label = "Flip Horizontal", description = "Reflect the source left to right around the anchor.");
    vertical: bool = false (label = "Flip Vertical", description = "Reflect the source top to bottom around the anchor.");
    anchor: Vec2 = Vec2::new(0.5, 0.5) [(0.0, 0.0)..(1.0, 1.0)] (label = "Anchor", description = "Normalized pivot for the reflections.", constraint_policy = "reject");
});

effect!(Lut, "mapgyver.media.fx.lut", "LUT (Lookup Table)", {
    preset: Enum = "Custom" (label = "Preset", enum_options = crate::parameters::enum_options(LUT_PRESETS), constraint_policy = "reject", description = "Choose a built-in color look or load a custom lookup table.");
    file: File = File::default() (label = "LUT File", file_allowed_extensions = vec!["cube".into(),"png".into(),"jpg".into(),"jpeg".into()],
        dependency = |node: &Self| node.preset.get_ref().as_str() == "Custom",
        description = "A .cube lookup table or a PNG/JPEG lookup-table image, not a regular photo. Paths can be project-relative.");
    image_layout: Enum = "Tiled or Strip" (label = "Image Layout", enum_options = crate::parameters::enum_options(LUT_LAYOUTS), constraint_policy = "reject",
        dependency = |node: &Self| node.preset.get_ref().as_str() == "Custom" && !node.file.get_ref().as_str().to_ascii_lowercase().ends_with(".cube"),
        description = "Use tiled/strip blue slices for common LUT images, or Hald for Hald CLUTs.");
    intensity: f64 = 1.0 [0.0..1.0] (label = "Intensity", description = "Blend between the untreated source and the selected look.", widget = "slider", constraint_policy = "reject");
    space: Enum = "sRGB" (label = "LUT Color Space", enum_options = crate::parameters::enum_options(LUT_SPACES),
        description = "The input and output encoding the lookup table expects.", constraint_policy = "reject");
}, file = file);

fn validate_lut_file(path: &str) -> Result<(), String> {
    if let Some(file) = crate::media::assets::parse_file(path)?
        && !std::path::Path::new(crate::media::assets::locator_path(&file))
            .extension()
            .is_some_and(|ext| {
                ["cube", "png", "jpg", "jpeg"]
                    .iter()
                    .any(|kind| ext.eq_ignore_ascii_case(kind))
            })
    {
        return Err("Select a .cube, PNG or JPEG lookup table".into());
    }
    Ok(())
}

effect!(Pixelate, "mapgyver.media.fx.pixelate", "Pixelate", {
    block_size: i32 = 12 [1..256] (label = "Block Size", description = "Width and height of each pixel block.", unit = "px", widget = "slider", constraint_policy = "reject");
});
effect!(Displacement, "mapgyver.media.fx.displacement", "Displacement", {
    map: NodeReference = NodeReference::empty() (label = "Displacement Map",
        description = "Media or Channel that offsets the image. Unset passes through.",
        reference_target_kind = ReferenceTargetKind::AnyNode, reference_allowed_node_types = texture_targets());
    amount: Vec2 = Vec2::new(30.0, 30.0) [(-1024.0, -1024.0)..(1024.0, 1024.0)] (label = "Amount", description = "Set the horizontal and vertical displacement distances in pixels.", unit = "px", constraint_policy = "reject");
    map_mode: Enum = "Red / Green" (label = "Map Channels", enum_options = crate::parameters::enum_options(MAP_TYPES),
        description = "Use red for horizontal and green for vertical, or use luminance on both axes. Linear 0.5 is neutral.", constraint_policy = "reject");
    edges: Enum = "Clamp" (label = "Edges", description = "Choose how sampling behaves outside the image.", enum_options = crate::parameters::enum_options(EDGES), constraint_policy = "reject");
});
effect!(PixelSorting, "mapgyver.media.fx.pixel_sorting", "Pixel Sorting", {
    mode: Enum = "Mosh" (label = "Mode", enum_options = crate::parameters::enum_options(SORT_TYPES), constraint_policy = "reject", description = "Mosh smears and carries blocks through time. Sort strictly orders pixels by luminance.");
    feedback: f64 = 0.78 [0.0..0.98] (label = "Feedback", widget = "slider", constraint_policy = "reject",
        dependency = |node: &Self| node.mode.get_ref().as_str() == "Mosh", description = "How much of the previous image the moving blocks retain.");
    axis: Enum = "Horizontal" (label = "Direction", description = "Choose horizontal lines or vertical columns.", enum_options = crate::parameters::enum_options(AXES), constraint_policy = "reject");
    reverse: bool = false (label = "Reverse Order", description = "Reverse the sort order or smear direction.");
    low: f64 = 0.15 [0.0..1.0] (label = "Low Threshold", description = "Lower luminance bound for affected pixels.", widget = "slider", constraint_policy = "reject");
    high: f64 = 0.85 [0.0..1.0] (label = "High Threshold", description = "Upper luminance bound for affected pixels.", widget = "slider", constraint_policy = "reject");
    span: i32 = 24 [2..32] (label = "Span", unit = "px", widget = "slider",
        description = "Width of smear blocks or maximum length of a sorted run.", constraint_policy = "reject");
});
effect!(Strobe, "mapgyver.media.fx.strobe", "Strobe", {
    rate: f64 = 2.0 [0.0..30.0] (label = "Rate", description = "Number of on/off cycles per second. Zero passes the input through.", unit = "Hz", widget = "slider", constraint_policy = "reject");
    duty: f64 = 0.5 [0.0..1.0] (label = "On Fraction", description = "Fraction of each cycle for which the source is visible.", widget = "slider", constraint_policy = "reject");
    phase: f64 = 0.0 [0.0..1.0] (label = "Phase", description = "Offset the timing within each strobe cycle.", widget = "slider", constraint_policy = "reject");
    off_mode: Enum = "Blackout" (label = "Off Mode", description = "Choose black, transparent, or a solid tint for the off part of the cycle.", enum_options = crate::parameters::enum_options(STROBE_TYPES), constraint_policy = "reject");
    off_color: Color = Color::new(1.0, 1.0, 1.0, 1.0) [0.0..1.0] (label = "Off Color", description = "Tint and opacity for the off part of a Color cycle.", constraint_policy = "reject",
        dependency = |node: &Self| node.off_mode.get_ref().as_str() == "Color");
});

impl Curves {
    fn restore_ranges(&mut self, ctx: &mut ProcessCtx, _: golden_core::node::NodeCreationContext) {
        for curve in [&self.master, &self.red, &self.green, &self.blue] {
            curve.with_mut(ctx, |curve, _| {
                curve.set_user_editable_range(false);
                curve.set_range_constraint(Some(CurveRangeConstraint::DEFAULT));
            });
        }
    }
}

// Keep category and effect ordering explicit in the shared catalog.
macro_rules! catalog {
    ($($node:ident, $variant:ident, $key:literal, $label:literal, $category:literal, $format:ident;)*) => {
        pub(super) fn items() -> Vec<UserCreatableItem> {
            vec![$(
                UserCreatableItem::new(concat!("mapgyver.media.fx.", $key), ITEM_KIND, $label)
                    .with_menu_path([$category]).with_select_when_created(false),
            )*]
        }
        pub(super) fn tree(kind: &str) -> Option<NodeTree> {
            if kind == "mapgyver.media.fx.lens_flare" {
                let mut flare = LensFlare::new();
                // Older sparse projects may omit a style value and still expect Cinematic.
                flare.style = ParameterHandle::new(Enum::new("Anamorphic"));
                return Some(NodeTree::new(flare).as_user_item());
            }
            $(if kind == concat!("mapgyver.media.fx.", $key) {
                let mut tree = NodeTree::new($node::new()).as_user_item();
                if kind == "mapgyver.media.fx.color_key" {
                    let mut folder = colors_folder();
                    folder.node_data_mut().meta.decl_id = DeclId(COLORS.into());
                    let mut colors = NodeTree::new(folder);
                    colors.push_child(NodeTree::new(key_color("Key Color")).as_user_item());
                    tree.push_child(colors);
                }
                return Some(tree);
            })*
            None
        }
        pub(super) fn is_effect(node: &AppNode) -> bool {
            matches!(node, $(AppNode::$variant(_))|*)
        }
        #[cfg(native_d3d11)]
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        pub(in crate::media) enum Kind { $($node),* }
        #[cfg(native_d3d11)]
        impl Kind {
            #[cfg(test)]
            pub(in crate::media) const ALL: &[Self] = &[$(Self::$node),*];

            pub(in crate::media) fn program(self) -> Result<&'static golden_video::shader::FragmentEffect, String> {
                use golden_video::shader::{FragmentEffect, FragmentFormat};
                use std::sync::OnceLock;
                let result = match self {
                    $(Self::$node => {
                        static PROGRAM: OnceLock<Result<FragmentEffect, String>> = OnceLock::new();
                        PROGRAM.get_or_init(|| FragmentEffect::compile(FragmentFormat::$format,
                            include_str!(concat!("programs/", $key, ".glsl"))).map_err(|error| error.to_string()))
                    })*
                };
                result.as_ref().map_err(|error| format!("{self:?} FX failed to compile: {error}"))
            }
        }
    };
}

catalog! {
    Brightness, FxBrightness, "brightness", "Brightness and Contrast", "Color", Glsl;
    Curves, FxCurves, "curves", "Color Adjustment (Curves)", "Color", Glsl;
    Hsl, FxHsl, "hsl", "HSL Adjustments", "Color", Glsl;
    Levels, FxLevels, "levels", "Levels", "Color", Glsl;
    Lut, FxLut, "lut", "LUT (Lookup Table)", "Color", Glsl;
    Bloom, FxBloom, "bloom", "Bloom", "Image", Isf;
    Blur, FxBlur, "blur", "Blur", "Image", Isf;
    Chromatic, FxChromatic, "chromatic", "Chromatic Aberration", "Image", Glsl;
    Edge, FxEdge, "edge", "Edge Detection", "Image", Isf;
    FilmGrain, FxFilmGrain, "film_grain", "Film Grain", "Image", Glsl;
    LensFlare, FxLensFlare, "lens_flare", "Lens Flare", "Image", Isf;
    NoiseReduction, FxNoiseReduction, "noise_reduction", "Noise Reduction", "Image", Glsl;
    PixelSorting, FxPixelSorting, "pixel_sorting", "Pixel Sorting", "Image", Isf;
    Pixelate, FxPixelate, "pixelate", "Pixelate", "Image", Glsl;
    Vignette, FxVignette, "vignette", "Vignette", "Image", Glsl;
    ChromaKey, FxChromaKey, "chroma_key", "Chroma Key", "Keying", Glsl;
    ColorKey, FxColorKey, "color_key", "Color Key", "Keying", Glsl;
    Extract, FxExtract, "extract", "Extract", "Keying", Glsl;
    Threshold, FxThreshold, "threshold", "Threshold", "Keying", Glsl;
    Delay, FxDelay, "delay", "Delay", "Temporal", Isf;
    FeedbackLoop, FxFeedbackLoop, "feedback_loop", "Feedback Loop", "Temporal", Isf;
    OpticalFlow, FxOpticalFlow, "optical_flow", "Optical Flow", "Temporal", Isf;
    Strobe, FxStrobe, "strobe", "Strobe", "Temporal", Glsl;
    Displacement, FxDisplacement, "displacement", "Displacement", "Transform", Glsl;
    Kaleidoscope, FxKaleidoscope, "kaleidoscope", "Kaleidoscope", "Transform", Glsl;
    Mirror, FxMirror, "mirror", "Mirror", "Transform", Glsl;
}
