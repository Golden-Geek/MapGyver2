use golden_core::{
    engine::{ProjectNodeMeta, ProjectNodeRecord},
    node::{DeclId, Node, NodeUuid, UserNodeRole},
    parameter::ParamValue,
};
use sha2::{Digest, Sha256};
use std::borrow::Cow;

fn derived_uuid(owner: NodeUuid, namespace: &[u8], name: &str) -> NodeUuid {
    let mut hash = Sha256::new();
    hash.update(namespace);
    hash.update(owner.0.as_bytes());
    hash.update(name.as_bytes());
    let mut bytes = [0; 16];
    bytes.copy_from_slice(&hash.finalize()[..16]);
    bytes[6] = (bytes[6] & 15) | 0x80;
    bytes[8] = (bytes[8] & 63) | 0x80;
    NodeUuid(uuid::Uuid::from_bytes(bytes))
}

pub(super) fn color_swatches(
    owner: NodeUuid,
    children: &[ProjectNodeRecord],
) -> Result<Cow<'_, [ProjectNodeRecord]>, String> {
    const LEGACY: &str = "mapgyver.media.fx.key_color";
    const NAMESPACE: &[u8] = b"MapGyver Color Key swatches";
    if !children.iter().any(|child| child.node_type == LEGACY) {
        return Ok(Cow::Borrowed(children));
    }

    let mut result = Vec::new();
    let mut swatches = Vec::new();
    for wrapper in children {
        if wrapper.node_type != LEGACY {
            result.push(wrapper.clone());
            continue;
        }
        let leaf = wrapper
            .children
            .iter()
            .find(|child| child.node_type == super::COLOR_PARAMETER);
        let label = wrapper.meta.label.as_deref().unwrap_or("Key Color");
        let mut parameter = super::key_color(label);
        if let Some(data) = leaf.and_then(|leaf| leaf.data.as_ref()) {
            parameter.project_decode_data(data)?;
        }
        let uuid = leaf
            .map(|leaf| leaf.uuid)
            .unwrap_or_else(|| derived_uuid(wrapper.uuid, NAMESPACE, "color"));
        let mut meta = leaf.map(|leaf| leaf.meta.clone()).unwrap_or_default();
        meta.decl_id = Some(super::swatch_decl_id(uuid));
        meta.short_name = None;
        meta.label = Some(label.into());
        meta.enabled = Some(wrapper.meta.enabled.unwrap_or(true) && meta.enabled.unwrap_or(true));
        meta.can_be_disabled = Some(true);
        meta.user_permissions = Some(super::editable());
        meta.description = parameter.node_data().meta.description.clone().map(Some);
        swatches.push(ProjectNodeRecord {
            uuid,
            node_type: super::COLOR_PARAMETER.into(),
            user_role: UserNodeRole::ItemRoot,
            meta,
            data: Some(parameter.project_encode_data()?),
            children: leaf.map(|leaf| leaf.children.clone()).unwrap_or_default(),
        });
    }
    if let Some(folder) = result
        .iter_mut()
        .find(|record| record.meta.decl_id.as_ref().is_some_and(|id| id.0 == super::COLORS))
    {
        folder.children.extend(swatches);
    } else {
        result.insert(
            0,
            ProjectNodeRecord {
                uuid: derived_uuid(owner, NAMESPACE, super::COLORS),
                node_type: "folder".into(),
                user_role: Default::default(),
                meta: ProjectNodeMeta {
                    decl_id: Some(DeclId(super::COLORS.into())),
                    label: Some("Colors".into()),
                    can_be_disabled: Some(false),
                    ..Default::default()
                },
                data: Some(super::colors_folder().project_encode_data()?),
                children: swatches,
            },
        );
    }
    Ok(Cow::Owned(result))
}

pub(super) fn chroma_ranges(owner: NodeUuid, children: &[ProjectNodeRecord]) -> Cow<'_, [ProjectNodeRecord]> {
    const OLD: &[&str] = &["hue", "saturation", "value", "tolerance"];
    let read = |key| {
        children
            .iter()
            .find(|record| record.meta.decl_id.as_ref().is_some_and(|id| id.0 == key))
    };
    if !OLD.iter().any(|key| read(*key).is_some()) {
        return Cow::Borrowed(children);
    }
    let scalar = |key, default| {
        read(key)
            .and_then(|r| r.data.as_ref()?.get("value")?.get("Float")?.as_f64())
            .unwrap_or(default)
    };
    let hue = scalar("hue", 120.0);
    let sat = scalar("saturation", 1.0);
    let value = scalar("value", 1.0);
    let tolerance = scalar("tolerance", 0.2).clamp(0.0, 1.0);
    let (hue_low, hue_high): (f64, f64) = if tolerance >= 1.0 {
        (0.0, 360.0)
    } else {
        (
            (hue - 180.0 * tolerance).rem_euclid(360.0),
            (hue + 180.0 * tolerance).rem_euclid(360.0),
        )
    };
    let mut result = children
        .iter()
        .filter(|r| !r.meta.decl_id.as_ref().is_some_and(|id| OLD.contains(&id.0.as_str())))
        .cloned()
        .collect::<Vec<_>>();
    for (name, value) in [
        ("hue_low", hue_low),
        ("hue_high", hue_high),
        ("sat_low", (sat - tolerance).clamp(0.0, 1.0)),
        ("sat_high", (sat + tolerance).clamp(0.0, 1.0)),
        ("value_low", (value - tolerance).clamp(0.0, 1.0)),
        ("value_high", (value + tolerance).clamp(0.0, 1.0)),
    ] {
        if read(name).is_some() {
            continue;
        }
        result.push(ProjectNodeRecord {
            uuid: derived_uuid(owner, b"MapGyver Chroma Key ranges", name),
            node_type: "float".into(),
            user_role: Default::default(),
            meta: ProjectNodeMeta {
                decl_id: Some(DeclId(name.into())),
                ..Default::default()
            },
            data: Some(serde_json::json!({"value": ParamValue::Float(value)})),
            children: Vec::new(),
        });
    }
    Cow::Owned(result)
}

pub(super) fn flow_threshold(children: &[ProjectNodeRecord]) -> Cow<'_, [ProjectNodeRecord]> {
    let Some(index) = children
        .iter()
        .position(|record| record.meta.decl_id.as_ref().is_some_and(|id| id.0 == "sensitivity"))
    else {
        return Cow::Borrowed(children);
    };
    let mut result = children.to_vec();
    let parameter = &mut result[index];
    parameter.meta.decl_id = Some(DeclId("threshold".into()));
    parameter.meta.short_name = None;
    parameter.meta.label = None;
    if let Some(value) = parameter
        .data
        .as_mut()
        .and_then(|data| data.pointer_mut("/value/Float"))
        && let Some(sensitivity) = value.as_f64()
    {
        let inverse = 1.0 - sensitivity.clamp(0.0, 1.0);
        *value = serde_json::json!(if inverse <= 0.45 {
            0.021 * inverse / 0.45
        } else {
            0.021 + (0.12 - 0.021) * (inverse - 0.45) / 0.55
        });
    }
    Cow::Owned(result)
}
