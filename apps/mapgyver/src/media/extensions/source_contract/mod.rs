//! Candidate media declaration and preparation checks. Keep registration tied to
//! actual playback, editor and transaction support in the shipping host.
use super::{
    AuthoredDefinition, ContractKey, Field, LocalId, ParamValue, QualifiedId, Schema, SchemaDocument, document, field,
    input::{Lanes, declared_field, declared_field_or_addition},
    keys, string,
};
use golden_core::extensions::{
    AuthoredField, AuthoredType, PackageId, ServiceDescriptor, ServiceEffect, ServiceExecution,
};
use golden_video::extension::TriangleProgram;
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeSet;

mod geometry;
pub(in crate::media::extensions) use geometry::VIEW_SLOTS;
mod proposal;
pub mod schema;
pub use super::geometry::pose;

pub use geometry::{
    Animation, Camera, Column, Geometry, Layout, Mode, Output, Role, Spatial, Surface, SurfaceField, TransformRows,
    View,
};
pub use proposal::Policy;
pub(in crate::media::extensions) use proposal::{PoseSampling, ReviewedToolService};

pub const CONTRACT: &str = "mapgyver.media.source@2";
pub const MINOR: u32 = 22;
const ROOTS: &[&str] = &["settings", "cue", "layer", "clip"];
const OPERATIONS: &[&str] = &[
    "create",
    "set",
    "reference",
    "move",
    "enable",
    "delete",
    "rename",
    "bind",
];
pub type Path = Vec<LocalId>;

/// Inputs resolved by the host from one package. The triangle declaration comes
/// from the selected renderer after Golden Video has checked its resource limits.
pub struct Package<'a> {
    pub owner: &'a PackageId,
    pub types: &'a [AuthoredType],
    pub services: &'a [ServiceDescriptor],
    pub triangles: Option<&'a TriangleProgram>,
}

#[derive(Debug, Deserialize)]
pub struct Alias {
    pub alias: String,
    pub path: Path,
}

impl Alias {
    /// Project captured parameters through full paths. Reference values and
    /// their cached hints must never escape into generation input.
    pub fn project(bindings: &[Self], mut read: impl FnMut(&Path) -> Option<ParamValue>) -> Result<Value, String> {
        let mut result = serde_json::Map::new();
        for binding in bindings {
            let value = read(&binding.path).ok_or_else(|| format!("Missing input for {}", binding.alias))?;
            if !matches!(value, ParamValue::Str(_) | ParamValue::Enum(_)) && Lanes::from_value(&value).is_none() {
                return Err(format!("Invalid generation input for {}", binding.alias));
            }
            let data = serde_json::to_value(value).map_err(|e| e.to_string())?;
            let inner = data
                .as_object()
                .and_then(|v| v.values().next())
                .ok_or("Expected a parameter")?;
            if result.insert(binding.alias.clone(), inner.clone()).is_some() {
                return Err(format!("Duplicate input {}", binding.alias));
            }
        }
        Ok(Value::Object(result))
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Generation {
    pub service: ContractKey,
    pub settings: Vec<Alias>,
    pub cue_fields: Vec<Alias>,
    #[serde(default)]
    pub frame_guides: bool,
    #[serde(default)]
    pub reference_images: bool,
    #[serde(default)]
    pub cue_titles: bool,
    #[serde(default)]
    pub frame_size: bool,
    #[serde(default)]
    pub repairs: bool,
    #[serde(default)]
    pub outlines: bool,
    #[serde(default)]
    pub inspection: bool,
}

#[derive(Deserialize)]
struct Timeline {
    cue: QualifiedId,
    layer: QualifiedId,
    clip: QualifiedId,
    tracks: LocalId,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Declaration {
    settings: QualifiedId,
    output: super::Output,
    canvas_input: Option<super::canvas::InputBinding>,
    timeline: Option<Timeline>,
    geometry: Option<Geometry>,
    generation: Option<Generation>,
    proposals: Option<Policy>,
}

#[derive(Debug)]
pub struct Prepared {
    pub geometry: Option<Geometry>,
    pub layout: Option<Layout>,
    pub generation: Option<Generation>,
    pub proposals: Option<Policy>,
}

fn parameter<'a>(fields: &'a [AuthoredField], path: &Path) -> Result<&'a ParamValue, String> {
    match declared_field(fields, path) {
        Some(AuthoredDefinition::Parameter { default, .. }) => Ok(default),
        _ => Err(format!(
            "Expected a required parameter at {}",
            path.iter().map(LocalId::as_str).collect::<Vec<_>>().join(".")
        )),
    }
}

fn collection<'a>(fields: &'a [AuthoredField], path: &[LocalId]) -> Result<(&'a [AuthoredField], u32), String> {
    match declared_field(fields, path) {
        Some(AuthoredDefinition::Collection { fields, max_rows, .. }) if *max_rows > 0 => Ok((fields, *max_rows)),
        _ => Err("Expected a required ordered collection".into()),
    }
}

impl<'a> Package<'a> {
    fn fields(&self, id: &QualifiedId) -> Result<&'a [AuthoredField], String> {
        let ty = self
            .types
            .iter()
            .find(|ty| ty.id == *id && id.owner().as_str() == self.owner.as_str())
            .ok_or_else(|| format!("Missing package-owned authored type {id}"))?;
        ty.identity().map_err(|e| e.to_string())?;
        Ok(&ty.fields)
    }

    /// Check the contribution, schema bindings and derived sizes before activation.
    /// This does not grant service access or mutate any project.
    pub fn prepare(&self, value: &Value) -> Result<Prepared, String> {
        schema::contribution()
            .compile()
            .and_then(|schema| schema.validate(value))
            .map_err(|e| e.to_string())?;
        let source: Declaration = serde_json::from_value(value.clone()).map_err(|e| e.to_string())?;
        if value["label"].as_str().is_none_or(|s| s.trim().is_empty()) {
            return Err("Missing source label".into());
        }
        for name in ["editor", "renderer"] {
            if let Some(id) = value[name].as_str() {
                id.parse::<LocalId>().map_err(|_| format!("Invalid {name}"))?;
            }
        }
        let settings = self.fields(&source.settings)?;
        let (cue, tracks) = if let Some(t) = &source.timeline {
            self.fields(&t.layer)?;
            let clip = self.fields(&t.clip)?;
            let (tracks, _) =
                collection(clip, std::slice::from_ref(&t.tracks)).map_err(|e| format!("timeline.tracks {e}"))?;
            (Some(self.fields(&t.cue)?), Some(tracks))
        } else {
            (None, None)
        };
        match (source.output, &source.canvas_input) {
            (super::Output::CanvasMarks, Some(input)) => input.validate(settings).map_err(|e| e.to_string())?,
            (super::Output::CanvasMarks, None) | (_, Some(_)) => {
                return Err("canvasInput requires a canvas-marks source and vice versa".into());
            }
            _ => {}
        }
        let layout = match (source.output, &source.geometry, self.triangles) {
            (super::Output::Triangles, Some(g), Some(program)) => Some(g.validate(settings, tracks, program)?),
            (super::Output::Triangles, _, _) | (_, Some(_), _) | (_, _, Some(_)) => {
                return Err("geometry needs exactly one matching triangle program".into());
            }
            _ => None,
        };
        if let Some(policy) = &source.proposals {
            policy.validate(
                cue.is_some(),
                source
                    .geometry
                    .as_ref()
                    .is_some_and(|geometry| geometry.spatial.is_some()),
            )?;
            policy.validate_reviewed_services(self.owner, self.services)?;
        }
        if let Some(binding) = &source.generation {
            let policy = source
                .proposals
                .as_ref()
                .ok_or("generation requires a proposal policy")?;
            binding.validate(self.owner, self.services, settings, cue, layout.as_ref(), policy)?;
        }
        Ok(Prepared {
            geometry: source.geometry,
            layout,
            generation: source.generation,
            proposals: source.proposals,
        })
    }
}

impl Generation {
    pub(in crate::media::extensions) fn validate(
        &self,
        owner: &PackageId,
        services: &[ServiceDescriptor],
        settings: &[AuthoredField],
        cue: Option<&[AuthoredField]>,
        layout: Option<&Layout>,
        policy: &Policy,
    ) -> Result<(), String> {
        if cue.is_none() && (self.cue_titles || !self.cue_fields.is_empty()) {
            return Err("generation cue inputs require a timeline".into());
        }
        let mut aliases = BTreeSet::new();
        for (scope, fields, bindings) in [
            ("settings", settings, &self.settings),
            ("cueFields", cue.unwrap_or_default(), &self.cue_fields),
        ] {
            let mut paths = BTreeSet::new();
            for (index, binding) in bindings.iter().enumerate() {
                let name = binding.alias.as_str();
                let at = format!("generation.{scope}[{index}]");
                if !name.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
                    || !name
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
                    || matches!(
                        name,
                        "duration"
                            | "fps"
                            | "cues"
                            | "at"
                            | "title"
                            | "previous"
                            | "currentScene"
                            | "snapshot"
                            | "openingFrame"
                            | "reviewFrames"
                            | "frameSize"
                            | "references"
                            | "guard"
                            | "session"
                            | "review"
                            | "constructor"
                            | "prototype"
                    )
                    || !aliases.insert(name)
                    || !paths.insert(&binding.path)
                    || (self.repairs && name == "repair")
                    || (self.outlines && name == "outline")
                {
                    return Err(format!("{at} invalid, duplicate or reserved alias or path '{name}'"));
                }
                let Some(AuthoredDefinition::Parameter { default, .. }) =
                    declared_field_or_addition(fields, &binding.path).map(|field| &field.definition)
                else {
                    let path = binding.path.iter().map(LocalId::as_str).collect::<Vec<_>>().join(".");
                    return Err(format!("{at} requires a declared parameter at {path}"));
                };
                if !matches!(default, ParamValue::Str(_) | ParamValue::Enum(_)) && Lanes::from_value(default).is_none()
                {
                    return Err(format!("{at} cannot expose a reference or resource"));
                }
            }
        }
        let service = services
            .iter()
            .find(|s| {
                s.key == self.service
                    && &s.owner == owner
                    && s.execution == ServiceExecution::QuickJs
                    && s.effect == ServiceEffect::ReadOnly
            })
            .ok_or("generation.service needs a package-owned read-only service")?;
        let method = |name: &str| {
            service
                .methods
                .iter()
                .find(|m| m.id.as_str() == name)
                .ok_or_else(|| format!("generation.service missing {name}"))
        };
        if self.outlines
            && !matches!(&method("preflight")?.input.root,
                Schema::Record { fields } if fields.contains(&schema::outline_field()))
        {
            return Err("generation.outlines requires the optional outline input on preflight".into());
        }
        let prepare = method("prepare")?;
        let scope = &prepare.scope;
        for name in ["preflight", "finish", "compose-generation"] {
            if &method(name)?.scope != scope {
                return Err(format!("{name} has a different scope"));
            }
        }
        let output = &method("compose-generation")?.output;
        let mut proposal = policy.result_schema();
        if self.outlines {
            proposal = schema::outline_proposal(proposal);
        }
        let inspection_context = if self.inspection {
            let inspect = method("inspect-generation")?;
            let Schema::Record { fields } = &inspect.input.root else {
                return Err("inspect-generation.input must be a staged inspection record".into());
            };
            let context = fields
                .iter()
                .find(|field| field.name.as_str() == "context")
                .ok_or("inspect-generation.input requires a declared context field")?
                .schema
                .clone();
            if &inspect.scope != scope
                || inspect.input != schema::generation_inspection_input(context.clone())
                || inspect.output != schema::generation_inspection_result()
            {
                return Err("inspect-generation must share the generation scope and use typed staged observations and diagnostics".into());
            }
            if let Ok(refine) = method("refine-generation")
                && (&refine.scope != scope
                    || refine.input != inspect.input
                    || refine.output != schema::generation_refinement_result())
            {
                return Err("refine-generation must share the inspection scope and return typed sample times".into());
            }
            let repair_context = if self.repairs {
                match &output.root {
                    Schema::Record { fields } => fields.iter().find_map(|field| {
                        if field.name != "inspection" {
                            return None;
                        }
                        let Schema::Record { fields } = &field.schema else {
                            return None;
                        };
                        fields
                            .iter()
                            .find(|field| field.name == "repairContext")
                            .map(|field| field.schema.clone())
                    }),
                    _ => None,
                }
            } else {
                None
            };
            proposal = schema::inspected_generation_proposal(proposal, context.clone(), repair_context.clone());
            Some(repair_context.unwrap_or(context))
        } else if method("inspect-generation").is_ok() || method("refine-generation").is_ok() {
            return Err("Staged inspection methods require the source to opt in with generation.inspection".into());
        } else {
            None
        };
        if self.repairs {
            let repair = if let Some(context) = inspection_context {
                schema::inspected_repair_input(policy.bindings(), context)
            } else {
                schema::repair_input_for(policy.bindings())
            };
            if !matches!(&method("preflight")?.input.root, Schema::Record { fields } if fields.contains(&repair)) {
                return Err("generation.repairs requires the optional repair input on preflight".into());
            }
        }
        let valid_output = if self.outlines || self.inspection {
            *output == proposal
        } else {
            policy.accepts_result_schema(output)
        };
        if !valid_output {
            return Err("compose-generation.output must use the typed change set".into());
        }
        if self.frame_size && layout.is_none() {
            return Err("generation.frameSize requires a declared review view".into());
        }
        if self.frame_guides {
            let guide = method("frame-guides")?;
            if !self.reference_images || &guide.scope != scope {
                return Err("frame-guides requires reference images and the generation scope".into());
            }
            layout
                .ok_or("frame-guides requires a geometry layout")?
                .check_guides(&guide.input)?;
        }
        Ok(())
    }
}
