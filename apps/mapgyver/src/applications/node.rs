//! Reusable app-control settings. Definitions project Parameters, never opaque node data.
use super::protocol::*;
use crate::app::AppEngine;
use golden_core::{
    edit::{Edit, NodeTree},
    node,
    node::{Node, NodeId, ParameterHandle, ParameterValidationContext, ParameterValueType, UserCreatableItem},
    parameter::{Enum, File, ParamValue, ParameterEventBehaviour},
    process_ctx::ProcessCtx,
};
use golden_io::{RevisionGuard, RevisionSource};
use std::sync::{
    Arc, OnceLock,
    atomic::{AtomicBool, Ordering},
};

#[node("mapgyver.app_control", label = "App control", can_be_disabled = false)]
#[children(folder(parameters, label = "App Control Parameters", short_name = "parameters", color = crate::parameters::folder_colors::AUTOMATION, can_be_disabled = false) {
    app_file: File = File::default() (
        label = "App file", file_allowed_extensions = vec!["exe".into()]
    );
    state: Enum = "Offline" (label = "State", read_only = true, transient_value = true,
        enum_options = crate::parameters::enum_options(&["Offline", "Launching", "Running", "Connected", "Quitting"]));
    directory: File = File::default() (label = "Working directory", widget = "directory");
    window: Enum = "Normal" (
        label = "Window", description = "Initial window state. Minimized leaves the window available without activating it.",
        enum_options = crate::parameters::enum_options(&["Normal", "Minimized", "Hidden"])
    );
    readiness: Enum = "ProcessStarted" (
        label = "Ready when", enum_options = crate::parameters::enum_options(&["ProcessStarted", "Spout"])
    );
    sender: String = "Sender" (label = "Spout sender");
    first_frame: bool = false (label = "Wait for first frame");
    timeout_ms: f64 = 5000.0 [1.0..600000.0] (
        label = "Ready timeout", widget = "time", unit = "ms", step = 1.0, constraint_policy = "reject"
    );
    inherit_environment: bool = true (label = "Inherit environment");
    graceful_ms: f64 = 2000.0 [0.0..600000.0] (
        label = "Graceful stop", widget = "time", unit = "ms", step = 1.0, constraint_policy = "reject"
    );
    kill_app: ParamValue = ParamValue::Trigger() (
        label = "Kill App", description = "Force-stop the managed process and leave it stopped until its current demand is released.",
        dependency = |node: &Self| node.configured()
    );
    retirement_ms: f64 = 5000.0 [1.0..600000.0] (
        label = "Retirement timeout", widget = "time", unit = "ms", step = 1.0, constraint_policy = "reject"
    );
    restart_enabled: bool = true (label = "Restart on failure");
    initial_ms: f64 = 500.0 [1.0..600000.0] (
        label = "Initial restart delay", widget = "time", unit = "ms", step = 1.0, constraint_policy = "reject"
    );
    maximum_ms: f64 = 30000.0 [1.0..600000.0] (
        label = "Maximum restart delay", widget = "time", unit = "ms", step = 1.0, constraint_policy = "reject"
    );
    pre: i32 = 0 [0..65535] (label = "Preload Before", description = "Count neighboring Columns for Column/Cell control, or neighboring groups at the same depth for Group control.", constraint_policy = "reject");
    post: i32 = 0 [0..65535] (label = "Keep After", description = "Count neighboring Columns for Column/Cell control, or neighboring groups at the same depth for Group control.", constraint_policy = "reject");
    folder(oscquery, label = "OSCQuery", color = crate::parameters::folder_colors::AUTOMATION, can_be_disabled = false) {
        oscquery_mode: Enum = "Auto" (
            label = "Connection", enum_options = super::oscquery::connection_options()
        );
        oscquery_connected: bool = false (label = "Connected", read_only = true);
        oscquery_server: Enum = "" (
            label = "Server", description = "Auto matches the app filename without its extension. Select Server lets you choose an advertised server.",
            enabled = false, can_be_disabled = false
        );
        oscquery_port: i32 = 0 [0..65535] (label = "Local port", constraint_policy = "reject",
            enabled = false, can_be_disabled = false);
        oscquery_refresh: ParamValue = ParamValue::Trigger() (label = "Refresh parameters");
        folder(remote, label = "Remote Parameters", color = crate::parameters::folder_colors::AUTOMATION, can_be_disabled = false) {}
    }
})]
pub struct AppControlNode {
    #[state(default = crate::matrix::controls::Pulses::default())]
    pulses: crate::matrix::controls::Pulses,
    #[state(default = RevisionSource::default())]
    revision: RevisionSource,
    #[state(default = uuid::Uuid::new_v4())]
    definition_instance: uuid::Uuid,
    #[state(default = OnceLock::new())]
    invalidation: OnceLock<Arc<dyn Fn() + Send + Sync>>,
    #[state(default = AtomicBool::new(false))]
    was_configured: AtomicBool,
    #[state(default = OnceLock::new())]
    osc_directory: OnceLock<super::oscquery::Directory>,
}

impl AppControlNode {
    pub(crate) fn claim_control(&mut self, action: crate::matrix::controls::Action, token: uuid::Uuid) -> bool {
        self.pulses.claim(action, token)
    }
    pub(crate) fn embedded() -> Self {
        let mut node = Self::new();
        node.node_data_mut().meta.can_be_disabled = false;
        node.node_data_mut().meta.user_permissions = Default::default();
        node
    }
    fn from_definition(definition: &ApplicationDefinition) -> Self {
        let mut node = Self::new();
        node.app_file = ParameterHandle::new(File::new(definition.executable.as_deref().unwrap_or_default()));
        node.directory = ParameterHandle::new(File::new(definition.directory.as_deref().unwrap_or_default()));
        node.window = ParameterHandle::new(Enum::new(match definition.window {
            ApplicationWindow::Hidden => "Hidden",
            ApplicationWindow::Normal => "Normal",
            ApplicationWindow::Minimized => "Minimized",
        }));
        if let ApplicationReadiness::Spout {
            sender,
            first_frame,
            timeout_ms,
        } = &definition.readiness
        {
            node.readiness = ParameterHandle::new(Enum::new("Spout"));
            node.sender = ParameterHandle::new(sender.clone());
            node.first_frame = ParameterHandle::new(*first_frame);
            node.timeout_ms = ParameterHandle::new(f64::from(*timeout_ms));
        }
        node.inherit_environment = ParameterHandle::new(definition.environment.is_none());
        node.graceful_ms = ParameterHandle::new(f64::from(definition.stop.graceful_ms));
        node.retirement_ms = ParameterHandle::new(f64::from(definition.stop.retirement_ms));
        node.restart_enabled = ParameterHandle::new(definition.restart.enabled);
        node.initial_ms = ParameterHandle::new(f64::from(definition.restart.initial_ms));
        node.maximum_ms = ParameterHandle::new(f64::from(definition.restart.maximum_ms));
        node
    }
    pub(crate) fn configured(&self) -> bool {
        !self.app_file.get_ref().as_str().is_empty()
    }
    pub(crate) fn state_feedback(&self) -> Option<(NodeId, uuid::Uuid)> {
        self.state
            .is_bound()
            .then(|| (self.state.id(), self.definition_instance))
    }
    /// Authored OSCQuery target for this App Control, independent of its process launch key.
    pub fn oscquery_connection(&self) -> Result<Option<super::oscquery::Connection>, String> {
        if !self.configured() {
            return Ok(None);
        }
        super::oscquery::Connection::from_parameters(
            self.app_file.get_ref().as_str(),
            self.oscquery_mode.get_ref().as_str(),
            self.osc_service_name(),
            self.oscquery_port.get(),
        )
        .map(Some)
    }
    pub(crate) fn osc_service(&self) -> (NodeId, &str) {
        (self.oscquery_server.id(), self.osc_service_name())
    }

    fn osc_service_name(&self) -> &str {
        self.oscquery_server.get_ref().as_str()
    }

    pub(crate) fn bind_osc_directory(&self, directory: &super::oscquery::Directory) {
        self.osc_directory.get_or_init(|| directory.clone());
    }

    pub(crate) fn osc_connected_parameter(&self) -> Option<NodeId> {
        self.oscquery_connected.is_bound().then(|| self.oscquery_connected.id())
    }

    fn sync_oscquery_editability(&self, ctx: &mut ProcessCtx) {
        let mode = self.oscquery_mode.get_ref().as_str();
        for (parameter, enabled) in [
            (self.oscquery_port.id(), mode == "LocalPort"),
            (self.oscquery_server.id(), mode == "Service"),
        ] {
            if parameter != NodeId(0) {
                ctx.patch_node_meta(
                    parameter,
                    golden_core::node::NodeMetaPatch {
                        enabled: Some(enabled),
                        ..Default::default()
                    },
                );
            }
        }
    }
    pub(super) fn set_file_edit(&self, executable: Option<String>) -> Edit {
        Edit::SetParam {
            node: self.app_file.id(),
            value: ParamValue::File(executable.unwrap_or_default()),
            behaviour: ParameterEventBehaviour::Append,
        }
    }
    pub(crate) fn enabled(&self, engine: &AppEngine) -> bool {
        crate::media::routing_enabled(engine, self)
    }
    pub(crate) fn availability(&self, engine: &AppEngine) -> super::demand::DefinitionAvailability {
        use super::demand::DefinitionAvailability;
        if !self.enabled(engine) {
            DefinitionAvailability::Disabled
        } else if !self.configured() {
            DefinitionAvailability::Unconfigured
        } else {
            DefinitionAvailability::Configured
        }
    }
    pub fn snapshot(&self, engine: &AppEngine) -> Result<ApplicationSnapshot, String> {
        let owner = self.node_data().parent.and_then(|id| engine.nodes.get(id));
        let id = match owner {
            Some(crate::app::AppNode::Media(media)) => media.node_data().meta.uuid,
            Some(crate::app::AppNode::MatrixCell(cell)) => cell.node_data().meta.uuid,
            Some(crate::app::AppNode::MatrixColumn(column)) => column.node_data().meta.uuid,
            Some(crate::app::AppNode::MatrixColumnGroup(group)) => group.node_data().meta.uuid,
            _ => self.node_data().meta.uuid,
        };
        Ok(ApplicationSnapshot {
            id: ApplicationId(id),
            label: self.node_data().meta.label.clone(),
            enablement: if !self.node_data().meta.enabled {
                ApplicationEnablement::Disabled
            } else if !self.enabled(engine) {
                ApplicationEnablement::DisabledByParent
            } else {
                ApplicationEnablement::Enabled
            },
            revision: self.revision.reader().current(),
            definition_instance: self.definition_instance,
            definition: self.definition(engine)?,
        })
    }
    pub fn guard(&self) -> RevisionGuard {
        let reader = self.revision.reader();
        reader.guard_at(reader.current())
    }
    pub(crate) fn invalidate(&self) {
        self.revision.advance();
        // Inactive, default Cell settings do not change demand when their declared
        // Parameters materialize. Both activation and clearing a configured file do.
        let configured = self.configured();
        let previous = self.was_configured.swap(configured, Ordering::AcqRel);
        if configured || previous {
            if let Some(directory) = self.osc_directory.get() {
                directory.configuration_changed();
            }
            if let Some(notify) = self.invalidation.get() {
                notify();
            }
        }
    }
    pub(crate) fn invalidate_osc_actions(&self) {
        if let Some(notify) = self.invalidation.get() {
            notify();
        }
    }
    pub(crate) fn bind_invalidation(&self, notify: impl Fn() + Send + Sync + 'static) {
        self.was_configured.store(self.configured(), Ordering::Release);
        let _ = self.invalidation.set(Arc::new(notify));
    }
    pub(crate) fn distances(&self) -> (u16, u16) {
        (self.pre.get() as u16, self.post.get() as u16)
    }
    pub(crate) fn distance_values(&self, pre: u16, post: u16) -> [(NodeId, ParamValue); 2] {
        [
            (self.pre.id(), ParamValue::Int(pre.into())),
            (self.post.id(), ParamValue::Int(post.into())),
        ]
    }
    fn scalar_values(&self) -> Vec<(NodeId, ParamValue)> {
        vec![
            (
                self.app_file.id(),
                ParamValue::File(self.app_file.get_ref().as_str().into()),
            ),
            (
                self.directory.id(),
                ParamValue::File(self.directory.get_ref().as_str().into()),
            ),
            (
                self.window.id(),
                ParamValue::Enum(self.window.get_ref().as_str().into()),
            ),
            (
                self.readiness.id(),
                ParamValue::Enum(self.readiness.get_ref().as_str().into()),
            ),
            (self.sender.id(), ParamValue::Str(self.sender.get_ref().clone())),
            (self.first_frame.id(), ParamValue::Bool(self.first_frame.get())),
            (self.timeout_ms.id(), ParamValue::Float(self.timeout_ms.get())),
            (
                self.inherit_environment.id(),
                ParamValue::Bool(self.inherit_environment.get()),
            ),
            (self.graceful_ms.id(), ParamValue::Float(self.graceful_ms.get())),
            (self.retirement_ms.id(), ParamValue::Float(self.retirement_ms.get())),
            (self.restart_enabled.id(), ParamValue::Bool(self.restart_enabled.get())),
            (self.initial_ms.id(), ParamValue::Float(self.initial_ms.get())),
            (self.maximum_ms.id(), ParamValue::Float(self.maximum_ms.get())),
        ]
    }
    fn scalar_definition(
        &self,
        change: Option<&ParameterValidationContext<'_>>,
    ) -> Result<ApplicationDefinition, String> {
        let optional = |value: String| (!value.is_empty()).then_some(value);
        let window = match read(&self.window, change)?.as_str() {
            "Hidden" => ApplicationWindow::Hidden,
            "Normal" => ApplicationWindow::Normal,
            "Minimized" => ApplicationWindow::Minimized,
            _ => return Err("unknown app-control window mode".into()),
        };
        let readiness = match read(&self.readiness, change)?.as_str() {
            "ProcessStarted" => ApplicationReadiness::ProcessStarted,
            "Spout" => ApplicationReadiness::Spout {
                sender: read(&self.sender, change)?,
                first_frame: read(&self.first_frame, change)?,
                timeout_ms: deadline(&self.timeout_ms, change)?,
            },
            _ => return Err("unknown app-control readiness mode".into()),
        };
        Ok(ApplicationDefinition {
            executable: optional(read(&self.app_file, change)?.as_str().into()),
            directory: optional(read(&self.directory, change)?.as_str().into()),
            arguments: vec![],
            environment: (!read(&self.inherit_environment, change)?).then(Vec::new),
            window,
            readiness,
            stop: ApplicationStop {
                graceful_ms: deadline(&self.graceful_ms, change)?,
                retirement_ms: deadline(&self.retirement_ms, change)?,
            },
            restart: ApplicationRestart {
                enabled: read(&self.restart_enabled, change)?,
                initial_ms: deadline(&self.initial_ms, change)?,
                maximum_ms: deadline(&self.maximum_ms, change)?,
            },
        })
    }
    pub(super) fn definition(&self, engine: &AppEngine) -> Result<ApplicationDefinition, String> {
        self.with_entries(
            self.scalar_definition(None)?,
            &|id| engine.nodes.get(id).map(|node| node as &dyn Node),
            None,
        )
    }
    fn with_entries<'a>(
        &self,
        mut definition: ApplicationDefinition,
        lookup: &dyn Fn(NodeId) -> Option<&'a dyn Node>,
        change: Option<&ParameterValidationContext<'_>>,
    ) -> Result<ApplicationDefinition, String> {
        let mut environments = Vec::new();
        let mut next = self.node_data().first_child;
        let mut count = 0;
        while let Some(id) = next {
            let child = lookup(id).ok_or("app-control child is missing")?;
            next = child.node_data().next_sibling;
            if crate::parameters::is_parameter_folder(child)
                || child.get_type() == crate::matrix::oscquery_actions::ACTION_TYPE
            {
                continue;
            }
            count += 1;
            if count > 384 {
                return Err("app control exceeds 256 Arguments or 128 Environment entries".into());
            }
            if let Some(node) = child.as_any().downcast_ref::<super::ArgumentNode>() {
                definition.arguments.push(node.project_value(change)?);
            } else if let Some(node) = child.as_any().downcast_ref::<super::EnvironmentNode>() {
                environments.push(node.project_entry(change)?);
            } else {
                return Err("app control only owns Argument and Environment children".into());
            }
            if definition.arguments.len() > 256 || environments.len() > 128 {
                return Err("app control exceeds 256 Arguments or 128 Environment entries".into());
            }
        }
        if definition.environment.is_some() {
            definition.environment = Some(environments);
        }
        definition.validate()?;
        Ok(definition)
    }
    pub(super) fn configuration_values(&self, definition: &ApplicationDefinition) -> Vec<(NodeId, ParamValue)> {
        self.scalar_values()
            .into_iter()
            .zip(Self::from_definition(definition).scalar_values())
            .map(|((node, _), (_, value))| (node, value))
            .collect()
    }
}

pub(crate) fn read<T: ParameterValueType + PartialEq>(
    handle: &ParameterHandle<T>,
    change: Option<&ParameterValidationContext<'_>>,
) -> Result<T, String> {
    match change.and_then(|change| change.parameter_value(handle.id())) {
        Some(value) => T::from_param_value(&value).ok_or_else(|| "app-control Parameter type is invalid".into()),
        None => Ok(handle.get_ref().clone()),
    }
}

fn deadline(handle: &ParameterHandle<f64>, change: Option<&ParameterValidationContext<'_>>) -> Result<u32, String> {
    let value = read(handle, change)?;
    if value.is_finite() && value.fract() == 0.0 && (0.0..=600_000.0).contains(&value) {
        Ok(value as u32)
    } else {
        Err("app-control deadlines must be whole milliseconds in 0..600000".into())
    }
}

#[node("mapgyver.app_control", from_struct)]
impl Node for AppControlNode {
    fn init(&mut self, ctx: &mut ProcessCtx) {
        self.sync_oscquery_editability(ctx);
    }
    fn attached_requires_tree_snapshot(&self) -> bool {
        // Fresh declarations bind from their generated child events. Existing descendants
        // (load/replacement) need the snapshot to recover their identities and values.
        self.node_data().first_child.is_some()
    }
    fn init_requires_tree_snapshot(&self) -> bool {
        false
    }
    fn ready_requires_tree_snapshot(&self) -> bool {
        false
    }
    fn needs_update(&self) -> bool {
        false
    }
    fn execution_rule(&self) -> golden_core::engine::NodeExecutionRule {
        golden_core::engine::NodeExecutionRule::passive()
    }
    fn destroy(&mut self, _: &mut ProcessCtx) {
        self.pulses.destroy();
        self.invalidate();
    }
    fn on_node_ready(&mut self, _: &mut ProcessCtx, _: golden_core::node::NodeCreationContext) {
        self.pulses.ready();
    }
    fn on_custom_event(&mut self, ctx: &mut ProcessCtx, event: golden_core::events::CustomEvent) {
        let id = self.id();
        self.pulses.result(ctx, id, &event);
    }
    fn on_effective_enabled_changed(&mut self, _: &mut ProcessCtx, enabled: bool) {
        if !enabled {
            self.pulses.revoke();
        }
        self.invalidate();
    }
    fn child_event_interest_depth(&self, event: &golden_core::events::Event) -> u32 {
        if matches!(event.kind, golden_core::events::EventKind::ParamChanged { .. }) {
            u32::MAX
        } else {
            1
        }
    }
    fn on_param_change(&mut self, ctx: &mut ProcessCtx, node: NodeId, _: ParamValue) {
        if node == self.kill_app.id() {
            self.pulses
                .invoke(ctx, &self.node_data, crate::matrix::controls::Action::KillApp);
        } else if node == self.state.id()
            || self.osc_connected_parameter() == Some(node)
            || ctx.current_event().is_some_and(|event| {
                matches!(event.kind, golden_core::events::EventKind::ParamChanged { source: Some(source), .. }
                    if ctx.tree_snapshot().and_then(|tree| tree.node(source))
                        .is_some_and(|node| node.node_type == "mapgyver.media.manager"))
            })
        {
            // Runtime feedback must not invalidate the binding that published it.
        } else if node == self.oscquery_refresh.id() {
            if let Some(directory) = self.osc_directory.get()
                && let Ok(Some(connection)) = self.oscquery_connection()
            {
                directory.refresh(&connection);
            }
        } else if let Some(remote) = ctx.tree_snapshot().and_then(|tree| tree.node(node))
            && let Some((path, tags)) = super::oscquery::graph::endpoint_parameter(&remote.decl_id)
        {
            if remote.tags.iter().any(|tag| tag == super::oscquery::graph::WRITABLE)
                && let Some(directory) = self.osc_directory.get()
                && let Ok(Some(connection)) = self.oscquery_connection()
                && let Some(golden_core::events::EventKind::ParamChanged { new_value, .. }) =
                    ctx.current_event().map(|event| &event.kind)
            {
                directory.write(connection, self.guard(), path, tags, new_value.clone());
            }
        } else if ctx.tree_snapshot().is_none_or(|tree| {
            tree.node(node)
                .and_then(|leaf| leaf.parent)
                .and_then(|parent| tree.node(parent))
                .and_then(|folder| folder.parent)
                .and_then(|owner| tree.node(owner))
                .is_none_or(|owner| owner.node_type != crate::matrix::oscquery_actions::ACTION_TYPE)
        }) {
            self.invalidate();
            if node == self.oscquery_mode.id() {
                self.sync_oscquery_editability(ctx);
            }
            if node == self.app_file.id()
                || node == self.oscquery_mode.id()
                || node == self.oscquery_server.id()
                || node == self.oscquery_port.id()
            {
                if let Some(status) = self.osc_connected_parameter() {
                    ctx.set_param_feedback_from(self.id(), status, None);
                }
                if !self.configured() {
                    if node == self.app_file.id() {
                        super::oscquery::graph::clear_server_hint(ctx, self.osc_service());
                    }
                    if self.state.is_bound() && self.state.get_ref().as_str() != "Offline" {
                        ctx.set_param_from(
                            self.id(),
                            self.state.id(),
                            ParamValue::Enum("Offline".into()),
                            ParameterEventBehaviour::Coalesce,
                        );
                    }
                }
                ctx.clear_node_warning(self.id(), Some(super::oscquery::graph::WARNING));
            }
        }
    }
    fn on_structure_changed(&mut self, ctx: &mut ProcessCtx) {
        use golden_core::events::EventKind;
        // Arguments, environment entries and actions are direct children.
        // Replacing projected OSCQuery folders or parameters is runtime feedback, not
        // a new definition. Invalidate those changes only at an authored boundary.
        let owner = self.id();
        if ctx.events.iter().any(|event| match event.kind {
            EventKind::ChildAdded { parent, .. }
            | EventKind::ChildRemoved { parent, .. }
            | EventKind::ChildReplaced { parent, .. }
            | EventKind::ChildReordered { parent, .. } => parent == owner,
            EventKind::ChildMoved {
                old_parent, new_parent, ..
            } => old_parent == owner || new_parent == owner,
            _ => false,
        }) {
            self.invalidate();
        }
    }
    fn project_decode_data(&mut self, value: &serde_json::Value) -> Result<(), String> {
        crate::parameters::reject_opaque(value)
    }
    fn engine_validate_project_candidate(&self) -> Result<(), String> {
        self.scalar_definition(None)?.validate()
    }
    fn validate_parameter_change(&self, change: &ParameterValidationContext<'_>) -> Result<(), String> {
        self.with_entries(
            self.scalar_definition(Some(change))?,
            &|id| change.node(id),
            Some(change),
        )
        .map(|_| ())
    }
    fn create_user_item(&self, node_type: &str) -> Option<Box<dyn Node>> {
        match node_type {
            super::entries::ARGUMENT_TYPE => Some(Box::new(super::ArgumentNode::new())),
            super::entries::ENVIRONMENT_TYPE => Some(Box::new(super::EnvironmentNode::new())),
            crate::matrix::oscquery_actions::ACTION_TYPE => {
                Some(Box::new(crate::matrix::oscquery_actions::ActionNode::new()))
            }
            _ => None,
        }
    }
    fn create_user_item_tree_with_context(
        &self,
        node_type: &str,
        context: &golden_core::node::UserItemCreationContext<'_>,
    ) -> Option<NodeTree> {
        let limit = match node_type {
            super::entries::ARGUMENT_TYPE => 256,
            super::entries::ENVIRONMENT_TYPE => 128,
            crate::matrix::oscquery_actions::ACTION_TYPE
                if context
                    .node(self.node_data().parent?)
                    .is_some_and(|node| crate::matrix::oscquery_actions::OWNER_TYPES.contains(&node.get_type())) =>
            {
                128
            }
            _ => return None,
        };
        let mut next = self.node_data().first_child;
        let mut count = 0;
        while let Some(id) = next {
            let child = context.node(id)?;
            next = child.node_data().next_sibling;
            if child.get_type() == node_type {
                count += 1;
            }
            if count == limit {
                return None;
            }
        }
        self.create_user_item_tree(node_type)
    }
    fn user_creatable_items_require_tree_snapshot(&self) -> bool {
        true
    }
    fn user_creatable_items_with_context(
        &self,
        snapshot: &golden_core::process_ctx::ProcessTreeSnapshot,
        _: NodeId,
        _: &dyn Fn(NodeId) -> Vec<UserCreatableItem>,
    ) -> Vec<UserCreatableItem> {
        if self
            .node_data()
            .parent
            .and_then(|owner| snapshot.node(owner))
            .is_some_and(|owner| crate::matrix::oscquery_actions::OWNER_TYPES.contains(&owner.node_type.as_str()))
        {
            let kind = crate::matrix::oscquery_actions::ACTION_TYPE;
            vec![UserCreatableItem::new(kind, kind, "Parameter Control").with_select_when_created(false)]
        } else {
            Vec::new()
        }
    }
    fn user_container_rules(&self) -> Option<golden_core::node::UserContainerRules> {
        Some(golden_core::node::UserContainerRules::new(&[
            super::entries::ARGUMENT_TYPE,
            super::entries::ENVIRONMENT_TYPE,
            crate::matrix::oscquery_actions::ACTION_TYPE,
        ]))
    }
}
