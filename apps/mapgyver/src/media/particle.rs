//! Golden document nodes for the media-owned scene. GPU resources are not project data.
use crate::app::{AppEngine, AppNode};
use golden_core::{
    edit::NodeTree,
    node,
    node::{
        DeclId, Node, NodeId, NodeUserPermissions, ParameterValidationContext, UserContainerRules, UserCreatableItem,
    },
    parameter::{Color, Enum, ParamValue, Vec3},
    process_ctx::ProcessCtx,
};

pub(crate) mod behavior;
#[cfg(all(windows, feature = "native-video"))]
pub(super) mod gpu;

const MAX_CAPACITY: i32 = 65_536;
pub(super) const EMITTER: &str = "mapgyver.particle.emitter";
pub(super) const DIRECTIONAL: &str = "mapgyver.particle.directional_force";
pub(super) const VORTEX: &str = "mapgyver.particle.vortex";
const MAX_EMITTERS: usize = 8;
const MAX_FORCES: usize = 8;
const TARGETS: &[&str] = &[
    "All", "Group 1", "Group 2", "Group 3", "Group 4", "Group 5", "Group 6", "Group 7", "Group 8",
];

fn editable_object() -> NodeUserPermissions {
    NodeUserPermissions {
        can_edit_name: true,
        can_remove_and_duplicate: true,
        ..NodeUserPermissions::none()
    }
}

#[node("mapgyver.particle.scene", label = "Particle Scene", user_permissions = NodeUserPermissions::none())]
#[children(
    capacity: i32 = 768 [1..MAX_CAPACITY] (label = "Capacity", description = "Maximum number of particles in this scene.", constraint_policy = "reject");
    paused: bool = false (label = "Paused", description = "Hold this scene without changing its output camera.");
    reset: ParamValue = ParamValue::Trigger() (label = "Reset", description = "Restart just this scene, even while paused.");
    point_size: f64 = 10.0 [1.0..128.0] (label = "Particle Size", unit = "px", constraint_policy = "reject");
    color: Color = Color::new(0.25, 0.75, 1.0, 0.9) [0.0..1.0] (label = "Particle Color", description = "Straight linear-light RGBA.", constraint_policy = "reject");
    appearance: Enum = "Soft Disc" (label = "Appearance", enum_options = crate::parameters::enum_options(&["Soft Disc", "Disc", "Square"]), constraint_policy = "reject");
    fade: f64 = 0.4 [0.0..1.0] (label = "End-of-life Fade", description = "Fraction of particle lifetime spent fading out.", constraint_policy = "reject");
    node emitter: EmitterNode = (EmitterNode::primary()) (label = "Emitter");
    node camera: CameraNode = CameraNode::new() (label = "Output Camera", can_be_disabled = false);
)]
pub struct SceneNode {
    #[state(default = 0)]
    reset_revision: u64,
}

#[node("mapgyver.particle.scene", from_struct)]
impl Node for SceneNode {
    fn user_container_rules(&self) -> Option<UserContainerRules> {
        Some(UserContainerRules::new(&[
            EMITTER,
            DIRECTIONAL,
            VORTEX,
            behavior::DEFINITION,
            behavior::INSTANCE,
        ]))
    }

    fn user_creatable_items(&self) -> Vec<UserCreatableItem> {
        vec![
            UserCreatableItem::new(EMITTER, EMITTER, "Emitter"),
            UserCreatableItem::new(DIRECTIONAL, DIRECTIONAL, "Directional Force"),
            UserCreatableItem::new(VORTEX, VORTEX, "Vortex"),
            UserCreatableItem::new(behavior::DEFINITION, behavior::DEFINITION, "GLSL Behavior Definition"),
        ]
    }

    fn create_user_item(&self, node_type: &str) -> Option<Box<dyn Node>> {
        match node_type {
            EMITTER => Some(Box::new(EmitterNode::new())),
            DIRECTIONAL => Some(Box::new(DirectionalForceNode::new())),
            VORTEX => Some(Box::new(VortexNode::new())),
            behavior::DEFINITION => Some(Box::new(behavior::DefinitionNode::new())),
            _ => None,
        }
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

impl SceneNode {
    pub(super) fn validate(&self, engine: &AppEngine) -> Result<(), String> {
        use super::protocol::MediaKind;
        checked_capacity(self.capacity.get())?;
        let owner = self.node_data().parent.and_then(|id| engine.nodes.get(id));
        if !matches!(owner, Some(AppNode::Media(media)) if media.kind() == MediaKind::ParticleSystem && media.particle_scene_node() == Some(self.id()))
        {
            return Err("Particle Scene belongs to a Particle System media".into());
        }
        let node = |id: Option<_>| id.and_then(|id| engine.nodes.get(id));
        if !matches!(node(self.emitter.current_id()), Some(AppNode::ParticleEmitter(_)))
            || !matches!(node(self.camera.current_id()), Some(AppNode::ParticleCamera(_)))
        {
            return Err("Particle Scene requires its emitter and output camera".into());
        }
        let mut count = ObjectCounts::default();
        for id in crate::parameters::domain_children(engine, self.id())? {
            let child = engine.nodes.get(id).ok_or("missing Particle Scene child")?;
            if child.engine_param_snapshot().is_some() || self.camera.current_id() == Some(id) {
                continue;
            }
            count
                .add(child.get_type())
                .map_err(|_| "Particle Scene child or object limit is invalid")?;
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
        let mut counts = Self::default();
        for child in crate::parameters::domain_children(engine, id)? {
            if let Some(node) = engine.nodes.get(child)
                && is_object(node.get_type())
            {
                counts.add(node.get_type())?;
            }
        }
        Ok(counts)
    }

    pub(super) fn add(&mut self, kind: &str) -> Result<(), String> {
        match kind {
            EMITTER if self.emitters < MAX_EMITTERS => self.emitters += 1,
            DIRECTIONAL | VORTEX if self.forces < MAX_FORCES => self.forces += 1,
            behavior::DEFINITION if self.definitions < behavior::MAX_DEFINITIONS => self.definitions += 1,
            behavior::INSTANCE if self.behaviors < behavior::MAX_INSTANCES => self.behaviors += 1,
            EMITTER => return Err(format!("Particle Scene permits at most {MAX_EMITTERS} emitters")),
            DIRECTIONAL | VORTEX => return Err(format!("Particle Scene permits at most {MAX_FORCES} forces")),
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
        EMITTER | DIRECTIONAL | VORTEX | behavior::DEFINITION | behavior::INSTANCE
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
    active: bool = true (label = "Emitting", description = "Stop new births without removing live particles.");
    shape: Enum = "Point" (label = "Shape", enum_options = crate::parameters::enum_options(&["Point", "Directional", "Box"]), constraint_policy = "reject");
    position: Vec3 = Vec3::new(0.0, -0.75, 0.0) [(-1000.0, -1000.0, -1000.0)..(1000.0, 1000.0, 1000.0)] (label = "Position", tags = vec!["mapgyver.spatial.translation".into()], constraint_policy = "reject");
    rotation: Vec3 = Vec3::new(90.0, 0.0, 0.0) [(-360.0, -360.0, -360.0)..(360.0, 360.0, 360.0)] (label = "Rotation", unit = "deg", description = "Local -Z is forward.", dependency = |node: &Self| node.shape.get_ref().as_str() != "Point", tags = vec!["mapgyver.spatial.rotation".into()], constraint_policy = "reject");
    extent: Vec3 = Vec3::new(1.0, 1.0, 1.0) [(0.01, 0.01, 0.01)..(1000.0, 1000.0, 1000.0)] (label = "Box Extent", description = "Full lengths along local axes.", dependency = |node: &Self| node.shape.get_ref().as_str() == "Box", tags = vec!["mapgyver.spatial.extent".into()], constraint_policy = "reject");
    rate: f64 = 240.0 [0.0..4000.0] (label = "Rate", unit = "particles/s", constraint_policy = "reject");
    lifetime: f64 = 2.4 [0.05..30.0] (label = "Lifetime", unit = "s", constraint_policy = "reject");
    speed: f64 = 1.65 [0.0..50.0] (label = "Speed", description = "Initial speed in world units per second.", constraint_policy = "reject");
    spread: f64 = 32.0 [0.0..85.0] (label = "Spread", unit = "deg", constraint_policy = "reject");
    group: Enum = "Group 1" (label = "Group", enum_options = crate::parameters::enum_options(&TARGETS[1..]), constraint_policy = "reject");
    tint: Color = Color::new(1.0, 1.0, 1.0, 1.0) [0.0..1.0] (label = "Birth Tint", description = "Multiplies scene color for particles born from this emitter.", constraint_policy = "reject");
)]
pub struct EmitterNode {}

#[node("mapgyver.particle.emitter", from_struct)]
impl Node for EmitterNode {}

impl EmitterNode {
    fn primary() -> Self {
        let mut emitter = Self::new();
        emitter.node_data_mut().meta.user_permissions.can_remove_and_duplicate = false;
        emitter
    }
}

#[node("mapgyver.particle.directional_force", label = "Directional Force", user_permissions = editable_object())]
#[children(
    rotation: Vec3 = Vec3::new(0.0, 0.0, 0.0) [(-360.0, -360.0, -360.0)..(360.0, 360.0, 360.0)] (label = "Rotation", unit = "deg", description = "Local -Z is the direction of positive acceleration.", tags = vec!["mapgyver.spatial.rotation".into()], constraint_policy = "reject");
    strength: f64 = 1.0 [-500.0..500.0] (label = "Strength", unit = "units/s²", constraint_policy = "reject");
    target: Enum = "All" (label = "Target", enum_options = crate::parameters::enum_options(TARGETS), constraint_policy = "reject");
)]
pub struct DirectionalForceNode {}

#[node("mapgyver.particle.directional_force", from_struct)]
impl Node for DirectionalForceNode {}

#[node("mapgyver.particle.vortex", label = "Vortex", user_permissions = editable_object())]
#[children(
    position: Vec3 = Vec3::new(0.0, 0.0, 0.0) [(-1000.0, -1000.0, -1000.0)..(1000.0, 1000.0, 1000.0)] (label = "Center", tags = vec!["mapgyver.spatial.translation".into()], constraint_policy = "reject");
    rotation: Vec3 = Vec3::new(0.0, 0.0, 0.0) [(-360.0, -360.0, -360.0)..(360.0, 360.0, 360.0)] (label = "Rotation", unit = "deg", description = "Local -Z is the axis of rotation.", tags = vec!["mapgyver.spatial.rotation".into()], constraint_policy = "reject");
    radius: f64 = 4.0 [0.01..1000.0] (label = "Radius", description = "Influence falls linearly to zero at this distance.", tags = vec!["mapgyver.spatial.radius".into()], constraint_policy = "reject");
    strength: f64 = 3.0 [-500.0..500.0] (label = "Strength", unit = "units/s²", constraint_policy = "reject");
    target: Enum = "All" (label = "Target", enum_options = crate::parameters::enum_options(TARGETS), constraint_policy = "reject");
)]
pub struct VortexNode {}

#[node("mapgyver.particle.vortex", from_struct)]
impl Node for VortexNode {}

#[node("mapgyver.particle.camera", label = "Output Camera", user_permissions = NodeUserPermissions::none())]
#[children(
    position: Vec3 = Vec3::new(0.0, 0.5, 6.0) [(-1000.0, -1000.0, -1000.0)..(1000.0, 1000.0, 1000.0)] (label = "Position", tags = vec!["mapgyver.spatial.translation".into()], constraint_policy = "reject");
    rotation: Vec3 = Vec3::new(0.0, 0.0, 0.0) [(-360.0, -360.0, -360.0)..(360.0, 360.0, 360.0)] (label = "Rotation", unit = "deg", description = "Local -Z is the viewing direction.", tags = vec!["mapgyver.spatial.rotation".into()], constraint_policy = "reject");
    projection: Enum = "Perspective" (label = "Projection", enum_options = crate::parameters::enum_options(&["Perspective", "Orthographic"]), constraint_policy = "reject");
    field_of_view: f64 = 48.0 [5.0..150.0] (label = "Vertical Field of View", unit = "deg", dependency = |node: &Self| node.projection.get_ref().as_str() == "Perspective", constraint_policy = "reject");
    view_height: f64 = 5.34 [0.01..1000.0] (label = "View Height", dependency = |node: &Self| node.projection.get_ref().as_str() == "Orthographic", constraint_policy = "reject");
)]
pub struct CameraNode {}

#[node("mapgyver.particle.camera", from_struct)]
impl Node for CameraNode {}

pub(super) fn tree() -> NodeTree {
    let mut scene = SceneNode::new();
    scene.node_data_mut().meta.decl_id = DeclId("particle_scene".into());
    NodeTree::new(scene)
}
