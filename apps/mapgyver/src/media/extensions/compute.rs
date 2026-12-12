use std::{
    collections::{BTreeMap, BTreeSet},
    hash::{DefaultHasher, Hash, Hasher},
};

use golden_core::{
    extensions::{ExtensionPackage, NodeField},
    node::NodeId,
    parameter::ParamValue,
};
use golden_video::compute::{
    ComputeDefinition, ComputeFormat, ComputeInvocation, ComputePass, ComputeProgram, ComputeResource,
};
use serde::Deserialize;

use crate::{app::AppEngine, media::sequence::animation::Samples};

use super::{child_path, children, field, unit, value};

const MAX_COMPUTE_BYTES: u64 = 32 * 1024 * 1024;
const MAX_STROKE_POINTS: usize = 256;
const SEED_HEADER: usize = 16;
const SEED_SEGMENT: usize = 32;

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
    seed_strokes: Option<SeedLayout>,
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
struct SeedLayout {
    resource: usize,
    collection: String,
    radius: String,
    samples: String,
    point: String,
}

impl Layout {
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
        if let Some(seeds) = &self.seed_strokes {
            let bytes = self
                .uniform_bytes(seeds.resource)
                .ok_or("compute seeds require a uniform buffer")?;
            if !bound.insert(seeds.resource) {
                return Err("compute seed buffer is already bound".into());
            }
            seeds.validate(fields, seed_capacity(bytes))?;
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
    ) -> Option<ComputeInvocation> {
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
        if let Some(seeds) = &self.seed_strokes {
            let data = seeds.capture(engine, settings, samples, self.uniform_bytes(seeds.resource)?)?;
            let mut revision = DefaultHasher::new();
            data.hash(&mut revision);
            invocation.reset_revision = revision.finish();
            invocation.set_uniform(seeds.resource, &data).ok()?;
        }
        Some(invocation)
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

fn seed_capacity(bytes: usize) -> usize {
    bytes.saturating_sub(SEED_HEADER) / SEED_SEGMENT
}

impl SeedLayout {
    fn validate(&self, fields: &[NodeField], capacity: usize) -> Result<(), String> {
        let Some(NodeField::Collection { fields, max_rows, .. }) = field(fields, &self.collection) else {
            return Err("compute seeds require a stroke collection".into());
        };
        if usize::from(*max_rows) > capacity || !matches!(default(fields, &self.radius), Some(ParamValue::Float(_))) {
            return Err("compute seeds require Float radii and capacity for every stroke".into());
        }
        let Some(NodeField::Collection { fields, max_rows, .. }) = field(fields, &self.samples) else {
            return Err("compute seeds require a sample collection on each stroke".into());
        };
        if usize::from(*max_rows) > MAX_STROKE_POINTS
            || !matches!(default(fields, &self.point), Some(ParamValue::Vec3(..)))
        {
            return Err(format!(
                "compute seeds require at most {MAX_STROKE_POINTS} Vec3 pressure samples per stroke"
            ));
        }
        Ok(())
    }

    fn capture(&self, engine: &AppEngine, owner: NodeId, sampled: &Samples, bytes: usize) -> Option<Vec<u8>> {
        let collection = child_path(engine, owner, &self.collection)?;
        let capacity = seed_capacity(bytes);
        let mut strokes = Vec::new();
        for (index, row) in children(engine, collection).enumerate() {
            if index >= capacity {
                return None;
            }
            let ParamValue::Float(radius) = value(engine, row, &self.radius, sampled)? else {
                return None;
            };
            let radius = unit(*radius)?.clamp(0.001, 0.2);
            let mut points = Vec::new();
            for point in children(engine, child_path(engine, row, &self.samples)?) {
                if points.len() >= MAX_STROKE_POINTS {
                    return None;
                }
                let ParamValue::Vec3(x, y, pressure) = value(engine, point, &self.point, sampled)? else {
                    return None;
                };
                let strength = 0.25 + 0.75 * unit(*pressure)?;
                points.push([unit(*x)?, unit(*y)?, radius * strength, strength]);
            }
            if !points.is_empty() {
                strokes.push(points);
            }
        }

        // Reserve a segment for each stroke, then share remaining capacity
        // in proportion to the detail still needed to represent each stroke.
        let mut extra_space = capacity - strokes.len();
        let mut extra_needed: usize = strokes.iter().map(|points| points.len().saturating_sub(2)).sum();
        let mut data = vec![0; SEED_HEADER];
        for points in strokes {
            let detail = points.len().saturating_sub(2);
            let extra = if extra_needed == 0 {
                0
            } else {
                detail * extra_space.min(extra_needed) / extra_needed
            };
            extra_needed -= detail;
            extra_space -= extra;
            let segments = 1 + extra;
            for index in 0..segments {
                let start = points[index * (points.len() - 1) / segments];
                let end = points[(index + 1) * (points.len() - 1) / segments];
                for component in start.into_iter().chain(end) {
                    data.extend_from_slice(&component.to_le_bytes());
                }
            }
        }
        let count = seed_capacity(data.len()) as f32;
        data[..4].copy_from_slice(&count.to_le_bytes());
        data.resize(bytes, 0);
        Some(data)
    }
}
