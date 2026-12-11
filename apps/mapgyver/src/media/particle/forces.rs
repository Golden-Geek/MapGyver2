//! Authored built-in particle fields.
use super::{TARGETS, editable_object};
use golden_core::{
    node,
    node::{Node, NodeUserPermissions, ParameterHandle, UserCreatableItem},
    parameter::{Enum, ParamValue, Vec3},
};

pub(in crate::media) const FIELD: &str = "mapgyver.particle.field_force";
const KINDS: &[&str] = &[
    "Drag",
    "Orthoradial",
    "Radial",
    "Perlin",
    "Curl",
    "Axial",
    "Orthoaxial",
    "Vortex",
    "Directional",
];

pub(super) fn catalog() -> impl Iterator<Item = UserCreatableItem> {
    KINDS
        .iter()
        .copied()
        .filter(|name| !matches!(*name, "Vortex" | "Directional")) // Legacy standalone nodes have their own entries.
        .map(|name| {
            UserCreatableItem::new(FIELD, name, format!("{name} Force"))
                .with_initial_param("physics/field", ParamValue::Enum(name.into()))
        })
}

#[node("mapgyver.particle.field_force", label = "Field Force", user_permissions = editable_object())]
#[children(
    folder(positioning, label = "Positioning", can_be_disabled = false) {
        local_force: bool = false (label = "Local Force", description = "Use a movable sphere to weight the force. Off applies full strength without a local position or radius.");
        position: Vec3 = Vec3::new(0.0, 0.0, 0.0) (label = "Center", tags = vec!["mapgyver.spatial.translation".into()]);
        rotation: Vec3 = Vec3::new(0.0, 0.0, 0.0) (label = "Rotation", unit = "deg", description = "Local +Z is the field axis.", tags = vec!["mapgyver.spatial.rotation".into()]);
        radius: f64 = 4.0 (label = "Radius", description = "Radius of the sphere that separates inside from outside.", tags = vec!["mapgyver.spatial.radius".into()], constraint_policy = "reject", min = 0.000001);
        weight_fade: f64 = 100.0 [0.0..100.0] (label = "Weight Fade", unit = "%", description = "Blends flat weights with a smooth curve that drops to zero at the surface and rises to the full outside weight at twice the radius.", constraint_policy = "reject");
        inside_factor: f64 = 1.0 [0.0..1.0] (label = "Inside Factor", description = "Strength multiplier inside the sphere.", constraint_policy = "reject");
        outside_factor: f64 = 0.0 [0.0..1.0] (label = "Outside Factor", description = "Strength multiplier outside the sphere.", constraint_policy = "reject");
    }
    folder(physics, label = "Physics", can_be_disabled = false) {
        field: Enum = "Orthoradial" (label = "Force Type", enum_options = crate::parameters::enum_options(KINDS), constraint_policy = "reject");
        strength: f64 = 3.0 (label = "Strength", unit = "units/s²");
        damping: f64 = 3.0 (label = "Damping", unit = "1/s", description = "Slows existing motion without reversing it. Zero has no effect.", constraint_policy = "reject", min = 0.0);
        target: Enum = "All" (label = "Target", enum_options = crate::parameters::enum_options(TARGETS), constraint_policy = "reject");
        frequency: f64 = 1.0 (label = "Noise Frequency", description = "Noise cells per world unit in the base octave.", constraint_policy = "reject", min = 0.0);
        evolution: f64 = 0.5 (label = "Noise Evolution", unit = "cells/s", description = "Morph the field over time without moving it through space. Set to zero for a stationary field.");
        octaves: i32 = 1 [1..5] (label = "Octaves", description = "Number of noise layers. More layers add detail and cost more GPU time.", constraint_policy = "reject");
        roughness: f64 = 0.5 [0.0..1.0] (label = "Roughness", description = "Relative strength of each finer layer. Zero keeps only the base layer.", constraint_policy = "reject");
        lacunarity: f64 = 2.0 (label = "Lacunarity", description = "Frequency multiplier between layers. Higher values make the next layer finer.", constraint_policy = "reject", min = 1.0);
    }
)]
pub struct FieldNode {}

#[node("mapgyver.particle.field_force", from_struct)]
impl Node for FieldNode {
    fn project_migrate_children<'a>(
        &self,
        children: &'a [golden_core::engine::ProjectNodeRecord],
    ) -> Result<std::borrow::Cow<'a, [golden_core::engine::ProjectNodeRecord]>, String> {
        Ok(super::project::group_parameters(
            self.node_data().meta.uuid,
            children,
            super::project::FORCE_GROUPS,
        ))
    }
}

impl FieldNode {
    pub(super) fn shared(local_default: bool) -> Self {
        let mut force = Self::new();
        force.local_force = ParameterHandle::new(local_default);
        force.node_data_mut().meta.user_permissions = NodeUserPermissions::none();
        force.node_data_mut().meta.can_be_disabled = false;
        force
    }

    #[cfg(particle_gpu)]
    pub(super) fn gpu_parameters(&self) -> [[f32; 4]; 3] {
        use super::gpu::{axis, basis, force_configuration, force_sphere};
        // Noise has no orientation. Reuse XYZ to keep the existing force/group register budget.
        let kind = self.field.get_ref().as_str();
        let axis_or_noise = if matches!(kind, "Perlin" | "Curl") {
            [
                self.octaves.get() as f32,
                self.roughness.get() as f32,
                self.lacunarity.get() as f32,
            ]
        } else {
            basis(self.rotation.get())[2]
        };
        let strength = if kind == "Drag" {
            self.damping.get()
        } else {
            self.strength.get()
        };
        [
            force_sphere(self.local_force.get(), self.position.get(), self.radius.get()),
            axis(axis_or_noise, strength as f32),
            force_configuration(
                self.target.get_ref().as_str(),
                self.gpu_kind(),
                self.local_force.get().then(|| {
                    [
                        self.weight_fade.get(),
                        self.inside_factor.get(),
                        self.outside_factor.get(),
                    ]
                }),
                [self.frequency.get() as f32, self.evolution.get() as f32],
            ),
        ]
    }

    #[cfg(particle_gpu)]
    fn gpu_kind(&self) -> u32 {
        match self.field.get_ref().as_str() {
            "Vortex" => 1,
            "Radial" => 2,
            "Orthoradial" => 3,
            "Axial" => 4,
            "Orthoaxial" => 5,
            "Perlin" => 6,
            "Curl" => 7,
            "Directional" => 8,
            "Drag" => 9,
            _ => 3,
        }
    }
}
