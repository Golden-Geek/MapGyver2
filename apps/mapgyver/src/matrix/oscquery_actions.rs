//! Matrix OSC actions are authored children of a Column or Cell's intrinsic App Control.
use crate::app::{AppEngine, AppNode};
use crate::applications::protocol::ApplicationId;
use golden_core::{
    edit::{Edit, NodeTree, UserItemTreeInsertion},
    node,
    node::{Node, NodeId, NodeReference, NodeUuid, ParameterHandle, ParameterValidationContext},
    parameter::{Enum, ParamValue, ParameterEventBehaviour},
    process_ctx::ProcessCtx,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub(crate) const ACTION_TYPE: &str = "mapgyver.app_control.osc_action.v1";
const MAX_ACTIONS: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub(crate) enum Target {
    Own,
    Column,
    Group { group: NodeUuid },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Easing {
    Linear,
    EaseIn,
    EaseOut,
    EaseInOut,
}

impl Easing {
    fn name(self) -> &'static str {
        match self {
            Self::Linear => "Linear",
            Self::EaseIn => "EaseIn",
            Self::EaseOut => "EaseOut",
            Self::EaseInOut => "EaseInOut",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub(crate) enum Operation {
    Set {
        values: Vec<Value>,
    },
    Trigger,
    Animate {
        values: Vec<Value>,
        duration_ms: u32,
        easing: Easing,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Definition {
    pub target: Target,
    pub path: String,
    pub type_tag: String,
    pub operation: Operation,
}

impl Definition {
    fn validate(&self) -> Result<(), String> {
        let path = self.path.as_str();
        if path.len() > 4096
            || !path.starts_with('/')
            || path[1..]
                .split('/')
                .any(|name| name.is_empty() || matches!(name, "." | ".."))
            || path.chars().any(|c| c.is_control() || "*?,[]{}#".contains(c))
        {
            return Err("Select an exact OSC parameter path".into());
        }
        let tags = self.type_tag.as_bytes();
        let trigger = tags.is_empty() || tags == b"I";
        let values = match &self.operation {
            Operation::Trigger if trigger => return Ok(()),
            Operation::Set { values } if !trigger && tags.iter().all(|tag| b"ifhdsbcrTFNI".contains(tag)) => values,
            Operation::Animate {
                values, duration_ms, ..
            } if *duration_ms > 0
                && !tags.is_empty()
                && tags.iter().all(|tag| b"ifhd".contains(tag))
                && values.iter().all(Value::is_number) =>
            {
                values
            }
            _ => return Err("Action is incompatible with the OSC parameter type".into()),
        };
        if tags.len() != values.len() || serde_json::to_string(values).map_or(true, |text| text.len() > 64 * 1024) {
            return Err("OSC action values must match the parameter's arguments".into());
        }
        Ok(())
    }
}

#[node("mapgyver.app_control.osc_action.v1", label = "OSC Action", can_be_disabled = false)]
#[children(folder(parameters, label = "Parameters", can_be_disabled = false) {
    target: Enum = "Own" (label = "Target", enum_options = crate::parameters::enum_options(&["Own", "Column", "Group"]));
    group: NodeReference = NodeReference::empty() (label = "Column Group");
    path: String = "" (label = "OSC path");
    tags: String = "" (label = "OSC type tags");
    operation: Enum = "Set" (label = "Action", enum_options = crate::parameters::enum_options(&["Set", "Trigger", "Animate"]));
    values: String = "[]" (label = "OSC arguments");
    duration: f64 = 250.0 [1.0..4294967295.0] (label = "Duration", widget = "time", unit = "ms", step = 1.0, constraint_policy = "reject");
    easing: Enum = "Linear" (label = "Easing", enum_options = crate::parameters::enum_options(&["Linear", "EaseIn", "EaseOut", "EaseInOut"]));
})]
pub struct ActionNode {}

struct Values {
    target: &'static str,
    group: NodeReference,
    operation: &'static str,
    values: String,
    duration: f64,
    easing: &'static str,
}

impl Values {
    fn from_definition(definition: &Definition) -> Self {
        let (target, group) = match definition.target {
            Target::Own => ("Own", NodeReference::empty()),
            Target::Column => ("Column", NodeReference::empty()),
            Target::Group { group } => ("Group", NodeReference::new(group)),
        };
        let (operation, values, duration, easing) = match &definition.operation {
            Operation::Set { values } => ("Set", values.as_slice(), 250, Easing::Linear),
            Operation::Trigger => ("Trigger", &[][..], 250, Easing::Linear),
            Operation::Animate {
                values,
                duration_ms,
                easing,
            } => ("Animate", values.as_slice(), *duration_ms, *easing),
        };
        Self {
            target,
            group,
            operation,
            values: serde_json::to_string(values).unwrap(),
            duration: f64::from(duration),
            easing: easing.name(),
        }
    }
}

impl ActionNode {
    fn from_definition(definition: Definition) -> Self {
        let values = Values::from_definition(&definition);
        let mut node = Self::new();
        node.target = ParameterHandle::new(Enum::new(values.target));
        node.group = ParameterHandle::new(values.group);
        node.path = ParameterHandle::new(definition.path);
        node.tags = ParameterHandle::new(definition.type_tag);
        node.operation = ParameterHandle::new(Enum::new(values.operation));
        node.values = ParameterHandle::new(values.values);
        node.duration = ParameterHandle::new(values.duration);
        node.easing = ParameterHandle::new(Enum::new(values.easing));
        node
    }

    fn parameter_values(&self, definition: Definition) -> Vec<(NodeId, ParamValue)> {
        let values = Values::from_definition(&definition);
        vec![
            (self.target.id(), ParamValue::Enum(values.target.into())),
            (self.group.id(), ParamValue::Reference(values.group)),
            (self.path.id(), ParamValue::Str(definition.path)),
            (self.tags.id(), ParamValue::Str(definition.type_tag)),
            (self.operation.id(), ParamValue::Enum(values.operation.into())),
            (self.values.id(), ParamValue::Str(values.values)),
            (self.duration.id(), ParamValue::Float(values.duration)),
            (self.easing.id(), ParamValue::Enum(values.easing.into())),
        ]
    }

    pub(crate) fn definition(&self) -> Result<Definition, String> {
        self.read(None)
    }

    fn read(&self, change: Option<&ParameterValidationContext<'_>>) -> Result<Definition, String> {
        use crate::applications::read_parameter as read;
        let target = match read(&self.target, change)?.as_str() {
            "Own" => Target::Own,
            "Column" => Target::Column,
            "Group" => Target::Group {
                group: read(&self.group, change)?.uuid,
            },
            _ => return Err("Unknown OSC action target".into()),
        };
        let values = || serde_json::from_str(&read(&self.values, change)?).map_err(|error| error.to_string());
        let operation = match read(&self.operation, change)?.as_str() {
            "Set" => Operation::Set { values: values()? },
            "Trigger" => Operation::Trigger,
            "Animate" => {
                let duration = read(&self.duration, change)?;
                if duration.fract() != 0.0 || !(1.0..=f64::from(u32::MAX)).contains(&duration) {
                    return Err("OSC action duration must be a positive whole number of milliseconds".into());
                }
                let easing = match read(&self.easing, change)?.as_str() {
                    "Linear" => Easing::Linear,
                    "EaseIn" => Easing::EaseIn,
                    "EaseOut" => Easing::EaseOut,
                    "EaseInOut" => Easing::EaseInOut,
                    _ => return Err("Unknown OSC action easing".into()),
                };
                Operation::Animate {
                    values: values()?,
                    duration_ms: duration as u32,
                    easing,
                }
            }
            _ => return Err("Unknown OSC action".into()),
        };
        let definition = Definition {
            target,
            path: read(&self.path, change)?,
            type_tag: read(&self.tags, change)?,
            operation,
        };
        definition.validate()?;
        Ok(definition)
    }
}

#[node("mapgyver.app_control.osc_action.v1", from_struct)]
impl Node for ActionNode {
    fn needs_update(&self) -> bool {
        false
    }
    fn execution_rule(&self) -> golden_core::engine::NodeExecutionRule {
        golden_core::engine::NodeExecutionRule::passive()
    }
    fn on_param_change(&mut self, ctx: &mut ProcessCtx, _: NodeId, _: ParamValue) {
        self.invalidate_owner(ctx);
    }
    fn on_node_ready(&mut self, ctx: &mut ProcessCtx, _: golden_core::node::NodeCreationContext) {
        self.invalidate_owner(ctx);
    }
    fn destroy(&mut self, ctx: &mut ProcessCtx) {
        self.invalidate_owner(ctx);
    }
    fn validate_parameter_change(&self, change: &ParameterValidationContext<'_>) -> Result<(), String> {
        self.read(Some(change)).map(|_| ())
    }
    fn project_decode_data(&mut self, data: &Value) -> Result<(), String> {
        crate::parameters::reject_opaque(data)
    }
}

impl ActionNode {
    fn invalidate_owner(&self, ctx: &mut ProcessCtx) {
        if let Some(parent) = self.node_data().parent {
            ctx.call_node_mutation_without_snapshot(parent, |node, _| {
                node.as_any_mut()
                    .downcast_mut::<crate::applications::AppControlNode>()
                    .ok_or("OSC action has no App Control")?
                    .invalidate_osc_actions();
                Ok(())
            });
        }
    }
}

#[derive(Deserialize)]
struct Inspect {
    owner: NodeUuid,
}

#[derive(Deserialize)]
#[serde(tag = "kind")]
enum ActionEdit {
    Add { definition: Definition },
    Update { action: NodeUuid, definition: Definition },
    Remove { action: NodeUuid },
    Move { action: NodeUuid, after: Option<NodeUuid> },
}

#[derive(Deserialize)]
struct EditRequest {
    owner: NodeUuid,
    edit: ActionEdit,
}

#[derive(Serialize)]
struct Choice {
    target: Target,
    label: String,
    control: Option<NodeUuid>,
}

struct Owner {
    control: NodeId,
    own: ApplicationId,
    column: Option<ApplicationId>,
    groups: Vec<ApplicationId>,
}

impl Owner {
    fn resolve(engine: &AppEngine, owner: NodeUuid) -> Result<Self, String> {
        let id = engine.node_id_by_uuid(owner).ok_or("OSC action owner is missing")?;
        let (control, own, column, is_cell) = match engine.nodes.get(id) {
            Some(AppNode::MatrixColumn(node)) => (node.application_node(), ApplicationId(owner), Some(id), false),
            Some(AppNode::MatrixCell(node)) => (
                node.application_node(),
                super::cell_application_links::owner(engine, super::protocol::CellId(owner))?,
                engine.node_id_by_uuid(node.column().0),
                true,
            ),
            _ => return Err("OSC actions belong to a Matrix Column or Cell".into()),
        };
        let control = control.ok_or("OSC action owner has no App Control")?;
        let column_node = column
            .and_then(|id| engine.nodes.get(id))
            .filter(|node| matches!(node, AppNode::MatrixColumn(_)));
        let mut next = column_node.and_then(|node| node.node_data().parent);
        let mut groups = Vec::new();
        for _ in 0..super::document::MAX_DEPTH {
            let Some(AppNode::MatrixColumnGroup(group)) = next.and_then(|id| engine.nodes.get(id)) else {
                break;
            };
            groups.push(ApplicationId(group.node_data().meta.uuid));
            next = group.node_data().parent;
        }
        Ok(Self {
            control,
            own,
            column: column_node
                .filter(|_| is_cell)
                .map(|node| ApplicationId(node.node_data().meta.uuid)),
            groups,
        })
    }

    fn target(&self, target: Target) -> Option<ApplicationId> {
        match target {
            Target::Own => Some(self.own),
            Target::Column => self.column,
            Target::Group { group } => self.groups.iter().find(|id| id.0 == group).copied(),
        }
    }

    fn choices(&self, engine: &AppEngine) -> Vec<Choice> {
        std::iter::once((Target::Own, self.own, Some("Own App Control")))
            .chain(self.column.map(|id| (Target::Column, id, Some("Column App Control"))))
            .chain(self.groups.iter().map(|&id| (Target::Group { group: id.0 }, id, None)))
            .filter_map(|(target, application, label)| {
                let owner = engine
                    .node_id_by_uuid(application.0)
                    .and_then(|id| engine.nodes.get(id))?;
                Some(Choice {
                    target,
                    label: label.unwrap_or(&owner.node_data().meta.label).to_owned(),
                    control: crate::applications::control_node(engine, application)
                        .map(|node| node.node_data().meta.uuid),
                })
            })
            .collect()
    }
}

pub(crate) fn children(engine: &AppEngine, control: NodeId) -> impl Iterator<Item = &ActionNode> {
    engine
        .nodes
        .get(control)
        .into_iter()
        .flat_map(move |parent| {
            std::iter::successors(parent.node_data().first_child, |id| {
                engine.nodes.get(*id).and_then(|node| node.node_data().next_sibling)
            })
        })
        .filter_map(|id| match engine.nodes.get(id) {
            Some(AppNode::OscQueryAction(node)) => Some(node.as_ref()),
            _ => None,
        })
}

pub(super) fn for_playback(engine: &AppEngine, owner: NodeUuid) -> Vec<(NodeUuid, ApplicationId, Definition)> {
    let control = match engine.node_id_by_uuid(owner).and_then(|id| engine.nodes.get(id)) {
        Some(AppNode::MatrixColumn(node)) => node.application_node(),
        Some(AppNode::MatrixCell(node)) => node.application_node(),
        _ => None,
    };
    if control.is_none_or(|control| children(engine, control).next().is_none()) {
        return Vec::new();
    }
    let Ok(owner) = Owner::resolve(engine, owner) else {
        return Vec::new();
    };
    children(engine, owner.control)
        .filter_map(|action| {
            let definition = action.definition().ok()?;
            let target = owner.target(definition.target)?;
            Some((action.node_data().meta.uuid, target, definition))
        })
        .collect()
}

pub(crate) fn inspect(engine: &AppEngine, payload: &Value) -> Result<Value, String> {
    let request = Inspect::deserialize(payload).map_err(|error| error.to_string())?;
    let owner = Owner::resolve(engine, request.owner)?;
    let hub = crate::media::authoring::manager(engine)
        .ok()
        .and_then(|id| engine.nodes.get(id))
        .and_then(|node| match node {
            AppNode::MediaManager(manager) => Some(&manager.osc_playback),
            _ => None,
        });
    let actions = children(engine, owner.control)
        .map(|node| {
            let definition = node.definition()?;
            Ok(serde_json::json!({
                "id": node.node_data().meta.uuid,
                "target_valid": owner.target(definition.target).is_some(),
                "warning": hub.and_then(|hub| hub.warning(node.node_data().meta.uuid)),
                "definition": definition,
            }))
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(serde_json::json!({ "targets": owner.choices(engine), "actions": actions }))
}

pub(crate) fn apply(engine: &mut AppEngine, payload: Value) -> Result<Value, String> {
    let request: EditRequest = serde_json::from_value(payload).map_err(|error| error.to_string())?;
    let owner = Owner::resolve(engine, request.owner)?;
    let validate = |definition: &Definition| {
        definition.validate()?;
        if owner.target(definition.target).is_none() {
            return Err("OSC action target is outside the owning Column's hierarchy".into());
        }
        Ok::<_, String>(())
    };
    let action_node = |uuid| {
        children(engine, owner.control)
            .find(|node| node.node_data().meta.uuid == uuid)
            .ok_or("OSC action is missing")
    };
    let edit = match request.edit {
        ActionEdit::Add { definition } => {
            validate(&definition)?;
            if children(engine, owner.control).count() >= MAX_ACTIONS {
                return Err("OSC action capacity reached".into());
            }
            Edit::AddUserItemTrees {
                items: vec![UserItemTreeInsertion::new(
                    owner.control,
                    NodeTree::new(ActionNode::from_definition(definition)),
                )],
            }
        }
        ActionEdit::Update { action, definition } => {
            validate(&definition)?;
            Edit::SetParamsAtomic {
                values: action_node(action)?.parameter_values(definition),
                behaviour: ParameterEventBehaviour::Append,
            }
        }
        ActionEdit::Remove { action } => Edit::RemoveNode {
            node: action_node(action)?.id(),
        },
        ActionEdit::Move { action, after } => {
            let node = action_node(action)?.id();
            if after == Some(action) {
                return Ok(Value::Null);
            }
            let previous = match after {
                Some(after) => Some(action_node(after)?.id()),
                None => children(engine, owner.control)
                    .next()
                    .and_then(|action| action.node_data().prev_sibling),
            };
            Edit::MoveNode {
                node,
                new_parent: owner.control,
                new_prev_sibling: previous,
            }
        }
    };
    engine.edits.push(edit);
    Ok(Value::Null)
}

pub(crate) fn validate_project_node(engine: &AppEngine, node: &ActionNode) -> Result<(), String> {
    let Some(AppNode::Application(control)) = node.node_data().parent.and_then(|id| engine.nodes.get(id)) else {
        return Err("OSC action has no App Control".into());
    };
    if !control
        .node_data()
        .parent
        .and_then(|id| engine.nodes.get(id))
        .is_some_and(|owner| matches!(owner, AppNode::MatrixColumn(_) | AppNode::MatrixCell(_)))
        || crate::parameters::has_domain_children(engine, node.id())
        || children(engine, control.id()).take(MAX_ACTIONS + 1).count() > MAX_ACTIONS
    {
        return Err("Invalid Matrix OSC action ownership".into());
    }
    node.definition().map(|_| ())
}
