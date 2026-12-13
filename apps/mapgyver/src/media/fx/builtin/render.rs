use super::{
    AXES, BLUR_TYPES, EDGE_COLORS, EDGES, EXTRACT_TYPES, FEEDBACK_BLENDS, FEEDBACK_EDGES, FLARE_STYLES, FLOW_TYPES,
    GRAIN_TYPES, Kind, LUT_LAYOUTS, LUT_PRESETS, LUT_SPACES, MAP_TYPES, MAX_KEY_COLORS, SORT_TYPES, STROBE_TYPES,
};
use crate::app::{AppEngine, AppNode};
use golden_core::{
    node::{Node, curve::curve_from_snapshot},
    parameter::ParameterValueType,
    process_ctx::ProcessTreeSnapshot,
};
use golden_io::RevisionGuard;
use golden_video::shader::UniformValue;
use std::{cell::OnceCell, sync::Arc};

#[derive(Clone)]
pub(in crate::media) struct Settings {
    pub kind: Kind,
    pub values: Arc<[(&'static str, UniformValue)]>,
    pub map: Option<golden_core::node::NodeUuid>,
    pub lut_file: Option<golden_assets::AssetLocator>,
}

pub(in crate::media) fn capture(
    engine: &AppEngine,
    node: &AppNode,
    tree: &OnceCell<Arc<ProcessTreeSnapshot>>,
    guards: &mut Vec<RevisionGuard>,
    values: &crate::media::sequence::animation::Samples,
) -> Option<Settings> {
    use crate::media::sequence::animation::read;
    use UniformValue::{Bool, Color, Float, Int, Point};
    let enabled = crate::media::routing_enabled(engine, node);
    let mode =
        |options: &[&str], value: &str| Int(options.iter().position(|&option| option == value).unwrap_or(0) as i32);
    macro_rules! read {
        ($node:ident, $kind:ident, $($field:ident => $value:expr),* $(,)?) => {{
            let reader = $node.revision.reader();
            guards.push(reader.guard_at(reader.current()));
            if !enabled { return None; }
            Settings {
                kind: Kind::$kind,
                values: Arc::from([$( (stringify!($field), $value), )*]),
                map: None,
                lut_file: None,
            }
        }};
    }
    macro_rules! float {
        ($node:ident.$field:ident) => {
            Float(read(values, &$node.$field) as f32)
        };
    }
    macro_rules! point {
        ($node:ident.$field:ident) => {{
            let value = read(values, &$node.$field);
            Point([value.x as f32, value.y as f32])
        }};
    }
    let rgba = |color: golden_core::parameter::Color| {
        Color([
            color.red as f32,
            color.green as f32,
            color.blue as f32,
            color.alpha as f32,
        ])
    };
    Some(match node {
        AppNode::FxBrightness(n) => {
            read!(n, Brightness, brightness => float!(n.brightness), contrast => float!(n.contrast))
        }
        AppNode::FxCurves(n) => {
            let reader = n.revision.reader();
            guards.push(reader.guard_at(reader.current()));
            if !enabled {
                return None;
            }
            let tree = tree.get_or_init(|| engine.process_tree_snapshot());
            let curves = [&n.master, &n.red, &n.green, &n.blue].map(|handle| {
                handle
                    .current_id()
                    .filter(|&id| tree.node(id).is_some_and(|node| node.enabled))
                    .and_then(|id| curve_from_snapshot(tree, id))
            });
            // Samples are packed as master, R, G and B at each of 32 uniformly spaced knots.
            const NAMES: [&str; 32] = [
                "k0", "k1", "k2", "k3", "k4", "k5", "k6", "k7", "k8", "k9", "k10", "k11", "k12", "k13", "k14", "k15",
                "k16", "k17", "k18", "k19", "k20", "k21", "k22", "k23", "k24", "k25", "k26", "k27", "k28", "k29",
                "k30", "k31",
            ];
            let values = NAMES
                .into_iter()
                .enumerate()
                .map(|(i, name)| {
                    let x = i as f64 / (NAMES.len() - 1) as f64;
                    let values = std::array::from_fn(|index| {
                        curves[index]
                            .as_ref()
                            .and_then(|curve| curve.sample(x))
                            .filter(|value| value.is_finite())
                            .unwrap_or(x)
                            .clamp(0.0, 1.0) as f32
                    });
                    (name, Color(values))
                })
                .collect();
            Settings {
                kind: Kind::Curves,
                values,
                map: None,
                lut_file: None,
            }
        }
        AppNode::FxHsl(n) => {
            read!(n, Hsl, hue => float!(n.hue), saturation => float!(n.saturation), lightness => float!(n.lightness))
        }
        AppNode::FxLevels(n) => read!(n, Levels, input_black => float!(n.input_black),
            input_white => float!(n.input_white), gamma => float!(n.gamma),
            output_black => float!(n.output_black), output_white => float!(n.output_white)),
        AppNode::FxBloom(n) => {
            let downsample = match read(values, &n.quality).as_str() {
                "Low" => 8,
                "High" => 2,
                _ => 4,
            };
            read!(n, Bloom, threshold => float!(n.threshold), intensity => float!(n.intensity),
                radius => float!(n.radius), downsample => Int(downsample))
        }
        AppNode::FxLensFlare(n) => read!(n, LensFlare, style => mode(FLARE_STYLES, read(values, &n.style).as_str()),
            threshold => float!(n.threshold), intensity => float!(n.intensity), size => float!(n.size)),
        AppNode::FxBlur(n) => read!(n, Blur, blur_type => mode(BLUR_TYPES, read(values, &n.blur_type).as_str()),
            radius => float!(n.radius), angle => float!(n.angle), center => point!(n.center)),
        AppNode::FxChromatic(n) => read!(n, Chromatic, amount => float!(n.amount),
            radial_intensity => float!(n.radial_intensity), center => point!(n.center)),
        AppNode::FxVignette(n) => read!(n, Vignette, intensity => float!(n.intensity),
            radius => float!(n.radius), softness => float!(n.softness), center => point!(n.center)),
        AppNode::FxEdge(n) => read!(n, Edge, strength => float!(n.strength), radius => float!(n.radius),
            overlay => Bool(read(values, &n.overlay)), denoise => float!(n.denoise),
            color_mode => mode(EDGE_COLORS, read(values, &n.color_mode).as_str()), edge_color => rgba(read(values, &n.edge_color))),
        AppNode::FxChromaKey(n) => read!(n, ChromaKey, hue_low => float!(n.hue_low), hue_high => float!(n.hue_high),
            sat_low => float!(n.sat_low), sat_high => float!(n.sat_high), value_low => float!(n.value_low), value_high => float!(n.value_high),
            softness => float!(n.softness), preview => Bool(read(values, &n.preview))),
        AppNode::FxExtract(n) => read!(n, Extract, mode => mode(EXTRACT_TYPES, read(values, &n.mode).as_str()),
            low => float!(n.low), high => float!(n.high), softness => float!(n.softness), preview => Bool(read(values, &n.preview))),
        AppNode::FxColorKey(n) => {
            let mut settings = read!(n, ColorKey, tolerance => float!(n.tolerance), softness => float!(n.softness), preview => Bool(read(values, &n.preview)));
            let mut uniforms = settings.values.to_vec();
            let mut colors = Vec::new();
            let mut next = n
                .colors
                .current_id()
                .and_then(|id| engine.nodes.get(id))
                .and_then(|folder| folder.node_data().first_child);
            while let Some(child) = next.and_then(|id| engine.nodes.get(id)) {
                next = child.node_data().next_sibling;
                if let AppNode::Parameter(key) = child
                    && crate::media::routing_enabled(engine, key.as_ref())
                    && let Some(color) = golden_core::parameter::Color::from_param_value(
                        values.get(&key.id()).unwrap_or_else(|| key.get()),
                    )
                {
                    colors.push(rgba(color));
                    if colors.len() == MAX_KEY_COLORS {
                        break;
                    }
                }
            }
            uniforms.push(("key_count", Int(colors.len() as i32)));
            const KEYS: [&str; MAX_KEY_COLORS] = ["key0", "key1", "key2", "key3", "key4", "key5", "key6", "key7"];
            uniforms.extend(
                KEYS.into_iter()
                    .enumerate()
                    .map(|(index, name)| (name, colors.get(index).copied().unwrap_or(Color([0.0; 4])))),
            );
            settings.values = uniforms.into();
            settings
        }
        AppNode::FxNoiseReduction(n) => {
            read!(n, NoiseReduction, amount => float!(n.amount), radius => float!(n.radius), detail => float!(n.detail))
        }
        AppNode::FxFilmGrain(n) => read!(n, FilmGrain, mode => mode(GRAIN_TYPES, read(values, &n.mode).as_str()),
            amount => float!(n.amount), size => float!(n.size), rate => float!(n.rate)),
        AppNode::FxThreshold(n) => {
            read!(n, Threshold, cutoff => float!(n.cutoff), softness => float!(n.softness), matte => Bool(read(values, &n.matte)))
        }
        AppNode::FxDelay(n) => {
            let rgb = read(values, &n.rgb_feedback);
            let feedback = read(values, &n.feedback) as f32;
            let [r, g, b] = if read(values, &n.separate_rgb) {
                [rgb.x as f32, rgb.y as f32, rgb.z as f32]
            } else {
                [feedback; 3]
            };
            read!(n, Delay, feedback_r => Float(r), feedback_g => Float(g), feedback_b => Float(b),
                scale => float!(n.scale), rotation => float!(n.rotation), offset => point!(n.offset))
        }
        AppNode::FxFeedbackLoop(n) => read!(n, FeedbackLoop, feedback => float!(n.feedback),
            source_opacity => float!(n.source_opacity), blend => mode(FEEDBACK_BLENDS, read(values, &n.blend).as_str()),
            zoom => float!(n.zoom), rotation => float!(n.rotation), offset => point!(n.offset), pivot => point!(n.pivot),
            edges => mode(FEEDBACK_EDGES, read(values, &n.edges).as_str()), blur => float!(n.blur),
            hue_shift => float!(n.hue_shift), saturation => float!(n.saturation)),
        AppNode::FxOpticalFlow(n) => read!(n, OpticalFlow, mode => mode(FLOW_TYPES, read(values, &n.mode).as_str()),
            threshold => float!(n.threshold), blur => float!(n.blur), strength => float!(n.strength)),
        AppNode::FxKaleidoscope(n) => {
            read!(n, Kaleidoscope, segments => Int(read(values, &n.segments)), rotation => float!(n.rotation), center => point!(n.center))
        }
        AppNode::FxMirror(n) => {
            read!(n, Mirror, horizontal => Bool(read(values, &n.horizontal)), vertical => Bool(read(values, &n.vertical)), anchor => point!(n.anchor))
        }
        AppNode::FxLut(n) => Settings {
            lut_file: (read(values, &n.preset).as_str() == "Custom")
                .then(|| {
                    crate::media::assets::parse_file(read(values, &n.file).as_str())
                        .ok()
                        .flatten()
                })
                .flatten(),
            ..read!(n, Lut, intensity => float!(n.intensity), space => mode(LUT_SPACES, read(values, &n.space).as_str()),
                preset => mode(LUT_PRESETS, read(values, &n.preset).as_str()),
                image_layout => Int(if read(values, &n.file).as_str().to_ascii_lowercase().ends_with(".cube") { 0 }
                    else if read(values, &n.image_layout).as_str() == LUT_LAYOUTS[0] { 1 } else { 2 }))
        },
        AppNode::FxPixelate(n) => read!(n, Pixelate, block_size => Int(read(values, &n.block_size))),
        AppNode::FxDisplacement(n) => Settings {
            map: Some(n.map.get_ref().uuid).filter(|uuid| !uuid.0.is_nil()),
            ..read!(n, Displacement, amount => point!(n.amount),
                map_mode => mode(MAP_TYPES, read(values, &n.map_mode).as_str()), edges => mode(EDGES, read(values, &n.edges).as_str()))
        },
        AppNode::FxPixelSorting(n) => read!(n, PixelSorting, axis => mode(AXES, read(values, &n.axis).as_str()),
            reverse => Bool(read(values, &n.reverse)), low => float!(n.low), high => float!(n.high), span => Int(read(values, &n.span)),
            mode => mode(SORT_TYPES, read(values, &n.mode).as_str()), feedback => float!(n.feedback)),
        AppNode::FxStrobe(n) => {
            let color = read(values, &n.off_color);
            read!(n, Strobe, rate => float!(n.rate), duty => float!(n.duty), phase => float!(n.phase),
                off_mode => mode(STROBE_TYPES, read(values, &n.off_mode).as_str()),
                off_color => Color([color.red as f32, color.green as f32, color.blue as f32, color.alpha as f32]))
        }
        _ => return None,
    })
}
