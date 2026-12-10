//! Layer/Group settings are authored Parameters; definitions are read projections only.
use super::controls::Action;
use super::playback::AutoNext;
use super::protocol::*;
use golden_core::{
    edit::Edit,
    node,
    node::{Node, NodeId, ParameterHandle, ParameterValidationContext, UserContainerRules},
    parameter::{Enum, ParamValue, ParameterEventBehaviour, Vec2},
    process_ctx::ProcessCtx,
};
use std::sync::OnceLock;

pub const LAYER_TYPE: &str = "mapgyver.matrix.layer";
pub const GROUP_TYPE: &str = "mapgyver.matrix.group";
pub use super::cell_node::CELL_TYPE;
pub use super::column_node::COLUMN_TYPE;

#[derive(Clone, Copy)]
enum Kind {
    Layer,
    Group,
}

#[node("mapgyver.matrix.element", label = "Matrix element", user_permissions = golden_core::node::NodeUserPermissions {
    can_edit_name: true, can_edit_color: true, ..Default::default()
})]
#[children(folder(parameters, label = "Layer Parameters", short_name = "parameters", color = crate::parameters::folder_colors::MATRIX, can_be_disabled = false) {
    stop: ParamValue = ParamValue::Trigger() (label = "Stop");
    previous_cell: ParamValue = ParamValue::Trigger() (label = "Previous Cell", dependency = |node: &Self| node.is_layer());
    next_cell: ParamValue = ParamValue::Trigger() (label = "Next Cell", dependency = |node: &Self| node.is_layer());
    navigation_wait: Enum = "Direct" (label = "Previous/Next Wait", enum_options = crate::parameters::enum_options(super::controls::WAIT_MODES), constraint_policy = "reject", dependency = |node: &Self| node.is_layer());
    auto_next: Enum = "None" (label = "Auto Next", description = "Loop through this Layer's playable Cells after playback starts.", enum_options = crate::parameters::enum_options(AutoNext::MODES), constraint_policy = "reject", dependency = |node: &Self| node.is_layer());
    auto_next_time_ms: f64 = 1000.0 [1.0..4294967295.0] (label = "Advance After", widget = "time", unit = "ms", step = 1.0, constraint_policy = "reject", dependency = |node: &Self| node.is_layer());
    auto_next_lead: bool = false (label = "Include Transition Time", description = "Start the next Cell early so this media keeps playing during the transition.", dependency = |node: &Self| node.is_layer());
    opacity: f64 = 1.0 [0.0..1.0] (label = "Opacity", constraint_policy = "reject");
    blend: Enum = "Normal" (label = "Blend Mode", enum_options = crate::parameters::enum_options(&["Normal", "Add", "Multiply", "Screen"]));
    expose_channel: bool = false (label = "Expose Channel");
    position: Vec2 = Vec2::new(0.0, 0.0) (label = "Position", dependency = |node: &Self| node.is_layer());
    canvas_size: Vec2 = Vec2::new(1920.0, 1080.0) [(1.0, 1.0)..(16384.0, 16384.0)] (
        label = "Canvas size", step = 1.0, constraint_policy = "reject", dependency = |node: &Self| node.is_layer());
    duration_ms: f64 = 250.0 [0.0..4294967295.0] (
        label = "Transition Time", widget = "time", unit = "ms", step = 1.0, constraint_policy = "reject",
        enabled = self.initial_transition_override, can_be_disabled = true, dependency = |node: &Self| node.is_layer());
})]
pub struct ElementNode {
    #[state(default = false)]
    initial_transition_override: bool,
    #[state(default = super::controls::Pulses::default())]
    pulses: super::controls::Pulses,
    #[state(default = Kind::Layer)]
    kind: Kind,
    #[state(default = OnceLock::new())]
    runtime: OnceLock<super::playback::RuntimeBinding>,
    #[state(default = false)]
    view_collapsed: bool,
}
impl ElementNode {
    pub(super) fn navigation_wait(&self) -> super::controls::WaitMode {
        super::controls::WaitMode::from_parameter(self.navigation_wait.get_ref().as_str())
    }

    pub(super) fn cell_navigation_parameters(&self) -> [(Action, NodeId); 2] {
        [
            (
                Action::NavigateCell(MatrixNavigationDirection::Previous),
                self.previous_cell.id(),
            ),
            (
                Action::NavigateCell(MatrixNavigationDirection::Next),
                self.next_cell.id(),
            ),
        ]
    }

    pub(super) fn geometry_bindings(
        &self,
        engine: &crate::app::AppEngine,
        item: golden_core::node::NodeUuid,
    ) -> MatrixGeometryBindings {
        let uuid = |id| {
            engine
                .nodes
                .get(id)
                .expect("materialized Layer Parameter")
                .node_data()
                .meta
                .uuid
        };
        MatrixGeometryBindings {
            item,
            position: uuid(self.position.id()),
            size: uuid(self.canvas_size.id()),
        }
    }
    pub(super) fn geometry_edit(
        &self,
        settings: LayerSettings,
        mode: crate::media::spatial::protocol::RectGeometryMode,
    ) -> Edit {
        let mut values = vec![(
            self.position.id(),
            ParamValue::Vec2(settings.position[0].into(), settings.position[1].into()),
        )];
        if matches!(mode, crate::media::spatial::protocol::RectGeometryMode::Resize { .. }) {
            values.push((
                self.canvas_size.id(),
                ParamValue::Vec2(settings.size.width().into(), settings.size.height().into()),
            ));
        }
        Edit::SetParamsAtomic {
            values,
            behaviour: ParameterEventBehaviour::Append,
        }
    }
    pub(crate) fn claim_control(&mut self, action: super::controls::Action, token: uuid::Uuid) -> bool {
        self.pulses.claim(action, token)
    }
    pub(super) fn is_layer(&self) -> bool {
        matches!(self.kind, Kind::Layer)
    }
    pub(super) fn auto_next(&self) -> Option<AutoNext> {
        if !self.is_layer() {
            return None;
        }
        let settings = AutoNext::from_parameters(
            self.auto_next.get_ref().as_str(),
            self.auto_next_time_ms.get(),
            self.auto_next_lead.get(),
        );
        (!matches!(settings, AutoNext::Disabled)).then_some(settings)
    }
    pub(crate) fn with_layer_settings(mut self, settings: LayerSettings) -> Self {
        self.position = ParameterHandle::new(Vec2::new(
            f64::from(settings.position[0]),
            f64::from(settings.position[1]),
        ));
        self.canvas_size = ParameterHandle::new(Vec2::new(
            f64::from(settings.size.width()),
            f64::from(settings.size.height()),
        ));
        self.duration_ms = ParameterHandle::new(f64::from(settings.duration_ms));
        self.initial_transition_override = settings.duration_ms != LayerSettings::default().duration_ms;
        self
    }
    pub(crate) fn layer_settings(&self) -> Result<Option<LayerSettings>, String> {
        if !self.is_layer() {
            return Ok(None);
        }
        self.validate_spatial(None)?;
        let position = self.position.get();
        let size = self.canvas_size.get();
        Ok(Some(LayerSettings {
            position: [position.x as f32, position.y as f32],
            size: golden_video::Extent2D::new(size.x as u32, size.y as u32).map_err(|error| error.to_string())?,
            duration_ms: self.duration_ms.get() as u32,
        }))
    }
    pub(super) fn transition_override(&self, engine: &crate::app::AppEngine) -> Option<TransitionDefinition> {
        engine
            .nodes
            .get(self.duration_ms.id())
            .filter(|node| node.node_data().meta.enabled)
            .map(|_| TransitionDefinition {
                duration_ms: self.duration_ms.get() as u32,
                ..Default::default()
            })
    }
    pub(super) fn configure_transition_override(
        &self,
        engine: &crate::app::AppEngine,
        settings: LayerSettings,
    ) -> Option<Edit> {
        (self.duration_ms.get() != f64::from(settings.duration_ms) && self.transition_override(engine).is_none()).then(
            || Edit::PatchMeta {
                node: self.duration_ms.id(),
                patch: golden_core::node::NodeMetaPatch {
                    enabled: Some(true),
                    ..Default::default()
                },
            },
        )
    }
    pub(super) fn spatial_edit(&self, settings: LayerSettings) -> Edit {
        Edit::SetParamsAtomic {
            values: vec![
                (
                    self.position.id(),
                    ParamValue::Vec2(f64::from(settings.position[0]), f64::from(settings.position[1])),
                ),
                (
                    self.canvas_size.id(),
                    ParamValue::Vec2(f64::from(settings.size.width()), f64::from(settings.size.height())),
                ),
                (
                    self.duration_ms.id(),
                    ParamValue::Float(f64::from(settings.duration_ms)),
                ),
            ],
            behaviour: ParameterEventBehaviour::Append,
        }
    }
    fn validate_spatial(&self, change: Option<&ParameterValidationContext<'_>>) -> Result<(), String> {
        if !self.is_layer() {
            return Ok(());
        }
        let vector =
            |handle: &ParameterHandle<Vec2>| match change.and_then(|change| change.parameter_value(handle.id())) {
                Some(ParamValue::Vec2(x, y)) => Vec2::new(x, y),
                _ => handle.get(),
            };
        let position = vector(&self.position);
        let size = vector(&self.canvas_size);
        let duration = match change.and_then(|change| change.parameter_value(self.duration_ms.id())) {
            Some(ParamValue::Float(value)) => value,
            _ => self.duration_ms.get(),
        };
        if ![position.x as f32, position.y as f32].into_iter().all(f32::is_finite)
            || ![size.x, size.y]
                .into_iter()
                .all(|value| value.is_finite() && value.fract() == 0.0 && (1.0..=16384.0).contains(&value))
        {
            return Err("Layer position must be finite and canvas size must be whole pixels in 1..16384".into());
        }
        super::column_node::validate(duration, "Linear")
    }
    pub(crate) fn from_definition(label: String, definition: ElementDefinition) -> Self {
        let mut node = Self::new();
        node.node_data_mut().meta.label = label;
        let settings = match definition {
            ElementDefinition::Layer { settings } => settings,
            ElementDefinition::Group { settings } => {
                node.kind = Kind::Group;
                settings
            }
        };
        node.opacity = ParameterHandle::new(f64::from(settings.opacity));
        node.blend = ParameterHandle::new(Enum::new(blend_name(settings.blend)));
        node.node_data_mut().meta.enabled = settings.enabled;
        node.expose_channel = ParameterHandle::new(settings.expose_channel);
        node
    }
    pub(crate) fn exposed_for_validation(&self, change: &ParameterValidationContext<'_>) -> bool {
        matches!(
            change.parameter_value(self.expose_channel.id()),
            Some(ParamValue::Bool(true))
        )
    }

    pub(crate) fn definition(&self) -> ElementDefinition {
        let settings = CompositeSettings {
            expose_channel: self.expose_channel.get(),
            opacity: self.opacity.get() as f32,
            blend: match self.blend.get_ref().as_str() {
                "Add" => golden_video::plan::BlendMode::Add,
                "Multiply" => golden_video::plan::BlendMode::Multiply,
                "Screen" => golden_video::plan::BlendMode::Screen,
                _ => golden_video::plan::BlendMode::Normal,
            },
            enabled: self.node_data().meta.enabled,
        };
        match self.kind {
            Kind::Layer => ElementDefinition::Layer { settings },
            Kind::Group => ElementDefinition::Group { settings },
        }
    }
    pub(super) fn configuration_edits(&self, settings: CompositeSettings) -> Vec<Edit> {
        vec![
            Edit::SetParamsAtomic {
                values: vec![
                    (self.opacity.id(), ParamValue::Float(f64::from(settings.opacity))),
                    (self.expose_channel.id(), ParamValue::Bool(settings.expose_channel)),
                    (self.blend.id(), ParamValue::Enum(blend_name(settings.blend).into())),
                ],
                behaviour: ParameterEventBehaviour::Append,
            },
            Edit::PatchMeta {
                node: self.id(),
                patch: golden_core::node::NodeMetaPatch {
                    enabled: Some(settings.enabled),
                    ..Default::default()
                },
            },
        ]
    }
    pub(crate) fn bind_runtime(&self, binding: super::playback::RuntimeBinding) {
        let _ = self.runtime.set(binding);
    }
    fn invalidate(&self) {
        if let Some(binding) = self.runtime.get() {
            binding.invalidate();
        }
    }
    fn validate(&self, change: Option<&ParameterValidationContext<'_>>) -> Result<(), String> {
        self.validate_spatial(change)?;
        if self.is_layer() {
            let time = match change.and_then(|change| change.parameter_value(self.auto_next_time_ms.id())) {
                Some(ParamValue::Float(value)) => value,
                _ => self.auto_next_time_ms.get(),
            };
            AutoNext::validate_time(time)?;
        }
        let opacity = match change.and_then(|change| change.parameter_value(self.opacity.id())) {
            Some(ParamValue::Float(value)) => value,
            _ => self.opacity.get(),
        };
        let blend = match change.and_then(|change| change.parameter_value(self.blend.id())) {
            Some(ParamValue::Enum(value)) => value,
            _ => self.blend.get_ref().as_str().into(),
        };
        if !opacity.is_finite() || !(0.0..=1.0).contains(&opacity) {
            return Err("Matrix opacity must be finite in 0..1".into());
        }
        if !["Normal", "Add", "Multiply", "Screen"].contains(&blend.as_str()) {
            return Err("Unknown Matrix blend mode".into());
        }
        Ok(())
    }
}
pub(crate) fn create(node_type: &str) -> Option<ElementNode> {
    let definition = match node_type {
        LAYER_TYPE => ElementDefinition::Layer {
            settings: CompositeSettings::default(),
        },
        GROUP_TYPE => ElementDefinition::Group {
            settings: CompositeSettings::default(),
        },
        _ => return None,
    };
    Some(ElementNode::from_definition("Matrix element".into(), definition))
}
#[node("mapgyver.matrix.element", from_struct)]
impl Node for ElementNode {
    fn init(&mut self, ctx: &mut ProcessCtx) {
        if self.is_layer() {
            ctx.add_event_listener_subtree(self.id(), self.id(), 2);
        } else {
            ctx.add_event_listener(self.id(), self.id());
        }
    }
    fn needs_update(&self) -> bool {
        false
    }
    fn execution_rule(&self) -> golden_core::engine::NodeExecutionRule {
        golden_core::engine::NodeExecutionRule::passive()
    }
    fn inbox_requires_tree_snapshot(&self, events: &golden_core::events::EventFrame) -> bool {
        self.is_layer() && events.iter().any(|event| matches!(event.kind, golden_core::events::EventKind::ChildAdded { parent, .. } if parent == self.id()))
    }
    fn on_child_added(&mut self, ctx: &mut ProcessCtx, parent: NodeId, child: NodeId) {
        if parent == self.id()
            && super::cell_application_links::snapshot_has_application(ctx, child)
            && let Some(binding) = self.runtime.get()
        {
            binding.invalidate_applications();
        }
    }
    fn get_type(&self) -> &str {
        match self.kind {
            Kind::Layer => LAYER_TYPE,
            Kind::Group => GROUP_TYPE,
        }
    }
    fn user_container_rules(&self) -> Option<UserContainerRules> {
        Some(match self.kind {
            Kind::Group => UserContainerRules::new(&[GROUP_TYPE, LAYER_TYPE]),
            Kind::Layer => UserContainerRules::new(&[CELL_TYPE]),
        })
    }
    fn create_user_item(&self, node_type: &str) -> Option<Box<dyn Node>> {
        if matches!(self.kind, Kind::Layer) && node_type == CELL_TYPE {
            return Some(Box::new(super::CellNode::new()));
        }
        create(node_type).map(|node| Box::new(node) as Box<dyn Node>)
    }
    fn on_structure_changed(&mut self, _: &mut ProcessCtx) {
        self.invalidate();
    }
    fn on_meta_changed(&mut self, _: &mut ProcessCtx, node: NodeId, patch: golden_core::node::NodeMetaPatch) {
        if node == self.duration_ms.id() && patch.enabled.is_some() {
            self.invalidate();
        }
        if node == self.id() && !self.is_layer() {
            let collapsed = self.node_data().meta.presentation.collapsed;
            if self.view_collapsed != collapsed {
                self.view_collapsed = collapsed;
                if let Some(binding) = self.runtime.get() {
                    binding.invalidate_view();
                }
            }
        }
    }
    fn on_effective_enabled_changed(&mut self, _: &mut ProcessCtx, enabled: bool) {
        if !enabled {
            self.pulses.revoke();
        }
        self.invalidate();
    }
    fn on_node_ready(&mut self, ctx: &mut ProcessCtx, _: golden_core::node::NodeCreationContext) {
        // Groups share the Layer's typed declarations and keep the same parameter paths.
        if !self.is_layer()
            && let Some(tree) = ctx.tree_snapshot()
            && let Some(folder) = tree.find_child_by_decl_id(self.id(), "parameters")
            && tree.node(folder).is_some_and(|node| node.label != "Group Parameters")
        {
            ctx.patch_node_meta(
                folder,
                golden_core::node::NodeMetaPatch {
                    label: Some("Group Parameters".into()),
                    ..Default::default()
                },
            );
        }
        self.view_collapsed = self.node_data().meta.presentation.collapsed;
        self.pulses.ready();
        if let Some(binding) = self.runtime.get() {
            binding.invalidate_videos();
        }
    }
    fn on_custom_event(&mut self, ctx: &mut ProcessCtx, event: golden_core::events::CustomEvent) {
        let id = self.id();
        self.pulses.result(ctx, id, &event);
    }
    fn on_param_change(&mut self, ctx: &mut ProcessCtx, parameter: NodeId, _: ParamValue) {
        if parameter == self.stop.id() {
            self.pulses.invoke(ctx, &self.node_data, super::controls::Action::Stop);
            return;
        }
        if self.is_layer()
            && let Some((action, _)) = self
                .cell_navigation_parameters()
                .into_iter()
                .find(|(_, id)| *id == parameter)
        {
            self.pulses.invoke(ctx, &self.node_data, action);
            return;
        }
        if self.is_layer()
            && [
                self.auto_next.id(),
                self.auto_next_time_ms.id(),
                self.auto_next_lead.id(),
            ]
            .contains(&parameter)
        {
            if let Some(binding) = self.runtime.get() {
                binding.invalidate_auto_next();
            }
            return;
        }
        self.invalidate();
    }
    fn destroy(&mut self, _: &mut ProcessCtx) {
        self.pulses.destroy();
        self.invalidate();
        if let Some(binding) = self.runtime.get() {
            binding.invalidate_videos();
        }
    }
    fn project_decode_data(&mut self, data: &serde_json::Value) -> Result<(), String> {
        crate::parameters::reject_opaque(data)
    }
    fn project_create(node_type: &str) -> Option<Self> {
        create(node_type)
    }
    fn engine_validate_project_candidate(&self) -> Result<(), String> {
        self.validate(None)
    }
    fn validate_parameter_change(&self, change: &ParameterValidationContext<'_>) -> Result<(), String> {
        self.validate(Some(change))
    }
}
fn blend_name(blend: golden_video::plan::BlendMode) -> &'static str {
    match blend {
        golden_video::plan::BlendMode::Normal => "Normal",
        golden_video::plan::BlendMode::Add | golden_video::plan::BlendMode::AdditiveLight => "Add",
        golden_video::plan::BlendMode::Multiply => "Multiply",
        golden_video::plan::BlendMode::Screen => "Screen",
    }
}
