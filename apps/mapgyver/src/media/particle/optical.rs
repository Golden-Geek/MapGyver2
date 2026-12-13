//! Authored optical-flow objects. The analysis is shared by the render plan, not by authored nodes.
use super::{DEFAULT_COLOR, TARGETS, editable_object};
use crate::media::channel_node::texture_targets;
use golden_core::node;
use golden_core::node::Node;
use golden_core::parameter::{Color, Enum, NodeReference, ReferenceTargetKind, Vec2, Vec3};

#[cfg(particle_gpu)]
pub(in crate::media) mod analysis;

pub(super) const FORCE: &str = "mapgyver.particle.optical_force";
pub(super) const EMITTER: &str = "mapgyver.particle.optical_emitter";

#[cfg(particle_gpu)]
mod packing;
#[cfg(particle_gpu)]
pub(super) use packing::FORCE_KIND;

// Keep the same field names and Inspector behavior on both consumers.
macro_rules! optical_node {
    ($name:ident, $kind:literal, $label:literal, { $($positioning:tt)* }, { $($extra:tt)* }) => {
        #[node($kind, label = $label, user_permissions = editable_object(), can_be_disabled = true)]
        #[children(
            folder(flow, label = "Optical Flow", color = super::colors::MOTION, can_be_disabled = false) {
                texture: NodeReference = NodeReference::empty() (label = "Motion Texture",
                    description = "Media or Channel whose changing image drives the particles.",
                    reference_target_kind = ReferenceTargetKind::AnyNode, reference_allowed_node_types = texture_targets());
                mode: Enum = "2D" (label = "Mode", enum_options = crate::parameters::enum_options(&["2D", "3D"]), constraint_policy = "reject");
                depth_texture: NodeReference = NodeReference::empty() (label = "Depth Map",
                    description = "Optional normalized grayscale depth. Black is at the projection plane and white at full Depth Factor along local +Z.",
                    reference_target_kind = ReferenceTargetKind::AnyNode, reference_allowed_node_types = texture_targets());
                depth_factor: f64 = 1.0 (label = "Depth Factor", description = "World-space multiplier for depth and depth motion along local +Z in 3D mode.");
                sensitivity: f64 = 0.55 [0.0..1.0] (label = "Optical Flow Sensitivity",
                    description = "Higher sensitivity responds to smaller motion.", constraint_policy = "reject");
                motion_strength: f64 = 1.0 (label = "Motion Strength", description = "Scales the detected motion. Negative values reverse its direction.");
            }
            folder(positioning, label = "Positioning", color = super::colors::POSITIONING, can_be_disabled = false) {
                position: Vec3 = Vec3::new(0.0, 0.0, 0.0) (label = "Position", tags = vec!["mapgyver.spatial.translation".into()]);
                rotation: Vec3 = Vec3::new(0.0, 0.0, 0.0) (label = "Rotation", unit = "deg", tags = vec!["mapgyver.spatial.rotation".into()]);
                plane_size: Vec2 = Vec2::new(4.0, 2.25) (label = "Plane Size", description = "Full width and height in local XY.",
                    tags = vec!["mapgyver.spatial.plane".into()], constraint_policy = "reject", min = 0.000001);
                $($positioning)*
            }
            $($extra)*
        )]
        pub struct $name {}

        #[node($kind, from_struct)]
        impl Node for $name {}

        #[cfg(particle_gpu)]
        impl $name {
            fn source(&self) -> Option<(analysis::Inputs<golden_core::node::NodeUuid>, f32)> {
                let motion = self.texture.get_ref().uuid;
                let depth = self.depth_texture.get_ref().uuid;
                let is_3d = self.mode.get_ref().as_str() == "3D";
                (!motion.0.is_nil()).then(|| (
                    analysis::Inputs { motion, depth: (is_3d && !depth.0.is_nil()).then_some(depth) },
                    if is_3d { self.depth_factor.get() as f32 } else { 0.0 },
                ))
            }
        }
    };
}

optical_node!(ForceNode, "mapgyver.particle.optical_force", "Optical Flow Force", {
    local_force: bool = false (label = "Local Force", description = "Fade along the projection axis. Off applies the projected force at any depth.");
    falloff: f64 = 1.0 (label = "Falloff Distance", description = "Distance from the projection surface where a local force fades to zero.",
        constraint_policy = "reject", min = 0.000001);
}, {
    force_active: bool = false (label = "Force Active", read_only = true, transient_value = true, show_in_inspector_content = false, show_in_nested_inspector = false);
    folder(physics, label = "Physics", color = super::colors::PHYSICS, can_be_disabled = false) {
        target: Enum = "All" (label = "Target", enum_options = crate::parameters::enum_options(TARGETS), constraint_policy = "reject");
    }
});

optical_node!(EmitterNode, "mapgyver.particle.optical_emitter", "Optical Emitter", {}, {
    folder(emission, label = "Emission", color = super::colors::EMISSION, can_be_disabled = false) {
        active: bool = true (label = "Emitting", description = "Stop new births without removing live particles.");
        rate: f64 = 240.0 (label = "Rate", unit = "particles/s", description = "Maximum birth attempts per second. Only moving locations produce particles.",
            constraint_policy = "reject", min = 0.0, widget = "slider");
        group: Enum = "Group 1" (label = "Group", enum_options = crate::parameters::enum_options(&TARGETS[1..]), constraint_policy = "reject");
    }
    folder(physics, label = "Physics", color = super::colors::PHYSICS, can_be_disabled = false) {
        lifetime: f64 = 2.4 (label = "Lifetime", unit = "s", constraint_policy = "reject", min = 0.001);
    }
    folder(appearance, label = "Appearance", color = super::colors::APPEARANCE, can_be_disabled = false) {
        birth_color: Color = DEFAULT_COLOR [0.0..1.0] (label = "Birth Color", description = "Straight linear RGBA captured at birth.", constraint_policy = "reject");
    }
});
