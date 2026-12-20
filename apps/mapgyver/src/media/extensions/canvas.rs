//! Package-declared authored inputs and the bounded canvas Wasm contract.
use crate::app::{AppEngine, AppNode};
use crate::media::{sequence::animation::Samples, source_parameters::children};
use golden_core::{
    application::ProductionRuntime,
    extensions::{AuthoredField, ChoiceRequest, PackedScalar},
    parameter::ParamValue,
};
use golden_video::{
    Extent2D, LinearColor, Opacity,
    plan::{
        BlendMode, CanvasPaint, CanvasPattern, CanvasPrimitive, Layer, LayerSource, MAX_CANVAS_PRIMITIVES, Pattern,
        SampleFilter,
    },
};
use serde::Deserialize;

use super::{
    AuthoredDefinition, Cardinality, ContractDescriptor, ContractKey, ContractResult, DiagnosticPhase, ExecutionClass,
    ExtensionBuilder, FallbackPolicy, FeatureBudget, LocalId, NativeSchema, Node, NodeId, Participation,
    PreparationPolicy, QualifiedId, RetirementPolicy, Schema, SelectionScope, document, field, invalid, string,
};
use std::sync::OnceLock;

const MAX_MARKS: u32 = 512;
const MARK_WIDTH: usize = 9;
const MAX_MARK_VALUES: u32 = MAX_MARKS * MARK_WIDTH as u32;
const EXTENT_WIDTH: u32 = 2;
const MAX_INPUT_VALUES: u32 = MAX_MARK_VALUES + EXTENT_WIDTH;
const MAX_COLLECTION_DEPTH: u32 = 4;
const UNIT: std::ops::RangeInclusive<f64> = 0.0..=1.0;

pub(super) fn key() -> &'static ContractKey {
    static KEY: OnceLock<ContractKey> = OnceLock::new();
    KEY.get_or_init(|| "mapgyver.media.render-canvas@2".parse().unwrap())
}

pub(super) fn register(builder: &mut ExtensionBuilder<'_>) -> ContractResult<()> {
    let input = NativeSchema::checked(packed_schema(EXTENT_WIDTH, MAX_INPUT_VALUES), |values: &Vec<f64>| {
        if !(EXTENT_WIDTH as usize..=MAX_INPUT_VALUES as usize).contains(&values.len())
            || values.iter().any(|value| !value.is_finite())
        {
            return Err(invalid(DiagnosticPhase::Invoke, "invalid packed canvas input"));
        }
        Ok(())
    });
    let output = NativeSchema::checked(packed_schema(0, MAX_MARK_VALUES), |values: &Vec<f64>| {
        if values.len() > MAX_MARK_VALUES as usize
            || !values.len().is_multiple_of(MARK_WIDTH)
            || values.iter().any(|value| !value.is_finite())
        {
            return Err(invalid(DiagnosticPhase::Invoke, "invalid packed canvas mark records"));
        }
        Ok(())
    });
    let decision = builder.decision(
        ContractDescriptor {
            owner: "mapgyver".parse().unwrap(),
            key: key().clone(),
            minor: 0,
            documentation: concat!(
                "Prepare ordered feathered marks. Input starts with width and height in pixels, followed by f64 records ",
                "defined in the media source's canvasInput. Output records have nine f64 values ",
                "center x, center y, horizontal radius, vertical radius, hardness, red, green, blue, alpha. ",
                "Coordinates are normalized and colors are straight linear RGBA."
            )
            .into(),
            input: input.document().clone(),
            output: output.document().clone(),
            contribution: None,
            cardinality: Cardinality::Single,
            participation: [Participation::Provide].into(),
            selection: SelectionScope::None,
            classes: [ExecutionClass::Rust, ExecutionClass::Wasm].into(),
            budget: FeatureBudget {
                max_input_bytes: MAX_INPUT_VALUES * size_of::<f64>() as u32,
                max_output_bytes: MAX_MARK_VALUES * size_of::<f64>() as u32,
                timeout_ms: 50,
            },
            permissions: Vec::new(),
            default_implementation: None,
            fallback: FallbackPolicy::RejectInvocation,
            preparation: PreparationPolicy::Prepare,
            retirement: RetirementPolicy::Cancel,
        },
        input,
        output,
    )?;
    builder.builtin(&decision, "mapgyver:empty-canvas".parse().unwrap(), |values| {
        if values.len() == EXTENT_WIDTH as usize {
            Ok(Vec::new())
        } else {
            Err("The empty canvas renderer accepts only the extent".into())
        }
    })
}

fn packed_schema(min_items: u32, max_items: u32) -> super::SchemaDocument {
    document(Schema::PackedArray {
        element: PackedScalar::F64,
        min_items,
        max_items,
    })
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
            .chunks(MAX_CANVAS_PRIMITIVES * MARK_WIDTH)
            .map(|batch| {
                let primitives = batch
                    .chunks_exact(MARK_WIDTH)
                    .map(|mark| {
                        let [x, y, rx, ry, hardness, r, g, b, a] = <[f64; MARK_WIDTH]>::try_from(mark).unwrap();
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

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct InputBinding {
    collections: Vec<Vec<LocalId>>,
    parameters: Vec<InputParameter>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct InputParameter {
    scope: usize,
    path: Vec<LocalId>,
}

pub(super) fn input_binding_schema() -> Schema {
    let path = || Schema::List {
        min_items: 1,
        max_items: 8,
        item: Box::new(string(64)),
    };
    Schema::Record {
        fields: vec![
            field(
                "collections",
                Schema::List {
                    min_items: 1,
                    max_items: MAX_COLLECTION_DEPTH,
                    item: Box::new(path()),
                },
            ),
            field(
                "parameters",
                Schema::List {
                    min_items: 1,
                    max_items: 32,
                    item: Box::new(Schema::Record {
                        fields: vec![
                            field(
                                "scope",
                                Schema::Integer {
                                    min: 0,
                                    max: i64::from(MAX_COLLECTION_DEPTH),
                                },
                            ),
                            field("path", path()),
                        ],
                    }),
                },
            ),
        ],
    }
}

impl InputBinding {
    pub(super) fn validate(&self, fields: &[AuthoredField]) -> ContractResult<()> {
        let reject = |message| invalid(DiagnosticPhase::Prepare, message);
        let mut scopes = vec![fields];
        let mut max_records = 1u32;
        for path in &self.collections {
            let Some(AuthoredDefinition::Collection {
                fields: row, max_rows, ..
            }) = declared_field(scopes[scopes.len() - 1], path)
            else {
                return Err(reject(
                    "Each canvas collection path must reach a required ordered collection",
                ));
            };
            max_records = max_records.saturating_mul(*max_rows);
            scopes.push(row);
        }
        let mut record_width = 0u32;
        for parameter in &self.parameters {
            let Some(AuthoredDefinition::Parameter { default, .. }) = scopes
                .get(parameter.scope)
                .and_then(|fields| declared_field(fields, &parameter.path))
            else {
                return Err(reject(
                    "Each canvas parameter path must reach a required parameter in its declared scope",
                ));
            };
            let lanes = Lanes::from_value(default).ok_or_else(|| {
                reject("Canvas inputs support finite Float, Int, Bool, Vec2, Vec3 and Color parameters")
            })?;
            record_width += lanes.count as u32;
        }
        if max_records.saturating_mul(record_width) > MAX_INPUT_VALUES - EXTENT_WIDTH {
            return Err(reject("The expanded canvas input exceeds the packed value limit"));
        }
        Ok(())
    }

    pub(super) fn capture(
        &self,
        engine: &AppEngine,
        settings: NodeId,
        renderer: QualifiedId,
        extent: Extent2D,
        values: &Samples,
    ) -> Result<Source, String> {
        let mut records = vec![f64::from(extent.width()), f64::from(extent.height())];
        self.pack(engine, values, &mut vec![settings], &self.collections, &mut records)?;
        Ok(Source { renderer, records })
    }

    fn pack(
        &self,
        engine: &AppEngine,
        values: &Samples,
        scopes: &mut Vec<NodeId>,
        collections: &[Vec<LocalId>],
        records: &mut Vec<f64>,
    ) -> Result<(), String> {
        if let Some((path, nested)) = collections.split_first() {
            let collection = live_field(engine, scopes[scopes.len() - 1], path)
                .ok_or("A declared canvas collection is unavailable")?;
            for row in children(engine, collection) {
                scopes.push(row.id());
                self.pack(engine, values, scopes, nested, records)?;
                scopes.pop();
            }
        } else {
            for parameter in &self.parameters {
                let node = scopes
                    .get(parameter.scope)
                    .and_then(|&scope| live_field(engine, scope, &parameter.path))
                    .ok_or("A declared canvas parameter is unavailable")?;
                let lanes = match values.get(&node) {
                    Some(value) => Lanes::from_value(value),
                    None => engine
                        .nodes
                        .get(node)
                        .and_then(Node::engine_param_snapshot)
                        .and_then(|parameter| Lanes::from_value(&parameter.value)),
                }
                .ok_or("A declared canvas parameter has an invalid value")?;
                if records.len() + lanes.count > MAX_INPUT_VALUES as usize {
                    return Err("The captured canvas input exceeds the packed value limit".into());
                }
                records.extend_from_slice(&lanes.values[..lanes.count]);
            }
        }
        Ok(())
    }
}

fn declared_field<'a>(fields: &'a [AuthoredField], path: &[LocalId]) -> Option<&'a AuthoredDefinition> {
    let (id, rest) = path.split_first()?;
    let definition = &fields
        .iter()
        .find(|field| field.required && field.id == *id)?
        .definition;
    match (definition, rest) {
        (_, []) => Some(definition),
        (AuthoredDefinition::Folder { fields, .. }, rest) => declared_field(fields, rest),
        _ => None,
    }
}

fn live_field(engine: &AppEngine, parent: NodeId, path: &[LocalId]) -> Option<NodeId> {
    path.iter().try_fold(parent, |parent, id| {
        children(engine, parent)
            .find(|node| node.node_data().meta.decl_id.0.as_str() == id.as_str())
            .map(Node::id)
    })
}

struct Lanes {
    values: [f64; 4],
    count: usize,
}

impl Lanes {
    fn from_value(value: &ParamValue) -> Option<Self> {
        let (values, count) = match *value {
            ParamValue::Float(value) => ([value, 0.0, 0.0, 0.0], 1),
            ParamValue::Int(value) => ([f64::from(value), 0.0, 0.0, 0.0], 1),
            ParamValue::Bool(value) => ([f64::from(u8::from(value)), 0.0, 0.0, 0.0], 1),
            ParamValue::Vec2(x, y) => ([x, y, 0.0, 0.0], 2),
            ParamValue::Vec3(x, y, z) => ([x, y, z, 0.0], 3),
            ParamValue::Color(r, g, b, a) => ([r, g, b, a], 4),
            _ => return None,
        };
        values[..count]
            .iter()
            .all(|value| value.is_finite())
            .then_some(Self { values, count })
    }
}
