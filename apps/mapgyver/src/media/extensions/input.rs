//! Required typed parameter paths shared by package input adapters.
use super::{AppEngine, AuthoredDefinition, LocalId, Node, NodeId, ParamValue};
use crate::media::source_parameters::children;
use golden_core::extensions::AuthoredField;

pub(super) fn declared_field<'a>(fields: &'a [AuthoredField], path: &[LocalId]) -> Option<&'a AuthoredDefinition> {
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

pub(super) fn live_field(engine: &AppEngine, parent: NodeId, path: &[LocalId]) -> Option<NodeId> {
    path.iter().try_fold(parent, |parent, id| {
        children(engine, parent)
            .find(|node| node.node_data().meta.decl_id.0.as_str() == id.as_str())
            .map(Node::id)
    })
}

pub(super) fn declared_field_or_addition<'a>(
    fields: &'a [AuthoredField],
    path: &[LocalId],
) -> Option<&'a AuthoredDefinition> {
    let (id, folders) = path.split_last()?;
    let fields = if folders.is_empty() {
        fields
    } else {
        let AuthoredDefinition::Folder { fields, .. } = declared_field(fields, folders)? else {
            return None;
        };
        fields
    };
    fields
        .iter()
        .find(|field| field.id == *id && (field.required || field.compatible_addition == Some(true)))
        .map(|field| &field.definition)
}

pub(super) fn choice_lane(value: &ParamValue, keys: &[LocalId]) -> Option<f32> {
    let ParamValue::Enum(key) = value else { return None };
    Some(
        keys.iter()
            .position(|choice| choice.as_str() == key)
            .map_or(0., |index| (index + 1) as f32),
    )
}

pub(super) struct Lanes {
    pub(super) values: [f64; 4],
    pub(super) count: usize,
}

impl Lanes {
    pub(super) fn from_value(value: &ParamValue) -> Option<Self> {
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
