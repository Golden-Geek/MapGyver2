use std::collections::{BTreeMap, BTreeSet};

use golden_core::{
    extensions::{ExtensionPackage, NodeField},
    node::NodeId,
    parameter::ParamValue,
};
use golden_video::compute::{
    ComputeDefinition, ComputeFormat, ComputeInvocation, ComputePass, ComputeProgram, ComputeResource, LiveUniform,
};
use serde::Deserialize;

use crate::{app::AppEngine, media::sequence::animation::Samples};

use super::super::protocol::ChannelReference;
use super::{child_path, children, field, value};
use golden_core::node::NodeUuid;

const MAX_COMPUTE_BYTES: u64 = 32 * 1024 * 1024;
const MAX_TEXTURE_ROWS: usize = 8;
const MAX_TEXTURE_COLUMNS: usize = 4;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Layout {
    source: String,
    resources: Vec<Resource>,
    reset: Vec<Dispatch>,
    step: Vec<Dispatch>,
    output: usize,
    #[serde(default)]
    uniforms: Vec<Uniform>,
    paused: Option<String>,
    live_input: Option<LiveInput>,
    texture_rows: Option<TextureRows>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
enum Resource {
    StorageBuffer { bytes: u32 },
    UniformBuffer { bytes: u32 },
    Texture { width: u32, height: u32, format: Format },
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Format {
    R32Float,
    Rgba8Unorm,
    Rgba16Float,
}

impl From<Resource> for ComputeResource {
    fn from(resource: Resource) -> Self {
        match resource {
            Resource::StorageBuffer { bytes } => Self::StorageBuffer { bytes },
            Resource::UniformBuffer { bytes } => Self::UniformBuffer { bytes },
            Resource::Texture { width, height, format } => Self::Texture {
                width,
                height,
                format: match format {
                    Format::R32Float => ComputeFormat::R32Float,
                    Format::Rgba8Unorm => ComputeFormat::Rgba8Unorm,
                    Format::Rgba16Float => ComputeFormat::Rgba16Float,
                },
            },
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Dispatch {
    entry: String,
    workgroups: [u32; 3],
    bindings: Vec<Binding>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Binding {
    binding: u32,
    resource: usize,
}

impl Dispatch {
    fn prepare(&self) -> Result<ComputePass, String> {
        let bindings: BTreeMap<_, _> = self.bindings.iter().map(|b| (b.binding, b.resource)).collect();
        if bindings.len() != self.bindings.len() {
            return Err(format!("{} binds the same slot more than once", self.entry));
        }
        Ok(ComputePass {
            entry: self.entry.clone(),
            workgroups: self.workgroups,
            bindings,
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Uniform {
    resource: usize,
    fields: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LiveInput {
    resource: usize,
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TextureRows {
    texture_resource: usize,
    uniform_resource: usize,
    collection: String,
    textures: Vec<String>,
    fields: Vec<RowField>,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
enum RowField {
    Float { parameter: String },
    EnumIndex { parameter: String, values: Vec<String> },
    TexturePresent { column: usize },
}

#[derive(Clone, Copy)]
pub(in crate::media) struct Atlas {
    pub slot: usize,
    pub extent: golden_video::Extent2D,
    pub rows: usize,
    pub columns: usize,
}

#[derive(Clone)]
pub(in crate::media) struct Capture {
    pub invocation: ComputeInvocation,
    pub atlas: Option<Atlas>,
    pub textures: Vec<Option<ChannelReference>>,
    targets: Vec<Option<NodeUuid>>,
}

impl Capture {
    pub fn resolve(
        &mut self,
        mut resolve: impl FnMut(NodeUuid) -> Result<Option<ChannelReference>, String>,
    ) -> Result<(), String> {
        self.textures.clear();
        for source in &self.targets {
            self.textures.push(source.map(&mut resolve).transpose()?.flatten());
        }
        Ok(())
    }

    pub fn dependencies(&self) -> impl Iterator<Item = ChannelReference> + '_ {
        self.textures.iter().flatten().copied()
    }
}

impl Layout {
    pub(super) fn parameter_paths(&self) -> impl Iterator<Item = &str> {
        self.uniforms
            .iter()
            .flat_map(|uniform| uniform.fields.iter().map(String::as_str))
            .chain(self.paused.as_deref())
    }

    pub(super) fn prepare(
        &self,
        package: &ExtensionPackage,
        fields: &[NodeField],
    ) -> Result<ComputeInvocation, String> {
        let mut bound = BTreeSet::new();
        for uniform in &self.uniforms {
            let bytes = self
                .uniform_bytes(uniform.resource)
                .ok_or("compute uniforms require a uniform buffer")?;
            if !bound.insert(uniform.resource) || uniform.fields.len() > bytes / 4 {
                return Err("compute uniform must be bound once and fit the buffer".into());
            }
            for path in &uniform.fields {
                if !matches!(
                    default(fields, path),
                    Some(ParamValue::Float(_) | ParamValue::Int(_) | ParamValue::Bool(_))
                ) {
                    return Err(format!(
                        "compute uniform {path} requires a Float, Int or Bool parameter"
                    ));
                }
            }
        }
        if let Some(path) = &self.paused
            && !matches!(default(fields, path), Some(ParamValue::Bool(_)))
        {
            return Err("compute paused requires a Bool parameter".into());
        }
        if let Some(input) = &self.live_input {
            if !bound.insert(input.resource)
                || self.uniform_bytes(input.resource).is_none()
                || input.name.is_empty()
                || input.name.len() > 64
                || !input
                    .name
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
            {
                return Err("invalid transient input declaration".into());
            }
        }
        if let Some(rows) = &self.texture_rows {
            if !bound.insert(rows.uniform_resource) || rows.texture_resource == self.output {
                return Err("invalid texture row resources".into());
            }
            rows.validate(self, fields)?;
        }

        let source = package.asset(&self.source).ok_or("compute WGSL asset is missing")?;
        let source = std::str::from_utf8(source).map_err(|error| error.to_string())?;
        let definition = ComputeDefinition {
            resources: self.resources.iter().copied().map(Into::into).collect(),
            reset: self.reset.iter().map(Dispatch::prepare).collect::<Result<_, _>>()?,
            step: self.step.iter().map(Dispatch::prepare).collect::<Result<_, _>>()?,
        };
        let program =
            ComputeProgram::compile(source, definition, MAX_COMPUTE_BYTES).map_err(|error| error.to_string())?;
        ComputeInvocation::new(program, self.output)
            .map(ComputeInvocation::on_primary_ticks)
            .map_err(|error| error.to_string())
    }

    pub(super) fn capture(
        &self,
        prepared: &ComputeInvocation,
        engine: &AppEngine,
        settings: NodeId,
        samples: &Samples,
        live: &mut Option<LiveUniform>,
    ) -> Option<Capture> {
        let read = |path| value(engine, settings, path, samples);
        let mut invocation = prepared.clone();
        if let Some(path) = &self.paused {
            let ParamValue::Bool(paused) = read(path.as_str())? else {
                return None;
            };
            invocation.paused = *paused;
        }
        for uniform in &self.uniforms {
            let mut data = vec![0; self.uniform_bytes(uniform.resource)?];
            for (slot, path) in data.chunks_exact_mut(4).zip(&uniform.fields) {
                let word = match read(path.as_str())? {
                    ParamValue::Float(value) if (*value as f32).is_finite() => (*value as f32).to_le_bytes(),
                    ParamValue::Int(value) => i32::try_from(*value).ok()?.to_le_bytes(),
                    ParamValue::Bool(value) => u32::from(*value).to_le_bytes(),
                    _ => return None,
                };
                slot.copy_from_slice(&word);
            }
            invocation.set_uniform(uniform.resource, &data).ok()?;
        }
        if let Some(input) = &self.live_input {
            let uniform = self.live_output(live, input)?;
            invocation.set_live_uniform(input.resource, uniform).ok()?;
        }
        let mut capture = Capture {
            invocation,
            atlas: None,
            targets: Default::default(),
            textures: Default::default(),
        };
        if let Some(rows) = &self.texture_rows {
            rows.capture(self, engine, settings, samples, &mut capture)?;
        }
        Some(capture)
    }

    fn live_output(&self, live: &mut Option<LiveUniform>, input: &LiveInput) -> Option<LiveUniform> {
        if let Some(output) = live {
            return Some(output.clone());
        }
        let output = LiveUniform::new(self.uniform_bytes(input.resource)?).ok()?;
        *live = Some(output.clone());
        Some(output)
    }

    pub(super) fn write_input(&self, live: &mut Option<LiveUniform>, name: &str, bytes: Vec<u8>) -> Result<(), String> {
        let input = self
            .live_input
            .as_ref()
            .filter(|input| input.name == name)
            .ok_or("unknown transient input")?;
        self.live_output(live, input)
            .ok_or("transient input is unavailable")?
            .publish(bytes)
            .map_err(|error| error.to_string())
    }

    pub(super) fn texture_rows_folder(&self, engine: &AppEngine, settings: NodeId) -> Option<NodeId> {
        child_path(engine, settings, &self.texture_rows.as_ref()?.collection)
    }

    pub(super) fn viewport(
        &self,
        invocation: &ComputeInvocation,
        fields: &[NodeField],
        paths: &[String],
    ) -> Result<super::super::protocol::MediaComputeViewport, String> {
        if paths.len() > 32 || paths.iter().any(|path| field(fields, path).is_none()) {
            return Err("native viewport controls must name declared fields".into());
        }
        let extent = invocation.output_descriptor().extent;
        let mut inspector = paths.to_vec();
        let collection = self.texture_rows.as_ref().map(|layout| layout.collection.clone());
        let rows = collection.as_ref().and_then(|path| match field(fields, path) {
            Some(NodeField::Collection {
                max_rows, row_label, ..
            }) => Some((*max_rows, row_label.clone())),
            _ => None,
        });
        if let Some(path) = &collection
            && !inspector.contains(path)
        {
            inspector.push(path.clone());
        }
        Ok(super::super::protocol::MediaComputeViewport {
            width: extent.width(),
            height: extent.height(),
            inspector,
            collection,
            row_limit: rows.as_ref().map(|(limit, _)| *limit),
            row_label: rows.map(|(_, label)| label),
            embed_panel: None,
        })
    }

    fn uniform_bytes(&self, resource: usize) -> Option<usize> {
        match self.resources.get(resource)? {
            Resource::UniformBuffer { bytes } => Some(*bytes as usize),
            _ => None,
        }
    }
}

fn default<'a>(fields: &'a [NodeField], path: &str) -> Option<&'a ParamValue> {
    match field(fields, path)? {
        NodeField::Parameter { default, .. } => Some(default),
        _ => None,
    }
}

impl TextureRows {
    fn atlas(&self, layout: &Layout, rows: usize) -> Option<Atlas> {
        let Resource::Texture {
            width,
            height,
            format: Format::Rgba8Unorm,
        } = *layout.resources.get(self.texture_resource)?
        else {
            return None;
        };
        let columns = self.textures.len();
        if !(1..=MAX_TEXTURE_COLUMNS).contains(&columns)
            || !(1..=MAX_TEXTURE_ROWS).contains(&rows)
            || !(width as usize).is_multiple_of(columns)
            || !(height as usize).is_multiple_of(rows)
        {
            return None;
        }
        Some(Atlas {
            slot: self.texture_resource,
            extent: golden_video::Extent2D::new(width, height).ok()?,
            rows,
            columns,
        })
    }

    fn max_rows(&self, layout: &Layout) -> Option<usize> {
        let bytes = layout.uniform_bytes(self.uniform_resource)?;
        let stride = (self.fields.len() * 4).next_multiple_of(16);
        (stride > 0 && bytes.is_multiple_of(stride)).then(|| bytes / stride)
    }

    fn validate(&self, layout: &Layout, fields: &[NodeField]) -> Result<(), String> {
        let Some(NodeField::Collection { fields, max_rows, .. }) = field(fields, &self.collection) else {
            return Err("texture rows require a collection".into());
        };
        let rows = usize::from(*max_rows);
        if self.atlas(layout, rows).is_none()
            || self.max_rows(layout) != Some(rows)
            || !self
                .textures
                .iter()
                .all(|path| matches!(default(fields, path), Some(ParamValue::Reference(_))))
            || !self.fields.iter().all(|binding| match binding {
                RowField::Float { parameter } => matches!(default(fields, parameter), Some(ParamValue::Float(_))),
                RowField::EnumIndex { parameter, values } => {
                    matches!(default(fields, parameter), Some(ParamValue::Enum(value)) if values.contains(value))
                        && (1..=32).contains(&values.len())
                }
                RowField::TexturePresent { column } => *column < self.textures.len(),
            })
        {
            return Err("invalid texture row bindings or buffer dimensions".into());
        }
        Ok(())
    }

    fn capture(
        &self,
        layout: &Layout,
        engine: &AppEngine,
        settings: NodeId,
        samples: &Samples,
        capture: &mut Capture,
    ) -> Option<()> {
        let folder = child_path(engine, settings, &self.collection)?;
        let rows = self.max_rows(layout)?;
        let atlas = self.atlas(layout, rows)?;
        let mut uniform = vec![0; layout.uniform_bytes(self.uniform_resource)?];
        let stride = uniform.len() / rows;
        for (index, row) in children(engine, folder).take(rows).enumerate() {
            let get = |path| value(engine, row, path, samples);
            let targets = self
                .textures
                .iter()
                .map(|path| match get(path) {
                    Some(ParamValue::Reference(reference)) if !reference.is_empty() => Some(reference.uuid),
                    _ => None,
                })
                .collect::<Vec<_>>();
            for (slot, binding) in self.fields.iter().enumerate() {
                let value = match binding {
                    RowField::Float { parameter } => match get(parameter)? {
                        ParamValue::Float(value) => *value as f32,
                        _ => return None,
                    },
                    RowField::EnumIndex { parameter, values } => match get(parameter)? {
                        ParamValue::Enum(value) => values.iter().position(|choice| choice == value)? as f32,
                        _ => return None,
                    },
                    RowField::TexturePresent { column } => {
                        if targets[*column].is_some() {
                            1.0
                        } else {
                            0.0
                        }
                    }
                };
                let offset = index * stride + slot * 4;
                uniform[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
            }
            capture.targets.extend(targets);
        }
        if capture.targets.iter().any(Option::is_some) {
            capture.atlas = Some(atlas);
        }
        capture.invocation.set_uniform(self.uniform_resource, &uniform).ok()
    }
}
