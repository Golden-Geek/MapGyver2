use super::{DEFAULT_COLOR, EMITTER, PARTICLES, SCALE_OVER_LIFE_RANGE, groups};
use golden_core::{
    engine::{ProjectNodeMeta, ProjectNodeRecord},
    node::{DeclId, NodeUuid, PARAMETER_ANIMATION_CURVE_NODE_TYPE, PARAMETER_ANIMATION_KEY_NODE_TYPE, UserNodeRole},
    parameter::{Color, ParamValue, RangeConstraint},
};
use sha2::{Digest, Sha256};
use std::borrow::Cow;

fn key(record: &ProjectNodeRecord) -> &str {
    record.meta.decl_id.as_ref().map_or("", |id| id.0.as_str())
}

pub(super) fn is_z_forward(data: Option<&serde_json::Value>) -> bool {
    data.and_then(|data| data.get("z_forward"))
        .and_then(serde_json::Value::as_bool)
        == Some(true)
}

/// Mark the scene record before Golden expands its children or decodes the dense tree,
/// so a legacy file is reflected once even when both load passes run migrations.
pub(in crate::media) fn migrate_media_axes(children: &mut Cow<'_, [ProjectNodeRecord]>) {
    for index in 0..children.len() {
        let scene = &children[index];
        if scene.node_type != "mapgyver.particle.scene" || is_z_forward(scene.data.as_ref()) {
            continue;
        }
        let scene = &mut children.to_mut()[index];
        scene.data = Some(serde_json::json!({ "z_forward": true }));
        for object in &mut scene.children {
            reflect_legacy_object(object);
        }
    }
}

fn reflect_legacy_object(object: &mut ProjectNodeRecord) {
    use super::{DIRECTIONAL, FOLDER, VORTEX, behavior, forces};
    match object.node_type.as_str() {
        EMITTER | DIRECTIONAL | VORTEX | forces::FIELD | "mapgyver.particle.camera" => {
            if let Some(position) = object.children.iter_mut().find(|child| key(child) == "position") {
                reflect_position(position);
            }
        }
        behavior::DEFINITION | behavior::INSTANCE => {
            if object.node_type == behavior::DEFINITION {
                object.data = Some(serde_json::json!({ "legacy_z": true }));
            }
            for input in &mut object.children {
                if input
                    .meta
                    .tags
                    .as_ref()
                    .is_some_and(|tags| tags.iter().any(|tag| tag == "mapgyver.spatial.translation"))
                {
                    reflect_position(input);
                }
            }
        }
        FOLDER | groups::EMITTER_GROUP | groups::FORCE_GROUP => {
            for child in &mut object.children {
                reflect_legacy_object(child);
            }
        }
        _ => {}
    }
}

fn reflect_position(position: &mut ProjectNodeRecord) {
    for field in ["value", "default_value"] {
        if let Some(z) = position
            .data
            .as_mut()
            .and_then(|data| data.get_mut(field))
            .and_then(|value| value.get_mut("Vec3"))
            .and_then(|value| value.get_mut(2))
            && let Some(number) = z.as_f64()
            && number != 0.0
        {
            *z = serde_json::json!(-number);
        }
    }
}

type Groups = &'static [(&'static str, &'static [&'static str])];

pub(super) const PARTICLE_GROUPS: Groups = &[
    (
        "appearance",
        &[
            "appearance",
            "blend_mode",
            "color_boost",
            "point_size",
            "orient_particle",
            "particle_stretch",
            "color_override",
            "soft_edge",
            "fade",
            "size_over_life",
            "color_over_life",
            "color_over_speed",
            "gradient_max_speed",
        ],
    ),
    ("simulation", &["capacity", "paused", "reset"]),
];

pub(super) const EMITTER_GROUPS: Groups = &[
    ("emission", &["active", "rate", "group"]),
    (
        "positioning",
        &[
            "shape",
            "position",
            "rotation",
            "extent",
            "plane_size",
            "torus_inner_radius",
            "torus_tube_radius",
        ],
    ),
    ("physics", &["lifetime", "speed", "spread"]),
    ("appearance", &["birth_color"]),
];

pub(super) const FORCE_GROUPS: Groups = &[
    (
        "positioning",
        &[
            "local_force",
            "position",
            "rotation",
            "radius",
            "weight_fade",
            "inside_factor",
            "outside_factor",
        ],
    ),
    (
        "physics",
        &[
            "field",
            "strength",
            "damping",
            "target",
            "frequency",
            "evolution",
            "octaves",
            "roughness",
            "lacunarity",
        ],
    ),
];

pub(super) const CAMERA_GROUPS: Groups = &[
    ("positioning", &["position", "target_position", "pan", "tilt"]),
    ("animation", &["pan_speed", "tilt_speed"]),
    ("lens", &["projection", "field_of_view", "view_height"]),
    ("depth_of_field", &["depth_of_field", "focus_distance", "max_blur"]),
];

pub(super) fn group_camera(owner: NodeUuid, children: &[ProjectNodeRecord]) -> Cow<'_, [ProjectNodeRecord]> {
    if children.iter().any(|child| key(child) == "rotation") {
        let retained: Vec<_> = children
            .iter()
            .filter(|child| key(child) != "rotation")
            .cloned()
            .collect();
        return Cow::Owned(group_parameters(owner, &retained, CAMERA_GROUPS).into_owned());
    }
    group_parameters(owner, children, CAMERA_GROUPS)
}

/// Move legacy standalone fields into Golden schema-owned folders without changing
/// the parameter records' UUIDs, edited values, animation children or bindings.
pub(super) fn group_parameters<'a>(
    owner: NodeUuid,
    children: &'a [ProjectNodeRecord],
    groups: Groups,
) -> Cow<'a, [ProjectNodeRecord]> {
    let destination = |child: &ProjectNodeRecord| {
        if child.node_type == "folder" {
            return None;
        }
        let name = key(child);
        groups
            .iter()
            .find(|(_, fields)| fields.contains(&name))
            .map(|(folder, _)| *folder)
    };
    if !children.iter().any(|child| destination(child).is_some()) {
        return Cow::Borrowed(children);
    }
    let mut grouped: Vec<_> = children
        .iter()
        .filter(|child| destination(child).is_none())
        .cloned()
        .collect();
    for child in children {
        let Some(folder) = destination(child) else { continue };
        let index = grouped
            .iter()
            .position(|node| node.node_type == "folder" && key(node) == folder)
            .unwrap_or_else(|| {
                grouped.push(record(owner, "folder", folder));
                grouped.len() - 1
            });
        let mut child = child.clone();
        let declaration = format!("{folder}/{}", key(&child));
        if !grouped[index]
            .children
            .iter()
            .any(|existing| key(existing) == declaration)
        {
            child.meta.decl_id = Some(DeclId(declaration));
            grouped[index].children.push(child);
        }
    }
    Cow::Owned(grouped)
}

pub(super) fn migrate_settings(children: &[ProjectNodeRecord]) -> Cow<'_, [ProjectNodeRecord]> {
    let mut normalized = Cow::Borrowed(children);
    for (index, child) in children.iter().enumerate() {
        if child.node_type == "gradient"
            && matches!(
                (key(child), child.meta.label.as_deref()),
                ("color_over_life", Some("color_over_life"))
                    | ("color_over_speed", Some("color_over_speed" | "colov_over_speed"))
            )
        {
            normalized.to_mut()[index].meta.label = None;
        } else if child.node_type == PARAMETER_ANIMATION_CURVE_NODE_TYPE && key(child) == "size_over_life" {
            migrate_scale_curve(&mut normalized.to_mut()[index]);
        }
    }
    normalized
}

fn migrate_scale_curve(curve: &mut ProjectNodeRecord) {
    const OLD_DESCRIPTION: &str = "X is normalized age (0 at birth, 1 at death). Y is the size multiplier from 0 to 4.";
    if curve.meta.label.as_deref() == Some("Size Over Life") {
        curve.meta.label = None;
    }
    if curve.meta.description.as_ref().and_then(Option::as_deref) == Some(OLD_DESCRIPTION) {
        curve.meta.description = None;
    }
    if curve.meta.declared_description.as_ref().and_then(Option::as_deref) == Some(OLD_DESCRIPTION) {
        curve.meta.declared_description = None;
    }
    let range = SCALE_OVER_LIFE_RANGE;
    for curve_key in curve
        .children
        .iter_mut()
        .filter(|child| child.node_type == PARAMETER_ANIMATION_KEY_NODE_TYPE)
    {
        for param in &mut curve_key.children {
            let (min, max) = match key(param) {
                "position" => (range.x_min, range.x_max),
                "value" => (range.y_min, range.y_max),
                _ => continue,
            };
            let Some(data) = param.data.as_mut().and_then(serde_json::Value::as_object_mut) else {
                continue;
            };
            if let Some(constraints) = data.get_mut("constraints").and_then(serde_json::Value::as_object_mut) {
                constraints.insert(
                    "range".into(),
                    serde_json::json!(RangeConstraint::uniform(Some(min), Some(max))),
                );
            }
            for field in ["value", "default_value"] {
                if let Some(number) = data.get_mut(field).and_then(|value| value.get_mut("Float"))
                    && let Some(value) = number.as_f64()
                    && !(min..=max).contains(&value)
                {
                    *number = serde_json::json!(value.clamp(min, max));
                }
            }
        }
    }
}

fn record(owner: NodeUuid, kind: &str, decl: &str) -> ProjectNodeRecord {
    let mut hash = Sha256::new();
    hash.update(b"mapgyver particle migration");
    hash.update(owner.0.as_bytes());
    hash.update(decl.as_bytes());
    let mut bytes = [0; 16];
    bytes.copy_from_slice(&hash.finalize()[..16]);
    bytes[6] = (bytes[6] & 15) | 0x80;
    bytes[8] = (bytes[8] & 63) | 0x80;
    ProjectNodeRecord {
        uuid: NodeUuid(uuid::Uuid::from_bytes(bytes)),
        node_type: kind.into(),
        user_role: Default::default(),
        meta: ProjectNodeMeta {
            decl_id: Some(DeclId(decl.into())),
            ..Default::default()
        },
        data: None,
        children: Vec::new(),
    }
}

fn value(record: &ProjectNodeRecord) -> Result<Option<ParamValue>, String> {
    record
        .data
        .as_ref()
        .and_then(|data| data.get("value"))
        .map(|value| serde_json::from_value(value.clone()).map_err(|error| error.to_string()))
        .transpose()
}

fn color(record: Option<&ProjectNodeRecord>, default: Color) -> Result<Color, String> {
    match record.map(value).transpose()?.flatten() {
        Some(ParamValue::Color(r, g, b, a)) => Ok(Color::new(r, g, b, a)),
        None => Ok(default),
        _ => Err("Invalid legacy particle color".into()),
    }
}

fn emitters(records: &[ProjectNodeRecord]) -> impl Iterator<Item = &ProjectNodeRecord> {
    records
        .iter()
        .flat_map(|item| match item.node_type.as_str() {
            EMITTER => std::slice::from_ref(item),
            groups::EMITTER_GROUP => &item.children,
            _ => &[],
        })
        .filter(|item| item.node_type == EMITTER)
}

fn bake_color(emitter: &mut ProjectNodeRecord, base: Color) -> Result<(), String> {
    if emitter.children.iter().any(|child| key(child) == "birth_color") {
        return Ok(());
    }
    let legacy = emitter.children.iter().position(|child| key(child) == "tint");
    let tint = color(
        legacy.map(|index| &emitter.children[index]),
        Color::new(1.0, 1.0, 1.0, 1.0),
    )?;
    let birth = Color::new(
        base.r() * tint.r(),
        base.g() * tint.g(),
        base.b() * tint.b(),
        base.a() * tint.a(),
    );
    if let Some(index) = legacy {
        let child = &mut emitter.children[index];
        child.meta.decl_id = Some(DeclId("birth_color".into()));
        child.meta.short_name = None;
        child.meta.label = None;
        child.meta.description = None;
        child.meta.declared_description = None;
        child.meta.declared_description_key = None;
        child.data.get_or_insert_with(|| serde_json::json!({}))["value"] = serde_json::json!(color_value(birth));
    } else if birth != DEFAULT_COLOR {
        let mut child = record(emitter.uuid, "color", "birth_color");
        child.data = Some(serde_json::json!({ "value": color_value(birth) }));
        emitter.children.push(child);
    }
    Ok(())
}

fn color_value(color: Color) -> ParamValue {
    ParamValue::Color(color.r(), color.g(), color.b(), color.a())
}

pub(super) fn migrate_scene(
    scene: NodeUuid,
    children: &[ProjectNodeRecord],
) -> Result<Cow<'_, [ProjectNodeRecord]>, String> {
    if children
        .iter()
        .any(|child| key(child) == "particles" && child.node_type == PARTICLES)
    {
        return Ok(Cow::Borrowed(children));
    }
    let has_color = children.iter().any(|child| key(child) == "color");
    let has_tint = emitters(children).any(|emitter| emitter.children.iter().any(|child| key(child) == "tint"));
    let has_legacy_curve = children
        .iter()
        .any(|child| key(child) == "size_over_life" && child.meta.can_be_disabled == Some(false));
    let mut children = children.to_vec();
    if let Some(index) = children.iter().position(|child| key(child) == "size_over_life_enabled") {
        let enabled = value(&children.remove(index))? == Some(ParamValue::Bool(true));
        if let Some(curve) = children.iter_mut().find(|child| key(child) == "size_over_life") {
            curve.meta.enabled = Some(enabled);
            curve.meta.can_be_disabled = Some(true);
        } else if enabled {
            let mut curve = record(scene, "animation_curve", "size_over_life");
            curve.meta.enabled = Some(true);
            children.push(curve);
        }
    } else if has_legacy_curve && let Some(curve) = children.iter_mut().find(|child| key(child) == "size_over_life") {
        // A full pre-toggle record could have the curve's old constructor flags.
        curve.meta.enabled = Some(false);
        curve.meta.can_be_disabled = Some(true);
    }
    if has_color || has_tint {
        let legacy = children.iter_mut().find(|child| key(child) == "color");
        let base = color(legacy.as_deref(), DEFAULT_COLOR)?;
        if let Some(legacy) = legacy {
            legacy.meta.decl_id = Some(DeclId("color_override".into()));
            legacy.meta.short_name = None;
            legacy.meta.description = None;
            legacy.meta.declared_description = None;
            legacy.meta.declared_description_key = None;
            legacy.meta.enabled = Some(false);
            legacy.meta.can_be_disabled = Some(true);
        }
        ensure_legacy_emitter(scene, &mut children);
        for child in &mut children {
            match child.node_type.as_str() {
                EMITTER => bake_color(child, base)?,
                groups::EMITTER_GROUP => {
                    if base != DEFAULT_COLOR && !child.children.iter().any(|child| key(child) == "template") {
                        child.children.push(record(child.uuid, EMITTER, "template"));
                    }
                    for template in child.children.iter_mut().filter(|child| child.node_type == EMITTER) {
                        bake_color(template, base)?;
                    }
                }
                _ => {}
            }
        }
    }
    ensure_legacy_emitter(scene, &mut children);
    for emitter in children.iter_mut().filter(|child| child.node_type == EMITTER) {
        emitter.user_role = UserNodeRole::ItemRoot;
        if let Some(permissions) = &mut emitter.meta.user_permissions {
            permissions.can_remove_and_duplicate = true;
        }
    }
    let mut particles = record(scene, PARTICLES, "particles");
    let (settings, mut objects) = children.into_iter().partition(|child| {
        matches!(
            key(child),
            "capacity"
                | "paused"
                | "reset"
                | "point_size"
                | "color_override"
                | "gradient_max_speed"
                | "appearance"
                | "fade"
                | "size_over_life"
                | "color_over_life"
                | "color_over_speed"
        ) && !super::is_object(&child.node_type)
    });
    particles.children = settings;
    objects.insert(0, particles);
    Ok(Cow::Owned(objects))
}

fn ensure_legacy_emitter(scene: NodeUuid, children: &mut Vec<ProjectNodeRecord>) {
    if !children
        .iter()
        .any(|child| child.node_type == EMITTER && key(child) == "emitter")
    {
        children.push(record(scene, EMITTER, "emitter"));
    }
}
