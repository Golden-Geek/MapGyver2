//! Groups share a stack of typed patterns across their authored objects.
use super::{EMITTER, EmitterNode, LIGHT, LightNode, ObjectCounts, editable_object, forces, forces::FieldNode};
use crate::app::{AppEngine, AppNode};
use golden_core::{
    edit::NodeTree,
    engine::ProjectNodeRecord,
    node,
    node::{
        Node, NodeId, NodeUserPermissions, ParameterValidationContext, UserContainerRules, UserCreatableItem,
        UserItemCreationContext,
    },
    parameter::{Enum, ParamValue, Vec3},
};
use std::borrow::Cow;

pub(in crate::media) mod animation;

pub(in crate::media) const EMITTER_GROUP: &str = "mapgyver.particle.emitter_group";
pub(in crate::media) const FORCE_GROUP: &str = "mapgyver.particle.force_group";
pub(in crate::media) const LIGHT_GROUP: &str = "mapgyver.particle.light_group";
pub(in crate::media) const PATTERN: &str = "mapgyver.particle.group_pattern";
pub(in crate::media) const PATTERN_LAYER: &str = "mapgyver.particle.group_pattern_layer";
pub(super) const DEFAULT_COUNT: i32 = 2;
pub(super) const MAX_COUNT: i32 = 8;

pub(in crate::media) fn is_group(kind: &str) -> bool {
    matches!(kind, EMITTER_GROUP | FORCE_GROUP | LIGHT_GROUP)
}

macro_rules! pattern_node {
    ($name:ident, $kind:literal, $label:literal, $permissions:expr, $($member_count:tt)*) => {
#[node($kind, label = $label, user_permissions = $permissions)]
#[children(
    $($member_count)*
    shape: Enum = "Circle" (label = "Shape", enum_options = crate::parameters::enum_options(&["Circle", "Line", "Perlin Noise"]), constraint_policy = "reject");
    orient_along_path: bool = false (label = "Orient Along Path", description = "Point each member's local +Z along the circle tangent. The shared Rotation adds an offset.", dependency = |node: &Self| node.shape.get_ref().as_str() == "Circle");
    size: f64 = 2.0 (label = "Size", description = "Circle radius or full line length, in world units.", tags = vec!["mapgyver.spatial.patternSize".into()], constraint_policy = "reject", min = 0.0, dependency = |node: &Self| node.shape.get_ref().as_str() != "Perlin Noise");
    noise_volume: Enum = "Box" (label = "Noise Volume", enum_options = crate::parameters::enum_options(&["Box", "Sphere"]), constraint_policy = "reject", dependency = |node: &Self| node.shape.get_ref().as_str() == "Perlin Noise");
    noise_extent: Vec3 = Vec3::new(4.0, 4.0, 4.0) (label = "Box Extent", description = "Full width, height and depth of the noise area centered on the group.", tags = vec!["mapgyver.spatial.extent".into()], constraint_policy = "reject", min = 0.0, dependency = |node: &Self| node.shape.get_ref().as_str() == "Perlin Noise" && node.noise_volume.get_ref().as_str() == "Box");
    noise_radius: f64 = 2.0 (label = "Sphere Radius", unit = "units", tags = vec!["mapgyver.spatial.radius".into()], constraint_policy = "reject", min = 0.0, dependency = |node: &Self| node.shape.get_ref().as_str() == "Perlin Noise" && node.noise_volume.get_ref().as_str() == "Sphere");
    noise_seed: i32 = 0 [0..65535] (label = "Noise Seed", description = "Changes the members' paths through the volume.", constraint_policy = "reject", dependency = |node: &Self| node.shape.get_ref().as_str() == "Perlin Noise");
    rotation: Vec3 = Vec3::new(0.0, 0.0, 0.0) (label = "Rotation", unit = "deg", description = "Circle lies in local XY. Line follows local X. The noise volume uses local axes.", tags = vec!["mapgyver.spatial.rotation".into()]);
    weight: f64 = 1.0 [0.0..1.0] (label = "Weight", description = "How much this pattern affects the member positions.", widget = "slider", constraint_policy = "reject");
    blend_mode: Enum = "Add" (label = "Blend Mode", description = "Add or subtract the weighted offsets, or mix the current positions toward this pattern.", enum_options = crate::parameters::enum_options(&["Add", "Mix", "Subtract"]), constraint_policy = "reject");
    speed: f64 = 0.25 (label = "Animation Speed", unit = "cycles/s", description = "Enable to animate the pattern. Negative reverses motion. Disabling returns to the authored phase.", enabled = false, can_be_disabled = true);
    animation_fade_time: f64 = 0.75 (label = "Animation Fade Time", unit = "s", description = "Ease into animation when enabled. When disabled, carry the current momentum into a smooth return to the authored phase. Zero switches instantly.", min = 0.0, constraint_policy = "reject");
    phase: f64 = 0.0 (label = "Phase", unit = "cycles", description = "Starting phase in cycles. Whole cycles wrap around.");
)]
pub struct $name {}

#[cfg(particle_gpu)]
impl $name {
    pub(super) fn gpu_layer(&self, count: usize) -> super::gpu::PatternLayer {
        let rotation = self.rotation.get();
        let [right, up, _] = super::gpu::basis(rotation);
        let noise = (self.shape.get_ref().as_str() == "Perlin Noise").then(|| {
            let sphere = self.noise_volume.get_ref().as_str() == "Sphere";
            let extent = self.noise_extent.get();
            let half_extent = if sphere { [self.noise_radius.get(); 3] } else { [extent.x * 0.5, extent.y * 0.5, extent.z * 0.5] };
            super::gpu::PatternNoise {
                half_extent: half_extent.map(|size| size.min(1.0e12) as f32),
                angles: [-rotation.x, -rotation.y, rotation.z].map(|value| value.rem_euclid(360.0).to_radians() as f32),
                seed: self.noise_seed.get() as u32,
                sphere,
            }
        });
        let count = count as f32;
        super::gpu::PatternLayer {
            right,
            up,
            size: if noise.is_some() { 1.0 } else { self.size.get() as f32 },
            noise,
            count: if self.shape.get_ref().as_str() == "Line" { -count } else { count },
            phase: self.phase.get().rem_euclid(1.0) as f32,
            weight: self.weight.get() as f32,
            orient: false,
            blend: match self.blend_mode.get_ref().as_str() {
                "Mix" => 1,
                "Subtract" => -1,
                _ => 0,
            },
        }
    }
}
    };
}

pattern_node!(
    PatternNode, "mapgyver.particle.group_pattern", "Pattern", NodeUserPermissions::none(),
    count: i32 = DEFAULT_COUNT [2..MAX_COUNT] (label = "Members", description = "Number of members shared by all patterns in this group.", constraint_policy = "reject");
);

pattern_node!(
    PatternLayerNode,
    "mapgyver.particle.group_pattern_layer",
    "Pattern Layer",
    editable_object(),
);

#[node("mapgyver.particle.group_pattern_layer", from_struct)]
impl Node for PatternLayerNode {}

#[node("mapgyver.particle.group_pattern", from_struct)]
impl Node for PatternNode {
    fn project_migrate_children<'a>(
        &self,
        children: &'a [ProjectNodeRecord],
    ) -> Result<Cow<'a, [ProjectNodeRecord]>, String> {
        Ok(super::project::migrate_pattern(self.node_data().meta.uuid, children))
    }

    fn validate_parameter_change(&self, change: &ParameterValidationContext<'_>) -> Result<(), String> {
        if change.parameter != self.count.id() {
            return Ok(());
        }
        checked_count(change.value)?;
        let Some(group) = self.node_data().parent.and_then(|id| change.node(id)) else {
            return Ok(()); // A prepared detached subtree has no siblings to check.
        };
        let Some(scene) = group
            .node_data()
            .parent
            .and_then(|id| super::owner_scene(id, |id| change.node(id)))
            .and_then(|id| change.node(id))
        else {
            return Ok(());
        };
        ObjectCounts::default().add_contents(scene, |id| change.node(id), |id| change.parameter_value(id))
    }
}

#[cfg(particle_gpu)]
impl PatternNode {
    pub(super) fn members(&self) -> usize {
        self.count.get() as usize
    }
}

fn pattern_item() -> UserCreatableItem {
    UserCreatableItem::new(PATTERN_LAYER, PATTERN_LAYER, "Pattern Layer")
}

#[node("mapgyver.particle.emitter_group", label = "Emitter Group", user_permissions = editable_object())]
#[children(
    node pattern: PatternNode = PatternNode::new() (label = "Pattern", can_be_disabled = false);
    node template: EmitterNode = (EmitterNode::shared()) (label = "Shared Emitter", can_be_disabled = false);
)]
pub struct EmitterGroupNode {}

#[node("mapgyver.particle.emitter_group", from_struct)]
impl Node for EmitterGroupNode {
    fn user_container_rules(&self) -> Option<UserContainerRules> {
        Some(UserContainerRules::new(&[PATTERN_LAYER]))
    }

    fn user_creatable_items(&self) -> Vec<UserCreatableItem> {
        vec![pattern_item()]
    }

    fn create_user_item(&self, node_type: &str) -> Option<Box<dyn Node>> {
        (node_type == PATTERN_LAYER).then(|| Box::new(PatternLayerNode::new()) as Box<dyn Node>)
    }
}

#[node("mapgyver.particle.light_group", label = "Light Group", user_permissions = editable_object(), can_be_disabled = true)]
#[children(
    light_active: bool = false (label = "Light Active", read_only = true, transient_value = true, show_in_inspector_content = false, show_in_nested_inspector = false);
    node pattern: PatternNode = PatternNode::new() (label = "Pattern", can_be_disabled = false);
    node template: LightNode = (LightNode::shared()) (label = "Shared Light", can_be_disabled = true);
)]
pub struct LightGroupNode {}

#[node("mapgyver.particle.light_group", from_struct)]
impl Node for LightGroupNode {
    fn user_container_rules(&self) -> Option<UserContainerRules> {
        Some(UserContainerRules::new(&[PATTERN_LAYER]))
    }

    fn user_creatable_items(&self) -> Vec<UserCreatableItem> {
        vec![pattern_item()]
    }

    fn create_user_item(&self, node_type: &str) -> Option<Box<dyn Node>> {
        (node_type == PATTERN_LAYER).then(|| Box::new(PatternLayerNode::new()) as Box<dyn Node>)
    }
}

impl LightGroupNode {
    pub(super) fn slots(&self) -> (Option<NodeId>, Option<NodeId>) {
        (self.pattern.current_id(), self.template.current_id())
    }
}

#[node("mapgyver.particle.force_group", label = "Force Group", user_permissions = editable_object())]
#[children(
    force_active: bool = false (label = "Force Active", read_only = true, transient_value = true, show_in_inspector_content = false, show_in_nested_inspector = false);
    node pattern: PatternNode = PatternNode::new() (label = "Pattern", can_be_disabled = false);
    node template: FieldNode = (FieldNode::shared(self.local_default)) (label = "Shared Force", can_be_disabled = true);
)]
pub struct ForceGroupNode {
    #[state(default = false)]
    local_default: bool,
}

#[node("mapgyver.particle.force_group", from_struct)]
impl Node for ForceGroupNode {
    fn project_migrate_children<'a>(
        &self,
        children: &'a [ProjectNodeRecord],
    ) -> Result<Cow<'a, [ProjectNodeRecord]>, String> {
        let mut children = Cow::Borrowed(children);
        if let Some(index) = children.iter().position(|child| {
            child.node_type == forces::FIELD
                && child.meta.decl_id.as_ref().is_some_and(|id| id.0 == "template")
                && child.meta.can_be_disabled == Some(false)
        }) {
            children.to_mut()[index].meta.can_be_disabled = Some(true);
        }
        Ok(children)
    }

    fn user_container_rules(&self) -> Option<UserContainerRules> {
        Some(UserContainerRules::new(forces::KINDS))
    }

    fn user_container_accepts_item(&self, node_type: &str, _: &str) -> bool {
        matches!(node_type, forces::FIELD | PATTERN_LAYER)
    }

    fn user_creatable_items(&self) -> Vec<UserCreatableItem> {
        std::iter::once(pattern_item()).chain(forces::field_catalog()).collect()
    }

    fn create_user_item(&self, node_type: &str) -> Option<Box<dyn Node>> {
        match node_type {
            PATTERN_LAYER => Some(Box::new(PatternLayerNode::new())),
            forces::FIELD => Some(Box::new(FieldNode::new())),
            _ => None,
        }
    }

    fn create_user_item_tree_with_context(&self, node_type: &str, _: &UserItemCreationContext<'_>) -> Option<NodeTree> {
        match node_type {
            forces::FIELD => Some(NodeTree::new(FieldNode::with_local_force(true))),
            _ => self.create_user_item_tree(node_type),
        }
    }
}

impl EmitterGroupNode {
    pub(super) fn slots(&self) -> (Option<NodeId>, Option<NodeId>) {
        (self.pattern.current_id(), self.template.current_id())
    }
}

impl ForceGroupNode {
    pub(super) fn local_by_default() -> Self {
        let mut group = Self::new();
        group.local_default = true;
        group
    }

    #[cfg(particle_gpu)]
    pub(super) fn pattern_id(&self) -> Option<NodeId> {
        self.pattern.current_id()
    }
}

fn checked_count(value: &ParamValue) -> Result<usize, String> {
    match value {
        ParamValue::Int(value) if (2..=MAX_COUNT).contains(value) => Ok(*value as usize),
        _ => Err(format!("A Particle Group requires 2 to {MAX_COUNT} members")),
    }
}

fn child<'a>(
    node: &dyn Node,
    lookup: &impl Fn(NodeId) -> Option<&'a dyn Node>,
    matches: impl Fn(&dyn Node) -> bool,
) -> Option<&'a dyn Node> {
    let mut next = node.node_data().first_child;
    while let Some(id) = next {
        let child = lookup(id)?;
        if matches(child) {
            return Some(child);
        }
        next = child.node_data().next_sibling;
    }
    None
}

pub(super) fn count<'a>(
    group: &dyn Node,
    lookup: impl Fn(NodeId) -> Option<&'a dyn Node>,
    value: impl Fn(NodeId) -> Option<ParamValue>,
) -> Result<usize, String> {
    let count = child(group, &lookup, |child| child.get_type() == PATTERN)
        .and_then(|pattern| child(pattern, &lookup, |child| child.node_data().meta.decl_id.0 == "count"))
        .and_then(|count| value(count.id()))
        .ok_or("Particle Group requires a member count")?;
    checked_count(&count)
}

/// The last contributing Circle with orientation enabled supplies the member frame.
pub(super) fn orientation_pattern(
    tree: &golden_core::process_ctx::ProcessTreeSnapshot,
    group: NodeId,
    mut watch: impl FnMut(NodeId),
) -> Option<NodeId> {
    let mut remaining = 1.0_f32;
    for &id in tree.child_ids_slice(group).iter().rev() {
        let Some(node) = tree.node(id) else { continue };
        if !node.enabled || !matches!(node.node_type.as_str(), PATTERN | PATTERN_LAYER) {
            continue;
        }
        let mut read = |key| {
            let id = tree.find_child_by_decl_id(id, key)?;
            watch(id);
            tree.node(id)?.param_value.as_ref()
        };
        let weight = match read("weight") {
            Some(ParamValue::Float(value)) => *value as f32,
            _ => 1.0,
        };
        let size = match read("size") {
            Some(ParamValue::Float(value)) => *value as f32,
            _ => 0.0,
        };
        if size * (remaining * weight) != 0.0
            && matches!(read("shape"), Some(ParamValue::Enum(shape)) if shape.as_str() == "Circle")
            && matches!(read("orient_along_path"), Some(ParamValue::Bool(true)))
        {
            return Some(id);
        }
        if matches!(read("blend_mode"), Some(ParamValue::Enum(mode)) if mode.as_str() == "Mix") {
            remaining *= 1.0 - weight;
        }
        if remaining == 0.0 {
            break;
        }
    }
    None
}

pub(in crate::media) fn validate(engine: &AppEngine, group: &AppNode) -> Result<(), String> {
    let ((pattern, template), kind, activity) = match group {
        AppNode::ParticleEmitterGroup(node) => (node.slots(), EMITTER, None),
        AppNode::ParticleLightGroup(node) => (node.slots(), LIGHT, Some(node.light_active.id())),
        AppNode::ParticleForceGroup(node) => (
            (node.pattern.current_id(), node.template.current_id()),
            forces::FIELD,
            Some(node.force_active.id()),
        ),
        _ => return Err("Not a Particle Group".into()),
    };
    if !matches!(
        pattern.and_then(|id| engine.nodes.get(id)),
        Some(AppNode::ParticleGroupPattern(_))
    ) || !template
        .and_then(|id| engine.nodes.get(id))
        .is_some_and(|node| node.get_type() == kind)
        || crate::parameters::domain_children(engine, group.id())?
            .into_iter()
            .any(|id| {
                Some(id) != pattern
                    && Some(id) != template
                    && Some(id) != activity
                    && !matches!(engine.nodes.get(id), Some(AppNode::ParticleGroupPatternLayer(_)))
                    && !(kind == forces::FIELD && matches!(engine.nodes.get(id), Some(AppNode::ParticleFieldForce(_))))
            })
    {
        return Err(
            "Particle Group requires its declared pattern and template and accepts only compatible children".into(),
        );
    }
    Ok(())
}

pub(in crate::media) fn scene_for_object_parent(engine: &AppEngine, parent: NodeId, kind: &str) -> Option<NodeId> {
    let node = engine.nodes.get(parent)?;
    let parent = match kind {
        PATTERN_LAYER if is_group(node.get_type()) => node.node_data().parent?,
        PATTERN_LAYER => return None,
        forces::FIELD if node.get_type() == FORCE_GROUP => node.node_data().parent?,
        _ => parent,
    };
    super::scene_for_container(engine, parent)
}

pub(in crate::media) fn is_fixed_child(engine: &AppEngine, node: &AppNode) -> bool {
    let parent = node.node_data().parent.and_then(|id| engine.nodes.get(id));
    match parent {
        Some(AppNode::ParticleEmitterGroup(group)) => {
            group.pattern.current_id() == Some(node.id()) || group.template.current_id() == Some(node.id())
        }
        Some(AppNode::ParticleLightGroup(group)) => {
            group.pattern.current_id() == Some(node.id())
                || group.template.current_id() == Some(node.id())
                || group.light_active.id() == node.id()
        }
        Some(AppNode::ParticleForceGroup(group)) => {
            group.pattern.current_id() == Some(node.id())
                || group.template.current_id() == Some(node.id())
                || group.force_active.id() == node.id()
        }
        Some(AppNode::ParticleScene(scene)) => {
            scene.particles.current_id() == Some(node.id()) || scene.camera.current_id() == Some(node.id())
        }
        Some(AppNode::Particles(_)) => true,
        _ => false,
    }
}
