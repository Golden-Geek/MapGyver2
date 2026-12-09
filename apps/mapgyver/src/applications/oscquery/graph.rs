//! Project the OSCQuery namespace as ordinary Golden folders and parameters.
use super::{
    BuiltIns, Connection, Directory,
    discovery::{Discovered, Observation},
};
use crate::app::{AppEngine, AppNode};
use crate::applications::runtime::{ControlPhase, ControlProcess};
use golden_core::{
    edit::{Edit, NodeTree},
    node::{DeclId, Folder, Node, NodeId, NodeUuid},
    parameter::{
        ParamValue, Parameter, ParameterChangeCheck, ParameterConstraintPolicy, ParameterEnumOption,
        ParameterEnumOptions, ParameterEventBehaviour, RangeConstraint,
    },
    process_ctx::{ProcessCtx, ProcessTreeSnapshot},
    transport::oscquery::{Catalog, Parameter as RemoteParameter},
};
use golden_io::RevisionGuard;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
    time::{Duration, Instant},
};

pub(crate) const REMOTE_DECL: &str = "parameters/oscquery/remote";
const PREFIX: &str = "oscquery:";
pub(crate) const WARNING: &str = "oscquery-connection";
pub(crate) const WRITABLE: &str = "OSCQuery writable";
const CONNECTION_GRACE: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Offline,
    Launching,
    Running,
    Connected,
    Quitting,
}
impl State {
    fn value(self) -> ParamValue {
        ParamValue::Enum(
            match self {
                Self::Offline => "Offline",
                Self::Launching => "Launching",
                Self::Running => "Running",
                Self::Connected => "Connected",
                Self::Quitting => "Quitting",
            }
            .into(),
        )
    }
}

#[derive(Default)]
struct Lifecycle {
    disconnected: Option<(Option<uuid::Uuid>, Instant)>,
}
impl Lifecycle {
    fn sample(&mut self, process: ControlProcess, connected: bool, now: Instant) -> (State, bool) {
        let state = match process.phase {
            ControlPhase::Launching => State::Launching,
            ControlPhase::Quitting => State::Quitting,
            _ if connected => State::Connected,
            ControlPhase::Running => State::Running,
            ControlPhase::Offline => State::Offline,
        };
        if state != State::Running {
            self.disconnected = None;
            return (state, false);
        }
        let since = if let Some((launch, since)) = self.disconnected
            && launch == process.launch
        {
            since
        } else {
            self.disconnected = Some((process.launch, now));
            now
        };
        (state, now.saturating_duration_since(since) >= CONNECTION_GRACE)
    }
}

pub(crate) fn endpoint_parameter(decl: &str) -> Option<(&str, &str)> {
    let (tags, path) = decl.strip_prefix(PREFIX)?.split_once(':')?;
    Some((path, tags))
}

#[cfg(test)]
#[path = "../tests/oscquery_lifecycle.rs"]
mod lifecycle_tests;

pub(super) struct Binding {
    control: NodeId,
    root: NodeId,
    server: NodeId,
    server_uuid: NodeUuid,
    connected: NodeId,
    state: NodeId,
    instance: uuid::Uuid,
    lifecycle: Lifecycle,
    selected: String,
    automatic: bool,
    pub(super) connection: Result<Option<Connection>, String>,
    pub(super) guard: RevisionGuard,
    previous: Option<View>,
}

struct View {
    catalog: Option<Arc<Catalog>>,
    state: State,
    warning: Option<String>,
    services: ParameterEnumOptions,
}

pub(super) struct Update {
    control: NodeId,
    root: NodeId,
    server: NodeId,
    server_uuid: NodeUuid,
    connected: NodeId,
    is_connected: bool,
    state: NodeId,
    control_state: State,
    selected: String,
    guard: RevisionGuard,
    tree: Option<Branch>,
    warning: Option<String>,
    services: ParameterEnumOptions,
}

impl Binding {
    pub(super) fn feedback_candidate(&self, directory: &Directory) -> Option<super::feedback::Candidate> {
        if !self.guard.is_current() {
            return None;
        }
        let (_, Observation::Ready(endpoint)) = directory.observe(self.connection.as_ref().ok()?.as_ref(), false)
        else {
            return None;
        };
        Some(super::feedback::Candidate {
            address: endpoint.host.listener?,
            control: self.control,
            root: self.root,
            guard: self.guard.clone(),
            catalog: endpoint.catalog,
            app_parameters: endpoint.app_parameters,
        })
    }

    pub(super) fn replace(current: &mut Vec<Self>, captured: Vec<Self>) {
        let mut old = std::mem::take(current)
            .into_iter()
            .filter(|binding| binding.guard.is_current())
            .map(|binding| ((binding.control, binding.root), binding))
            .collect::<HashMap<_, _>>();
        *current = captured
            .into_iter()
            .map(|binding| old.remove(&(binding.control, binding.root)).unwrap_or(binding))
            .collect();
    }
    pub(super) fn capture(engine: &AppEngine, directory: &Directory) -> Vec<Self> {
        engine
            .nodes
            .iter()
            .filter_map(|(id, node)| {
                let AppNode::Application(control) = node else {
                    return None;
                };
                control.bind_osc_directory(directory);
                if !control.configured() {
                    return None;
                }
                let group = child(engine, child(engine, id, "parameters")?, "parameters/oscquery")?;
                let root = child(engine, group, REMOTE_DECL)?;
                let (server, selected) = control.osc_service();
                let server_uuid = engine.nodes.get(server)?.node_data().meta.uuid;
                let (state, instance) = control.state_feedback()?;
                let automatic = control
                    .node_data()
                    .parent
                    .and_then(|parent| engine.nodes.get(parent))
                    .is_some_and(crate::applications::automatic_owner);
                Some(Self {
                    control: id,
                    root,
                    server,
                    server_uuid,
                    connected: control.osc_connected_parameter()?,
                    state,
                    instance,
                    lifecycle: Lifecycle::default(),
                    selected: selected.into(),
                    automatic,
                    connection: control.oscquery_connection(),
                    guard: control.guard(),
                    previous: None,
                })
            })
            .collect()
    }

    pub(super) fn update(
        &mut self,
        directory: &Directory,
        processes: &HashMap<uuid::Uuid, ControlProcess>,
        now: Instant,
    ) -> Option<Update> {
        if !self.guard.is_current() {
            return None;
        }
        let connection = self.connection.as_ref().ok().and_then(Option::as_ref);
        let (services, observed) = directory.observe(connection, false);
        let choices = service_choices(&services, &self.selected, auto_server_label(connection, &observed));
        let (catalog, warning) = match observed {
            Observation::Ready(endpoint) => (Some(endpoint.catalog), None),
            Observation::Error(error) => (None, Some(error)),
            Observation::Ambiguous => (
                None,
                Some("Several OSCQuery servers match. Choose a server to connect.".into()),
            ),
            Observation::Waiting => (
                None,
                match &self.connection {
                    Err(error) => Some(error.clone()),
                    Ok(Some(Connection::Service(_))) => {
                        Some("Selected OSCQuery server is not currently advertised.".into())
                    }
                    _ => None,
                },
            ),
        };
        let process = processes.get(&self.instance).copied().unwrap_or_default();
        let (state, warn) = self.lifecycle.sample(process, catalog.is_some(), now);
        let view = View {
            catalog,
            state,
            warning: warn
                .then(|| warning.unwrap_or_else(|| "Application is running but OSCQuery is not connected.".into())),
            services: choices,
        };
        let catalog_changed = self
            .previous
            .as_ref()
            .is_none_or(|previous| match (&previous.catalog, &view.catalog) {
                (Some(a), Some(b)) => !Arc::ptr_eq(a, b),
                (None, None) => false,
                _ => true,
            });
        if !catalog_changed
            && self.previous.as_ref().is_some_and(|old| {
                old.state == view.state && old.warning == view.warning && old.services == view.services
            })
        {
            return None;
        }
        let tree = view
            .catalog
            .as_ref()
            .filter(|_| catalog_changed)
            .map(|catalog| Branch::from_catalog(catalog, self.automatic));
        let update = Update {
            control: self.control,
            root: self.root,
            server: self.server,
            server_uuid: self.server_uuid,
            connected: self.connected,
            is_connected: view.catalog.is_some(),
            state: self.state,
            control_state: view.state,
            selected: self.selected.clone(),
            guard: self.guard.clone(),
            tree,
            warning: view.warning.clone(),
            services: view.services.clone(),
        };
        self.previous = Some(view);
        Some(update)
    }
}

fn child(engine: &AppEngine, parent: NodeId, decl: &str) -> Option<NodeId> {
    let mut next = engine.nodes.get(parent)?.node_data().first_child;
    while let Some(id) = next {
        let node = engine.nodes.get(id)?.node_data();
        if node.meta.decl_id.0 == decl {
            return Some(id);
        }
        next = node.next_sibling;
    }
    None
}

pub(super) fn projected_parameter(
    engine: &AppEngine,
    mut root: NodeId,
    remote: &RemoteParameter,
) -> Option<(NodeId, NodeUuid)> {
    let (parent, _) = remote.path()[1..].rsplit_once('/').unwrap_or(("", &remote.path()[1..]));
    for segment in parent.split('/').filter(|segment| !segment.is_empty()) {
        root = child(engine, root, segment)?;
    }
    let tags = remote.type_tag.as_deref().unwrap_or_default();
    let id = child(engine, root, &format!("{PREFIX}{tags}:{}", remote.path()))?;
    Some((id, engine.nodes.get(id)?.node_data().meta.uuid))
}

fn auto_server_label(connection: Option<&Connection>, observation: &Observation) -> Option<String> {
    let Some(Connection::Auto(expected)) = connection else {
        return None;
    };
    Some(match observation {
        Observation::Ready(endpoint) => endpoint.host.name.as_ref().unwrap_or(expected).clone(),
        _ => format!("<{expected}>"),
    })
}

fn service_choices(services: &[Discovered], selected: &str, auto_label: Option<String>) -> ParameterEnumOptions {
    let mut options = crate::parameters::enum_options(&[""]);
    options[0].label = "Choose a server".into();
    for service in services {
        let id = &service.service.id;
        options.push(ParameterEnumOption {
            variant_id: id.clone(),
            value: ParamValue::Enum(id.clone()),
            label: service.name.as_ref().unwrap_or(&service.service.label).clone(),
            tags: vec![],
            ordering: None,
        });
    }
    // Auto changes only what the locked picker displays, not the saved manual selection.
    if let Some(option) = options.iter_mut().find(|option| option.variant_id == selected) {
        if let Some(label) = auto_label {
            option.label = label;
        }
    } else {
        options.push(ParameterEnumOption {
            variant_id: selected.into(),
            value: ParamValue::Enum(selected.into()),
            label: auto_label.unwrap_or_else(|| format!("{selected} (unavailable)")),
            tags: vec![],
            ordering: None,
        });
    }
    options.into()
}

pub(crate) fn clear_server_hint(ctx: &mut ProcessCtx, (server, selected): (NodeId, &str)) {
    if let Some(uuid) = ctx
        .tree_snapshot()
        .and_then(|tree| tree.node(server))
        .map(|node| node.uuid)
    {
        ctx.edits.push(Edit::SetParamEnumOptions {
            node: server,
            expected_uuid: uuid,
            expected_value: ParamValue::Enum(selected.into()),
            selected_value: None,
            options: service_choices(&[], selected, None),
        });
    }
}

impl Update {
    pub(super) fn control(&self) -> NodeId {
        self.control
    }

    pub(super) fn keep_pending_catalog(&mut self, previous: Self) {
        if self.tree.is_none() && self.root == previous.root && previous.guard.is_current() {
            self.tree = previous.tree;
        }
    }

    pub(super) fn apply(self, ctx: &mut ProcessCtx, source: NodeId) {
        if !self.guard.is_current() {
            return;
        }
        ctx.set_param_feedback_guarded_from(
            source,
            self.connected,
            Some(ParamValue::Bool(self.is_connected)),
            None,
            self.guard.clone(),
        );
        // Golden's scalar feedback channel does not accept enums. A runtime-owned write
        // to the transient enum still uses the normal live Parameter event, with no history.
        let value = self.control_state.value();
        if ctx
            .tree_snapshot()
            .and_then(|tree| tree.node(self.state))
            .and_then(|node| node.param_value.as_ref())
            .is_some_and(|previous| *previous != value)
        {
            ctx.set_param_from(source, self.state, value, ParameterEventBehaviour::Coalesce);
        }
        if let Some(warning) = self.warning.as_deref() {
            ctx.set_node_warning_with(self.control, Some(WARNING), warning, None);
        } else {
            ctx.clear_node_warning(self.control, Some(WARNING));
        }
        ctx.edits.push(Edit::SetParamEnumOptions {
            node: self.server,
            expected_uuid: self.server_uuid,
            expected_value: ParamValue::Enum(self.selected),
            selected_value: None,
            options: self.services,
        });
        if let Some(branch) = self.tree
            && let Some(tree) = ctx.tree_snapshot_arc()
        {
            branch.apply(ctx, &tree, self.root, source);
        }
    }
}

#[derive(Default)]
struct Branch {
    folders: BTreeMap<String, Branch>,
    parameters: BTreeMap<String, (Parameter, bool)>,
}

impl Branch {
    fn from_catalog(catalog: &Catalog, automatic: bool) -> Self {
        let mut tree = Self::default();
        let builtins = automatic.then(|| BuiltIns::detect(catalog));
        for remote in catalog.parameters() {
            let (parent, name) = remote.path()[1..].rsplit_once('/').unwrap_or(("", &remote.path()[1..]));
            let mut branch = &mut tree;
            for segment in parent.split('/').filter(|segment| !segment.is_empty()) {
                branch = branch.folders.entry(segment.into()).or_default();
            }
            let tags = remote.type_tag.as_deref().unwrap_or_default();
            let decl = format!("{PREFIX}{tags}:{}", remote.path());
            let writable =
                remote.supports_write() && !builtins.as_ref().is_some_and(|fields| fields.reserves(remote.path()));
            let mut parameter = Parameter::new(name, value(remote), ParameterChangeCheck::None);
            let meta = &mut parameter.node_data_mut().meta;
            meta.decl_id = DeclId(decl.clone());
            meta.description = remote.description.clone();
            if writable {
                meta.tags.push(WRITABLE.into());
            }
            parameter.read_only = !writable;
            parameter.transient_value = writable;
            parameter.control_modes_enabled = false;
            parameter.constraints.policy = ParameterConstraintPolicy::Reject;
            let range = |index: usize| remote.ranges.get(index).and_then(Option::as_ref);
            if matches!(parameter.value, ParamValue::Int(_) | ParamValue::Float(_))
                && let Some(range) = range(0)
            {
                parameter.constraints.range = RangeConstraint::uniform(
                    range.min.as_ref().and_then(Value::as_f64),
                    range.max.as_ref().and_then(Value::as_f64),
                );
            }
            if matches!(parameter.value, ParamValue::Enum(_))
                && let Some(range) = range(0)
            {
                parameter.constraints.enum_options =
                    crate::parameters::enum_options(&range.values.iter().filter_map(Value::as_str).collect::<Vec<_>>())
                        .into();
            }
            branch.parameters.insert(decl, (parameter, remote.value.is_some()));
        }
        tree
    }

    fn apply(mut self, ctx: &mut ProcessCtx, tree: &ProcessTreeSnapshot, parent: NodeId, source: NodeId) {
        for child in tree.child_ids_slice(parent).iter().filter_map(|id| tree.node(*id)) {
            if let Some(folder) = self.folders.remove(&child.decl_id) {
                folder.apply(ctx, tree, child.id, source);
            } else if let Some((mut parameter, sampled)) = self.parameters.remove(&child.decl_id) {
                if child
                    .param_value
                    .as_ref()
                    .is_some_and(|value| std::mem::discriminant(value) == std::mem::discriminant(&parameter.value))
                    && child.param_constraints.as_ref() == Some(&parameter.constraints)
                    && child.tags == parameter.node_data().meta.tags
                {
                    if sampled
                        && child.param_value.as_ref() != Some(&parameter.value)
                        && !matches!(parameter.value, ParamValue::Trigger())
                        && let Ok(value) = parameter.engine_prepare_param_value(parameter.value.clone())
                    {
                        ctx.set_param_from(source, child.id, value, ParameterEventBehaviour::Coalesce);
                    }
                    continue;
                }
                parameter.node_data_mut().meta.uuid = child.uuid;
                self.parameters.insert(child.decl_id.clone(), (parameter, sampled));
                ctx.edits.push(Edit::RemoveNode { node: child.id });
            } else {
                ctx.edits.push(Edit::RemoveNode { node: child.id });
            }
        }
        for tree in self.trees() {
            ctx.edits.push(Edit::AddNodeTree {
                parent,
                prev_sibling: None,
                tree,
            });
        }
    }

    fn trees(self) -> Vec<NodeTree> {
        self.folders
            .into_iter()
            .map(|(label, branch)| {
                let mut folder = Folder::new_schema_owned(&label);
                folder.node_data_mut().meta.decl_id = DeclId(label);
                folder.node_data_mut().meta.presentation.default_color =
                    Some(crate::parameters::folder_colors::AUTOMATION);
                let mut tree = NodeTree::new(folder);
                for child in branch.trees() {
                    tree.push_child(child);
                }
                tree
            })
            .chain(
                self.parameters
                    .into_values()
                    .map(|(parameter, _)| NodeTree::new(parameter)),
            )
            .collect()
    }
}

fn value(remote: &RemoteParameter) -> ParamValue {
    value_from(remote, remote.value.as_deref().unwrap_or_default())
}

pub(super) fn feedback_value(remote: &RemoteParameter, values: &[Value]) -> Option<ParamValue> {
    let tags = remote.type_tag.as_deref()?;
    let first = values.first()?;
    let valid = match tags {
        "i" => first.as_i64().is_some_and(|value| i32::try_from(value).is_ok()),
        "f" | "d" => first.as_f64().is_some(),
        "s" | "c" => first.is_string(),
        "T" | "F" => first.is_boolean() || first.as_i64().is_some_and(|value| matches!(value, 0 | 1)),
        tags if remote.is_numeric() => values.len() == tags.len() && values.iter().all(Value::is_number),
        _ => true,
    };
    valid.then(|| value_from(remote, values))
}

fn value_from(remote: &RemoteParameter, values: &[Value]) -> ParamValue {
    let first = values.first().unwrap_or(&Value::Null);
    let component = |index| values.get(index).and_then(Value::as_f64).unwrap_or(0.0);
    match remote.type_tag.as_deref() {
        _ if remote.is_trigger() => ParamValue::Trigger(),
        Some("i") => ParamValue::Int(first.as_i64().and_then(|n| i32::try_from(n).ok()).unwrap_or_default()),
        Some("f" | "d") => ParamValue::Float(component(0)),
        Some("s") => match remote
            .ranges
            .first()
            .and_then(Option::as_ref)
            .and_then(|range| range.values.first())
            .and_then(Value::as_str)
        {
            Some(default) => ParamValue::Enum(first.as_str().unwrap_or(default).into()),
            None => ParamValue::Str(first.as_str().unwrap_or_default().into()),
        },
        Some("c") => ParamValue::Str(first.as_str().unwrap_or_default().into()),
        Some("T" | "F") => ParamValue::Bool(
            first
                .as_bool()
                .or_else(|| first.as_i64().map(|value| value != 0))
                .unwrap_or(remote.type_tag.as_deref() == Some("T")),
        ),
        Some(tags) if remote.is_numeric() && !tags.contains('h') && tags.len() == 2 => {
            ParamValue::Vec2(component(0), component(1))
        }
        Some(tags) if remote.is_numeric() && !tags.contains('h') && tags.len() == 3 => {
            ParamValue::Vec3(component(0), component(1), component(2))
        }
        _ => ParamValue::Str(serde_json::to_string(values).unwrap_or_default()),
    }
}

pub(crate) fn arguments(tags: &str, value: &ParamValue) -> Option<Vec<Value>> {
    Some(match value {
        ParamValue::Trigger() => vec![],
        ParamValue::Int(value) => vec![json!(value)],
        ParamValue::Float(value) => vec![json!(value)],
        ParamValue::Enum(value) => vec![json!(value)],
        ParamValue::Str(value) if matches!(tags, "s" | "c") => vec![json!(value)],
        ParamValue::Bool(value) => vec![json!(value)],
        ParamValue::Vec2(x, y) => return numeric_arguments(tags, &[*x, *y]),
        ParamValue::Vec3(x, y, z) => return numeric_arguments(tags, &[*x, *y, *z]),
        ParamValue::Str(value) => serde_json::from_str(value).ok()?,
        _ => return None,
    })
}

fn numeric_arguments(tags: &str, values: &[f64]) -> Option<Vec<Value>> {
    if tags.len() != values.len() {
        return None;
    }
    tags.bytes()
        .zip(values)
        .map(|(tag, &value)| {
            if tag == b'i' {
                (value.fract() == 0.0 && (f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(&value))
                    .then(|| json!(value as i32))
            } else {
                value.is_finite().then(|| json!(value))
            }
        })
        .collect()
}
