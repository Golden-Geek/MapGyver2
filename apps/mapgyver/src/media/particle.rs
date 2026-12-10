//! Golden document nodes for the media-owned scene. GPU resources are not project data.
use crate::app::{AppEngine, AppNode};
use golden_core::{
    edit::NodeTree,
    node,
    node::{DeclId, Node, NodeId, NodeUserPermissions, ParameterValidationContext},
    parameter::{Color, ParamValue, Vec3},
    process_ctx::ProcessCtx,
};

#[cfg(all(windows, feature = "native-video"))]
pub(super) mod gpu;

const MAX_CAPACITY: i32 = 65_536;

#[node("mapgyver.particle.scene", label = "Particle Scene", user_permissions = NodeUserPermissions::none())]
#[children(
    capacity: i32 = 768 [1..MAX_CAPACITY] (label = "Capacity", description = "Maximum number of particles in this scene.", constraint_policy = "reject");
    paused: bool = false (label = "Paused", description = "Hold this scene without changing its output camera.");
    reset: ParamValue = ParamValue::Trigger() (label = "Reset", description = "Restart just this scene, even while paused.");
    point_size: f64 = 10.0 [1.0..128.0] (label = "Particle Size", unit = "px", constraint_policy = "reject");
    color: Color = Color::new(0.25, 0.75, 1.0, 0.9) [0.0..1.0] (label = "Particle Color", description = "Straight linear-light RGBA.", constraint_policy = "reject");
    node emitter: EmitterNode = EmitterNode::new() (label = "Emitter");
    node camera: CameraNode = CameraNode::new() (label = "Output Camera", can_be_disabled = false);
)]
pub struct SceneNode {
    #[state(default = 0)]
    reset_revision: u64,
}

#[node("mapgyver.particle.scene", from_struct)]
impl Node for SceneNode {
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
        let children = crate::parameters::domain_children(engine, self.id())?;
        let child_nodes = children.iter().filter(|&&id| {
            engine
                .nodes
                .get(id)
                .is_some_and(|node| node.engine_param_snapshot().is_none())
        });
        let node = |id: Option<_>| id.and_then(|id| engine.nodes.get(id));
        if child_nodes.count() != 2
            || !matches!(node(self.emitter.current_id()), Some(AppNode::ParticleEmitter(_)))
            || !matches!(node(self.camera.current_id()), Some(AppNode::ParticleCamera(_)))
        {
            return Err("Particle Scene requires its emitter and output camera".into());
        }
        Ok(())
    }
}

fn checked_capacity(value: i32) -> Result<u32, String> {
    if !(1..=MAX_CAPACITY).contains(&value) {
        return Err(format!("Particle capacity must be between 1 and {MAX_CAPACITY}"));
    }
    Ok(value as u32)
}

#[node("mapgyver.particle.emitter", label = "Emitter", user_permissions = NodeUserPermissions::none())]
#[children(
    position: Vec3 = Vec3::new(0.0, -0.75, 0.0) [(-1000.0, -1000.0, -1000.0)..(1000.0, 1000.0, 1000.0)] (label = "Position", constraint_policy = "reject");
    rate: f64 = 240.0 [0.0..4000.0] (label = "Rate", unit = "particles/s", constraint_policy = "reject");
    lifetime: f64 = 2.4 [0.05..30.0] (label = "Lifetime", unit = "s", constraint_policy = "reject");
    speed: f64 = 1.65 [0.0..50.0] (label = "Speed", description = "Initial speed in world units per second.", constraint_policy = "reject");
    spread: f64 = 32.0 [0.0..85.0] (label = "Spread", unit = "deg", constraint_policy = "reject");
)]
pub struct EmitterNode {}

#[node("mapgyver.particle.emitter", from_struct)]
impl Node for EmitterNode {}

#[node("mapgyver.particle.camera", label = "Output Camera", user_permissions = NodeUserPermissions::none())]
#[children(
    position: Vec3 = Vec3::new(0.0, 0.5, 6.0) [(-1000.0, -1000.0, -1000.0)..(1000.0, 1000.0, 1000.0)] (label = "Position", description = "The default camera looks down the negative Z axis.", constraint_policy = "reject");
    field_of_view: f64 = 48.0 [5.0..150.0] (label = "Vertical Field of View", unit = "deg", constraint_policy = "reject");
)]
pub struct CameraNode {}

#[node("mapgyver.particle.camera", from_struct)]
impl Node for CameraNode {}

pub(super) fn tree() -> NodeTree {
    let mut scene = SceneNode::new();
    scene.node_data_mut().meta.decl_id = DeclId("particle_scene".into());
    NodeTree::new(scene)
}
