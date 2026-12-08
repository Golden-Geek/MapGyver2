//! Matrix OSC actions are authored children of a Column or Cell's intrinsic App Control.
use crate::app::{AppEngine, AppNode};
use crate::applications::oscquery::graph::REMOTE_DECL;
use crate::applications::protocol::ApplicationId;
use golden_core::{
    edit::Edit,
    node,
    node::{Node, NodeId, NodeReference, NodeUuid, ParameterValidationContext},
    parameter::{Enum, ParamValue, ParameterEnumOption, ParameterEnumOptions, ReferenceRoot},
    process_ctx::ProcessCtx,
};
use serde_json::Value;

pub(crate) const ACTION_TYPE: &str = "mapgyver.app_control.osc_action";
pub(crate) const OWNER_TYPES: &[&str] = &["mapgyver.matrix.column", "mapgyver.matrix.cell"];
pub(crate) const TARGET_FILTER: &str = "mapgyver.parameter-control-target";
const MAX_ACTIONS: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Target {
    Own,
    Column,
    Group { group: NodeUuid },
    Matrix,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Easing {
    Linear,
    EaseIn,
    EaseOut,
    EaseInOut,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Scope {
    UntilNextChange,
    ThisColumnOnly,
}

#[derive(Clone, Debug, PartialEq)]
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

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Definition {
    pub target: Target,
    pub path: String,
    pub type_tag: String,
    pub operation: Operation,
    pub scope: Scope,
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

#[node("mapgyver.app_control.osc_action", label = "Parameter Control", can_be_disabled = false,
    user_permissions = golden_core::node::NodeUserPermissions {
        can_edit_name: true, can_remove_and_duplicate: true, ..Default::default()
    }
)]
#[children(folder(parameters, label = "Control Parameters", short_name = "parameters", color = crate::parameters::folder_colors::AUTOMATION, can_be_disabled = false) {
    target_app: Enum = "" (label = "Target App", enum_domain = golden_core::parameter::ParameterEnumDomainPolicy::Open);
    app_reference: NodeReference = NodeReference::empty() (show_in_inspector_content = false);
    target_parameter: NodeReference = NodeReference::empty() (label = "Target Parameter",
        reference_target_kind = golden_core::parameter::ReferenceTargetKind::ParameterOnly,
        reference_allow_projections = false, reference_custom_filter_key = Some(TARGET_FILTER.into()));
    target: Enum = "Own" (show_in_inspector_content = false, enum_options = crate::parameters::enum_options(&["Own", "Column", "Group", "Matrix"]));
    group: NodeReference = NodeReference::empty() (show_in_inspector_content = false);
    path: String = "" (show_in_inspector_content = false);
    tags: String = "" (show_in_inspector_content = false);
    operation: Enum = "Set" (label = "Action", enum_options = crate::parameters::enum_options(&["Set", "Trigger", "Animate"]));
    scope: Enum = "Until next change" (label = "Scope", enum_options = crate::parameters::enum_options(&["Until next change", "This Column only"]),
        constraint_policy = "reject", dependency = |node: &Self| node.operation.get_ref().as_str() != "Trigger");
    values: String = "[]" (show_in_inspector_content = false);
    argument_values: String = "[]" (label = "Values", description = "JSON array of parameter values", dependency = |node: &Self| node.shows_value("arguments"));
    value_kind: String = "arguments" (show_in_inspector_content = false);
    float_value: f64 = 0.0 (label = "Value", dependency = |node: &Self| node.shows_value("float"));
    int_value: i32 = 0 (label = "Value", dependency = |node: &Self| node.shows_value("int"));
    bool_value: bool = false (label = "Value", dependency = |node: &Self| node.shows_value("bool"));
    text_value: String = "" (label = "Value", dependency = |node: &Self| node.shows_value("text"));
    vec2_value: ParamValue = ParamValue::Vec2(0.0, 0.0) (label = "Value", dependency = |node: &Self| node.shows_value("vec2"));
    vec3_value: ParamValue = ParamValue::Vec3(0.0, 0.0, 0.0) (label = "Value", dependency = |node: &Self| node.shows_value("vec3"));
    duration: f64 = 250.0 [1.0..4294967295.0] (label = "Duration", widget = "time", unit = "ms", step = 1.0, constraint_policy = "reject", dependency = |node: &Self| node.operation.get_ref().as_str() == "Animate");
    easing: Enum = "Linear" (label = "Easing", enum_options = crate::parameters::enum_options(&["Linear", "EaseIn", "EaseOut", "EaseInOut"]), dependency = |node: &Self| node.operation.get_ref().as_str() == "Animate");
})]
pub struct ActionNode {
    #[state(default = golden_io::RevisionSource::default())]
    revision: golden_io::RevisionSource,
}

impl ActionNode {
    pub(super) fn guard(&self) -> golden_io::RevisionGuard {
        let reader = self.revision.reader();
        reader.guard_at(reader.current())
    }
    fn shows_value(&self, kind: &str) -> bool {
        self.operation.get_ref().as_str() != "Trigger"
            && self.value_kind.get_ref() == kind
            && (!self.target_parameter.get_ref().is_empty() || !self.path.get_ref().is_empty())
    }

    fn arguments(&self, tags: &str) -> Option<Vec<Value>> {
        use crate::applications::oscquery::graph::arguments;
        let value = match self.value_kind.get_ref().as_str() {
            "float" => ParamValue::Float(self.float_value.get()),
            "int" => ParamValue::Int(self.int_value.get()),
            "bool" => ParamValue::Bool(self.bool_value.get()),
            "text" => ParamValue::Str(self.text_value.get_ref().clone()),
            "vec2" => self.vec2_value.get_ref().clone(),
            "vec3" => self.vec3_value.get_ref().clone(),
            _ => return serde_json::from_str(self.argument_values.get_ref()).ok(),
        };
        arguments(tags, &value)
    }

    pub(crate) fn definition(&self) -> Result<Definition, String> {
        self.read(None)
    }

    fn read(&self, change: Option<&ParameterValidationContext<'_>>) -> Result<Definition, String> {
        use crate::applications::read_parameter as read;
        let target = match read(&self.target, change)?.as_str() {
            "Own" => Target::Own,
            "Column" => Target::Column,
            "Matrix" => Target::Matrix,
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
            scope: if read(&self.scope, change)?.as_str() == "This Column only" {
                Scope::ThisColumnOnly
            } else {
                Scope::UntilNextChange
            },
        };
        Ok(definition)
    }
}

#[node("mapgyver.app_control.osc_action", from_struct)]
impl Node for ActionNode {
    fn needs_update(&self) -> bool {
        false
    }
    fn execution_rule(&self) -> golden_core::engine::NodeExecutionRule {
        golden_core::engine::NodeExecutionRule::passive()
    }
    fn on_param_change(&mut self, ctx: &mut ProcessCtx, parameter: NodeId, _: ParamValue) {
        if parameter == self.target_app.id() || parameter == self.app_reference.id() {
            self.update_target_root(ctx);
        }
        // The catalog can repair the displayed choice after load or duplication. Explicit
        // retargeting also changes the authored reference or clears the old target.
        if parameter != self.target_app.id() {
            self.revision.advance();
            self.invalidate_owner(ctx);
        }
    }
    fn on_child_moved(&mut self, _: &mut ProcessCtx, child: NodeId, old_parent: NodeId, new_parent: NodeId) {
        if child == self.id() && old_parent != new_parent {
            self.revision.advance();
        }
    }
    fn on_effective_enabled_changed(&mut self, _: &mut ProcessCtx, enabled: bool) {
        if !enabled {
            self.revision.advance();
        }
    }
    fn on_node_ready(&mut self, ctx: &mut ProcessCtx, _: golden_core::node::NodeCreationContext) {
        self.update_target_root(ctx);
        self.invalidate_owner(ctx);
    }
    fn destroy(&mut self, ctx: &mut ProcessCtx) {
        self.revision.advance();
        self.invalidate_owner(ctx);
    }
    fn validate_parameter_change(&self, change: &ParameterValidationContext<'_>) -> Result<(), String> {
        if change.parameter == self.operation.id() {
            let reference = crate::applications::read_parameter(&self.target_parameter, Some(change))?;
            if let Some(selected) = change.resolve(reference.uuid).and_then(|id| change.node(id))
                && let Some((_, tags)) =
                    crate::applications::oscquery::graph::endpoint_parameter(&selected.node_data().meta.decl_id.0)
            {
                let trigger = tags.is_empty() || tags == "I";
                let compatible = match change.value {
                    ParamValue::Enum(action) => match action.as_str() {
                        "Set" => !trigger,
                        "Trigger" => trigger,
                        "Animate" => !trigger && tags.bytes().all(|tag| b"ifhd".contains(&tag)),
                        _ => false,
                    },
                    _ => false,
                };
                if !compatible {
                    return Err("This operation is incompatible with the Target Parameter".into());
                }
            }
        }
        if change.parameter == self.values.id() || change.parameter == self.argument_values.id() {
            let ParamValue::Str(value) = change.value else {
                return Err("Expected a JSON array".into());
            };
            if value.len() > 64 * 1024 || serde_json::from_str::<Vec<Value>>(value).is_err() {
                return Err("Values must be a JSON array".into());
            }
        }
        Ok(())
    }
    fn parameter_companion_changes(
        &self,
        change: &ParameterValidationContext<'_>,
    ) -> Result<Vec<(NodeId, ParamValue)>, String> {
        if change.parameter == self.target_app.id() {
            let ParamValue::Enum(selection) = change.value else {
                return Ok(Vec::new());
            };
            let current = self.target_app.get_ref().as_str();
            if selection == current {
                return Ok(Vec::new());
            }
            let app = if selection.is_empty() {
                NodeReference::empty()
            } else {
                let allowed = change
                    .node(self.target_app.id())
                    .and_then(|node| node.engine_param_snapshot())
                    .is_some_and(|parameter| {
                        parameter.constraints.enum_options.iter().any(|option| {
                            option.variant_id == *selection && !option.tags.iter().any(|tag| tag == "unavailable")
                        })
                    });
                let uuid = uuid::Uuid::parse_str(selection)
                    .map(NodeUuid)
                    .map_err(|_| "Choose an available Target App")?;
                if !allowed
                    || change
                        .resolve(uuid)
                        .and_then(|id| change.node(id))
                        .is_none_or(|node| node.get_type() != "mapgyver.app_control")
                {
                    return Err("Choose an available Target App".into());
                }
                NodeReference::new(uuid)
            };
            return Ok(vec![
                (self.app_reference.id(), ParamValue::Reference(app)),
                (
                    self.target_parameter.id(),
                    ParamValue::Reference(NodeReference::empty()),
                ),
                (self.path.id(), ParamValue::Str(String::new())),
            ]);
        }
        if change.parameter != self.target_parameter.id() {
            return Ok(Vec::new());
        }
        let ParamValue::Reference(reference) = change.value else {
            return Ok(Vec::new());
        };
        let selected = change.resolve(reference.uuid).and_then(|id| change.node(id));
        let mut companions = vec![(self.path.id(), ParamValue::Str(String::new()))];
        let Some(selected) = selected else {
            return Ok(companions);
        };
        let Some((path, tags)) =
            crate::applications::oscquery::graph::endpoint_parameter(&selected.node_data().meta.decl_id.0)
        else {
            return Ok(companions);
        };
        let Some(parameter) = selected.engine_param_snapshot() else {
            return Ok(companions);
        };
        companions[0].1 = ParamValue::Str(path.into());
        companions.push((self.tags.id(), ParamValue::Str(tags.into())));
        let kind = match parameter.value {
            ParamValue::Float(_) => "float",
            ParamValue::Int(_) => "int",
            ParamValue::Bool(_) => "bool",
            ParamValue::Vec2(..) => "vec2",
            ParamValue::Vec3(..) => "vec3",
            ParamValue::Str(_) if matches!(tags, "s" | "c") => "text",
            ParamValue::Enum(_) => "text",
            _ => "arguments",
        };
        let operation = self.operation.get_ref().as_str();
        let next = if tags.is_empty() || tags == "I" {
            "Trigger"
        } else if operation == "Trigger" || operation == "Animate" && !tags.bytes().all(|tag| b"ifhd".contains(&tag)) {
            "Set"
        } else {
            operation
        };
        if next != operation {
            companions.push((self.operation.id(), ParamValue::Enum(next.into())));
        }
        companions.push((self.value_kind.id(), ParamValue::Str(kind.into())));
        Ok(companions)
    }
    fn project_decode_data(&mut self, data: &Value) -> Result<(), String> {
        crate::parameters::reject_opaque(data)
    }
}

impl ActionNode {
    fn selected_app(&self) -> Option<NodeUuid> {
        let binding = self.app_reference.get_ref();
        if !binding.is_empty() {
            return Some(binding.uuid);
        }
        uuid::Uuid::parse_str(self.target_app.get_ref().as_str())
            .ok()
            .map(NodeUuid)
    }

    fn update_target_root(&self, ctx: &mut ProcessCtx) {
        let id = self.target_parameter.id();
        let Some(tree) = ctx.tree_snapshot() else {
            return;
        };
        let Some(mut constraints) = tree.node(id).and_then(|node| node.param_constraints.clone()) else {
            return;
        };
        let root = self
            .selected_app()
            .and_then(|uuid| tree.node_id_by_uuid(uuid))
            .and_then(|app| tree.find_child_by_decl_id(app, "parameters"))
            .and_then(|parameters| tree.find_child_by_decl_id(parameters, "parameters/oscquery"))
            .and_then(|oscquery| tree.find_child_by_decl_id(oscquery, REMOTE_DECL))
            .and_then(|remote| tree.node(remote))
            .map_or_else(ReferenceRoot::default, |remote| ReferenceRoot::Uuid(remote.uuid));
        if constraints.reference.root != root {
            constraints.reference.root = root;
            ctx.edits.push(Edit::SetParamConstraints { node: id, constraints });
        }
    }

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

struct Owner {
    control: NodeId,
    own: ApplicationId,
    column: Option<ApplicationId>,
    groups: Vec<ApplicationId>,
    matrix: Option<ApplicationId>,
}

impl Owner {
    fn of_action(engine: &AppEngine, action: &ActionNode) -> Option<Self> {
        let control = engine.nodes.get(action.node_data().parent?)?;
        let owner = engine.nodes.get(control.node_data().parent?)?;
        Self::resolve(engine, owner.node_data().meta.uuid).ok()
    }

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
            matrix: super::controls::matrix_owner(engine, id).map(|media| ApplicationId(media.0)),
        })
    }

    fn target(&self, target: Target) -> Option<ApplicationId> {
        match target {
            Target::Own => Some(self.own),
            Target::Column => self.column,
            Target::Matrix => self.matrix,
            Target::Group { group } => self.groups.iter().find(|id| id.0 == group).copied(),
        }
    }

    fn target_for(&self, app: ApplicationId) -> Option<Target> {
        if app == self.own {
            Some(Target::Own)
        } else if Some(app) == self.column {
            Some(Target::Column)
        } else if self.groups.contains(&app) {
            Some(Target::Group { group: app.0 })
        } else if Some(app) == self.matrix {
            Some(Target::Matrix)
        } else {
            None
        }
    }

    fn available_apps(&self, engine: &AppEngine) -> Vec<ParameterEnumOption> {
        let mut options = crate::parameters::enum_options(&[""]);
        options[0].label = "Choose an app".into();
        for app in std::iter::once(self.own)
            .chain(self.column)
            .chain(self.groups.iter().copied())
            .chain(self.matrix)
        {
            let Some(control) = crate::applications::control_node(engine, app).filter(|control| control.configured())
            else {
                continue;
            };
            let Some(owner) = control.node_data().parent.and_then(|id| engine.nodes.get(id)) else {
                continue;
            };
            let value = control.node_data().meta.uuid.0.to_string();
            if options.iter().any(|option| option.variant_id == value) {
                continue;
            }
            options.push(app_option(value, owner.node_data().meta.label.clone()));
        }
        options
    }
}

fn app_option(value: String, label: String) -> ParameterEnumOption {
    ParameterEnumOption {
        variant_id: value.clone(),
        value: ParamValue::Enum(value),
        label,
        tags: Vec::new(),
        ordering: None,
    }
}

pub(crate) fn target_menu_updates(engine: &AppEngine, actions: &[NodeId]) -> Vec<(NodeId, Edit)> {
    actions
        .iter()
        .filter_map(|id| {
            let AppNode::OscQueryAction(action) = engine.nodes.get(*id)? else {
                return None;
            };
            let owner = Owner::of_action(engine, action)?;
            let id = action.target_app.id();
            let field = engine.nodes.get(id)?;
            let current = field.engine_param_snapshot()?;
            let ParamValue::Enum(selected) = &current.value else {
                return None;
            };
            let mut choices = owner.available_apps(engine);
            // Golden remaps references on duplication. Refresh the matching Enum choice from the
            // remapped reference, and infer a choice for projects saved before Target App existed.
            let bound = action.app_reference.get_ref();
            let preferred = if bound.is_empty() {
                let parameter = engine
                    .node_id_by_uuid(action.target_parameter.get_ref().uuid)
                    .and_then(|id| parameter_target(engine, id));
                let target = parameter.map(|(app, ..)| app).or_else(|| {
                    (!action.path.get_ref().is_empty())
                        .then(|| action.definition().ok())
                        .flatten()
                        .and_then(|definition| owner.target(definition.target))
                });
                target
                    .filter(|&app| owner.target_for(app).is_some())
                    .and_then(|app| crate::applications::control_node(engine, app))
                    .map(|control| control.node_data().meta.uuid.0.to_string())
                    .filter(|value| choices.iter().any(|option| option.variant_id == *value))
                    .unwrap_or_else(|| selected.clone())
            } else {
                bound.uuid.0.to_string()
            };
            if !choices.iter().any(|option| option.variant_id == preferred) {
                let mut unavailable = app_option(preferred.clone(), "Unavailable app".into());
                unavailable.tags.push("unavailable".into());
                choices.push(unavailable);
            }
            let options: ParameterEnumOptions = choices.into();
            let selected_value = (preferred != *selected).then_some(ParamValue::Enum(preferred));
            if selected_value.is_none() && options == current.constraints.enum_options {
                return None;
            }
            Some((
                id,
                Edit::SetParamEnumOptions {
                    node: id,
                    expected_uuid: field.node_data().meta.uuid,
                    expected_value: current.value,
                    selected_value,
                    options,
                },
            ))
        })
        .collect()
}

pub(crate) fn feedback_paths(
    engine: &AppEngine,
    actions: &[NodeId],
) -> std::collections::HashMap<NodeId, std::collections::BTreeSet<String>> {
    let mut paths = std::collections::HashMap::<_, std::collections::BTreeSet<_>>::new();
    for &id in actions {
        let Some(AppNode::OscQueryAction(action)) = engine.nodes.get(id) else {
            continue;
        };
        let Some(owner) = Owner::of_action(engine, action) else {
            continue;
        };
        let reference = action.target_parameter.get_ref();
        let target = if reference.is_empty() {
            action
                .definition()
                .ok()
                .and_then(|definition| owner.target(definition.target).map(|app| (app, definition.path)))
        } else {
            engine
                .node_id_by_uuid(reference.uuid)
                .and_then(|parameter| parameter_target(engine, parameter))
                .map(|(app, path, _)| (app, path.to_owned()))
        };
        let Some((app, path)) = target else { continue };
        if owner.target_for(app).is_none() {
            continue;
        }
        let Some(control) = crate::applications::control_node(engine, app) else {
            continue;
        };
        if action
            .selected_app()
            .is_some_and(|id| id != control.node_data().meta.uuid)
        {
            continue;
        }
        paths.entry(control.id()).or_default().insert(path);
    }
    paths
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

pub(crate) fn for_playback(engine: &AppEngine, owner: NodeUuid) -> Vec<(NodeUuid, ApplicationId, Definition)> {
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
        .filter(|action| action.node_data().effective_enabled)
        .filter_map(|action| {
            let mut definition = action.definition().ok()?;
            let reference = action.target_parameter.get_ref();
            let target = if reference.is_empty() {
                owner.target(definition.target)?
            } else {
                let (application, path, tags) = if let Some(parameter) = engine.node_id_by_uuid(reference.uuid) {
                    parameter_target(engine, parameter)?
                } else {
                    // Catalog projection can arrive after a managed process has started.
                    let app = action.selected_app()?;
                    let AppNode::Application(control) = engine.nodes.get(engine.node_id_by_uuid(app)?)? else {
                        return None;
                    };
                    let owner_node = engine.nodes.get(control.node_data().parent?)?;
                    let application = ApplicationId(owner_node.node_data().meta.uuid);
                    let path = action.path.get_ref().as_str();
                    let tags = action.tags.get_ref().as_str();
                    (application, path, tags)
                };
                if action.selected_app().is_some_and(|id| {
                    crate::applications::control_node(engine, application)
                        .is_none_or(|control| control.node_data().meta.uuid != id)
                }) {
                    return None;
                }
                definition.target = owner.target_for(application)?;
                definition.path = path.into();
                definition.type_tag = tags.into();
                if let Operation::Set { values } | Operation::Animate { values, .. } = &mut definition.operation {
                    *values = action.arguments(tags)?;
                }
                application
            };
            definition.validate().ok()?;
            Some((action.node_data().meta.uuid, target, definition))
        })
        .collect()
}

fn parameter_target(engine: &AppEngine, id: NodeId) -> Option<(ApplicationId, &str, &str)> {
    let AppNode::Parameter(parameter) = engine.nodes.get(id)? else {
        return None;
    };
    if parameter.read_only {
        return None;
    }
    let (path, tags) = crate::applications::oscquery::graph::endpoint_parameter(&parameter.node_data().meta.decl_id.0)?;
    let mut parent = parameter.node_data().parent;
    let mut remote = false;
    while let Some(id) = parent {
        let node = engine.nodes.get(id)?;
        parent = node.node_data().parent;
        match node {
            AppNode::Folder(folder) => remote |= folder.node_data().meta.decl_id.0 == REMOTE_DECL,
            AppNode::Application(control) if remote && control.configured() => {
                let owner = engine.nodes.get(parent?)?;
                return Some((ApplicationId(owner.node_data().meta.uuid), path, tags));
            }
            _ => return None,
        }
    }
    None
}

pub(crate) fn filter_target(engine: &AppEngine, parameter: NodeId, _: NodeId, candidate: NodeId) -> bool {
    let Some((application, ..)) = parameter_target(engine, candidate) else {
        return false;
    };
    let Some(action) = (|| {
        let folder = engine.nodes.get(engine.nodes.get(parameter)?.node_data().parent?)?;
        let AppNode::OscQueryAction(action) = engine.nodes.get(folder.node_data().parent?)? else {
            return None;
        };
        Some(action)
    })() else {
        return false;
    };
    action.selected_app().is_some_and(|id| {
        crate::applications::control_node(engine, application)
            .is_some_and(|control| control.node_data().meta.uuid == id)
    }) && Owner::of_action(engine, action).is_some_and(|owner| owner.target_for(application).is_some())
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
    Ok(())
}
