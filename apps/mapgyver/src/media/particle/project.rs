use super::{DEFAULT_COLOR, EMITTER, NORMALIZED_CURVE_RANGE, PARTICLES, groups};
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
    ("positioning", &["position", "target_position", "pan", "tilt", "roll"]),
    (
        "animation",
        &["pan_speed", "tilt_speed", "roll_speed", "animation_fade_time"],
    ),
    ("lens", &["lens_type", "field_of_view", "view_height"]),
    ("depth_of_field", &["focus_distance", "max_blur"]),
];

pub(super) fn migrate_pattern(owner: NodeUuid, children: &[ProjectNodeRecord]) -> Cow<'_, [ProjectNodeRecord]> {
    let Some(legacy) = children.iter().find(|child| key(child) == "animation") else {
        return Cow::Borrowed(children);
    };
    let enabled = legacy
        .data
        .as_ref()
        .and_then(|data| data.get("value").or_else(|| data.get("default_value")))
        .and_then(|value| value.get("Enum")?.as_str())
        == Some("Along Shape");
    let mut retained = children
        .iter()
        .filter(|child| key(child) != "animation")
        .cloned()
        .collect::<Vec<_>>();
    if let Some(speed) = retained.iter_mut().find(|child| key(child) == "speed") {
        speed.meta.enabled = Some(enabled);
        speed.meta.can_be_disabled = None;
    } else if enabled {
        let mut speed = record(owner, "float", "speed");
        speed.meta.enabled = Some(true);
        retained.push(speed);
    }
    Cow::Owned(retained)
}

pub(super) fn group_camera(owner: NodeUuid, children: &[ProjectNodeRecord]) -> Cow<'_, [ProjectNodeRecord]> {
    let legacy_projection = |node: &ProjectNodeRecord| {
        key(node) == "projection"
            && matches!(
                node.data
                    .as_ref()
                    .and_then(|data| data.get("value")?.get("Enum")?.as_str()),
                Some("Perspective" | "Orthographic")
            )
    };
    let legacy_lens = |node: &ProjectNodeRecord| {
        key(node) == "lens" && node.children.iter().any(|child| key(child) == "lens/projection")
    };
    let mut grouped = if children
        .iter()
        .any(|child| key(child) == "rotation" || legacy_projection(child) || legacy_lens(child))
    {
        let retained = children
            .iter()
            .filter(|child| key(child) != "rotation")
            .cloned()
            .map(|mut child| {
                if legacy_projection(&child) {
                    child.meta.decl_id = Some(DeclId("lens_type".into()));
                    child.meta.label = None;
                }
                if legacy_lens(&child) {
                    for field in &mut child.children {
                        if key(field) == "lens/projection" {
                            field.meta.decl_id = Some(DeclId("lens/lens_type".into()));
                            field.meta.label = None;
                        }
                    }
                }
                child
            })
            .collect::<Vec<_>>();
        Cow::Owned(group_parameters(owner, &retained, CAMERA_GROUPS).into_owned())
    } else {
        group_parameters(owner, children, CAMERA_GROUPS)
    };
    if let Some(index) = grouped.iter().position(|child| {
        child.node_type == "folder" && key(child) == "animation" && child.meta.can_be_disabled == Some(false)
    }) {
        grouped.to_mut()[index].meta.can_be_disabled = None;
    }
    migrate_depth_of_field(owner, &mut grouped);
    migrate_projection(owner, &mut grouped);
    grouped
}

fn migrate_projection(owner: NodeUuid, children: &mut Cow<'_, [ProjectNodeRecord]>) {
    const FACES: [(&str, &str); 6] = [
        ("room/front", "room/front_enabled"),
        ("room/right", "room/right_enabled"),
        ("room/back", "room/back_enabled"),
        ("room/left", "room/left_enabled"),
        ("room/floor", "room/floor_enabled"),
        ("room/ceiling", "room/ceiling_enabled"),
    ];
    let unranged = |decl: &str| {
        matches!(
            decl,
            "room/room_size"
                | "room/room_offset"
                | "dome/dome_radius"
                | "dome/dome_height"
                | "cylinder/cylinder_radius"
                | "cylinder/cylinder_height"
                | "cylinder/cylinder_ground"
                | "cylinder/cylinder_eye"
                | "lens/min_distance"
                | "lens/max_distance"
                | "lens/min_dist_fade"
                | "lens/max_dist_fade"
        )
    };
    for i in 0..children.len() {
        let group = &children[i];
        if key(group) == "projection" && group.meta.label.as_deref() == Some("Projection") {
            children.to_mut()[i].meta.label = None;
        } else if key(group) == "room"
            && group.children.iter().any(|node| {
                FACES.iter().any(|(face, _)| key(node) == *face)
                    && (node.meta.enabled.is_some() || node.meta.can_be_disabled.is_some())
            })
        {
            let room = &mut children.to_mut()[i].children;
            for (face, pref) in FACES {
                let Some(channel) = room.iter_mut().find(|node| key(node) == face) else {
                    continue;
                };
                let disabled = channel.meta.enabled.take() == Some(false);
                channel.meta.can_be_disabled = None;
                if disabled && !room.iter().any(|node| key(node) == pref) {
                    let mut toggle = record(owner, "bool", pref);
                    toggle.data = Some(serde_json::json!({ "value": ParamValue::Bool(false) }));
                    room.push(toggle);
                }
            }
        }
        for j in 0..children[i].children.len() {
            let child = &children[i].children[j];
            let remove_range = unranged(key(child))
                && child
                    .data
                    .as_ref()
                    .and_then(|d| d.get("constraints")?.get("range"))
                    .is_some();
            let angle = key(child) == "cylinder/cylinder_angle"
                && child.data.as_ref().is_some_and(|d| {
                    ["value", "default_value"].into_iter().any(|field| {
                        d.get(field)
                            .and_then(|v| v.get("Float")?.as_f64())
                            .is_some_and(|v| !(0.0..=360.0).contains(&v))
                    })
                });
            if remove_range || angle {
                let Some(data) = children.to_mut()[i].children[j].data.as_mut() else {
                    continue;
                };
                if remove_range
                    && let Some(constraints) = data.get_mut("constraints").and_then(serde_json::Value::as_object_mut)
                {
                    constraints.remove("range");
                }
                if angle {
                    for field in ["value", "default_value"] {
                        if let Some(value) = data.get_mut(field).and_then(|v| v.get_mut("Float"))
                            && let Some(degrees) = value.as_f64()
                            && !(0.0..=360.0).contains(&degrees)
                        {
                            *value = serde_json::json!(degrees.rem_euclid(360.0));
                        }
                    }
                }
            }
        }
    }
}

fn migrate_depth_of_field(owner: NodeUuid, children: &mut Cow<'_, [ProjectNodeRecord]>) {
    let is_folder = |node: &ProjectNodeRecord| node.node_type == "folder" && key(node) == "depth_of_field";
    let is_legacy_switch = |node: &ProjectNodeRecord| {
        node.node_type == "bool" && matches!(key(node), "depth_of_field" | "depth_of_field/depth_of_field")
    };
    // Unkeyed/generic leftovers in the old lens layout do not carry a reliable lens state.
    let obsolete = |node: &ProjectNodeRecord| {
        is_legacy_switch(node) || (node.node_type == "bool" && matches!(key(node), "bool" | ""))
    };
    let legacy_enabled = |records: &[ProjectNodeRecord]| {
        records
            .iter()
            .filter(|node| is_legacy_switch(node))
            .find_map(|node| node.data.as_ref()?.get("value")?.get("Bool")?.as_bool())
    };
    let folder = children.iter().find(|node| is_folder(node));
    let old_enabled = folder
        .and_then(|node| legacy_enabled(&node.children))
        .or_else(|| legacy_enabled(children));
    // Old dense records can retain an always-on folder even when their switch was off.
    let locked_folder = folder.is_some_and(|node| node.meta.can_be_disabled == Some(false));
    let nested_obsolete = folder.is_some_and(|node| node.children.iter().any(obsolete));
    if !locked_folder && !nested_obsolete && !children.iter().any(obsolete) {
        return;
    }
    let nodes = children.to_mut();
    nodes.retain(|node| !obsolete(node));
    if let Some(folder) = nodes.iter_mut().find(|node| is_folder(node)) {
        folder.children.retain(|node| !obsolete(node));
        if locked_folder {
            folder.meta.can_be_disabled = None;
        }
        if let Some(enabled) = old_enabled.or(locked_folder.then_some(false)) {
            folder.meta.enabled = Some(enabled);
        }
    } else if old_enabled == Some(true) {
        let mut folder = record(owner, "folder", "depth_of_field");
        folder.meta.enabled = Some(true);
        nodes.push(folder);
    }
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
    let range = NORMALIZED_CURVE_RANGE;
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
