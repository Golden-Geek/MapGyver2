//! A group is one typed template and one typed layout. Members are derived, not document nodes.
use super::{EMITTER, EmitterNode, ObjectCounts, editable_object, forces::FieldNode};
use crate::app::{AppEngine, AppNode};
use golden_core::{
    engine::ProjectNodeRecord,
    node,
    node::{Node, NodeId, NodeUserPermissions, ParameterValidationContext},
    parameter::{Enum, ParamValue, Vec3},
};
use std::borrow::Cow;

pub(in crate::media) mod animation;

pub(in crate::media) const EMITTER_GROUP: &str = "mapgyver.particle.emitter_group";
pub(in crate::media) const FORCE_GROUP: &str = "mapgyver.particle.force_group";
pub(super) const DEFAULT_COUNT: i32 = 2;
const MAX_COUNT: i32 = 8;

pub(in crate::media) fn is_group(kind: &str) -> bool {
    matches!(kind, EMITTER_GROUP | FORCE_GROUP)
}

#[node("mapgyver.particle.group_pattern", label = "Pattern", user_permissions = NodeUserPermissions::none())]
#[children(
    count: i32 = DEFAULT_COUNT [2..MAX_COUNT] (label = "Members", description = "Group members share the scene's emitter or force slot budget.", constraint_policy = "reject");
    shape: Enum = "Circle" (label = "Shape", enum_options = crate::parameters::enum_options(&["Circle", "Line"]), constraint_policy = "reject");
    size: f64 = 2.0 (label = "Size", description = "Circle radius or full line length, in world units.", tags = vec!["mapgyver.spatial.patternSize".into()], constraint_policy = "reject", min = 0.0);
    rotation: Vec3 = Vec3::new(0.0, 0.0, 0.0) (label = "Rotation", unit = "deg", description = "Circle lies in local XY. Line follows local X.", tags = vec!["mapgyver.spatial.rotation".into()]);
    speed: f64 = 0.25 (label = "Animation Speed", unit = "cycles/s", description = "Enable to loop a Circle or travel back and forth on a Line. Negative reverses motion. Disabling returns to the authored phase.", enabled = false, can_be_disabled = true);
    animation_fade_time: f64 = 0.75 (label = "Animation Fade Time", unit = "s", description = "Ease into animation when enabled. When disabled, carry the current momentum into a smooth return to the authored phase. Zero switches instantly.", min = 0.0, constraint_policy = "reject");
    phase: f64 = 0.0 (label = "Phase", unit = "cycles", description = "Starting phase in cycles. Whole cycles wrap around.");
)]
pub struct PatternNode {}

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
    pub(super) fn gpu_pattern(&self) -> (usize, [[f32; 4]; 3]) {
        use super::gpu::{axis, basis};
        let count = self.count.get() as usize;
        let [right, up, _] = basis(self.rotation.get());
        let signed_count = if self.shape.get_ref().as_str() == "Line" {
            -(count as f32)
        } else {
            count as f32
        };
        (
            count,
            [
                axis(right, self.size.get() as f32),
                axis(up, 0.0),
                [signed_count, 0.0, self.start_phase(), 0.0],
            ],
        )
    }

    fn start_phase(&self) -> f32 {
        self.phase.get().rem_euclid(1.0) as f32
    }
}

#[node("mapgyver.particle.emitter_group", label = "Emitter Group", user_permissions = editable_object())]
#[children(
    node pattern: PatternNode = PatternNode::new() (label = "Pattern", can_be_disabled = false);
    node template: EmitterNode = (EmitterNode::shared()) (label = "Shared Emitter", can_be_disabled = false);
)]
pub struct EmitterGroupNode {}

#[node("mapgyver.particle.emitter_group", from_struct)]
impl Node for EmitterGroupNode {}

#[node("mapgyver.particle.force_group", label = "Force Group", user_permissions = editable_object())]
#[children(
    node pattern: PatternNode = PatternNode::new() (label = "Pattern", can_be_disabled = false);
    node template: FieldNode = (FieldNode::shared(self.local_default)) (label = "Shared Force", can_be_disabled = false);
)]
pub struct ForceGroupNode {
    #[state(default = false)]
    local_default: bool,
}

#[node("mapgyver.particle.force_group", from_struct)]
impl Node for ForceGroupNode {}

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

    pub(super) fn slots(&self) -> (Option<NodeId>, Option<NodeId>) {
        (self.pattern.current_id(), self.template.current_id())
    }
}

fn checked_count(value: &ParamValue) -> Result<usize, String> {
    match value {
        ParamValue::Int(value) if (2..=MAX_COUNT).contains(value) => Ok(*value as usize),
        _ => Err(format!("A Particle Group requires 2 to {MAX_COUNT} members")),
    }
}

fn child<'a>(node: &dyn Node, lookup: &impl Fn(NodeId) -> Option<&'a dyn Node>, decl: &str) -> Option<&'a dyn Node> {
    let mut next = node.node_data().first_child;
    while let Some(id) = next {
        let child = lookup(id)?;
        if child.node_data().meta.decl_id.0 == decl {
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
    let count = child(group, &lookup, "pattern")
        .and_then(|pattern| child(pattern, &lookup, "count"))
        .and_then(|count| value(count.id()))
        .ok_or("Particle Group requires a member count")?;
    checked_count(&count)
}

pub(in crate::media) fn validate(engine: &AppEngine, group: &AppNode) -> Result<(), String> {
    let ((pattern, template), kind) = match group {
        AppNode::ParticleEmitterGroup(node) => (node.slots(), EMITTER),
        AppNode::ParticleForceGroup(node) => (node.slots(), super::forces::FIELD),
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
            .any(|id| Some(id) != pattern && Some(id) != template)
    {
        return Err("Particle Group requires exactly one pattern and one shared template".into());
    }
    Ok(())
}

pub(in crate::media) fn is_fixed_child(engine: &AppEngine, node: &AppNode) -> bool {
    let parent = node.node_data().parent.and_then(|id| engine.nodes.get(id));
    match parent {
        Some(AppNode::ParticleEmitterGroup(group)) => {
            group.pattern.current_id() == Some(node.id()) || group.template.current_id() == Some(node.id())
        }
        Some(AppNode::ParticleForceGroup(group)) => {
            group.pattern.current_id() == Some(node.id()) || group.template.current_id() == Some(node.id())
        }
        Some(AppNode::ParticleScene(scene)) => {
            scene.particles.current_id() == Some(node.id()) || scene.camera.current_id() == Some(node.id())
        }
        Some(AppNode::Particles(_)) => true,
        _ => false,
    }
}
