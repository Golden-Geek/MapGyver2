//! Declarative folding rules for bound clip timelines. The editor always
//! edits the real layer, clip and timing nodes. No alternate score is stored.
use super::{
    AppEngine, AppNode, AuthoredDefinition, ExtensionCatalogContext, Field, LocalId, Node, ParamValue, Schema,
    active_source, field, input::declared_field, keys, string,
};
use golden_core::{extensions::AuthoredField, node::NodeUuid};
use golden_timeline::{
    extensions::TimelineBinding,
    nodes::{CLIP, SequenceNode},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashSet;

type Path = Vec<LocalId>;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Binding {
    layers: Path,
    blocks: Path,
    layer_modes: Vec<LayerMode>,
    block_modes: Vec<BlockMode>,
    target: Option<Path>,
    lookup: Option<Lookup>,
    marker: Option<Path>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct LayerMode {
    value: String,
    by: String,
    label: Option<String>,
    separate: Option<String>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct BlockMode {
    value: String,
    by: String,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Lookup {
    collection: Path,
    key: Path,
    group: Path,
}

pub(super) fn schema() -> Schema {
    let path = || Schema::List {
        min_items: 1,
        max_items: 16,
        item: Box::new(string(64)),
    };
    let optional = |name: &str, schema| Field {
        required: false,
        ..field(name, schema)
    };
    let modes = |fields| Schema::List {
        min_items: 1,
        max_items: 16,
        item: Box::new(Schema::Record { fields }),
    };
    Schema::Record {
        fields: vec![
            field("layers", path()),
            field("blocks", path()),
            field(
                "layerModes",
                modes(vec![
                    field("value", string(96)),
                    field("by", keys(&["all", "partition", "lookup", "target", "source"])),
                    optional("label", string(96)),
                    optional("separate", string(96)),
                ]),
            ),
            field(
                "blockModes",
                modes(vec![
                    field("value", string(96)),
                    field("by", keys(&["all", "markers", "cues", "source"])),
                ]),
            ),
            optional("target", path()),
            optional("marker", path()),
            optional(
                "lookup",
                Schema::Record {
                    fields: vec![
                        field("collection", path()),
                        field("key", path()),
                        field("group", path()),
                    ],
                },
            ),
        ],
    }
}

fn choices<'a>(fields: &[AuthoredField], path: &Path, modes: impl Iterator<Item = &'a str>) -> bool {
    let Some(AuthoredDefinition::Parameter {
        default: ParamValue::Enum(_),
        constraints,
    }) = declared_field(fields, path)
    else {
        return false;
    };
    let mut values = HashSet::new();
    for mode in modes {
        if !values.insert(mode) {
            return false;
        }
    }
    values.len() == constraints.enum_options.len()
        && constraints
            .enum_options
            .iter()
            .all(|o| matches!(&o.value,ParamValue::Enum(v) if values.contains(v.as_str())))
}
fn text(fields: &[AuthoredField], path: &Path) -> bool {
    matches!(
        declared_field(fields, path),
        Some(AuthoredDefinition::Parameter {
            default: ParamValue::Str(_) | ParamValue::Enum(_),
            ..
        })
    )
}

impl Binding {
    pub(super) fn validate(
        &self,
        context: &ExtensionCatalogContext<'_>,
        fields: &[AuthoredField],
        timeline: Option<&TimelineBinding>,
    ) -> Result<(), &'static str> {
        let timeline = timeline.ok_or("Clip layout requires a timeline")?;
        if self.layers == self.blocks
            || !choices(fields, &self.layers, self.layer_modes.iter().map(|m| m.value.as_str()))
            || !choices(fields, &self.blocks, self.block_modes.iter().map(|m| m.value.as_str()))
        {
            return Err("Clip layout choices must cover two distinct enum parameters exactly once");
        }
        let missing = |s: &Option<String>| {
            s.as_deref()
                .is_none_or(|v| v.trim().is_empty() || v.chars().any(char::is_control))
        };
        for mode in &self.layer_modes {
            if matches!(mode.by.as_str(), "all" | "partition") && missing(&mode.label)
                || mode.by == "partition" && missing(&mode.separate)
                || mode.by == "lookup" && self.lookup.is_none()
                || matches!(mode.by.as_str(), "partition" | "lookup" | "target") && self.target.is_none()
            {
                return Err("Incomplete clip layout layer rule");
            }
        }
        if let Some(target) = &self.target {
            let clip = timeline
                .identity_for(CLIP)
                .and_then(|id| context.authored_type(&id.id))
                .ok_or("Missing clip schema")?;
            let Some(AuthoredDefinition::Collection { fields: tracks, .. }) = declared_field(
                &clip.declaration().fields,
                std::slice::from_ref(timeline.track_collection()),
            ) else {
                return Err("Missing clip layout tracks");
            };
            if !text(tracks, target) {
                return Err("Clip layout target requires a text or enum track parameter");
            }
        }
        if let Some(lookup) = &self.lookup {
            let Some(AuthoredDefinition::Collection { fields: rows, .. }) = declared_field(fields, &lookup.collection)
            else {
                return Err("Clip layout lookup requires a collection");
            };
            if !text(rows, &lookup.key) || !text(rows, &lookup.group) {
                return Err("Clip grouping requires text or enum row parameters");
            }
        }
        if let Some(marker) = &self.marker {
            let cue = timeline
                .identity_for("golden.timeline.cue")
                .and_then(|id| context.authored_type(&id.id))
                .ok_or("Missing cue schema")?;
            if !matches!(
                declared_field(&cue.declaration().fields, marker),
                Some(AuthoredDefinition::Parameter {
                    default: ParamValue::Bool(_),
                    ..
                })
            ) {
                return Err("Clip layout marker requires a boolean cue parameter");
            }
        } else if self.block_modes.iter().any(|mode| mode.by == "markers") {
            return Err("Marker grouping requires a cue marker");
        }
        Ok(())
    }
}

pub(in crate::media) fn inspect(engine: &AppEngine, payload: &Value) -> Result<Value, String> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Request {
        sequence: NodeUuid,
    }
    let request = Request::deserialize(payload).map_err(|e| e.to_string())?;
    let seq = engine
        .node_id_by_uuid(request.sequence)
        .and_then(|id| engine.nodes.get(id))
        .and_then(|n| n.as_any().downcast_ref::<SequenceNode>())
        .ok_or("Missing sequence")?;
    let Some(AppNode::Media(media)) = seq.node_data().parent.and_then(|id| engine.nodes.get(id)) else {
        return Ok(Value::Null);
    };
    let Some((settings, source, _)) = active_source(engine, media) else {
        return Ok(Value::Null);
    };
    let Some(layout) = source.clip_layout else {
        return Ok(Value::Null);
    };
    let owner = media.extension_source().ok_or("Missing clip source")?;
    let bound = seq
        .timeline_binding()
        .filter(|binding| binding.belongs_to(&owner))
        .ok_or("Timeline binding changed")?;
    Ok(
        json!({"settings":engine.nodes.get(settings).ok_or("Missing settings")?.node_data().meta.uuid,
              "tracks":bound.track_collection(),"layout":layout}),
    )
}
