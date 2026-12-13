use std::{collections::BTreeMap, sync::Arc};

use golden_core::{
    node::{DeclId, Node, NodeId},
    parameter::{ParamValue, Parameter, ParameterChangeCheck, RangeConstraint},
    process_ctx::ProcessCtx,
};
use golden_video::shader::{FragmentFormat, FragmentUniform, UniformValue};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::app::{AppEngine, AppNode};
use crate::media::{
    protocol::{ChannelReference, MediaEditResult},
    source_parameters::{self, Declared},
};

const FOLDER: &str = "parameters/shader_uniforms";
const PREFIX: &str = "parameters/shader_uniforms/";

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct ShaderUniformRow {
    pub name: String,
    pub label: String,
    #[ts(type = "number | null")]
    pub parameter: Option<NodeId>,
}

#[cfg(all(windows, feature = "native-video"))]
pub(in crate::media) type Values = Arc<BTreeMap<String, ParamValue>>;

pub(in crate::media) fn is_uniform(decl_id: &str) -> bool {
    decl_id.starts_with(PREFIX) || decl_id == FOLDER
}

fn existing(engine: &AppEngine, parent: NodeId) -> impl Iterator<Item = &crate::app::AppNode> {
    let mut pending = source_parameters::children(engine, parent)
        .filter(|node| is_uniform(&node.node_data().meta.decl_id.0))
        .collect::<Vec<_>>();
    pending.reverse();
    std::iter::from_fn(move || {
        let node = pending.pop()?;
        if node.get_type() == "folder" {
            let at = pending.len();
            pending.extend(
                source_parameters::children(engine, node.id())
                    .filter(|node| is_uniform(&node.node_data().meta.decl_id.0)),
            );
            pending[at..].reverse();
        }
        Some(node)
    })
}

pub(crate) fn inspect(engine: &AppEngine, reference: ChannelReference) -> Result<MediaEditResult, String> {
    let id = crate::media::authoring::channel_id(engine, reference)?;
    let Some(AppNode::MediaChannel(channel)) = engine.nodes.get(id) else {
        return Err("Expected a Shader channel".into());
    };
    if channel.kind() != crate::media::protocol::MediaKind::Shader {
        return Err("Expected a Shader channel".into());
    }
    let parent = source_parameters::parameters(engine, id).ok_or("Shader Parameters are missing")?;
    let rows = existing(engine, parent)
        .filter_map(|node| {
            let AppNode::Parameter(parameter) = node else {
                return None;
            };
            let name = parameter.node_data().meta.decl_id.0.strip_prefix(PREFIX)?;
            Some(ShaderUniformRow {
                name: name.into(),
                label: parameter.node_data().meta.label.clone(),
                parameter: Some(parameter.id()),
            })
        })
        .collect();
    #[cfg(all(windows, feature = "native-video"))]
    let revision = channel.shader_file_revision();
    #[cfg(not(all(windows, feature = "native-video")))]
    let revision = None;
    Ok(MediaEditResult::ShaderUniforms { rows, revision })
}

#[cfg(all(windows, feature = "native-video"))]
pub(in crate::media) fn parameters(engine: &AppEngine, channel: NodeId) -> impl Iterator<Item = &Parameter> {
    source_parameters::parameters(engine, channel)
        .into_iter()
        .flat_map(|parent| existing(engine, parent))
        .filter_map(|node| match node {
            AppNode::Parameter(parameter) => Some(parameter.as_ref()),
            _ => None,
        })
}

#[cfg(all(windows, feature = "native-video"))]
pub(in crate::media) fn capture_with_samples(
    engine: &AppEngine,
    channel: NodeId,
    values: &crate::media::sequence::animation::Samples,
) -> Values {
    Arc::new(
        parameters(engine, channel)
            .filter_map(|parameter| {
                if !parameter.node_data().effective_enabled {
                    return None;
                }
                let name = parameter.node_data().meta.decl_id.0.strip_prefix(PREFIX)?;
                Some((
                    name.to_owned(),
                    values.get(&parameter.id()).unwrap_or_else(|| parameter.get()).clone(),
                ))
            })
            .collect(),
    )
}

pub(in crate::media) fn declarations(format: FragmentFormat, code: &str) -> Result<Arc<[FragmentUniform]>, String> {
    if code.trim().is_empty() {
        return Ok(Arc::default());
    }
    let mut uniforms = golden_video::shader::inspect_uniforms(format, code).map_err(|error| error.to_string())?;
    if format != FragmentFormat::Isf {
        let mut labels = BTreeMap::new();
        let mut collect = |code: &str| {
            for line in code.lines() {
                let Some(annotation) = line.trim_start().strip_prefix("// @label ") else {
                    continue;
                };
                let Some((name, label)) = annotation.trim().split_once(char::is_whitespace) else {
                    continue;
                };
                labels.entry(name.to_owned()).or_insert_with(|| label.trim().to_owned());
            }
        };
        if format == FragmentFormat::ShaderToy
            && code.trim_start_matches('\u{feff}').trim_start().starts_with(['{', '['])
        {
            if let Ok(document) = serde_json::from_str::<serde_json::Value>(code.trim_start_matches('\u{feff}')) {
                let shader = document.get("Shader").or_else(|| document.get(0)).unwrap_or(&document);
                if let Some(passes) = shader.get("renderpass").and_then(serde_json::Value::as_array) {
                    for pass in passes {
                        if let Some(code) = pass.get("code").and_then(serde_json::Value::as_str) {
                            collect(code);
                        }
                    }
                }
            }
        } else {
            collect(code);
        }
        for uniform in &mut uniforms {
            uniform.label = labels.remove(&uniform.name);
        }
    }
    Ok(uniforms.into())
}

pub(in crate::media) fn sync(
    ctx: &mut ProcessCtx,
    channel: NodeId,
    uniforms: &[FragmentUniform],
    refresh_defaults: bool,
) -> bool {
    source_parameters::sync(
        ctx,
        channel,
        FOLDER,
        "Shader Parameters",
        is_uniform,
        uniforms.iter().map(|uniform| {
            let label = uniform
                .label
                .as_deref()
                .map(str::trim)
                .filter(|label| !label.is_empty() && label.len() <= 128 && !label.contains(char::is_control))
                .unwrap_or(&uniform.name);
            Declared {
                label: label.to_owned(),
                parameter: parameter(uniform, label),
            }
        }),
        refresh_defaults,
    )
}

fn parameter(uniform: &FragmentUniform, label: &str) -> Parameter {
    let value = match uniform.default {
        UniformValue::Float(value) => ParamValue::Float(f64::from(value)),
        UniformValue::Int(value) => ParamValue::Int(value),
        UniformValue::Bool(value) => ParamValue::Bool(value),
        UniformValue::Point([x, y]) => ParamValue::Vec2(f64::from(x), f64::from(y)),
        UniformValue::Vector3([x, y, z]) => ParamValue::Vec3(f64::from(x), f64::from(y), f64::from(z)),
        UniformValue::Color([r, g, b, a]) => ParamValue::Color(f64::from(r), f64::from(g), f64::from(b), f64::from(a)),
    };
    let mut parameter = Parameter::new(label, value, ParameterChangeCheck::ValueChange);
    let metadata = &mut parameter.node_data_mut().meta;
    metadata.decl_id = DeclId(format!("{PREFIX}{}", uniform.name));
    metadata.description = Some(uniform.name.clone());
    let scalar = |value| match value {
        Some(UniformValue::Float(value)) => Some(f64::from(value)),
        Some(UniformValue::Int(value)) => Some(f64::from(value)),
        _ => None,
    };
    let components = |value| match value {
        Some(UniformValue::Point(value)) => Some(value.into_iter().map(f64::from).collect()),
        Some(UniformValue::Vector3(value)) => Some(value.into_iter().map(f64::from).collect()),
        Some(UniformValue::Color(value)) => Some(value.into_iter().map(f64::from).collect()),
        _ => None,
    };
    parameter.constraints.range = RangeConstraint::uniform(scalar(uniform.min), scalar(uniform.max))
        .or_else(|| RangeConstraint::components(components(uniform.min), components(uniform.max)));
    parameter
}

#[cfg(all(windows, feature = "native-video"))]
pub(in crate::media) fn value(value: &ParamValue) -> Option<golden_video::shader::UniformValue> {
    use golden_video::shader::UniformValue;

    Some(match *value {
        ParamValue::Float(value) => UniformValue::Float(value as f32),
        ParamValue::Int(value) => UniformValue::Int(value),
        ParamValue::Bool(value) => UniformValue::Bool(value),
        ParamValue::Vec2(x, y) => UniformValue::Point([x as f32, y as f32]),
        ParamValue::Vec3(x, y, z) => UniformValue::Vector3([x as f32, y as f32, z as f32]),
        ParamValue::Color(r, g, b, a) => UniformValue::Color([r as f32, g as f32, b as f32, a as f32]),
        _ => return None,
    })
}
