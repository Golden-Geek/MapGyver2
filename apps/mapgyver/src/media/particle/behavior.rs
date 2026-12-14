//! Authored definitions and instances. The project saves ordinary Golden nodes and values,
//! as it does for embedded Shader Media. No shader binaries or runtime state are persisted.
use super::{ObjectCounts, TARGETS, editable_object};
use crate::app::{AppEngine, AppNode};
use golden_core::{
    edit::{Edit, NodeTree},
    node,
    node::{DeclId, Node, NodeId, NodeUuid, ParameterHandle, ParameterValidationContext},
    parameter::{
        Enum, NodeReference, ParamValue, Parameter, ParameterChangeCheck, RangeConstraint, ReferenceTargetKind,
    },
};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[cfg(particle_gpu)]
pub(in crate::media) mod compiler;

pub(in crate::media) const DEFINITION: &str = "mapgyver.particle.behavior_definition";
pub(in crate::media) const INSTANCE: &str = "mapgyver.particle.behavior_instance";
pub(in crate::media) const MAX_DEFINITIONS: usize = 6;
pub(in crate::media) const MAX_INSTANCES: usize = 8;
pub(in crate::media) const MAX_INPUTS: usize = 4;
const MAX_SOURCE: usize = 8192;
const PREFIX: &str = "glsl/";
// Sparse projects can omit the original default source.
const LEGACY_SOURCE: &str = "vec3 force(Particle p, Context ctx, Parameters inputs) {\n    return vec3(0.0);\n}\n";
const STARTER_SOURCE: &str = include_str!("behavior/starter.glsl");

#[node("mapgyver.particle.behavior_definition", label = "GLSL Behavior Definition", user_permissions = editable_object())]
#[children(
    hook: Enum = "Force" (label = "Hook", enum_options = crate::parameters::enum_options(&["Spawn", "Force"]), constraint_policy = "reject");
    source: String = LEGACY_SOURCE.to_string() (label = "GLSL Source", show_in_inspector_content = false);
)]
pub struct DefinitionNode {
    #[state(default = false)]
    legacy_z: bool,
}

impl DefinitionNode {
    pub(super) fn with_starter() -> Self {
        let mut node = Self::new();
        node.source = ParameterHandle::new(STARTER_SOURCE.into());
        node
    }
}

#[node("mapgyver.particle.behavior_definition", from_struct)]
impl Node for DefinitionNode {
    fn project_encode_data(&self) -> Result<serde_json::Value, String> {
        Ok(if self.legacy_z {
            serde_json::json!({ "legacy_z": true })
        } else {
            serde_json::Value::Null
        })
    }

    fn project_decode_data(&mut self, data: &serde_json::Value) -> Result<(), String> {
        self.legacy_z = data.get("legacy_z").and_then(serde_json::Value::as_bool) == Some(true);
        Ok(())
    }

    fn validate_parameter_change(&self, change: &ParameterValidationContext<'_>) -> Result<(), String> {
        if change.parameter == self.source.id()
            && let ParamValue::Str(code) = change.value
            && code.len() > MAX_SOURCE
        {
            return Err(format!("GLSL behavior source is limited to {MAX_SOURCE} bytes"));
        }
        Ok(())
    }
}

#[node("mapgyver.particle.behavior_instance", label = "GLSL Behavior", user_permissions = editable_object())]
#[children(
    definition: NodeReference = NodeReference::empty() (label = "Definition", read_only = true, persist_read_only_value = true,
        reference_target_kind = ReferenceTargetKind::AnyNode, reference_allowed_node_types = vec![DEFINITION.into()]);
    target: Enum = "All" (label = "Target", enum_options = crate::parameters::enum_options(TARGETS), constraint_policy = "reject");
)]
pub struct InstanceNode {}

#[node("mapgyver.particle.behavior_instance", from_struct)]
impl Node for InstanceNode {}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Serialize, Deserialize, TS)]
pub enum ParticleInputType {
    Float,
    Vec3,
    Color,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub enum ParticleInputRole {
    #[default]
    None,
    Center,
    Rotation,
    Extent,
    Radius,
}

impl ParticleInputRole {
    fn tag(self) -> Option<&'static str> {
        match self {
            Self::None => None,
            Self::Center => Some("mapgyver.spatial.translation"),
            Self::Rotation => Some("mapgyver.spatial.rotation"),
            Self::Extent => Some("mapgyver.spatial.extent"),
            Self::Radius => Some("mapgyver.spatial.radius"),
        }
    }

    fn accepts(self, kind: ParticleInputType) -> bool {
        match self {
            Self::None => true,
            Self::Center | Self::Rotation | Self::Extent => kind == ParticleInputType::Vec3,
            Self::Radius => kind == ParticleInputType::Float,
        }
    }
}

impl ParticleInputType {
    fn from_value(value: &ParamValue) -> Option<Self> {
        match value {
            ParamValue::Float(_) => Some(Self::Float),
            ParamValue::Vec3(..) => Some(Self::Vec3),
            ParamValue::Color(..) => Some(Self::Color),
            _ => None,
        }
    }
}

fn good_symbol(symbol: &str) -> bool {
    !symbol.is_empty()
        && symbol.len() <= 32
        && !symbol.starts_with("gl_")
        && !symbol.starts_with("mg_")
        && symbol.as_bytes()[0].is_ascii_alphabetic()
        && symbol.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

fn symbol(parameter: &Parameter) -> Option<&str> {
    parameter.node_data().meta.decl_id.0.strip_prefix(PREFIX)
}

fn inputs(engine: &AppEngine, parent: NodeId) -> Result<Vec<(&str, &Parameter)>, String> {
    let mut fields = crate::parameters::domain_children(engine, parent)?
        .into_iter()
        .filter_map(|id| {
            let AppNode::Parameter(parameter) = engine.nodes.get(id)? else {
                return None;
            };
            symbol(parameter).map(|name| (name, parameter.as_ref()))
        })
        .collect::<Vec<_>>();
    fields.sort_unstable_by_key(|(name, _)| *name);
    if fields.len() > MAX_INPUTS
        || fields.windows(2).any(|p| p[0].0 == p[1].0)
        || fields
            .iter()
            .any(|(name, param)| !good_symbol(name) || ParticleInputType::from_value(param.get()).is_none())
    {
        return Err("Invalid GLSL input declarations".into());
    }
    Ok(fields)
}

fn definition(engine: &AppEngine, uuid: NodeUuid) -> Result<(NodeId, &DefinitionNode), String> {
    let id = engine.node_id_by_uuid(uuid).ok_or("GLSL definition is missing")?;
    let Some(AppNode::ParticleBehaviorDefinition(definition)) = engine.nodes.get(id) else {
        return Err("Expected a GLSL behavior definition".into());
    };
    Ok((id, definition))
}

fn scene_of(engine: &AppEngine, definition: &DefinitionNode) -> Result<NodeId, String> {
    let id = definition.node_data().parent.ok_or("GLSL definition has no scene")?;
    super::scene_for_container(engine, id).ok_or_else(|| "GLSL definition must belong to a Particle Scene".into())
}

pub(in crate::media) fn validate_child(engine: &AppEngine, scene: NodeId, child: &AppNode) -> Result<(), String> {
    match child {
        AppNode::ParticleBehaviorDefinition(def) => {
            if def.source.get_ref().len() > MAX_SOURCE {
                return Err("GLSL definition source exceeds the size limit".into());
            }
            inputs(engine, def.id())?;
        }
        AppNode::ParticleBehaviorInstance(instance) => {
            let values = inputs(engine, instance.id())?;
            if let Some(id) = engine.node_id_by_uuid(instance.definition.get_ref().uuid()) {
                let Some(AppNode::ParticleBehaviorDefinition(def)) = engine.nodes.get(id) else {
                    return Err("GLSL reference must select a definition".into());
                };
                if def
                    .node_data()
                    .parent
                    .and_then(|id| super::scene_for_container(engine, id))
                    != Some(scene)
                {
                    return Err("GLSL instances must use definitions from their own scene".into());
                }
                let declarations = inputs(engine, id)?;
                if !values
                    .iter()
                    .map(|(key, param)| (*key, ParticleInputType::from_value(param.get())))
                    .eq(declarations
                        .iter()
                        .map(|(key, param)| (*key, ParticleInputType::from_value(param.get()))))
                {
                    return Err("GLSL instance inputs do not match the definition".into());
                }
            }
        }
        _ => {}
    }
    Ok(())
}

fn instance_ids(engine: &AppEngine, scene: NodeId, uuid: NodeUuid) -> Result<Vec<NodeId>, String> {
    Ok(super::scene_contents(engine, scene)?.into_iter().filter(|id| {
        matches!(engine.nodes.get(*id), Some(AppNode::ParticleBehaviorInstance(item)) if item.definition.get_ref().uuid() == uuid)
    }).collect())
}

pub(in crate::media) fn instantiate(engine: &mut AppEngine, uuid: NodeUuid) -> Result<NodeUuid, String> {
    let (definition_id, def) = definition(engine, uuid)?;
    let scene = scene_of(engine, def)?;
    let parent = def.node_data().parent.ok_or("GLSL definition has no container")?;
    ObjectCounts::from_scene(engine, scene)?.add(INSTANCE)?;
    let mut instance = InstanceNode::new();
    instance.definition = ParameterHandle::new(NodeReference::new(uuid));
    instance.node_data_mut().meta.label = crate::app::labels::unique(
        engine,
        parent,
        None,
        &format!("{} Instance", def.node_data().meta.label),
        &[],
    )?;
    let id = instance.node_data().meta.uuid;
    let mut tree = NodeTree::new(instance);
    for (name, param) in inputs(engine, definition_id)? {
        tree.push_child(copy_input(name, param));
    }
    engine.edits.push(Edit::AddUserItemTree {
        parent,
        prev_sibling: engine.nodes.get(parent).and_then(|node| node.node_data().last_child),
        tree,
    });
    Ok(id)
}

fn copy_input(name: &str, from: &Parameter) -> NodeTree {
    let meta = &from.node_data().meta;
    let mut parameter = Parameter::new(&meta.label, from.get().clone(), ParameterChangeCheck::ValueChange);
    parameter.constraints.clone_from(&from.constraints);
    let to = &mut parameter.node_data_mut().meta;
    to.decl_id = DeclId(format!("{PREFIX}{name}"));
    to.tags.clone_from(&meta.tags);
    to.description = Some(format!("GLSL inputs.{name}"));
    NodeTree::new(parameter)
}

pub(in crate::media) fn declare(
    engine: &mut AppEngine,
    uuid: NodeUuid,
    name: &str,
    kind: ParticleInputType,
    role: ParticleInputRole,
) -> Result<(), String> {
    let (id, def) = definition(engine, uuid)?;
    let scene = scene_of(engine, def)?;
    let current = inputs(engine, id)?;
    if !good_symbol(name) || !role.accepts(kind) {
        return Err("Use a GLSL identifier and a spatial role compatible with the input type".into());
    }
    if current.len() == MAX_INPUTS || current.iter().any(|(symbol, _)| *symbol == name) {
        return Err("A GLSL definition accepts up to four distinctly named inputs".into());
    }
    if let Some(tag) = role.tag()
        && current
            .iter()
            .any(|(_, parameter)| parameter.node_data().meta.tags.iter().any(|current| current == tag))
    {
        return Err("A GLSL definition accepts one input for each spatial role".into());
    }
    let (value, range) = match (kind, role) {
        (ParticleInputType::Float, ParticleInputRole::Radius) => (
            ParamValue::Float(4.0),
            RangeConstraint::uniform(Some(0.01), Some(1000.0)),
        ),
        (ParticleInputType::Float, _) => (
            ParamValue::Float(1.0),
            RangeConstraint::uniform(Some(-4096.0), Some(4096.0)),
        ),
        (ParticleInputType::Vec3, ParticleInputRole::Extent) => (
            ParamValue::Vec3(1., 1., 1.),
            RangeConstraint::uniform(Some(0.01), Some(1000.0)),
        ),
        (ParticleInputType::Vec3, ParticleInputRole::Rotation) => (
            ParamValue::Vec3(0., 0., 0.),
            RangeConstraint::uniform(Some(-360.0), Some(360.0)),
        ),
        (ParticleInputType::Vec3, _) => (
            ParamValue::Vec3(0., 0., 0.),
            RangeConstraint::uniform(Some(-1000.0), Some(1000.0)),
        ),
        (ParticleInputType::Color, _) => (
            ParamValue::Color(1., 1., 1., 1.),
            RangeConstraint::uniform(Some(0.0), Some(1.0)),
        ),
    };
    let mut template = Parameter::new(name, value, ParameterChangeCheck::ValueChange);
    template.constraints.range = range;
    if let Some(tag) = role.tag() {
        template.node_data_mut().meta.tags.push(tag.into());
    }
    for parent in std::iter::once(id).chain(instance_ids(engine, scene, uuid)?) {
        engine.edits.push(Edit::AddNodeTree {
            parent,
            prev_sibling: engine.nodes.get(parent).and_then(|node| node.node_data().last_child),
            tree: copy_input(name, &template),
        });
    }
    Ok(())
}

pub(in crate::media) fn remove_input(engine: &mut AppEngine, uuid: NodeUuid, name: &str) -> Result<(), String> {
    let (id, def) = definition(engine, uuid)?;
    let scene = scene_of(engine, def)?;
    let nodes = std::iter::once(id)
        .chain(instance_ids(engine, scene, uuid)?)
        .map(|parent| {
            inputs(engine, parent)?
                .into_iter()
                .find(|(symbol, _)| *symbol == name)
                .map(|(_, parameter)| parameter.id())
                .ok_or_else(|| "GLSL input is missing".to_owned())
        })
        .collect::<Result<Vec<_>, _>>()?;
    for node in nodes {
        engine.edits.push(Edit::RemoveNode { node });
    }
    Ok(())
}
