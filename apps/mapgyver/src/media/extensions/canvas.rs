//! Authored brush strokes and the bounded packed Wasm canvas contract.
use crate::app::{AppEngine, AppNode};
use crate::media::{
    MediaNode, authoring,
    protocol::{MarkSample, MediaEditResult, MediaId},
    sequence::animation::Samples,
    source_parameters::children,
};
use golden_core::{
    application::ProductionRuntime,
    extensions::{AuthoredField, AuthoredFieldValue, AuthoredRowValues, ChoiceRequest, PackedScalar},
    parameter::ParamValue,
};
use golden_video::{
    LinearColor, Opacity,
    plan::{
        BlendMode, CanvasPaint, CanvasPattern, CanvasPrimitive, Layer, LayerSource, MAX_CANVAS_PRIMITIVES, Pattern,
        SampleFilter,
    },
};

use super::{
    AuthoredDefinition, Cardinality, ContractDescriptor, ContractKey, ContractResult, DiagnosticPhase, ExecutionClass,
    ExtensionBuilder, FallbackPolicy, FeatureBudget, LocalId, NativeSchema, Node, NodeId, Participation,
    PreparationPolicy, QualifiedId, RetirementPolicy, Schema, SelectionScope, document, invalid,
};
use std::sync::OnceLock;

const MAX_STROKES: u32 = 16;
const MAX_SAMPLES: u32 = 32;
const RECORD_LEN: usize = 9;
const MAX_VALUES: u32 = MAX_STROKES * MAX_SAMPLES * RECORD_LEN as u32;
const MAX_BYTES: u32 = MAX_VALUES * size_of::<f64>() as u32;
const RADIUS: std::ops::RangeInclusive<f64> = 0.001..=0.25;
const UNIT: std::ops::RangeInclusive<f64> = 0.0..=1.0;

pub(super) fn key() -> &'static ContractKey {
    static KEY: OnceLock<ContractKey> = OnceLock::new();
    KEY.get_or_init(|| "mapgyver.media.render-canvas@1".parse().unwrap())
}

pub(super) fn register(builder: &mut ExtensionBuilder<'_>) -> ContractResult<()> {
    let schema = packed_schema();
    let decision = builder.decision(
        ContractDescriptor {
            owner: "mapgyver".parse().unwrap(),
            key: key().clone(),
            minor: 0,
            documentation: concat!(
                "Prepare ordered feathered marks from authored stroke samples. Input records have nine f64 values ",
                "x, y, pressure, radius, hardness, red, green, blue, alpha. Output records have nine f64 values ",
                "center x, center y, horizontal radius, vertical radius, hardness, red, green, blue, alpha. ",
                "Coordinates are normalized and colors are straight linear RGBA."
            )
            .into(),
            input: schema.document().clone(),
            output: schema.document().clone(),
            contribution: None,
            cardinality: Cardinality::Single,
            participation: [Participation::Provide].into(),
            selection: SelectionScope::None,
            classes: [ExecutionClass::Rust, ExecutionClass::Wasm].into(),
            budget: FeatureBudget {
                max_input_bytes: MAX_BYTES,
                max_output_bytes: MAX_BYTES,
                timeout_ms: 50,
            },
            permissions: Vec::new(),
            default_implementation: None,
            fallback: FallbackPolicy::RejectInvocation,
            preparation: PreparationPolicy::Prepare,
            retirement: RetirementPolicy::Cancel,
        },
        packed_schema(),
        schema,
    )?;
    builder.builtin(&decision, "mapgyver:empty-canvas".parse().unwrap(), |values| {
        if values.is_empty() {
            Ok(Vec::new())
        } else {
            Err("The empty canvas renderer accepts no stroke samples".into())
        }
    })
}

fn packed_schema() -> NativeSchema<Vec<f64>> {
    NativeSchema::checked(
        document(Schema::PackedArray {
            element: PackedScalar::F64,
            min_items: 0,
            max_items: MAX_VALUES,
        }),
        |values: &Vec<f64>| {
            if values.len() > MAX_VALUES as usize
                || !values.len().is_multiple_of(RECORD_LEN)
                || values.iter().any(|value| !value.is_finite())
            {
                return Err(invalid(DiagnosticPhase::Invoke, "invalid packed canvas mark records"));
            }
            Ok(())
        },
    )
}

#[derive(Clone, PartialEq)]
pub(in crate::media) struct Source {
    renderer: QualifiedId,
    records: Vec<f64>,
}

impl Source {
    pub(in crate::media) fn prepare(&self, runtime: &ProductionRuntime<AppNode>) -> ContractResult<Vec<Layer>> {
        let output = runtime.invoke_extension_decision::<_, Vec<f64>>(
            key(),
            ChoiceRequest::Keyed(&self.renderer),
            self.records.clone(),
        )?;
        output
            .output
            .chunks(MAX_CANVAS_PRIMITIVES * RECORD_LEN)
            .map(|batch| {
                let primitives = batch
                    .chunks_exact(RECORD_LEN)
                    .map(|mark| {
                        let [x, y, rx, ry, hardness, r, g, b, a] = <[f64; RECORD_LEN]>::try_from(mark).unwrap();
                        if ![x, y, hardness, r, g, b, a].iter().all(|value| UNIT.contains(value))
                            || ![rx, ry].iter().all(|radius| (1.0 / 16384.0..=0.25).contains(radius))
                        {
                            return Err(invalid(
                                DiagnosticPhase::Invoke,
                                "canvas mark is outside its geometric or paint bounds",
                            ));
                        }
                        let color = LinearColor::from_straight(r as f32, g as f32, b as f32, a as f32).unwrap();
                        CanvasPrimitive::feathered_ellipse_at(
                            [x as f32, y as f32],
                            [rx as f32, ry as f32],
                            Opacity::new(hardness as f32).unwrap(),
                            CanvasPaint::solid(color),
                        )
                        .ok_or_else(|| invalid(DiagnosticPhase::Invoke, "canvas mark cannot be placed"))
                    })
                    .collect::<ContractResult<Vec<_>>>()?;
                let pattern = CanvasPattern::new(primitives)
                    .ok_or_else(|| invalid(DiagnosticPhase::Invoke, "canvas mark batch exceeds the Video limits"))?;
                Ok(Layer {
                    source: LayerSource::Pattern(Pattern::Canvas(pattern)),
                    opacity: Opacity::OPAQUE,
                    opacity_envelope: None,
                    blend: BlendMode::Normal,
                    filter: SampleFilter::Linear,
                    mapping: None,
                })
            })
            .collect()
    }
}

pub(super) fn validate_fields(fields: &[AuthoredField]) -> ContractResult<()> {
    let failure = || {
        invalid(
            DiagnosticPhase::Prepare,
            "canvas settings require a brush and bounded ordered strokes with typed sample rows",
        )
    };
    let Some(AuthoredDefinition::Folder {
        can_be_disabled: false,
        fields: brush,
    }) = declared(fields, "brush")
    else {
        return Err(failure());
    };
    let Some(AuthoredDefinition::Collection {
        min_rows: 0,
        max_rows: 1..=MAX_STROKES,
        fields: strokes,
    }) = declared(fields, "strokes")
    else {
        return Err(failure());
    };
    let Some(AuthoredDefinition::Collection {
        min_rows: 1,
        max_rows: 1..=MAX_SAMPLES,
        fields: samples,
    }) = declared(strokes, "samples")
    else {
        return Err(failure());
    };
    if fields.len() != 2
        || brush.len() != 3
        || strokes.len() != 4
        || samples.len() != 2
        || Brush::read(|id| default(brush, id)).is_none()
        || Brush::read(|id| default(strokes, id)).is_none()
        || sample_values(default(samples, "position"), default(samples, "pressure")).is_none()
    {
        return Err(failure());
    }
    Ok(())
}

pub(super) fn validate_view_actions(
    fields: &[AuthoredField],
    actions: &[super::ExtensionViewportAction],
) -> ContractResult<()> {
    use super::ExtensionViewportAction::{Command, Stroke};
    let Some(AuthoredDefinition::Collection { fields: strokes, .. }) = declared(fields, "strokes") else {
        unreachable!("validated canvas fields");
    };
    let Some(AuthoredDefinition::Collection { max_rows, .. }) = declared(strokes, "samples") else {
        unreachable!("validated canvas sample fields");
    };
    if actions.iter().any(|action| match action {
        Stroke { id, max_samples, .. } => id.as_str() != "brush" || max_samples > max_rows,
        Command { id, .. } => id.as_str() != "clear",
        super::ExtensionViewportAction::Pointer { .. } => true,
    }) {
        return Err(invalid(
            DiagnosticPhase::Prepare,
            "invalid canvas editor action or stroke limit",
        ));
    }
    Ok(())
}

fn declared<'a>(fields: &'a [AuthoredField], id: &str) -> Option<&'a AuthoredDefinition> {
    fields
        .iter()
        .find(|field| field.required && field.id.as_str() == id)
        .map(|field| &field.definition)
}

fn default(fields: &[AuthoredField], id: &str) -> Option<ParamValue> {
    let AuthoredDefinition::Parameter { default, .. } = declared(fields, id)? else {
        return None;
    };
    Some(default.clone())
}

struct Brush {
    color: [f64; 4],
    radius: f64,
    hardness: f64,
}

impl Brush {
    fn read(value: impl Fn(&str) -> Option<ParamValue>) -> Option<Self> {
        let ParamValue::Color(r, g, b, a) = value("color")? else {
            return None;
        };
        let ParamValue::Float(radius) = value("radius")? else {
            return None;
        };
        let ParamValue::Float(hardness) = value("hardness")? else {
            return None;
        };
        let color = [r, g, b, a];
        (RADIUS.contains(&radius) && UNIT.contains(&hardness) && color.iter().all(|value| UNIT.contains(value)))
            .then_some(Self {
                color,
                radius,
                hardness,
            })
    }
}

fn sample_values(position: Option<ParamValue>, pressure: Option<ParamValue>) -> Option<[f64; 3]> {
    let (Some(ParamValue::Vec2(x, y)), Some(ParamValue::Float(pressure))) = (position, pressure) else {
        return None;
    };
    let sample = [x, y, pressure];
    sample.iter().all(|value| UNIT.contains(value)).then_some(sample)
}

fn field(engine: &AppEngine, parent: NodeId, id: &str) -> Option<NodeId> {
    children(engine, parent)
        .find(|node| node.node_data().meta.decl_id.0.as_str() == id)
        .map(Node::id)
}

fn read(engine: &AppEngine, parent: NodeId, id: &str, values: &Samples) -> Option<ParamValue> {
    let node = field(engine, parent, id)?;
    values
        .get(&node)
        .cloned()
        .or_else(|| engine.nodes.get(node)?.engine_param_snapshot().map(|param| param.value))
}

pub(super) fn capture(engine: &AppEngine, settings: NodeId, renderer: QualifiedId, values: &Samples) -> Option<Source> {
    let strokes = field(engine, settings, "strokes")?;
    let mut records = Vec::new();
    for stroke in children(engine, strokes) {
        let brush = Brush::read(|id| read(engine, stroke.id(), id, values))?;
        let samples = field(engine, stroke.id(), "samples")?;
        for sample in children(engine, samples) {
            let [x, y, pressure] = sample_values(
                read(engine, sample.id(), "position", values),
                read(engine, sample.id(), "pressure", values),
            )?;
            records.extend([x, y, pressure, brush.radius, brush.hardness]);
            records.extend(brush.color);
        }
    }
    Some(Source { renderer, records })
}

fn stroke_target(engine: &AppEngine, media: MediaId) -> Result<(&MediaNode, NodeId, NodeId), String> {
    let (id, _) = authoring::media(engine, media)?;
    let Some(AppNode::Media(media)) = engine.nodes.get(id) else {
        return Err("The source is not a canvas".into());
    };
    let settings = super::canvas_settings(engine, media).ok_or("The canvas source is unavailable")?;
    let strokes = field(engine, settings, "strokes").ok_or("Canvas stroke collection is missing")?;
    Ok((media, settings, strokes))
}

pub(in crate::media) fn append(
    engine: &mut AppEngine,
    media: MediaId,
    samples: Vec<MarkSample>,
) -> Result<MediaEditResult, String> {
    if !(1..=MAX_SAMPLES as usize).contains(&samples.len()) {
        return Err(format!("A stroke requires 1..={MAX_SAMPLES} samples"));
    }
    let (_, settings, strokes) = stroke_target(engine, media)?;
    let brush = field(engine, settings, "brush").ok_or("Canvas brush is missing")?;
    let brush = Brush::read(|id| read(engine, brush, id, &Samples::new())).ok_or("Canvas brush values are invalid")?;
    let [r, g, b, a] = brush.color;
    let points = samples
        .into_iter()
        .map(|sample| {
            let [x, y] = sample.position;
            if ![x, y, sample.pressure].iter().all(|value| UNIT.contains(value)) {
                return Err("Stroke position and pressure must be normalized");
            }
            Ok(AuthoredRowValues::from([
                (local("position"), AuthoredFieldValue::Parameter(ParamValue::Vec2(x, y))),
                (
                    local("pressure"),
                    AuthoredFieldValue::Parameter(ParamValue::Float(sample.pressure)),
                ),
            ]))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let values = AuthoredRowValues::from([
        (
            local("color"),
            AuthoredFieldValue::Parameter(ParamValue::Color(r, g, b, a)),
        ),
        (
            local("radius"),
            AuthoredFieldValue::Parameter(ParamValue::Float(brush.radius)),
        ),
        (
            local("hardness"),
            AuthoredFieldValue::Parameter(ParamValue::Float(brush.hardness)),
        ),
        (local("samples"), AuthoredFieldValue::Collection(points)),
    ]);
    let (_, edit) = engine
        .prepare_authored_collection_append(strokes, "Stroke", values)
        .map_err(|error| error.to_string())?;
    engine.edits.push(edit);
    Ok(MediaEditResult::Changed)
}

pub(in crate::media) fn clear(engine: &mut AppEngine, media: MediaId) -> Result<MediaEditResult, String> {
    let (_, _, strokes) = stroke_target(engine, media)?;
    for edit in engine
        .prepare_authored_collection_clear(strokes)
        .map_err(|error| error.to_string())?
    {
        engine.edits.push(edit);
    }
    Ok(MediaEditResult::Changed)
}

fn local(id: &str) -> LocalId {
    id.parse().unwrap()
}
