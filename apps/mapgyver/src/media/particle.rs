//! Golden document nodes for the media-owned scene. GPU resources are not project data.
use crate::app::{AppEngine, AppNode};
use golden_core::{
    edit::{Edit, NodeTree},
    engine::{NodeExecutionRule, ProjectNodeRecord},
    events::EventFrame,
    node,
    node::{
        DeclId, GRADIENT_STOP_NODE_TYPE, GradientInterpolation, GradientNode, GradientStopNode, Node,
        NodeCreationContext, NodeId, NodeUserPermissions, PARAMETER_ANIMATION_KEY_NODE_TYPE,
        PARAMETER_ANIMATION_RANGE_NODE_TYPE, ParameterValidationContext, UserContainerRules, UserCreatableItem,
        UserItemCreationContext,
        curve::{CurveEasing, CurveHandle, CurveKeyNode, CurveNode, CurveRangeConstraint},
    },
    parameter::{Color, Enum, ParamValue, RangeConstraint, Vec2, Vec3},
    process_ctx::ProcessCtx,
};
use std::borrow::Cow;

pub(crate) mod behavior;
pub(super) mod camera;
pub(crate) mod forces;
#[cfg(particle_gpu)]
pub(super) mod gpu;
pub(crate) mod groups;
pub(crate) mod optical;
pub(super) mod project;
pub(super) mod projection;
mod trajectory;

const MAX_CAPACITY: i32 = 2_000_000;
#[cfg(particle_gpu)]
pub(crate) const MAX_POOLS: u32 = 8; // Also the radix of the packed GPU pool register.
pub(super) const FOLDER: &str = "mapgyver.particle.folder";
const PARTICLES: &str = "mapgyver.particle.particles";
pub(super) const EMITTER: &str = "mapgyver.particle.emitter";
pub(super) const DIRECTIONAL: &str = "mapgyver.particle.directional_force";
pub(super) const VORTEX: &str = "mapgyver.particle.vortex";
const MAX_EMITTERS: usize = 8;
const MAX_FORCES: usize = 8;
const DEFAULT_COLOR: Color = Color::new(0.25, 0.75, 1.0, 0.9);
const TARGETS: &[&str] = &[
    "All", "Group 1", "Group 2", "Group 3", "Group 4", "Group 5", "Group 6", "Group 7", "Group 8",
];

#[cfg(particle_gpu)]
pub(crate) fn composite_pools(
    sources: impl IntoIterator<Item = golden_video::TextureId>,
    blend: golden_video::plan::BlendMode,
    background: Option<golden_video::TextureId>,
) -> golden_video::plan::RenderOperation {
    use golden_video::plan::{BlendMode, Layer, RenderOperation, SampleFilter};
    RenderOperation::Composite {
        layers: background
            .into_iter()
            .map(|source| (source, BlendMode::Normal))
            .chain(sources.into_iter().map(|source| (source, blend)))
            .map(|(source, blend)| Layer {
                source: source.into(),
                opacity: golden_video::Opacity::OPAQUE,
                opacity_envelope: None,
                blend,
                filter: SampleFilter::Linear,
                mapping: None,
            })
            .collect(),
    }
}

const SCALE_OVER_LIFE_RANGE: CurveRangeConstraint = CurveRangeConstraint::DEFAULT;

fn scale_curve() -> CurveNode {
    let mut curve = CurveNode::new_with_label("Scale Over Life")
        .with_user_editable_range(false)
        .with_range_constraint(Some(SCALE_OVER_LIFE_RANGE));
    curve.node_data_mut().meta.user_permissions = NodeUserPermissions::none();
    curve
}

fn restore_scale_curve_range(curve: &mut CurveNode, ctx: &mut ProcessCtx) {
    // Project reconstruction can use Golden's generic, editable curve constructor.
    curve.set_user_editable_range(false);
    curve.set_range_constraint(Some(SCALE_OVER_LIFE_RANGE));
    let Some(tree) = ctx.tree_snapshot() else { return };
    let mut edits = Vec::new();
    let range = SCALE_OVER_LIFE_RANGE;
    for child in tree.child_ids(curve.id()).into_iter().filter_map(|id| tree.node(id)) {
        match child.node_type.as_str() {
            PARAMETER_ANIMATION_RANGE_NODE_TYPE => edits.push(Edit::RemoveNode { node: child.id }),
            PARAMETER_ANIMATION_KEY_NODE_TYPE => {
                for (decl, min, max) in [
                    ("position", range.x_min, range.x_max),
                    ("value", range.y_min, range.y_max),
                ] {
                    let Some(param) = tree.find_child(child.id, decl).and_then(|id| tree.node(id)) else {
                        continue;
                    };
                    let Some(mut constraints) = param.param_constraints.clone() else {
                        continue;
                    };
                    let bounds = RangeConstraint::uniform(Some(min), Some(max));
                    if constraints.range != bounds {
                        constraints.range = bounds;
                        edits.push(Edit::SetParamConstraints {
                            node: param.id,
                            constraints,
                        });
                    }
                }
            }
            _ => {}
        }
    }
    for edit in edits {
        ctx.edits.push(edit);
    }
}

fn color_gradient() -> GradientNode {
    let mut gradient = GradientNode::new();
    gradient.node_data_mut().meta.user_permissions = NodeUserPermissions::none();
    gradient
}

fn replace_default_items<N: Node + 'static>(
    ctx: &mut ProcessCtx,
    node: NodeId,
    node_type: &str,
    items: impl IntoIterator<Item = N>,
) {
    let defaults = ctx.tree_snapshot().map(|tree| {
        tree.child_ids(node)
            .into_iter()
            .filter(|&id| tree.node(id).is_some_and(|child| child.node_type == node_type))
            .collect::<Vec<_>>()
    });
    for node in defaults.into_iter().flatten() {
        ctx.edits.push(Edit::RemoveNode { node });
    }
    for item in items {
        ctx.add_user_item(node, item, None);
    }
}

fn seed_particle_effects(ctx: &mut ProcessCtx, particles: NodeId) {
    let Some(tree) = ctx.tree_snapshot() else { return };
    let Some(appearance) = tree.find_child(particles, "appearance") else {
        return;
    };
    let curve = tree.find_child(appearance, "appearance/size_over_life");
    let life = tree.find_child(appearance, "appearance/color_over_life");
    let speed = tree.find_child(appearance, "appearance/color_over_speed");

    let ease = || CurveEasing::Bezier {
        out_handle: CurveHandle::new(1.0 / 3.0, 0.0),
        in_handle: CurveHandle::new(-1.0 / 3.0, 0.0),
    };
    if let Some(curve) = curve {
        let keys = [
            (0.0, 0.0, ease()),
            (0.13, 0.97, CurveEasing::Linear),
            (0.88, 0.97, ease()),
            (1.0, 0.0, CurveEasing::Linear),
        ];
        replace_default_items(
            ctx,
            curve,
            PARAMETER_ANIMATION_KEY_NODE_TYPE,
            keys.map(|(position, value, easing)| {
                CurveKeyNode::new_with_values_and_range_and_easing(position, value, Some(SCALE_OVER_LIFE_RANGE), easing)
            }),
        );
    }

    let stop = |(position, [r, g, b]): (f64, [u8; 3])| {
        let color = Color::new(f64::from(r) / 255.0, f64::from(g) / 255.0, f64::from(b) / 255.0, 1.0);
        GradientStopNode::new_with_values(position, color, GradientInterpolation::Linear)
    };
    if let Some(life) = life {
        let stops = [
            (0.0, [82, 224, 79]),
            (0.43, [255, 242, 48]),
            (0.88, [255, 13, 0]),
            (1.0, [0, 0, 0]),
        ];
        replace_default_items(ctx, life, GRADIENT_STOP_NODE_TYPE, stops.map(stop));
    }
    if let Some(speed) = speed {
        let stops = [(0.0, [13, 136, 255]), (1.0, [255, 10, 10])];
        replace_default_items(ctx, speed, GRADIENT_STOP_NODE_TYPE, stops.map(stop));
    }
}

fn editable_object() -> NodeUserPermissions {
    NodeUserPermissions {
        can_edit_name: true,
        can_remove_and_duplicate: true,
        ..NodeUserPermissions::none()
    }
}

#[node("mapgyver.particle.scene", label = "Particle Scene", user_permissions = NodeUserPermissions::none())]
#[children(
    node particles: ParticlesNode = ParticlesNode::new() (label = "Particles", can_be_disabled = false);
    node camera: CameraNode = CameraNode::new() (label = "Output Camera", can_be_disabled = false);
)]
pub struct SceneNode {
    #[state(default = false)]
    z_forward: bool,
    #[state(default = groups::animation::Animation::default())]
    pattern_animation: groups::animation::Animation,
}

#[node("mapgyver.particle.scene", from_struct)]
impl Node for SceneNode {
    fn init(&mut self, ctx: &mut ProcessCtx) {
        ctx.add_event_listener_subtree(self.id(), self.id(), u32::MAX);
    }

    fn on_node_ready(&mut self, ctx: &mut ProcessCtx, creation: NodeCreationContext) {
        self.z_forward = true;
        self.sync_pattern_animation(ctx, None);
        // Only fresh scenes get the preset. Loading, duplicating, and history restore authored items.
        if !creation.has_loaded_data()
            && let Some(particles) = self.particles.current_id()
        {
            seed_particle_effects(ctx, particles);
        }
    }

    fn inbox_requires_tree_snapshot(&self, events: &EventFrame) -> bool {
        self.pattern_animation.changed(events)
    }

    fn on_inbox(&mut self, ctx: &mut ProcessCtx) {
        self.dispatch_inbox(ctx);
        if self.pattern_animation.changed(&ctx.events) {
            self.sync_pattern_animation(ctx, Some(&ctx.events));
        }
    }

    fn on_effective_enabled_changed(&mut self, ctx: &mut ProcessCtx, _: bool) {
        self.sync_pattern_animation(ctx, None);
    }

    fn project_migrate_children<'a>(
        &self,
        children: &'a [ProjectNodeRecord],
    ) -> Result<Cow<'a, [ProjectNodeRecord]>, String> {
        project::migrate_scene(self.node_data().meta.uuid, children)
    }

    fn project_encode_data(&self) -> Result<serde_json::Value, String> {
        Ok(if self.z_forward {
            serde_json::json!({ "z_forward": true })
        } else {
            serde_json::Value::Null
        })
    }

    fn project_decode_data(&mut self, data: &serde_json::Value) -> Result<(), String> {
        self.z_forward = project::is_z_forward(Some(data));
        Ok(())
    }

    fn user_container_rules(&self) -> Option<UserContainerRules> {
        Some(object_rules())
    }

    fn user_creatable_items(&self) -> Vec<UserCreatableItem> {
        object_catalog()
    }

    fn create_user_item(&self, node_type: &str) -> Option<Box<dyn Node>> {
        create_object(node_type)
    }

    fn create_user_item_tree_with_context(&self, node_type: &str, _: &UserItemCreationContext<'_>) -> Option<NodeTree> {
        create_live_object(node_type)
    }
}

#[node("mapgyver.particle.particles", label = "Particles", user_permissions = NodeUserPermissions::none(), can_be_disabled = false)]
#[children(
    folder(appearance, label = "Appearance", can_be_disabled = false) {
        appearance: Enum = "Soft Disc" (label = "Appearance", enum_options = crate::parameters::enum_options(&["Soft Disc", "Disc", "Square"]), constraint_policy = "reject");
        blend_mode: Enum = "Additive" (label = "Blend Mode", description = "Additive sums light. Alpha blends particles over one another. Soft Additive adds less light as the overlap brightens.", enum_options = crate::parameters::enum_options(&["Additive", "Alpha", "Soft Additive"]), constraint_policy = "reject");
        color_boost: f64 = 1.0 (label = "Color Boost", unit = "?", description = "Multiply the final linear RGB after particle color and gradients. Does not change alpha.");
        point_size: f64 = 10.0 (label = "Particle Size", unit = "px", description = "Diameter at the default camera framing. In perspective, farther particles appear smaller.", constraint_policy = "reject", min = 0.0);
        orient_particle: Enum = "Face Camera" (label = "Orient Particle", enum_options = crate::parameters::enum_options(&["Face Camera", "Along Velocity"]), constraint_policy = "reject");
        particle_stretch: f64 = 1.0 (label = "Particle Stretch", unit = "×", description = "Length multiplier along projected velocity. At 1, particles keep their original proportions.", constraint_policy = "reject", min = 1.0, widget = "slider");
        color_override: Color = DEFAULT_COLOR [0.0..1.0] (label = "Particle Color", description = "When enabled, replaces the birth color of every live particle immediately.", enabled = false, can_be_disabled = true, constraint_policy = "reject");
        soft_edge: f64 = 0.5 [0.0..1.0] (label = "Soft Edge", description = "Override the appearance preset's edge. 0 is hard, and 1 feathers all the way to the center.", enabled = false, can_be_disabled = true, constraint_policy = "reject");
        fade: f64 = 0.4 [0.0..1.0] (label = "End-of-life Fade", description = "Fraction of particle lifetime spent fading out.", constraint_policy = "reject");
        node size_over_life: CurveNode = (scale_curve()) (label = "Scale Over Life", description = "X is normalized age (0 at birth, 1 at death). Y scales particle size from 0 to 1.", enabled = false, can_be_disabled = true);
        node color_over_life: GradientNode = (color_gradient()) (label = "Color Over Life", description = "Multiplies particle RGBA by normalized age, from birth to death.", enabled = false, can_be_disabled = true);
        node color_over_speed: GradientNode = (color_gradient()) (label = "Color Over Speed", description = "Multiplies particle RGBA by current speed, from zero to Gradient Max Speed.", enabled = false, can_be_disabled = true);
        gradient_max_speed: f64 = 5.0 (label = "Gradient Max Speed", unit = "units/s", description = "Speed at the end of Color Over Speed. Higher speeds use the last color.", constraint_policy = "reject", min = 0.001);
    }
    folder(simulation, label = "Simulation", can_be_disabled = false) {
        capacity: i32 = 768 [1..MAX_CAPACITY] (label = "Capacity", description = "Maximum number of particles in this scene.", constraint_policy = "reject", widget = "slider", step = 1.0);
        paused: bool = false (label = "Paused", description = "Hold this scene without changing its output camera.");
        reset: ParamValue = ParamValue::Trigger() (label = "Reset", description = "Restart just this scene, even while paused.");
    }
)]
pub struct ParticlesNode {
    #[state(default = 0)]
    reset_revision: u64,
}

#[node("mapgyver.particle.particles", from_struct)]
impl Node for ParticlesNode {
    fn on_node_ready(&mut self, ctx: &mut ProcessCtx, creation: NodeCreationContext) {
        if creation.has_loaded_data() && creation != NodeCreationContext::HistoryRestore {
            self.size_over_life.with_mut(ctx, restore_scale_curve_range);
        }
    }

    fn project_migrate_children<'a>(
        &self,
        children: &'a [ProjectNodeRecord],
    ) -> Result<Cow<'a, [ProjectNodeRecord]>, String> {
        let owner = self.node_data().meta.uuid;
        let settings = project::migrate_settings(children);
        Ok(match settings {
            Cow::Borrowed(children) => project::group_parameters(owner, children, project::PARTICLE_GROUPS),
            Cow::Owned(children) => {
                Cow::Owned(project::group_parameters(owner, &children, project::PARTICLE_GROUPS).into_owned())
            }
        })
    }

    fn project_preserve_identity(&self) -> bool {
        // This addressable settings container also identifies the new scene layout
        // in sparse files, so an intentionally empty scene stays empty on reload.
        true
    }

    fn on_param_change(&mut self, _: &mut ProcessCtx, parameter: NodeId, _: ParamValue) {
        if parameter == self.reset.id() || parameter == self.capacity.id() {
            // A→B→A may still find the old buffer in GPU retirement. It must not restore old state.
            self.reset_revision = self.reset_revision.wrapping_add(1);
        }
    }

    fn validate_parameter_change(&self, change: &ParameterValidationContext<'_>) -> Result<(), String> {
        if change.parameter == self.capacity.id()
            && let ParamValue::Int(capacity) = change.value
        {
            checked_capacity(*capacity)?;
        }
        Ok(())
    }
}

#[node("mapgyver.particle.folder", label = "Folder", user_permissions = editable_object(), can_be_disabled = true)]
pub struct FolderNode {}

#[node("mapgyver.particle.folder", from_struct)]
impl Node for FolderNode {
    fn user_container_rules(&self) -> Option<UserContainerRules> {
        Some(object_rules())
    }

    fn user_creatable_items(&self) -> Vec<UserCreatableItem> {
        object_catalog()
    }

    fn create_user_item(&self, node_type: &str) -> Option<Box<dyn Node>> {
        create_object(node_type)
    }

    fn create_user_item_tree_with_context(&self, node_type: &str, _: &UserItemCreationContext<'_>) -> Option<NodeTree> {
        create_live_object(node_type)
    }
}

fn object_rules() -> UserContainerRules {
    UserContainerRules::new(&[
        FOLDER,
        EMITTER,
        DIRECTIONAL,
        VORTEX,
        optical::FORCE,
        optical::EMITTER,
        forces::FIELD,
        "Radial",
        "Orthoradial",
        "Axial",
        "Orthoaxial",
        "Perlin",
        "Curl",
        "Drag",
        groups::EMITTER_GROUP,
        groups::FORCE_GROUP,
        behavior::DEFINITION,
        behavior::INSTANCE,
    ])
}

fn object_catalog() -> Vec<UserCreatableItem> {
    let mut items = vec![
        UserCreatableItem::new(FOLDER, FOLDER, "Folder"),
        UserCreatableItem::new(EMITTER, EMITTER, "Emitter"),
        UserCreatableItem::new(DIRECTIONAL, DIRECTIONAL, "Directional Force"),
        UserCreatableItem::new(VORTEX, VORTEX, "Vortex"),
        UserCreatableItem::new(optical::FORCE, optical::FORCE, "Optical Flow Force"),
        UserCreatableItem::new(optical::EMITTER, optical::EMITTER, "Optical Emitter"),
        UserCreatableItem::new(behavior::DEFINITION, behavior::DEFINITION, "GLSL Behavior Definition"),
        UserCreatableItem::new(groups::EMITTER_GROUP, groups::EMITTER_GROUP, "Emitter Group"),
        UserCreatableItem::new(groups::FORCE_GROUP, groups::FORCE_GROUP, "Force Group"),
    ];
    items.extend(forces::catalog());
    items
}

fn create_object(node_type: &str) -> Option<Box<dyn Node>> {
    match node_type {
        FOLDER => Some(Box::new(FolderNode::new())),
        EMITTER => Some(Box::new(EmitterNode::new())),
        DIRECTIONAL => Some(Box::new(DirectionalForceNode::new())),
        VORTEX => Some(Box::new(VortexNode::new())),
        optical::FORCE => Some(Box::new(optical::ForceNode::new())),
        optical::EMITTER => Some(Box::new(optical::EmitterNode::new())),
        forces::FIELD => Some(Box::new(forces::FieldNode::new())),
        groups::EMITTER_GROUP => Some(Box::new(groups::EmitterGroupNode::new())),
        groups::FORCE_GROUP => Some(Box::new(groups::ForceGroupNode::new())),
        behavior::DEFINITION => Some(Box::new(behavior::DefinitionNode::new())),
        _ => None,
    }
}

fn create_live_object(node_type: &str) -> Option<NodeTree> {
    // Keep the intrinsic factory's former sparse baseline for existing projects.
    if node_type == groups::FORCE_GROUP {
        return Some(NodeTree::new(groups::ForceGroupNode::local_by_default()));
    }
    create_object(node_type).map(NodeTree::boxed)
}

fn owner_scene<'a>(mut id: NodeId, lookup: impl Fn(NodeId) -> Option<&'a dyn Node>) -> Option<NodeId> {
    loop {
        let node = lookup(id)?;
        match node.get_type() {
            "mapgyver.particle.scene" => return Some(id),
            FOLDER => id = node.node_data().parent?,
            _ => return None,
        }
    }
}

pub(super) fn scene_for_container(engine: &AppEngine, id: NodeId) -> Option<NodeId> {
    owner_scene(id, |id| engine.nodes.get(id).map(|node| node as &dyn Node))
}

fn contents<'a>(root: &dyn Node, lookup: &impl Fn(NodeId) -> Option<&'a dyn Node>) -> Result<Vec<NodeId>, String> {
    let mut remaining = Vec::new();
    remaining.extend(root.node_data().first_child);
    let mut result = Vec::new();
    while let Some(id) = remaining.pop() {
        let child = lookup(id).ok_or("Missing Particle Scene child")?;
        remaining.extend(child.node_data().next_sibling);
        if child.get_type() == FOLDER {
            remaining.extend(child.node_data().first_child);
        }
        result.push(id);
    }
    Ok(result)
}

pub(super) fn scene_contents(engine: &AppEngine, id: NodeId) -> Result<Vec<NodeId>, String> {
    let root = engine.nodes.get(id).ok_or("Missing Particle Scene")?;
    contents(root, &|id| engine.nodes.get(id).map(|node| node as &dyn Node))
}

impl SceneNode {
    fn sync_pattern_animation(&mut self, ctx: &ProcessCtx, frame: Option<&EventFrame>) {
        if let (Some(tree), Some(settings)) = (ctx.tree_snapshot(), self.particles.current_id()) {
            let scene = self.id();
            self.pattern_animation.sync(tree, scene, settings, frame, camera::now());
        }
    }

    pub(super) fn validate(&self, engine: &AppEngine) -> Result<(), String> {
        use super::protocol::MediaKind;
        let owner = self.node_data().parent.and_then(|id| engine.nodes.get(id));
        if !matches!(owner, Some(AppNode::Media(media)) if media.kind() == MediaKind::ParticleSystem && media.particle_scene_node() == Some(self.id()))
        {
            return Err("Particle Scene belongs to a Particle System media".into());
        }
        let Some(AppNode::Particles(settings)) = self.particles.current_id().and_then(|id| engine.nodes.get(id)) else {
            return Err("Particle Scene requires its Particles settings".into());
        };
        checked_capacity(settings.capacity.get())?;
        if !matches!(
            self.camera.current_id().and_then(|id| engine.nodes.get(id)),
            Some(AppNode::ParticleCamera(_))
        ) {
            return Err("Particle Scene requires its output camera".into());
        }
        ObjectCounts::from_scene(engine, self.id())?;
        for id in scene_contents(engine, self.id())? {
            if id == settings.id() || self.camera.current_id() == Some(id) {
                continue;
            }
            let child = engine.nodes.get(id).ok_or("Missing Particle Scene child")?;
            if !is_object(child.get_type()) {
                return Err("Unsupported Particle Scene child or folder content".into());
            }
            behavior::validate_child(engine, self.id(), child)?;
        }
        Ok(())
    }
}

/// Admission limits for authored objects. The GPU ABI uses the same fixed bounds.
#[derive(Default)]
pub(super) struct ObjectCounts {
    emitters: usize,
    forces: usize,
    definitions: usize,
    behaviors: usize,
}

impl ObjectCounts {
    pub(super) fn from_scene(engine: &AppEngine, id: NodeId) -> Result<Self, String> {
        let root = engine.nodes.get(id).ok_or("Missing Particle Scene")?;
        let lookup = |id| engine.nodes.get(id).map(|node| node as &dyn Node);
        let mut counts = Self::default();
        counts.add_contents(root, lookup, |id| lookup(id)?.engine_param_snapshot().map(|p| p.value))?;
        Ok(counts)
    }

    pub(super) fn add(&mut self, kind: &str) -> Result<(), String> {
        if kind == FOLDER {
            return Ok(());
        }
        self.add_weighted(
            kind,
            if groups::is_group(kind) {
                groups::DEFAULT_COUNT as usize
            } else {
                1
            },
        )
    }

    pub(super) fn add_node<'a>(
        &mut self,
        node: &dyn Node,
        lookup: impl Fn(NodeId) -> Option<&'a dyn Node>,
    ) -> Result<(), String> {
        let value = |id| lookup(id)?.engine_param_snapshot().map(|p| p.value);
        if node.get_type() == FOLDER {
            self.add_contents(node, &lookup, value)
        } else {
            self.add_leaf(node, &lookup, &value)
        }
    }

    fn add_contents<'a>(
        &mut self,
        root: &dyn Node,
        lookup: impl Fn(NodeId) -> Option<&'a dyn Node>,
        value: impl Fn(NodeId) -> Option<ParamValue>,
    ) -> Result<(), String> {
        for id in contents(root, &lookup)? {
            let node = lookup(id).ok_or("Missing Particle Scene child")?;
            if is_object(node.get_type()) && node.get_type() != FOLDER {
                self.add_leaf(node, &lookup, &value)?;
            }
        }
        Ok(())
    }

    fn add_leaf<'a>(
        &mut self,
        node: &dyn Node,
        lookup: impl Fn(NodeId) -> Option<&'a dyn Node>,
        value: impl Fn(NodeId) -> Option<ParamValue>,
    ) -> Result<(), String> {
        let kind = node.get_type();
        let count = if groups::is_group(kind) {
            groups::count(node, lookup, value)?
        } else {
            1
        };
        self.add_weighted(kind, count)
    }

    pub(super) fn add_weighted(&mut self, kind: &str, count: usize) -> Result<(), String> {
        if matches!(kind, EMITTER | optical::EMITTER | groups::EMITTER_GROUP) {
            self.emitters += count;
            return (self.emitters <= MAX_EMITTERS).then_some(()).ok_or_else(|| {
                format!("Particle Scene permits at most {MAX_EMITTERS} emitter members, including groups")
            });
        }
        if matches!(
            kind,
            DIRECTIONAL | VORTEX | optical::FORCE | forces::FIELD | groups::FORCE_GROUP
        ) {
            self.forces += count;
            return (self.forces <= MAX_FORCES)
                .then_some(())
                .ok_or_else(|| format!("Particle Scene permits at most {MAX_FORCES} force members, including groups"));
        }
        match kind {
            behavior::DEFINITION if self.definitions < behavior::MAX_DEFINITIONS => self.definitions += 1,
            behavior::INSTANCE if self.behaviors < behavior::MAX_INSTANCES => self.behaviors += 1,
            behavior::DEFINITION => {
                return Err(format!(
                    "Particle Scene permits at most {} GLSL definitions",
                    behavior::MAX_DEFINITIONS
                ));
            }
            behavior::INSTANCE => {
                return Err(format!(
                    "Particle Scene permits at most {} GLSL instances",
                    behavior::MAX_INSTANCES
                ));
            }
            _ => return Err("Unsupported Particle Scene child".into()),
        }
        Ok(())
    }
}

pub(super) fn is_object(kind: &str) -> bool {
    matches!(
        kind,
        FOLDER
            | EMITTER
            | DIRECTIONAL
            | VORTEX
            | optical::FORCE
            | optical::EMITTER
            | forces::FIELD
            | groups::EMITTER_GROUP
            | groups::FORCE_GROUP
            | behavior::DEFINITION
            | behavior::INSTANCE
    )
}

fn checked_capacity(value: i32) -> Result<u32, String> {
    if !(1..=MAX_CAPACITY).contains(&value) {
        return Err(format!("Particle capacity must be between 1 and {MAX_CAPACITY}"));
    }
    Ok(value as u32)
}

#[node("mapgyver.particle.emitter", label = "Emitter", user_permissions = editable_object())]
#[children(
    folder(emission, label = "Emission", can_be_disabled = false) {
        active: bool = true (label = "Emitting", description = "Stop new births without removing live particles.");
        rate: f64 = 240.0 (label = "Rate", unit = "particles/s", constraint_policy = "reject", min = 0.0, widget = "slider");
        group: Enum = "Group 1" (label = "Group", enum_options = crate::parameters::enum_options(&TARGETS[1..]), constraint_policy = "reject");
    }
    folder(positioning, label = "Positioning", can_be_disabled = false) {
        shape: Enum = "Point" (label = "Shape", enum_options = crate::parameters::enum_options(&["Point", "Directional", "Box", "Omni", "Plane", "Torus"]), description = "Plane and Torus spawn on their local XY-oriented surfaces. Omni emits from Position in every direction.", constraint_policy = "reject");
        position: Vec3 = Vec3::new(0.0, -0.75, 0.0) (label = "Position", tags = vec!["mapgyver.spatial.translation".into()]);
        rotation: Vec3 = Vec3::new(90.0, 0.0, 0.0) (label = "Rotation", unit = "deg", description = "Local +Z is forward.", dependency = |node: &Self| matches!(node.shape.get_ref().as_str(), "Directional" | "Box" | "Plane" | "Torus"), tags = vec!["mapgyver.spatial.rotation".into()]);
        extent: Vec3 = Vec3::new(1.0, 1.0, 1.0) (label = "Box Extent", description = "Full lengths along local axes.", dependency = |node: &Self| node.shape.get_ref().as_str() == "Box", tags = vec!["mapgyver.spatial.extent".into()], constraint_policy = "reject", min = 0.0);
        plane_size: Vec2 = Vec2::new(2.0, 2.0) (label = "Plane Size", description = "Full width and height in local XY.", tags = vec!["mapgyver.spatial.plane".into()], constraint_policy = "reject", min = 0.0);
        torus_inner_radius: f64 = 0.75 (label = "Inner Radius", description = "Radius of the hole at the middle of the torus.", tags = vec!["mapgyver.spatial.torusInner".into()], constraint_policy = "reject", min = 0.0);
        torus_tube_radius: f64 = 0.25 (label = "Tube Radius", description = "Radius of the circular cross-section of the torus.", tags = vec!["mapgyver.spatial.torusTube".into()], constraint_policy = "reject", min = 0.0);
    }
    folder(physics, label = "Physics", can_be_disabled = false) {
        lifetime: f64 = 2.4 (label = "Lifetime", unit = "s", constraint_policy = "reject", min = 0.001);
        speed: f64 = 1.65 (label = "Speed", description = "Initial speed in world units per second.", constraint_policy = "reject", min = 0.0);
        spread: f64 = 32.0 [0.0..180.0] (label = "Spread", unit = "deg", dependency = |node: &Self| node.shape.get_ref().as_str() != "Omni", constraint_policy = "reject");
    }
    folder(appearance, label = "Appearance", can_be_disabled = false) {
        birth_color: Color = DEFAULT_COLOR [0.0..1.0] (label = "Birth Color", description = "Straight linear RGBA captured when each particle is born. Edits affect only future births.", constraint_policy = "reject");
    }
)]
pub struct EmitterNode {}

#[node("mapgyver.particle.emitter", from_struct)]
impl Node for EmitterNode {
    fn project_migrate_children<'a>(
        &self,
        children: &'a [golden_core::engine::ProjectNodeRecord],
    ) -> Result<std::borrow::Cow<'a, [golden_core::engine::ProjectNodeRecord]>, String> {
        Ok(project::group_parameters(
            self.node_data().meta.uuid,
            children,
            project::EMITTER_GROUPS,
        ))
    }
}

impl EmitterNode {
    fn shared() -> Self {
        let mut emitter = Self::new();
        emitter.node_data_mut().meta.user_permissions = NodeUserPermissions::none();
        emitter.node_data_mut().meta.can_be_disabled = false;
        emitter
    }
}

#[node("mapgyver.particle.directional_force", label = "Directional Force", user_permissions = editable_object())]
#[children(
    folder(positioning, label = "Positioning", can_be_disabled = false) {
        local_force: bool = false (label = "Local Force", description = "Use a movable sphere to weight the force. Off applies full strength without a local position or radius.");
        position: Vec3 = Vec3::new(0.0, 0.0, 0.0) (label = "Center", tags = vec!["mapgyver.spatial.translation".into()]);
        rotation: Vec3 = Vec3::new(0.0, 0.0, 0.0) (label = "Rotation", unit = "deg", description = "Local +Z is the direction of positive acceleration.", tags = vec!["mapgyver.spatial.rotation".into()]);
        radius: f64 = 4.0 (label = "Radius", description = "Radius of the sphere that separates inside from outside.", tags = vec!["mapgyver.spatial.radius".into()], constraint_policy = "reject", min = 0.000001);
        weight_fade: f64 = 100.0 [0.0..100.0] (label = "Weight Fade", unit = "%", description = "Blends flat weights with a smooth curve that drops to zero at the surface and rises to the full outside weight at twice the radius.", constraint_policy = "reject");
        inside_factor: f64 = 1.0 [0.0..1.0] (label = "Inside Factor", description = "Strength multiplier inside the sphere.", constraint_policy = "reject");
        outside_factor: f64 = 0.0 [0.0..1.0] (label = "Outside Factor", description = "Strength multiplier outside the sphere.", constraint_policy = "reject");
    }
    folder(physics, label = "Physics", can_be_disabled = false) {
        strength: f64 = 1.0 (label = "Strength", unit = "units/s²");
        target: Enum = "All" (label = "Target", enum_options = crate::parameters::enum_options(TARGETS), constraint_policy = "reject");
    }
)]
pub struct DirectionalForceNode {}

#[node("mapgyver.particle.directional_force", from_struct)]
impl Node for DirectionalForceNode {
    fn project_migrate_children<'a>(
        &self,
        children: &'a [golden_core::engine::ProjectNodeRecord],
    ) -> Result<std::borrow::Cow<'a, [golden_core::engine::ProjectNodeRecord]>, String> {
        Ok(project::group_parameters(
            self.node_data().meta.uuid,
            children,
            project::FORCE_GROUPS,
        ))
    }
}

#[node("mapgyver.particle.vortex", label = "Vortex", user_permissions = editable_object())]
#[children(
    folder(positioning, label = "Positioning", can_be_disabled = false) {
        local_force: bool = false (label = "Local Force", description = "Use a movable sphere to weight the force. Off applies full strength without a local position or radius.");
        position: Vec3 = Vec3::new(0.0, 0.0, 0.0) (label = "Center", tags = vec!["mapgyver.spatial.translation".into()]);
        rotation: Vec3 = Vec3::new(0.0, 0.0, 0.0) (label = "Rotation", unit = "deg", description = "Local +Z is the axis of rotation.", tags = vec!["mapgyver.spatial.rotation".into()]);
        radius: f64 = 4.0 (label = "Radius", description = "Radius of the sphere that separates inside from outside.", tags = vec!["mapgyver.spatial.radius".into()], constraint_policy = "reject", min = 0.000001);
        weight_fade: f64 = 100.0 [0.0..100.0] (label = "Weight Fade", unit = "%", description = "Blends flat weights with a smooth curve that drops to zero at the surface and rises to the full outside weight at twice the radius.", constraint_policy = "reject");
        inside_factor: f64 = 1.0 [0.0..1.0] (label = "Inside Factor", description = "Strength multiplier inside the sphere.", constraint_policy = "reject");
        outside_factor: f64 = 0.0 [0.0..1.0] (label = "Outside Factor", description = "Strength multiplier outside the sphere.", constraint_policy = "reject");
    }
    folder(physics, label = "Physics", can_be_disabled = false) {
        strength: f64 = 3.0 (label = "Strength", unit = "units/s²");
        target: Enum = "All" (label = "Target", enum_options = crate::parameters::enum_options(TARGETS), constraint_policy = "reject");
    }
)]
pub struct VortexNode {}

#[node("mapgyver.particle.vortex", from_struct)]
impl Node for VortexNode {
    fn project_migrate_children<'a>(
        &self,
        children: &'a [golden_core::engine::ProjectNodeRecord],
    ) -> Result<std::borrow::Cow<'a, [golden_core::engine::ProjectNodeRecord]>, String> {
        Ok(project::group_parameters(
            self.node_data().meta.uuid,
            children,
            project::FORCE_GROUPS,
        ))
    }
}

#[node("mapgyver.particle.camera", label = "Output Camera", user_permissions = NodeUserPermissions::none())]
#[children(
    projection: Enum = "Standard" (label = "Projection Mode", enum_options = crate::parameters::enum_options(&["Standard", "Room", "Cylinder", "Dome"]), constraint_policy = "reject");
    background_color: Color = Color::new(0.0, 0.0, 0.0, 1.0) [0.0..1.0] (label = "Background Color", description = "Color behind the particles in the rendered output. Set alpha to zero for a transparent background.", constraint_policy = "reject");
    folder(projection_transform, label = "Positioning", can_be_disabled = false) {
        projection_position: Vec3 = Vec3::new(0.0, 0.0, 0.0) (label = "Position", description = "World position of the immersive projection setup, before applying its camera offset.", tags = vec!["mapgyver.spatial.translation".into()]);
        projection_rotation: Vec3 = Vec3::new(0.0, 0.0, 0.0) (label = "Rotation", unit = "deg", description = "Rotate the entire projection setup and camera around Position.", tags = vec!["mapgyver.spatial.rotation".into()]);
    }
    folder(positioning, label = "Positioning", can_be_disabled = false) {
        position: Vec3 = Vec3::new(0.0, 0.5, -6.0) (label = "Position", description = "Camera's starting point before applying pan and tilt around the target.", tags = vec!["mapgyver.spatial.translation".into()]);
        target_position: Vec3 = Vec3::new(0.0, 0.5, 0.0) (label = "Target Position", description = "Aim at and orbit this point.", tags = vec!["mapgyver.spatial.cameraTarget".into()]);
        pan: f64 = 0.0 (label = "Pan", unit = "deg", description = "Orbit the target around the scene's vertical axis.");
        tilt: f64 = 0.0 (label = "Tilt", unit = "deg", description = "Orbit the target around the camera's horizontal axis.");
    }
    folder(animation, label = "Animation", enabled = true, can_be_disabled = true) {
        pan_speed: f64 = 0.0 (label = "Pan Speed", unit = "deg/s", description = "Continuous pan around the target. Zero holds the current angle and negative values reverse the motion.");
        tilt_speed: f64 = 0.0 (label = "Tilt Speed", unit = "deg/s", description = "Continuous tilt around the target. Zero holds the current angle and negative values reverse the motion.");
        animation_fade_time: f64 = 0.75 (label = "Animation Fade Time", unit = "s", description = "Ease into animation when enabled. When disabled, carry the current momentum into a smooth return to the authored pose. Zero switches instantly.", min = 0.0, constraint_policy = "reject");
    }
    folder(lens, label = "Lens", can_be_disabled = false) {
        lens_type: Enum = "Perspective" (label = "Lens Type", enum_options = crate::parameters::enum_options(&["Perspective", "Orthographic"]), constraint_policy = "reject");
        field_of_view: f64 = 48.0 [0.01..179.99] (label = "Vertical Field of View", unit = "deg", constraint_policy = "reject");
        view_height: f64 = 5.34 (label = "View Height", constraint_policy = "reject", min = 0.000001);
        min_distance: f64 = 0.05 (label = "Min Distance", unit = "units", description = "Hide particles nearer than this depth. Standard measures along the viewing axis; immersive modes measure from the camera eye.", enabled = false, can_be_disabled = true);
        min_dist_fade: f64 = 0.0 (label = "Min Dist Fade", unit = "units", description = "Fade in over this distance beyond Min Distance. Zero clips at the limit.");
        max_distance: f64 = 100.0 (label = "Max Distance", unit = "units", description = "Hide particles farther than this depth. Standard measures along the viewing axis; immersive modes measure from the camera eye.", enabled = false, can_be_disabled = true);
        max_dist_fade: f64 = 0.0 (label = "Max Dist Fade", unit = "units", description = "Fade out over this distance before Max Distance. Zero clips at the limit.");
    }
    folder(depth_of_field, label = "Depth of Field", description = "Blur particles outside the focus range in rendered output.", enabled = false, can_be_disabled = true) {
        blur_style: Enum = "Soft" (label = "Blur Style", description = "Soft keeps the original look. Fast uses a cheaper falloff. Gaussian gives a soft halo and Bokeh uses a hexagonal aperture.", enum_options = crate::parameters::enum_options(&["Soft", "Fast", "Gaussian", "Bokeh"]), constraint_policy = "reject");
        focus_distance: f64 = 6.0 (label = "Focus Distance", unit = "units", description = "Center of the sharp depth range. Immersive modes measure this distance from the camera eye.", constraint_policy = "reject", min = 0.05);
        focus_range: f64 = 0.0 (label = "Focus Range", unit = "units", description = "Total depth that stays sharp, centered on Focus Distance. At zero, only the focus plane stays sharp.", constraint_policy = "reject", min = 0.0);
        max_blur: f64 = 16.0 [0.0..64.0] (label = "Max Blur", unit = "px", description = "Maximum blur radius for out-of-focus particles.", constraint_policy = "reject");
        blur_brightness: f64 = 1.0 (label = "Blur Brightness", unit = "×", description = "Boost or dim the RGB of defocused particles without changing their opacity. At 1, the selected style keeps its normal brightness.", min = 0.0, constraint_policy = "reject");
    }
    folder(room, label = "Room", can_be_disabled = false) {
        room_size: Vec3 = Vec3::new(8.0, 4.0, 8.0) (label = "Room Size", unit = "units", description = "Width, height and depth. The room is centered on local X and Z with its floor at local Y = 0.");
        room_anchor: Enum = "Center" (label = "Camera Anchor", description = "The selected point on the floor, before the camera offset.", enum_options = crate::parameters::enum_options(&["Center", "Front", "Right", "Back", "Left"]), constraint_policy = "reject");
        room_offset: Vec3 = Vec3::new(0.0, 1.6, 0.0) (label = "Camera Offset", unit = "units", description = "Offset from the selected floor anchor in room coordinates. Move inward when projecting onto the anchor wall.");
        front_enabled: bool = true (label = "Front Wall");
        right_enabled: bool = true (label = "Right Wall");
        back_enabled: bool = true (label = "Back Wall");
        left_enabled: bool = true (label = "Left Wall");
        floor_enabled: bool = true (label = "Floor");
        ceiling_enabled: bool = true (label = "Ceiling");
        node front: super::ChannelNode = (projection::face_channel("Front Wall")) (label = "Front Wall", can_be_disabled = false, show_in_inspector_content = false);
        node right: super::ChannelNode = (projection::face_channel("Right Wall")) (label = "Right Wall", can_be_disabled = false, show_in_inspector_content = false);
        node back: super::ChannelNode = (projection::face_channel("Back Wall")) (label = "Back Wall", can_be_disabled = false, show_in_inspector_content = false);
        node left: super::ChannelNode = (projection::face_channel("Left Wall")) (label = "Left Wall", can_be_disabled = false, show_in_inspector_content = false);
        node floor: super::ChannelNode = (projection::face_channel("Floor")) (label = "Floor", can_be_disabled = false, show_in_inspector_content = false);
        node ceiling: super::ChannelNode = (projection::face_channel("Ceiling")) (label = "Ceiling", can_be_disabled = false, show_in_inspector_content = false);
    }
    folder(cylinder, label = "Cylinder", can_be_disabled = false) {
        cylinder_spread: f64 = 360.0 [0.01..360.0] (label = "Angle Spread", unit = "deg", constraint_policy = "reject");
        cylinder_angle: f64 = 0.0 [0.0..360.0] (label = "Angle Offset", unit = "deg", description = "Rotate the middle of the panorama from local +Z towards +X.");
        cylinder_radius: f64 = 4.0 (label = "Radius", unit = "units");
        cylinder_height: f64 = 4.0 (label = "Height", unit = "units");
        cylinder_ground: f64 = 0.0 (label = "Ground Offset", unit = "units", description = "Local Y of the cylinder's bottom edge.");
        cylinder_eye: Vec3 = Vec3::new(0.0, 1.6, 0.0) (label = "Camera Offset", unit = "units", description = "Offset from the cylinder's center at its bottom edge, in cylinder coordinates.");
    }
    folder(dome, label = "Dome", can_be_disabled = false) {
        dome_radius: f64 = 4.0 (label = "Radius", unit = "units");
        dome_height: f64 = 4.0 (label = "Height", unit = "units", description = "Height from the rim to the zenith. Set equal to Radius for a hemisphere.");
        dome_mode: Enum = "Dome Master 180°" (label = "Dome Projection Mode", enum_options = crate::parameters::enum_options(&["Dome Master 180°", "Dome Master 210°", "Equirectangular"]), constraint_policy = "reject");
    }
)]
pub struct CameraNode {
    #[state(default = camera::Orbit::default())]
    orbit: camera::Orbit,
}

#[node("mapgyver.particle.camera", from_struct)]
impl Node for CameraNode {
    fn init(&mut self, ctx: &mut ProcessCtx) {
        ctx.add_event_listener_subtree(self.id(), self.id(), 2);
    }

    fn on_node_ready(&mut self, ctx: &mut ProcessCtx, _: NodeCreationContext) {
        self.sync_orbit(ctx);
    }

    fn on_inbox(&mut self, ctx: &mut ProcessCtx) {
        self.dispatch_inbox(ctx);
        self.sync_orbit(ctx);
    }

    fn on_effective_enabled_changed(&mut self, ctx: &mut ProcessCtx, _: bool) {
        self.sync_orbit(ctx);
    }

    fn execution_rule(&self) -> NodeExecutionRule {
        NodeExecutionRule::periodic(camera::HISTORY_HZ).with_compiled_kernel("mapgyver.particle.camera_history")
    }

    fn needs_update(&self) -> bool {
        self.orbit.is_moving()
    }

    fn update(&mut self, _: &mut ProcessCtx) {
        self.orbit.record(camera::now());
    }

    fn project_migrate_children<'a>(
        &self,
        children: &'a [ProjectNodeRecord],
    ) -> Result<Cow<'a, [ProjectNodeRecord]>, String> {
        Ok(project::group_camera(self.node_data().meta.uuid, children))
    }
}

impl CameraNode {
    fn sync_orbit(&mut self, ctx: &ProcessCtx) {
        let Some(folder) = ctx.tree_snapshot().and_then(|tree| {
            tree.find_child_by_decl_id(self.id(), "animation")
                .and_then(|id| tree.node(id))
        }) else {
            return;
        };
        let rig = camera::Rig::read(self);
        self.orbit.configure(
            camera::now(),
            rig,
            folder.enabled && self.projection.get_ref().as_str() == "Standard",
            [self.pan_speed.get(), self.tilt_speed.get()],
            self.animation_fade_time.get(),
        );
    }
}

pub(super) fn tree() -> NodeTree {
    let mut scene = SceneNode::new();
    scene.node_data_mut().meta.decl_id = DeclId("particle_scene".into());
    let mut emitter = EmitterNode::new();
    emitter.node_data_mut().meta.decl_id = DeclId("emitter".into());
    NodeTree::new(scene).with_child(NodeTree::new(emitter).as_user_item())
}
