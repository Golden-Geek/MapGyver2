//! Golden document nodes for the media-owned scene. GPU resources are not project data.
use crate::app::{AppEngine, AppNode};
use crate::parameters::folder_colors::{ORGANIZATION, particle as colors};
use golden_core::{
    edit::{Edit, NodeTree},
    engine::{NodeExecutionRule, ProjectNodeRecord},
    events::{EventFrame, EventKind},
    node,
    node::{
        DeclId, GRADIENT_STOP_NODE_TYPE, GradientInterpolation, GradientNode, GradientStopNode, Node,
        NodeCreationContext, NodeId, NodeUserPermissions, PARAMETER_ANIMATION_KEY_NODE_TYPE,
        PARAMETER_ANIMATION_RANGE_NODE_TYPE, ParameterValidationContext, UserContainerRules, UserCreatableItem,
        UserItemCreationContext,
        curve::{CurveEasing, CurveHandle, CurveKeyNode, CurveNode, CurveRangeConstraint},
    },
    parameter::{
        Color, Enum, File, NodeReference, ParamValue, RangeConstraint, ReferenceRoot, ReferenceTargetKind, Vec2, Vec3,
    },
    process_ctx::ProcessCtx,
};
use std::borrow::Cow;
use std::collections::HashSet;

pub(crate) mod behavior;
pub(super) mod camera;
mod force_slots;
pub(crate) mod forces;
#[cfg(particle_gpu)]
pub(super) mod gpu;
pub(crate) mod groups;
mod light_slots;
#[cfg(particle_gpu)]
pub(super) mod mesh;
pub(crate) mod optical;
pub(super) mod project;
pub(super) mod projection;
#[cfg(particle_gpu)]
pub(crate) mod solid;
mod trajectory;

const MAX_CAPACITY: i32 = 5_000_000;
#[cfg(particle_gpu)]
pub(crate) const MAX_POOL_BYTES: u64 = gpu::MAX_SCENE_STORAGE_BYTES;
pub(super) const FOLDER: &str = "mapgyver.particle.folder";
const PARTICLES: &str = "mapgyver.particle.particles";
pub(super) const EMITTER: &str = "mapgyver.particle.emitter";
const LIGHT: &str = "mapgyver.particle.light";
const MAX_ACTIVE_LIGHTS: usize = 32;
pub(super) const DIRECTIONAL: &str = "mapgyver.particle.directional_force";
pub(super) const VORTEX: &str = "mapgyver.particle.vortex";
const FOCUS_ELEMENT_TYPES: [&str; 6] = [
    EMITTER,
    DIRECTIONAL,
    VORTEX,
    forces::FIELD,
    optical::EMITTER,
    optical::FORCE,
];
const MAX_EMITTERS: usize = 8;
const MAX_ACTIVE_FORCES: usize = 32;
const DEFAULT_COLOR: Color = Color::new(0.25, 0.75, 1.0, 0.9);
const TARGETS: &[&str] = &[
    "All", "Group 1", "Group 2", "Group 3", "Group 4", "Group 5", "Group 6", "Group 7", "Group 8",
];

#[cfg(particle_gpu)]
pub(crate) fn raster_view(
    view: golden_video::TextureId,
    sources: &[golden_video::TextureId],
    parameters: golden_video::plan::RasterParameters,
    wrapping: bool,
    solid: Option<&solid::Mesh>,
    shadows: &[golden_video::TextureId],
    clock: (f64, f64),
    background: Option<golden_video::LinearColor>,
    volume_targets: Option<(golden_video::Extent2D, [golden_video::TextureId; 3])>,
    defocus_targets: Option<(golden_video::Extent2D, [golden_video::TextureId; 2])>,
    passes: &mut Vec<golden_video::plan::RenderPass>,
) -> golden_video::plan::RenderOperation {
    use golden_video::plan::{ProcedureRaster, ProcedureRasterMode, RenderOperation};
    let background = background.unwrap_or(golden_video::LinearColor::TRANSPARENT);
    let draw = if let Some(mesh) = solid {
        mesh.draw(
            view,
            sources,
            parameters,
            wrapping,
            shadows,
            clock,
            background,
            volume_targets,
            defocus_targets,
            passes,
        )
    } else {
        // A closed panorama joins the two quads with a degenerate strip.
        ProcedureRaster::with_mode(
            sources,
            parameters,
            if wrapping { 10 } else { 4 },
            [None; golden_video::procedure::MAX_PROCEDURE_TEXTURES],
            ProcedureRasterMode::BlendedStrip,
        )
        .expect("bounded sprite draw")
        .with_purpose(golden_video::plan::RasterPurpose::Sprites)
        .with_clear(background)
    };
    RenderOperation::ProcedureRaster(draw)
}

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

const NORMALIZED_CURVE_RANGE: CurveRangeConstraint = CurveRangeConstraint::DEFAULT;

fn normalized_curve(label: &str) -> CurveNode {
    let mut curve = CurveNode::new_with_label(label)
        .with_user_editable_range(false)
        .with_range_constraint(Some(NORMALIZED_CURVE_RANGE));
    curve.node_data_mut().meta.user_permissions = NodeUserPermissions::none();
    curve
}

fn restore_normalized_curve_range(curve: &mut CurveNode, ctx: &mut ProcessCtx) {
    // Project reconstruction can use Golden's generic, editable curve constructor.
    curve.set_user_editable_range(false);
    curve.set_range_constraint(Some(NORMALIZED_CURVE_RANGE));
    let Some(tree) = ctx.tree_snapshot() else { return };
    let mut edits = Vec::new();
    let range = NORMALIZED_CURVE_RANGE;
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
                CurveKeyNode::new_with_values_and_range_and_easing(
                    position,
                    value,
                    Some(NORMALIZED_CURVE_RANGE),
                    easing,
                )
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

#[node("mapgyver.particle.scene", label = "Particle Scene", color = colors::SIMULATION, collapsed = true, user_permissions = NodeUserPermissions::none())]
#[children(
    node particles: ParticlesNode = ParticlesNode::new() (label = "Particles", can_be_disabled = false);
    node camera: CameraNode = CameraNode::new() (label = "Output Camera", can_be_disabled = false);
)]
pub struct SceneNode {
    #[state(default = false)]
    z_forward: bool,
    #[state(default = groups::animation::Animation::default())]
    pattern_animation: groups::animation::Animation,
    #[state(default = HashSet::new())]
    force_slot_parameters: HashSet<NodeId>,
    #[state(default = HashSet::new())]
    light_slot_parameters: HashSet<NodeId>,
}

#[node("mapgyver.particle.scene", from_struct)]
impl Node for SceneNode {
    fn on_node_ready(&mut self, ctx: &mut ProcessCtx, creation: NodeCreationContext) {
        ctx.add_event_listener_subtree(self.id(), self.id(), u32::MAX);
        self.z_forward = true;
        self.sync_pattern_animation(ctx, None);
        self.sync_force_slots(ctx);
        self.sync_light_slots(ctx);
        // Only fresh scenes get the preset. Loading, duplicating, and history restore authored items.
        if !creation.has_loaded_data()
            && let Some(particles) = self.particles.current_id()
        {
            seed_particle_effects(ctx, particles);
        }
    }

    fn inbox_requires_tree_snapshot(&self, events: &EventFrame) -> bool {
        self.pattern_animation.changed(events) || self.force_slots_changed(events) || self.light_slots_changed(events)
    }

    fn on_inbox(&mut self, ctx: &mut ProcessCtx) {
        self.dispatch_inbox(ctx);
        let pattern_changed = self.pattern_animation.changed(&ctx.events);
        if pattern_changed {
            self.sync_pattern_animation(ctx, Some(&ctx.events));
        }
        if pattern_changed || self.force_slots_changed(&ctx.events) {
            self.sync_force_slots(ctx);
        }
        if pattern_changed || self.light_slots_changed(&ctx.events) {
            self.sync_light_slots(ctx);
        }
    }

    fn on_effective_enabled_changed(&mut self, ctx: &mut ProcessCtx, _: bool) {
        self.sync_pattern_animation(ctx, None);
        self.sync_force_slots(ctx);
        self.sync_light_slots(ctx);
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
    folder(appearance, label = "Appearance", color = colors::APPEARANCE, can_be_disabled = false) {
        render_mode: Enum = "Sprite" (label = "Render Mode", enum_options = crate::parameters::enum_options(&["Sprite", "Solid Mesh"]), constraint_policy = "reject");
        appearance: Enum = "Soft Disc" (label = "Appearance", enum_options = crate::parameters::enum_options(&["Soft Disc", "Disc", "Square"]), constraint_policy = "reject");
        blend_mode: Enum = "Additive" (label = "Blend Mode", description = "Additive sums light. Alpha blends particles over one another. Soft Additive adds less light as the overlap brightens.", enum_options = crate::parameters::enum_options(&["Additive", "Alpha", "Soft Additive"]), constraint_policy = "reject");
        color_boost: f64 = 1.0 (label = "Color Boost", unit = "?", description = "Multiply the final linear RGB after particle color and gradients. Does not change alpha.");
        point_size: f64 = 10.0 (label = "Particle Size", unit = "px", description = "Diameter at the default camera framing. In perspective, farther particles appear smaller.", constraint_policy = "reject", min = 0.0);
        orient_particle: Enum = "Face Camera" (label = "Orient Particle", enum_options = crate::parameters::enum_options(&["Face Camera", "Along Velocity"]), constraint_policy = "reject");
        particle_stretch: f64 = 1.0 (label = "Particle Stretch", unit = "×", description = "Length multiplier along projected velocity. At 1, particles keep their original proportions.", constraint_policy = "reject", min = 1.0, widget = "slider");
        color_override: Color = DEFAULT_COLOR [0.0..1.0] (label = "Particle Color", description = "When enabled, replaces the birth color of every live particle immediately.", enabled = false, can_be_disabled = true, constraint_policy = "reject");
        soft_edge: f64 = 0.5 [0.0..1.0] (label = "Soft Edge", description = "Override the appearance preset's edge. 0 is hard, and 1 feathers all the way to the center.", enabled = false, can_be_disabled = true, constraint_policy = "reject");
        fade: f64 = 0.4 [0.0..1.0] (label = "End-of-life Fade", description = "Fraction of particle lifetime spent fading out.", constraint_policy = "reject");
        node size_over_life: CurveNode = (normalized_curve("Scale Over Life")) (label = "Scale Over Life", description = "X is normalized age (0 at birth, 1 at death). Y scales particle size from 0 to 1.", enabled = false, can_be_disabled = true);
        node color_over_life: GradientNode = (color_gradient()) (label = "Color Over Life", description = "Multiplies particle RGBA by normalized age, from birth to death.", enabled = false, can_be_disabled = true);
        node color_over_speed: GradientNode = (color_gradient()) (label = "Color Over Speed", description = "Multiplies particle RGBA by current speed, from zero to Gradient Max Speed.", enabled = false, can_be_disabled = true);
        gradient_max_speed: f64 = 5.0 (label = "Gradient Max Speed", unit = "units/s", description = "Speed at the end of Color Over Speed. Higher speeds use the last color.", constraint_policy = "reject", min = 0.001);
    }
    folder(solid_mesh, label = "Solid Mesh", color = colors::APPEARANCE, can_be_disabled = false) {
        mesh_shape: Enum = "Sphere" (label = "Mesh Shape", description = "Sphere and Cube use exact surfaces. Choose a faceted shape for a low-poly silhouette.", enum_options = crate::parameters::enum_options(&["Sphere", "Faceted Sphere", "Cube", "Faceted Cube"]), constraint_policy = "reject");
        sphere_lod: i32 = 2 [1..4] (label = "Sphere LOD", description = "Subdivisions per octahedron edge for Faceted Sphere.", constraint_policy = "reject");
        cube_roundness: f64 = 0.2 [0.0..1.0] (label = "Cube Roundness", description = "Bevel radius as a fraction of half the cube width. Disable for a sharp cube.", enabled = false, can_be_disabled = true, constraint_policy = "reject");
        mesh_rotation: Vec3 = Vec3::new(22.0, 30.0, 0.0) (label = "Rotation", unit = "deg", description = "World rotation of the particle mesh.");
        cast_shadows: bool = false (label = "Cast Shadows", description = "Let solid particles cast shadows from active lights in Outliner order.");
        shadow_limit: i32 = 2 [1..4] (label = "Shadowed Lights", description = "Maximum number of lights that cast shadows. Each Light Group member uses one slot. Other lights still illuminate the scene.", constraint_policy = "reject");
        shadow_resolution: Enum = "1024" (label = "Shadow Resolution", description = "Pixels per shadow map edge. Omni lights need six faces.", enum_options = crate::parameters::enum_options(&["512", "1024", "2048"]), constraint_policy = "reject");
        shadow_filter: Enum = "Soft" (label = "Shadow Filter", description = "Basic uses one depth comparison. Soft uses a fixed radius. Contact Hardening widens the penumbra as the receiver moves away from the caster.", enum_options = crate::parameters::enum_options(&["Basic", "Soft", "Contact Hardening"]), constraint_policy = "reject");
        shadow_softness: f64 = 1.0 [0.0..4.0] (label = "Shadow Softness", description = "Filter width in shadow texels. Contact Hardening uses it as the maximum width. Zero uses a single comparison.", widget = "slider", step = 0.05, constraint_policy = "reject");
    }
    folder(material, label = "Material", color = colors::APPEARANCE, can_be_disabled = false) {
        material_color: Color = Color::new(1.0, 1.0, 1.0, 1.0) [0.0..1.0] (label = "Base Color", description = "Multiplies the live particle color.", constraint_policy = "reject");
        roughness: f64 = 0.32 [0.04..1.0] (label = "Roughness", description = "Lower values produce tighter reflections.", constraint_policy = "reject");
        metallic: f64 = 0.18 [0.0..1.0] (label = "Metallic", constraint_policy = "reject");
        ambient: f64 = 0.24 [0.0..1.0] (label = "Ambient Light", description = "Strength of the ambient studio reflection and fill.", constraint_policy = "reject");
        emissive: f64 = 0.0 [0.0..8.0] (label = "Emissive Strength", constraint_policy = "reject");
    }
    folder(volumetric_light, label = "Volumetric Light", color = colors::APPEARANCE, description = "Scatter light through haze and let shadows cut through the beams.", enabled = false, can_be_disabled = true) {
        haze_density: f64 = 0.1 [0.0..2.0] (label = "Density", description = "Haze density at and below the base height.", widget = "slider", step = 0.01, constraint_policy = "reject");
        particle_contribution: f64 = 0.0 [0.0..1.0] (label = "Particle Contribution", description = "Strength of the haze from live particles. Their opacity and size shape the cloud. Zero skips the density draw.", widget = "slider", step = 0.01, constraint_policy = "reject");
        cloud_radius: f64 = 1.0 [0.01..64.0] (label = "Cloud Radius", description = "Multiply each particle's radius when adding it to the cloud.", constraint_policy = "reject");
        volume_only: bool = false (label = "Volume Only", description = "Hide solid surfaces and their shadow maps. Keep the particles as sources of density.");
        haze_color: Color = Color::new(1.0, 1.0, 1.0, 1.0) [0.0..1.0] (label = "Scattering Color", description = "Tint the scattered light. Alpha scales its brightness.", constraint_policy = "reject");
        haze_scattering: f64 = 1.0 [0.0..1.0] (label = "Scattering", description = "How much Spot and Omni light the haze redirects.", widget = "slider", step = 0.01, constraint_policy = "reject");
        haze_absorption: f64 = 0.08 [0.0..10.0] (label = "Absorption", description = "How much light disappears in the haze.", constraint_policy = "reject");
        haze_anisotropy: f64 = 0.25 [0.0..0.8] (label = "Forward Scattering", description = "Zero scatters light evenly. Higher values brighten shafts when a light points toward the camera.", widget = "slider", step = 0.01, constraint_policy = "reject");
        haze_height: f64 = 0.0 [-10000.0..10000.0] (label = "Base Height", unit = "units", description = "World Y where haze starts to thin when Height Falloff is above zero.", constraint_policy = "reject");
        haze_falloff: f64 = 0.0 [0.0..20.0] (label = "Height Falloff", description = "Density halvings per unit above the base height. Zero keeps haze uniform.", constraint_policy = "reject");
        limit_haze_distance: bool = false (label = "Limit Distance", description = "Set a cutoff for haze along the camera ray. When off, haze covers the active Spot and Omni light ranges.");
        haze_distance: f64 = 12.0 [0.1..10000.0] (label = "Distance", unit = "units", description = "Sets the end of the haze along the camera ray when Limit Distance is on.", constraint_policy = "reject");
        haze_distance_fade: f64 = 2.0 [0.0..10000.0] (label = "Distance Fade", unit = "units", description = "Fade haze out over this span before the distance limit. Zero gives a hard cutoff.", constraint_policy = "reject");
        volume_tile: Enum = "8" (label = "Tile Size", unit = "px", description = "Smaller tiles resolve narrower shafts.", enum_options = crate::parameters::enum_options(&["12", "8", "4"]), constraint_policy = "reject");
        volume_slices: Enum = "64" (label = "Depth Slices", enum_options = crate::parameters::enum_options(&["32", "64", "96"]), constraint_policy = "reject");
    }
    folder(simulation, label = "Simulation", color = colors::SIMULATION, can_be_disabled = false) {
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
            self.size_over_life.with_mut(ctx, restore_normalized_curve_range);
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

#[node("mapgyver.particle.folder", label = "Folder", color = ORGANIZATION, user_permissions = editable_object(), can_be_disabled = true)]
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
        LIGHT,
        groups::LIGHT_GROUP,
        DIRECTIONAL,
        VORTEX,
        optical::FORCE,
        optical::EMITTER,
        forces::FIELD,
        "Radial",
        "Orthoradial",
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
        UserCreatableItem::new(EMITTER, EMITTER, "Emitter").with_menu_path(["Emitters"]),
        UserCreatableItem::new(optical::EMITTER, optical::EMITTER, "Optical Emitter").with_menu_path(["Emitters"]),
        UserCreatableItem::new(groups::EMITTER_GROUP, groups::EMITTER_GROUP, "Emitter Group")
            .with_menu_path(["Emitters"]),
        UserCreatableItem::new(LIGHT, LIGHT, "Light").with_menu_path(["Lights"]),
        UserCreatableItem::new(groups::LIGHT_GROUP, groups::LIGHT_GROUP, "Light Group").with_menu_path(["Lights"]),
        UserCreatableItem::new(DIRECTIONAL, DIRECTIONAL, "Directional Force").with_menu_path(["Forces"]),
        UserCreatableItem::new(VORTEX, VORTEX, "Vortex").with_menu_path(["Forces"]),
        UserCreatableItem::new(optical::FORCE, optical::FORCE, "Optical Flow Force").with_menu_path(["Forces"]),
        UserCreatableItem::new(groups::FORCE_GROUP, groups::FORCE_GROUP, "Force Group").with_menu_path(["Forces"]),
        UserCreatableItem::new(behavior::DEFINITION, behavior::DEFINITION, "GLSL Behavior Definition"),
    ];
    items.extend(forces::catalog().map(|item| item.with_menu_path(["Forces"])));
    items
}

fn create_object(node_type: &str) -> Option<Box<dyn Node>> {
    match node_type {
        FOLDER => Some(Box::new(FolderNode::new())),
        EMITTER => Some(Box::new(EmitterNode::new())),
        LIGHT => Some(Box::new(LightNode::new())),
        groups::LIGHT_GROUP => Some(Box::new(groups::LightGroupNode::new())),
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
    match node_type {
        groups::FORCE_GROUP => Some(NodeTree::new(groups::ForceGroupNode::local_by_default())),
        behavior::DEFINITION => Some(NodeTree::new(behavior::DefinitionNode::with_starter())),
        _ => create_object(node_type).map(NodeTree::boxed),
    }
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
    fn force_slots_changed(&self, events: &EventFrame) -> bool {
        events.iter().any(|event| match event.kind {
            EventKind::ChildReordered { .. } => true,
            EventKind::ParamChanged { param, .. } => self.force_slot_parameters.contains(&param),
            _ => false,
        })
    }

    fn sync_force_slots(&mut self, ctx: &mut ProcessCtx) {
        use force_slots::Activity;
        let Some(tree) = ctx.tree_snapshot_arc() else { return };
        let scene = self.id();
        let warning_id = Some("particle-force-slots");
        self.force_slot_parameters.clear();
        let slots = force_slots::select(
            &tree,
            scene,
            |id| {
                self.force_slot_parameters.insert(id);
            },
            |id, activity| {
                let active = activity == Activity::Active;
                if let Some(status) = tree
                    .find_child_by_decl_id(id, "force_active")
                    .and_then(|id| tree.node(id))
                    && status.param_value != Some(ParamValue::Bool(active))
                {
                    ctx.set_param_feedback_from(scene, status.id, active.then_some(ParamValue::Bool(true)));
                }
                let warned = tree.node(id).is_some_and(|node| {
                    node.presentation
                        .warnings
                        .iter()
                        .any(|warning| Some(warning.id.as_str()) == warning_id)
                });
                if activity == Activity::Bypassed && !warned {
                    ctx.set_node_warning_with(
                        id,
                        warning_id,
                        "This force is bypassed because there are too few simulation slots available.",
                        Some("Free slots by disabling forces, setting their effect to zero, or reducing a Force Group's member count."),
                    );
                } else if activity != Activity::Bypassed && warned {
                    ctx.clear_node_warning(id, warning_id);
                }
            },
        );
        let was_overflowing = self
            .node_data()
            .meta
            .presentation
            .warnings
            .iter()
            .any(|warning| Some(warning.id.as_str()) == warning_id);
        if slots.overflow && !was_overflowing {
            self.set_warning_with(
                ctx,
                warning_id,
                &format!("Some forces are bypassed. The simulation has {MAX_ACTIVE_FORCES} force slots."),
                Some("Free slots by disabling forces, setting their effect to zero, or reducing a Force Group's member count."),
            );
        } else if !slots.overflow && was_overflowing {
            self.clear_warning(ctx, warning_id);
        }
    }

    fn light_slots_changed(&self, events: &EventFrame) -> bool {
        events.iter().any(|event| match event.kind {
            EventKind::ChildReordered { .. } => true,
            EventKind::ParamChanged { param, .. } => self.light_slot_parameters.contains(&param),
            _ => false,
        })
    }

    fn sync_light_slots(&mut self, ctx: &mut ProcessCtx) {
        use force_slots::Activity;
        let Some(tree) = ctx.tree_snapshot_arc() else { return };
        let scene = self.id();
        let warning_id = Some("particle-light-slots");
        self.light_slot_parameters.clear();
        let slots = light_slots::select(
            &tree,
            scene,
            |id| {
                self.light_slot_parameters.insert(id);
            },
            |id, activity| {
                let active = activity == Activity::Active;
                if let Some(status) = tree
                    .find_child_by_decl_id(id, "light_active")
                    .and_then(|id| tree.node(id))
                    && status.param_value != Some(ParamValue::Bool(active))
                {
                    ctx.set_param_feedback_from(scene, status.id, active.then_some(ParamValue::Bool(true)));
                }
                let warned = tree.node(id).is_some_and(|node| {
                    node.presentation
                        .warnings
                        .iter()
                        .any(|warning| Some(warning.id.as_str()) == warning_id)
                });
                if activity == Activity::Bypassed && !warned {
                    ctx.set_node_warning_with(
                        id,
                        warning_id,
                        "This light is bypassed because the scene has too few light slots available.",
                        None,
                    );
                } else if activity != Activity::Bypassed && warned {
                    ctx.clear_node_warning(id, warning_id);
                }
            },
        );
        let warned = self
            .node_data()
            .meta
            .presentation
            .warnings
            .iter()
            .any(|warning| Some(warning.id.as_str()) == warning_id);
        if slots.overflow && !warned {
            self.set_warning_with(
                ctx,
                warning_id,
                &format!("Some lights are bypassed. The scene has {MAX_ACTIVE_LIGHTS} light slots."),
                None,
            );
        } else if !slots.overflow && warned {
            self.clear_warning(ctx, warning_id);
        }
        let warning_id = Some("particle-shadow-slots");
        let warned = self
            .node_data()
            .meta
            .presentation
            .warnings
            .iter()
            .any(|warning| Some(warning.id.as_str()) == warning_id);
        if slots.shadow_overflow && !warned {
            self.set_warning_with(
                ctx, warning_id,
                "Some lights illuminate the scene without shadows because the shadow limit or atlas is full.",
                Some("Reduce Shadow Resolution, raise Shadowed Lights, or turn off Cast Shadows on a lower-priority light. Each Omni light needs six faces."),
            );
        } else if !slots.shadow_overflow && warned {
            self.clear_warning(ctx, warning_id);
        }
    }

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

/// Admission limits for authored emitters and GLSL behaviors.
#[derive(Default)]
pub(super) struct ObjectCounts {
    emitters: usize,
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
            DIRECTIONAL
                | VORTEX
                | optical::FORCE
                | forces::FIELD
                | groups::FORCE_GROUP
                | groups::PATTERN_LAYER
                | LIGHT
                | groups::LIGHT_GROUP
        ) {
            return Ok(());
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
            | LIGHT
            | groups::LIGHT_GROUP
            | DIRECTIONAL
            | VORTEX
            | optical::FORCE
            | optical::EMITTER
            | forces::FIELD
            | groups::EMITTER_GROUP
            | groups::FORCE_GROUP
            | groups::PATTERN_LAYER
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

#[node("mapgyver.particle.light", label = "Light", color = colors::APPEARANCE, user_permissions = editable_object(), can_be_disabled = true)]
#[children(
    light_active: bool = false (label = "Light Active", read_only = true, transient_value = true, show_in_inspector_content = false, show_in_nested_inspector = false);
    shape: Enum = "Directional" (label = "Shape", enum_options = crate::parameters::enum_options(&["Omni", "Spot", "Directional"]), constraint_policy = "reject");
    color: Color = Color::new(1.0, 0.95, 0.86, 1.0) [0.0..1.0] (label = "Color", constraint_policy = "reject");
    intensity: f64 = 2.0 [0.0..64.0] (label = "Intensity", constraint_policy = "reject");
    position: Vec3 = Vec3::new(-2.0, 3.0, -4.0) (label = "Position", description = "For a directional light, Position centers its shadow volume.", tags = vec!["mapgyver.spatial.translation".into()]);
    rotation: Vec3 = Vec3::new(-35.0, -25.0, 0.0) (label = "Rotation", unit = "deg", description = "Local +Z points along the light beam.", tags = vec!["mapgyver.spatial.rotation".into()], dependency = |node: &Self| node.shape.get_ref().as_str() != "Omni");
    range: f64 = 12.0 [0.1..10000.0] (label = "Range", unit = "units", description = "Falloff distance for Omni and Spot. Full shadow volume width for Directional.", constraint_policy = "reject");
    cone_angle: f64 = 55.0 [1.0..170.0] (label = "Cone Angle", unit = "deg", description = "Full outer angle of the spot beam.", constraint_policy = "reject", dependency = |node: &Self| node.shape.get_ref().as_str() == "Spot");
    volumetric_intensity: f64 = 1.0 [0.0..16.0] (label = "Volumetric Intensity", description = "Scale the light scattered by haze independently of the surface lighting.", constraint_policy = "reject", dependency = |node: &Self| node.shape.get_ref().as_str() != "Directional");
    volumetric_softness: f64 = 1.0 [0.0..4.0] (label = "Volumetric Softness", description = "Filter the beam's shadows in shadow texels.", constraint_policy = "reject", dependency = |node: &Self| node.shape.get_ref().as_str() != "Directional");
    cast_shadows: bool = true (label = "Cast Shadows");
    folder(lens_flare, label = "Lens Flare", color = colors::APPEARANCE, enabled = false, can_be_disabled = true, description = "Draw a camera flare in Solid Mesh mode. The scene renders the first eight active flares in Outliner order.") {
        streak_strength: f64 = 0.65 [0.0..6.0] (label = "Streak Strength", widget = "slider", constraint_policy = "reject");
        streak_length: f64 = 0.45 [0.02..2.0] (label = "Streak Length", description = "Length relative to the image height.", widget = "slider", constraint_policy = "reject");
        streak_width: f64 = 0.012 [0.002..0.1] (label = "Streak Width", description = "Width relative to the image height.", widget = "slider", constraint_policy = "reject");
        streak_angle: f64 = 0.0 [-180.0..180.0] (label = "Streak Angle", unit = "deg", description = "Rotate the streak clockwise in the camera image.", constraint_policy = "reject");
        streak_spread: f64 = 0.0 [0.0..0.1] (label = "Streak Color Spread", description = "Separate the red and blue streaks on either side of the light.", widget = "slider", constraint_policy = "reject");
        streak_color: Color = Color::new(0.35, 0.65, 1.0, 1.0) [0.0..1.0] (label = "Streak Color", constraint_policy = "reject");
        ghost_strength: f64 = 0.45 [0.0..6.0] (label = "Ghost Strength", widget = "slider", constraint_policy = "reject");
        ghost_count: i32 = 3 [0..6] (label = "Ghost Count", constraint_policy = "reject");
        ghost_size: f64 = 0.05 [0.005..0.3] (label = "Ghost Size", description = "Radius relative to the image height.", widget = "slider", constraint_policy = "reject");
        ghost_spacing: f64 = 0.55 [0.05..2.0] (label = "Ghost Spacing", description = "Set the spacing along the line from the light through the image center.", widget = "slider", constraint_policy = "reject");
        ghost_color: Color = Color::new(0.8, 0.55, 1.0, 1.0) [0.0..1.0] (label = "Ghost Color", constraint_policy = "reject");
        streak_glitch: f64 = 0.0 [0.0..1.0] (label = "Streak Glitch", description = "Add timed offsets and breaks to the streak.", widget = "slider", constraint_policy = "reject");
        streak_glitch_rate: f64 = 8.0 [0.0..30.0] (label = "Glitch Rate", unit = "Hz", description = "Changes per second of show time. Zero holds one pattern.", widget = "slider", constraint_policy = "reject");
    }
)]
pub struct LightNode {}

#[node("mapgyver.particle.light", from_struct)]
impl Node for LightNode {}

impl LightNode {
    fn shared() -> Self {
        let mut light = Self::new();
        light.node_data_mut().meta.user_permissions = NodeUserPermissions::none();
        light
    }
}

#[node("mapgyver.particle.emitter", label = "Emitter", user_permissions = editable_object())]
#[children(
    folder(emission, label = "Emission", color = colors::EMISSION, can_be_disabled = false) {
        active: bool = true (label = "Emitting", description = "Stop new births without removing live particles.");
        rate: f64 = 240.0 (label = "Rate", unit = "particles/s", constraint_policy = "reject", min = 0.0, widget = "slider");
        group: Enum = "Group 1" (label = "Group", enum_options = crate::parameters::enum_options(&TARGETS[1..]), constraint_policy = "reject");
    }
    folder(positioning, label = "Positioning", color = colors::POSITIONING, can_be_disabled = false) {
        shape: Enum = "Point" (label = "Shape", enum_options = crate::parameters::enum_options(&["Point", "Directional", "Box", "Omni", "Plane", "Torus", "Mesh"]), description = "Plane and Torus emit on local XY-oriented surfaces. Mesh emits from procedural or imported geometry. Omni emits from Position in every direction.", constraint_policy = "reject");
        position: Vec3 = Vec3::new(0.0, -0.75, 0.0) (label = "Position", tags = vec!["mapgyver.spatial.translation".into()]);
        rotation: Vec3 = Vec3::new(90.0, 0.0, 0.0) (label = "Rotation", unit = "deg", description = "Local +Z is forward. For a shared Point emitter, this is the offset when the group follows a path.", dependency = |node: &Self| match node.shape.get_ref().as_str() { "Point" => node.node_data().meta.decl_id.0 == "template", "Omni" => false, _ => true }, tags = vec!["mapgyver.spatial.rotation".into()]);
        extent: Vec3 = Vec3::new(1.0, 1.0, 1.0) (label = "Box Extent", description = "Full lengths along local axes.", dependency = |node: &Self| node.shape.get_ref().as_str() == "Box", tags = vec!["mapgyver.spatial.extent".into()], constraint_policy = "reject", min = 0.0);
        plane_size: Vec2 = Vec2::new(2.0, 2.0) (label = "Plane Size", description = "Full width and height in local XY.", tags = vec!["mapgyver.spatial.plane".into()], constraint_policy = "reject", min = 0.0);
        media_mask: NodeReference = NodeReference::empty() (label = "Media Mask",
            description = "Optional live Media or Channel. The selected component sets the probability of a birth at each point.",
            reference_target_kind = ReferenceTargetKind::AnyNode, reference_allowed_node_types = super::channel_node::texture_targets());
        mask_source: Enum = "Brightness" (label = "Mask Source", enum_options = crate::parameters::enum_options(&["Brightness", "Alpha", "Saturation", "Red", "Green", "Blue"]), constraint_policy = "reject");
        mesh_type: Enum = "Torus" (label = "Mesh Type", enum_options = crate::parameters::enum_options(&["Torus", "Pyramid", "Cone", "Egg", "Teapot", "Custom"]), constraint_policy = "reject");
        mesh_file: File = File::default() (label = "Mesh File", description = "Project-relative or absolute path to the model.", file_allowed_extensions = vec!["fbx".into(), "obj".into(), "stl".into(), "glb".into(), "gltf".into()]);
        mesh_emission: Enum = "Surface" (label = "Emit From", enum_options = crate::parameters::enum_options(&["Vertices", "Edges", "Surface", "Volume"]),
            description = "Sample vertices, edges by length, faces by area, or the inside of a closed mesh.", constraint_policy = "reject");
        mesh_scale: f64 = 1.0 (label = "Mesh Scale", min = 0.0, tags = vec!["mapgyver.spatial.meshScale".into()], constraint_policy = "reject");
        mesh_segments: i32 = 32 [8..128] (label = "Mesh Segments", description = "Resolution of curved procedural geometry.", constraint_policy = "reject");
        mesh_height: f64 = 1.0 (label = "Mesh Height Ratio", description = "Height relative to the default shape.", min = 0.000001, constraint_policy = "reject");
        torus_inner_radius: f64 = 0.75 (label = "Inner Radius", description = "Radius of the hole at the middle of the torus.", tags = vec!["mapgyver.spatial.torusInner".into()], constraint_policy = "reject", min = 0.0);
        torus_tube_radius: f64 = 0.25 (label = "Tube Radius", description = "Radius of the circular cross-section of the torus.", tags = vec!["mapgyver.spatial.torusTube".into()], constraint_policy = "reject", min = 0.0);
    }
    folder(physics, label = "Physics", color = colors::PHYSICS, can_be_disabled = false) {
        lifetime: f64 = 2.4 (label = "Lifetime", unit = "s", constraint_policy = "reject", min = 0.001);
        speed: f64 = 1.65 (label = "Speed", description = "Initial speed in world units per second.", constraint_policy = "reject", min = 0.0);
        spread: f64 = 32.0 [0.0..180.0] (label = "Spread", unit = "deg", dependency = |node: &Self| node.shape.get_ref().as_str() != "Omni", constraint_policy = "reject");
    }
    folder(appearance, label = "Appearance", color = colors::APPEARANCE, can_be_disabled = false) {
        birth_color: Color = DEFAULT_COLOR [0.0..1.0] (label = "Birth Color", description = "Straight linear RGBA captured when each particle is born. Edits affect only future births.", constraint_policy = "reject");
    }
)]
pub struct EmitterNode {}

#[node("mapgyver.particle.emitter", from_struct)]
impl Node for EmitterNode {
    fn engine_validate_project_candidate(&self) -> Result<(), String> {
        super::assets::parse_file(self.mesh_file.get_ref().as_str()).map(|_| ())
    }

    fn validate_parameter_change(&self, change: &ParameterValidationContext<'_>) -> Result<(), String> {
        if change.parameter == self.mesh_file.id()
            && let ParamValue::File(path) = change.value
        {
            super::assets::parse_file(path)?;
        }
        Ok(())
    }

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
    force_active: bool = false (label = "Force Active", read_only = true, transient_value = true, show_in_inspector_content = false, show_in_nested_inspector = false);
    folder(positioning, label = "Positioning", color = colors::POSITIONING, can_be_disabled = false) {
        local_force: bool = false (label = "Local Force", description = "Use a movable sphere to weight the force. Off applies full strength without a local position or radius.");
        position: Vec3 = Vec3::new(0.0, 0.0, 0.0) (label = "Center", tags = vec!["mapgyver.spatial.translation".into()]);
        rotation: Vec3 = Vec3::new(0.0, 0.0, 0.0) (label = "Rotation", unit = "deg", description = "Local +Z is the direction of positive acceleration.", tags = vec!["mapgyver.spatial.rotation".into()]);
        radius: f64 = 4.0 (label = "Radius", description = "Radius of the sphere that separates inside from outside. At zero, only Outside Factor applies.", tags = vec!["mapgyver.spatial.radius".into()], constraint_policy = "reject", min = 0.0);
        weight_fade: f64 = 100.0 [0.0..100.0] (label = "Weight Fade", unit = "%", description = "Blends flat weights with the distance fade.", constraint_policy = "reject");
        node fade_curve: CurveNode = (normalized_curve("Force Fade Curve")) (label = "Force Fade Curve", description = "Overrides the smooth distance fade. X is 0 at the center and at twice the radius, and 1 at the sphere surface. Y is the fraction of weight removed at 100% Weight Fade.", enabled = false, can_be_disabled = true);
        inside_factor: f64 = 1.0 [0.0..1.0] (label = "Inside Factor", description = "Strength multiplier inside the sphere.", constraint_policy = "reject");
        outside_factor: f64 = 0.0 [0.0..1.0] (label = "Outside Factor", description = "Strength multiplier outside the sphere.", constraint_policy = "reject");
    }
    folder(physics, label = "Physics", color = colors::PHYSICS, can_be_disabled = false) {
        strength: f64 = 1.0 (label = "Strength", unit = "units/s²");
        target: Enum = "All" (label = "Target", enum_options = crate::parameters::enum_options(TARGETS), constraint_policy = "reject");
    }
)]
pub struct DirectionalForceNode {}

#[node("mapgyver.particle.directional_force", from_struct)]
impl Node for DirectionalForceNode {
    fn on_node_ready(&mut self, ctx: &mut ProcessCtx, creation: NodeCreationContext) {
        if creation.has_loaded_data() && creation != NodeCreationContext::HistoryRestore {
            self.fade_curve.with_mut(ctx, restore_normalized_curve_range);
        }
    }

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
    force_active: bool = false (label = "Force Active", read_only = true, transient_value = true, show_in_inspector_content = false, show_in_nested_inspector = false);
    folder(positioning, label = "Positioning", color = colors::POSITIONING, can_be_disabled = false) {
        local_force: bool = false (label = "Local Force", description = "Use a movable sphere to weight the force. Off applies full strength without a local position or radius.");
        position: Vec3 = Vec3::new(0.0, 0.0, 0.0) (label = "Center", tags = vec!["mapgyver.spatial.translation".into()]);
        rotation: Vec3 = Vec3::new(0.0, 0.0, 0.0) (label = "Rotation", unit = "deg", description = "Local +Z is the axis of rotation.", tags = vec!["mapgyver.spatial.rotation".into()]);
        radius: f64 = 4.0 (label = "Radius", description = "Radius of the sphere that separates inside from outside. At zero, only Outside Factor applies.", tags = vec!["mapgyver.spatial.radius".into()], constraint_policy = "reject", min = 0.0);
        weight_fade: f64 = 100.0 [0.0..100.0] (label = "Weight Fade", unit = "%", description = "Blends flat weights with the distance fade.", constraint_policy = "reject");
        node fade_curve: CurveNode = (normalized_curve("Force Fade Curve")) (label = "Force Fade Curve", description = "Overrides the smooth distance fade. X is 0 at the center and at twice the radius, and 1 at the sphere surface. Y is the fraction of weight removed at 100% Weight Fade.", enabled = false, can_be_disabled = true);
        inside_factor: f64 = 1.0 [0.0..1.0] (label = "Inside Factor", description = "Strength multiplier inside the sphere.", constraint_policy = "reject");
        outside_factor: f64 = 0.0 [0.0..1.0] (label = "Outside Factor", description = "Strength multiplier outside the sphere.", constraint_policy = "reject");
    }
    folder(physics, label = "Physics", color = colors::PHYSICS, can_be_disabled = false) {
        strength: f64 = 3.0 (label = "Strength", unit = "units/s²");
        inward_pull: f64 = 50.0 [0.0..100.0] (label = "Inward Pull", unit = "%", description = "Acceleration toward the axis as a percentage of the spin acceleration. Negative Strength reverses the spin and keeps the pull inward.", constraint_policy = "reject");
        target: Enum = "All" (label = "Target", enum_options = crate::parameters::enum_options(TARGETS), constraint_policy = "reject");
    }
)]
pub struct VortexNode {}

#[node("mapgyver.particle.vortex", from_struct)]
impl Node for VortexNode {
    fn on_node_ready(&mut self, ctx: &mut ProcessCtx, creation: NodeCreationContext) {
        if creation.has_loaded_data() && creation != NodeCreationContext::HistoryRestore {
            self.fade_curve.with_mut(ctx, restore_normalized_curve_range);
        }
    }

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
    folder(projection_transform, label = "Positioning", color = colors::POSITIONING, can_be_disabled = false) {
        projection_position: Vec3 = Vec3::new(0.0, 0.0, 0.0) (label = "Position", description = "World position of the immersive projection setup, before applying its camera offset.", tags = vec!["mapgyver.spatial.translation".into()]);
        projection_rotation: Vec3 = Vec3::new(0.0, 0.0, 0.0) (label = "Rotation", unit = "deg", description = "Rotate the entire projection setup and camera around Position.", tags = vec!["mapgyver.spatial.rotation".into()]);
    }
    folder(positioning, label = "Positioning", color = colors::POSITIONING, can_be_disabled = false) {
        position: Vec3 = Vec3::new(0.0, 0.5, -6.0) (label = "Position", description = "Camera's starting point before applying pan and tilt around the target.", tags = vec!["mapgyver.spatial.translation".into()]);
        target_position: Vec3 = Vec3::new(0.0, 0.5, 0.0) (label = "Target Position", description = "Aim at and orbit this point.", tags = vec!["mapgyver.spatial.cameraTarget".into()]);
        pan: f64 = 0.0 (label = "Pan", unit = "deg", description = "Orbit the target around the scene's vertical axis.");
        tilt: f64 = 0.0 (label = "Tilt", unit = "deg", description = "Orbit the target around the camera's horizontal axis.");
        roll: f64 = 0.0 (label = "Roll", unit = "deg", description = "Rotate the camera around its viewing axis.");
    }
    folder(animation, label = "Animation", color = colors::MOTION, enabled = true, can_be_disabled = true) {
        pan_speed: f64 = 0.0 (label = "Pan Speed", unit = "deg/s", description = "Continuous pan around the target. Zero holds the current angle and negative values reverse the motion.");
        tilt_speed: f64 = 0.0 (label = "Tilt Speed", unit = "deg/s", description = "Continuous tilt around the target. Zero holds the current angle and negative values reverse the motion.");
        roll_speed: f64 = 0.0 (label = "Roll Speed", unit = "deg/s", description = "Continuous rotation around the viewing axis. Zero holds the current angle and negative values reverse the motion.");
        animation_fade_time: f64 = 0.75 (label = "Animation Fade Time", unit = "s", description = "Ease into animation when enabled. When disabled, carry the current momentum into a smooth return to the authored pose. Zero switches instantly.", min = 0.0, constraint_policy = "reject");
    }
    folder(lens, label = "Lens", color = colors::APPEARANCE, can_be_disabled = false) {
        lens_type: Enum = "Perspective" (label = "Lens Type", enum_options = crate::parameters::enum_options(&["Perspective", "Orthographic"]), constraint_policy = "reject");
        field_of_view: f64 = 48.0 [0.01..179.99] (label = "Vertical Field of View", unit = "deg", constraint_policy = "reject");
        view_height: f64 = 5.34 (label = "View Height", constraint_policy = "reject", min = 0.000001);
        min_distance: f64 = 0.05 (label = "Min Distance", unit = "units", description = "Hide particles nearer than this depth. Standard measures along the viewing axis; immersive modes measure from the camera eye.", enabled = false, can_be_disabled = true);
        min_dist_fade: f64 = 0.0 (label = "Min Dist Fade", unit = "units", description = "Fade in over this distance beyond Min Distance. Zero clips at the limit.");
        max_distance: f64 = 100.0 (label = "Max Distance", unit = "units", description = "Hide particles farther than this depth. Standard measures along the viewing axis; immersive modes measure from the camera eye.", enabled = false, can_be_disabled = true);
        max_dist_fade: f64 = 0.0 (label = "Max Dist Fade", unit = "units", description = "Fade out over this distance before Max Distance. Zero clips at the limit.");
    }
    folder(depth_of_field, label = "Depth of Field", color = colors::APPEARANCE, description = "Blur particles outside the focus range in rendered output.", enabled = false, can_be_disabled = true) {
        blur_style: Enum = "Soft" (label = "Blur Style", description = "Soft keeps the original look. Fast uses a cheaper falloff. Gaussian gives a soft halo and Bokeh uses a hexagonal aperture.", enum_options = crate::parameters::enum_options(&["Soft", "Fast", "Gaussian", "Bokeh"]), constraint_policy = "reject");
        focus_anchor: Enum = "Camera" (label = "Focus Anchor", description = "Measure Focus Distance from the camera eye, the Standard camera's Target Position, or a scene element.", enum_options = crate::parameters::enum_options(&["Camera", "Target", "Element"]), constraint_policy = "reject");
        focus_element: NodeReference = NodeReference::empty() (label = "Focus Element", description = "Follow an emitter's position or a force's center in this scene. If the element is unavailable, measure from the camera.",
            reference_root = ReferenceRoot::RelativeToOwner { path: vec!["..".into(), "..".into()] }, reference_target_kind = ReferenceTargetKind::AnyNode,
            reference_allowed_node_types = FOCUS_ELEMENT_TYPES.map(str::to_owned).to_vec(), reference_allow_projections = false);
        focus_distance: f64 = 6.0 (label = "Focus Distance", unit = "units", description = "Offset from the anchor. Negative values move focus closer to the camera. Standard measures along the viewing axis and immersive modes measure radially from the eye.");
        focus_range: f64 = 0.0 (label = "Focus Range", unit = "units", description = "Total depth that stays sharp, centered on the resolved focus depth. At zero, only that depth stays sharp.", constraint_policy = "reject", min = 0.0);
        max_blur: f64 = 16.0 [0.0..64.0] (label = "Max Blur", unit = "px", description = "Maximum blur radius for out-of-focus particles.", constraint_policy = "reject");
        blur_brightness: f64 = 1.0 (label = "Blur Brightness", unit = "×", description = "Boost or dim the RGB of defocused particles without changing their opacity. At 1, the selected style keeps its normal brightness.", min = 0.0, constraint_policy = "reject");
    }
    folder(room, label = "Room", color = colors::POSITIONING, can_be_disabled = false) {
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
    folder(cylinder, label = "Cylinder", color = colors::POSITIONING, can_be_disabled = false) {
        cylinder_spread: f64 = 360.0 [0.01..360.0] (label = "Angle Spread", unit = "deg", constraint_policy = "reject");
        cylinder_angle: f64 = 0.0 [0.0..360.0] (label = "Angle Offset", unit = "deg", description = "Rotate the middle of the panorama from local +Z towards +X.");
        cylinder_radius: f64 = 4.0 (label = "Radius", unit = "units");
        cylinder_height: f64 = 4.0 (label = "Height", unit = "units");
        cylinder_ground: f64 = 0.0 (label = "Ground Offset", unit = "units", description = "Local Y of the cylinder's bottom edge.");
        cylinder_eye: Vec3 = Vec3::new(0.0, 1.6, 0.0) (label = "Camera Offset", unit = "units", description = "Offset from the cylinder's center at its bottom edge, in cylinder coordinates.");
    }
    folder(dome, label = "Dome", color = colors::POSITIONING, can_be_disabled = false) {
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
            [self.pan_speed.get(), self.tilt_speed.get(), self.roll_speed.get()],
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
