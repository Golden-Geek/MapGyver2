use super::{
    DEFAULT_CONTENT,
    effects::{CHARACTER_OFFSET, OPACITY, POSITION, Unit},
};
use golden_core::{
    engine::{ProjectNodeMeta, ProjectNodeRecord},
    node::{DeclId, NodeUuid},
    parameter::ParamValue,
};
use sha2::{Digest, Sha256};
use std::borrow::Cow;

const LEGACY: &str = "mapgyver.media.text_effect";

fn field<'a>(children: &'a [ProjectNodeRecord], id: &str) -> Option<&'a ProjectNodeRecord> {
    children
        .iter()
        .find(|child| child.meta.decl_id.as_ref().is_some_and(|decl| decl.0 == id))
}

fn value(record: Option<&ProjectNodeRecord>) -> Option<ParamValue> {
    serde_json::from_value(record?.data.as_ref()?.get("value")?.clone()).ok()
}

fn migrated_uuid(owner: NodeUuid, slot: &str) -> NodeUuid {
    let mut hash = Sha256::new();
    hash.update(b"MapGyver text effects");
    hash.update(owner.0.as_bytes());
    hash.update(slot.as_bytes());
    let mut bytes = [0; 16];
    bytes.copy_from_slice(&hash.finalize()[..16]);
    bytes[6] = (bytes[6] & 15) | 0x80;
    bytes[8] = (bytes[8] & 63) | 0x80;
    NodeUuid(uuid::Uuid::from_bytes(bytes))
}

fn float(owner: NodeUuid, id: &str, value: f64) -> ProjectNodeRecord {
    ProjectNodeRecord {
        uuid: migrated_uuid(owner, id),
        node_type: "float".into(),
        user_role: Default::default(),
        meta: ProjectNodeMeta {
            decl_id: Some(DeclId(id.into())),
            ..Default::default()
        },
        data: Some(serde_json::json!({ "value": ParamValue::Float(value) })),
        children: Vec::new(),
    }
}

fn split_effect(record: &ProjectNodeRecord, text: &str, output: &mut Vec<ProjectNodeRecord>) {
    let unit_field = field(&record.children, "unit");
    let unit = match value(unit_field) {
        Some(ParamValue::Enum(unit)) if unit.as_str() == "Word" => Unit::Word,
        _ => Unit::Character,
    };
    let index = value(field(&record.children, "index"))
        .and_then(|value| value.as_int())
        .unwrap_or(0);
    let count = unit.count(text);
    let fraction = |at: usize| at.min(count) as f64 / count.max(1) as f64;
    let selection = if index > 0 {
        let index = index as usize;
        [fraction(index - 1), fraction(index)]
    } else {
        [0.0, 1.0]
    };
    let mut first = true;
    let mut push = |kind: &str,
                    label: &str,
                    slot: &str,
                    [start, end]: [f64; 2],
                    payload: Option<ProjectNodeRecord>,
                    opacity: Option<f64>| {
        let mut item = record.clone();
        item.node_type = kind.into();
        item.children.clear();
        if first {
            if item.meta.label.as_deref().is_none_or(|name| name == "Text Effect") {
                item.meta.label = Some(label.into());
                item.meta.short_name = None;
            }
        } else {
            item.uuid = migrated_uuid(record.uuid, slot);
            item.meta.decl_id = None;
            item.meta.short_name = None;
            item.meta.label = Some(label.into());
        }
        if let Some(unit) = unit_field {
            let mut unit = unit.clone();
            if !first {
                unit.uuid = migrated_uuid(item.uuid, "unit");
                unit.children.clear();
                unit.data = value(unit_field).map(|value| serde_json::json!({ "value": value }));
            }
            item.children.push(unit);
        }
        item.children
            .extend([float(item.uuid, "start", start), float(item.uuid, "end", end)]);
        item.children.extend(payload);
        if let Some(opacity) = opacity {
            item.children.push(float(item.uuid, "opacity", opacity));
        }
        output.push(item);
        first = false;
    };

    let shift = field(&record.children, "character_offset");
    let position = field(&record.children, "position_offset");
    if let Some(shift) = shift {
        push(
            CHARACTER_OFFSET,
            "Character Offset",
            "shift",
            selection,
            Some(shift.clone()),
            None,
        );
    }
    if let Some(position) = position {
        push(
            POSITION,
            "Position",
            "position",
            selection,
            Some(position.clone()),
            None,
        );
    }
    let trim = value(field(&record.children, "trim"))
        .and_then(|value| value.as_float())
        .unwrap_or(1.0);
    if trim < 1.0 && count == 0 {
        push(OPACITY, "Opacity", "trim", [trim, 1.0], None, Some(0.0));
    } else if trim < 1.0 {
        let revealed = trim * count as f64;
        let complete = revealed.floor() as usize;
        let fade = value(field(&record.children, "trim_fade"))
            .and_then(|value| value.as_float())
            .unwrap_or(0.0);
        let partial = if fade > 0.0 {
            (1.0 - (complete as f64 + 1.0 - revealed) / fade).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let hidden = complete + usize::from(partial > 0.0);
        if partial > 0.0 {
            push(
                OPACITY,
                "Opacity",
                "partial",
                [fraction(complete), fraction(hidden)],
                None,
                Some(partial),
            );
        }
        if hidden < count {
            push(OPACITY, "Opacity", "trim", [fraction(hidden), 1.0], None, Some(0.0));
        }
    } else if position.is_none() && shift.is_none() {
        push(POSITION, "Position", "position", selection, None, None);
    }
}

pub(in crate::media) fn migrate_effects(children: &[ProjectNodeRecord]) -> Cow<'_, [ProjectNodeRecord]> {
    let Some(container_index) = children.iter().position(|child| {
        child.node_type == "mapgyver.media.text_effects"
            && child.children.iter().any(|effect| effect.node_type == LEGACY)
    }) else {
        return Cow::Borrowed(children);
    };
    let text = field(children, "parameters")
        .and_then(|parameters| field(&parameters.children, "parameters/text_content"))
        .or_else(|| field(children, "parameters/text_content"));
    let text = match value(text) {
        Some(ParamValue::Str(text)) => text,
        _ => DEFAULT_CONTENT.into(),
    };
    let mut migrated = children.to_vec();
    let container = &mut migrated[container_index];
    for record in std::mem::take(&mut container.children) {
        if record.node_type == LEGACY {
            split_effect(&record, &text, &mut container.children);
        } else {
            container.children.push(record);
        }
    }
    Cow::Owned(migrated)
}
