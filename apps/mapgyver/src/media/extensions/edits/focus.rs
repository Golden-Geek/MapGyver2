//! A focused patch updates existing parameters by local row UUID and field.
//! No provider can supply a node address, a replacement collection or a layer.
use super::super::{
    AuthoredDefinition, ContractKey, ExtensionCatalogContext, Field, Schema, field, geometry,
    input::{declared_field, live_field},
    string,
};
use super::{AppEngine, Edit, LocalId, Node, NodeId, ParamValue, SequenceNode, Value, children, json};
use golden_core::{
    extensions::{AuthoredField, ServiceEffect, ServiceExecution},
    node::{Folder, NodeUuid},
    parameter::ParameterEventBehaviour,
};
use golden_timeline::nodes::{BlockNode, CLIP, ClipLayerNode, ClipNode, GroupNode};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::media::extensions) struct Binding {
    pub(in crate::media::extensions) service: ContractKey,
    collection: Vec<LocalId>,
    key: Option<LocalId>,
    group: Option<LocalId>,
    context: Option<Vec<LocalId>>,
    fields: Vec<LocalId>,
    tracks: Option<Tracks>,
    baseline: Option<Baseline>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Baseline {
    collection: Vec<LocalId>,
    key: LocalId,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Tracks {
    target: LocalId,
    property: LocalId,
    fields: Vec<LocalId>,
}

pub(in crate::media::extensions) fn schema() -> Schema {
    let list = || Schema::List {
        min_items: 1,
        max_items: 16,
        item: Box::new(string(64)),
    };
    let optional = |name, ty| Field {
        required: false,
        ..field(name, ty)
    };
    Schema::Record {
        fields: vec![
            field("service", string(192)),
            field("collection", list()),
            optional("key", string(64)),
            optional("group", string(64)),
            optional("context", list()),
            optional(
                "baseline",
                Schema::Record {
                    fields: vec![field("collection", list()), field("key", string(64))],
                },
            ),
            field("fields", list()),
            optional(
                "tracks",
                Schema::Record {
                    fields: vec![
                        field("target", string(64)),
                        field("property", string(64)),
                        field("fields", list()),
                    ],
                },
            ),
        ],
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Patch {
    scope: Vec<NodeUuid>,
    changes: Vec<Change>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    slot: usize,
    field: LocalId,
    before: ParamValue,
    value: ParamValue,
}

fn check(fields: &[AuthoredField], names: &[LocalId], selectors: &[&LocalId]) -> Result<(), &'static str> {
    let mut keys = HashSet::new();
    for key in selectors {
        if !matches!(
            declared_field(fields, std::slice::from_ref(*key)),
            Some(AuthoredDefinition::Parameter {
                default: ParamValue::Str(_) | ParamValue::Enum(_),
                ..
            })
        ) {
            return Err("Focus labels must be text or enum parameters");
        }
    }
    for name in names {
        if !keys.insert(name.as_str())
            || !matches!(
                declared_field(fields, std::slice::from_ref(name)),
                Some(AuthoredDefinition::Parameter {
                    default: ParamValue::Int(_)
                        | ParamValue::Float(_)
                        | ParamValue::Vec2(..)
                        | ParamValue::Vec3(..)
                        | ParamValue::Color(..),
                    ..
                })
            )
        {
            return Err("Focus fields must name distinct required numeric, vector or color parameters");
        }
    }
    Ok(())
}

struct Row<'a> {
    id: NodeId,
    fields: &'a [LocalId],
    timing: Option<(NodeUuid, f64, f64)>,
}

impl Row<'_> {
    fn field(&self, engine: &AppEngine, geometry: Option<&geometry::Binding>, field: &LocalId) -> Option<NodeId> {
        if self.timing.is_some()
            && let Some(id) = geometry.and_then(|layout| layout.track_field(engine, self.id, field))
        {
            return Some(id);
        }
        live_field(engine, self.id, std::slice::from_ref(field))
    }
}

impl Binding {
    pub(in crate::media::extensions) fn validate(
        &self,
        context: &ExtensionCatalogContext<'_>,
        fields: &[AuthoredField],
        timeline: Option<&golden_timeline::extensions::TimelineBinding>,
    ) -> Result<(), &'static str> {
        let service = context
            .artifact()
            .manifest()
            .publishes_services
            .iter()
            .find(|s| {
                s.key == self.service && s.execution == ServiceExecution::QuickJs && s.effect == ServiceEffect::ReadOnly
            })
            .ok_or("Focused edits need a package read-only service")?;
        let scope = service
            .methods
            .iter()
            .find(|m| m.id.as_str() == "prepare")
            .map(|m| &m.scope);
        if !["prepare", "finish", "compose-generation"].iter().all(|id| {
            service
                .methods
                .iter()
                .any(|m| m.id.as_str() == *id && Some(&m.scope) == scope)
        }) {
            return Err("Focus methods must share one permission scope");
        }
        let Some(AuthoredDefinition::Collection { fields: rows, .. }) = declared_field(fields, &self.collection) else {
            return Err("Missing focus collection");
        };
        if let Some(baseline) = &self.baseline {
            let Some(AuthoredDefinition::Collection { fields: keys, .. }) =
                declared_field(fields, &baseline.collection)
            else {
                return Err("Missing generation baseline collection");
            };
            if self.context.is_none() || self.collection == baseline.collection {
                return Err("Generation context needs context fields and a distinct baseline collection");
            }
            check(keys, &[], &[&baseline.key])?;
        }
        // Context fields describe the selection or an explicitly shared snapshot. They are never writable.
        let mut fields = self.fields.clone();
        if let Some(context) = &self.context {
            fields.extend(context.iter().cloned());
        }
        check(rows, &fields, &self.key.iter().chain(&self.group).collect::<Vec<_>>())?;
        if let Some(tracks) = &self.tracks {
            let timeline = timeline.ok_or("Missing focus timeline")?;
            let clip = timeline
                .identity_for(CLIP)
                .and_then(|id| context.authored_type(&id.id))
                .ok_or("Missing bound clip fields")?;
            let Some(AuthoredDefinition::Collection { fields, .. }) = declared_field(
                &clip.declaration().fields,
                std::slice::from_ref(timeline.track_collection()),
            ) else {
                return Err("Missing bound track collection");
            };
            check(fields, &tracks.fields, &[&tracks.target, &tracks.property])?;
        }
        Ok(())
    }

    fn rows(&self, engine: &AppEngine, root: NodeId, sequence: Option<&SequenceNode>) -> Result<Vec<Row<'_>>, String> {
        let collection = live_field(engine, root, &self.collection).ok_or("Missing focus collection")?;
        let mut rows = engine
            .authored_collection_rows(collection)
            .map(|row| Row {
                id: row.id(),
                fields: &self.fields,
                timing: None,
            })
            .collect::<Vec<_>>();
        let Some(tracks) = &self.tracks else { return Ok(rows) };
        let seq = sequence.ok_or("Missing focus timeline")?;
        let binding = seq.timeline_binding().ok_or("Missing timeline binding")?;
        let mut pending = vec![seq.id()];
        while let Some(parent) = pending.pop() {
            for layer in children(engine, parent) {
                if layer.as_any().is::<GroupNode>() {
                    pending.push(layer.id());
                    continue;
                }
                if !layer.as_any().is::<ClipLayerNode>() {
                    continue;
                }
                for clip in children(engine, layer.id()).filter_map(|n| n.as_any().downcast_ref::<ClipNode>()) {
                    let block = clip
                        .timing_id()
                        .and_then(|id| engine.nodes.get(id))
                        .and_then(|n| n.as_any().downcast_ref::<BlockNode>())
                        .ok_or("Missing clip timing")?
                        .block();
                    for row in children(engine, binding.tracks(engine, clip.id())?) {
                        rows.push(Row {
                            id: row.id(),
                            fields: &tracks.fields,
                            timing: Some((
                                clip.node_data().meta.uuid,
                                block.start as f64 / 1e9,
                                block.length as f64 / 1e9,
                            )),
                        });
                    }
                }
            }
        }
        Ok(rows)
    }

    /// Previous keys stay in the local dialog. Only the resulting delta is shared on opt-in.
    pub(super) fn baseline(&self, engine: &AppEngine, root: NodeId) -> Result<Option<Vec<String>>, String> {
        let Some(binding) = &self.baseline else { return Ok(None) };
        let parent = live_field(engine, root, &binding.collection).ok_or("Missing generation baseline")?;
        engine
            .authored_collection_rows(parent)
            .map(|row| {
                let id =
                    live_field(engine, row.id(), std::slice::from_ref(&binding.key)).ok_or("Missing baseline key")?;
                match engine
                    .nodes
                    .get(id)
                    .and_then(|n| n.engine_param_snapshot())
                    .map(|p| p.value)
                {
                    Some(ParamValue::Str(s) | ParamValue::Enum(s)) => Ok(s),
                    _ => Err("Invalid generation baseline key".into()),
                }
            })
            .collect::<Result<Vec<_>, _>>()
            .map(Some)
    }

    pub(super) fn snapshot(
        &self,
        engine: &AppEngine,
        root: NodeId,
        sequence: Option<&SequenceNode>,
        geometry: Option<&geometry::Binding>,
    ) -> Result<Value, String> {
        let mut result = vec![];
        for row in self.rows(engine, root, sequence)? {
            let node = engine.nodes.get(row.id).ok_or("Missing focus row")?.node_data();
            let meta = &node.meta;
            let read = |field: &LocalId| -> Result<ParamValue, String> {
                let id = row.field(engine, geometry, field).ok_or("Missing focused parameter")?;
                Ok(engine
                    .nodes
                    .get(id)
                    .and_then(|n| n.engine_param_snapshot())
                    .ok_or("Missing focused value")?
                    .value)
            };
            let name = |field: &LocalId| match read(field)? {
                ParamValue::Str(s) | ParamValue::Enum(s) => Ok(s),
                _ => Err(String::from("Missing focus label")),
            };
            let mut item = json!({"id":meta.uuid,"label":meta.label,"values":{}});
            if let Some((clip, start, duration)) = row.timing {
                let t = self.tracks.as_ref().ok_or("Missing tracks")?;
                item["clip"] = json!(clip);
                item["name"] = json!(name(&t.target)?);
                item["property"] = json!(name(&t.property)?);
                if let Some(blend) = geometry.and_then(|layout| layout.track_blend(engine, row.id)) {
                    item["blend"] = json!(blend);
                }
                item["start"] = json!(start);
                item["duration"] = json!(duration);
            } else {
                let mut folders = Vec::new();
                let mut parent = node.parent;
                while let Some(folder) = parent
                    .and_then(|id| engine.nodes.get(id))
                    .and_then(|node| node.as_any().downcast_ref::<Folder>())
                    .filter(|folder| folder.is_authored_row_folder())
                {
                    let node = folder.node_data();
                    folders.push(json!({"id": node.meta.uuid, "label": node.meta.label}));
                    parent = node.parent;
                }
                if !folders.is_empty() {
                    folders.reverse();
                    item["folders"] = json!(folders);
                }
                if let Some(context) = &self.context {
                    item["enabled"] = json!(
                        engine
                            .nodes
                            .get(row.id)
                            .ok_or("Missing focus row")?
                            .node_data()
                            .effective_enabled
                    );
                    item["context"] = json!({});
                    for field in context {
                        item["context"][field.as_str()] = json!(read(field)?);
                    }
                }
                item["name"] = json!(
                    self.key
                        .as_ref()
                        .map(name)
                        .transpose()?
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or_else(|| meta.label.to_string())
                );
                if let Some(group) = &self.group {
                    item["group"] = json!(name(group)?);
                }
            }
            for field in row.fields {
                item["values"][field.as_str()] = json!(read(field)?);
            }
            result.push(item);
        }
        Ok(Value::Array(result))
    }

    pub(super) fn prepare(
        &self,
        engine: &AppEngine,
        root: NodeId,
        sequence: Option<&SequenceNode>,
        geometry: Option<&geometry::Binding>,
        patch: Patch,
    ) -> Result<Vec<Edit>, String> {
        let rows = self.rows(engine, root, sequence)?;
        let mut index = HashMap::new();
        for row in rows {
            index.insert(
                engine
                    .nodes
                    .get(row.id)
                    .ok_or("Missing focus row")?
                    .node_data()
                    .meta
                    .uuid,
                row,
            );
        }
        let mut ids = HashSet::new();
        if patch.changes.is_empty()
            || patch.scope.is_empty()
            || patch.scope.iter().any(|id| !index.contains_key(id) || !ids.insert(*id))
        {
            return Err("Missing, duplicate or unknown focus target".into());
        }
        let mut touched = HashSet::new();
        let mut values = vec![];
        for change in patch.changes {
            let row = &index[patch
                .scope
                .get(change.slot)
                .ok_or("Change outside the selected scope")?];
            if !row.fields.contains(&change.field) {
                return Err("Field outside the selected scope".into());
            }
            let id = row
                .field(engine, geometry, &change.field)
                .ok_or("Missing focus field")?;
            if !touched.insert(id) {
                return Err("Duplicate focus field".into());
            }
            let node = engine.nodes.get(id).ok_or("Missing focus node")?;
            let current = node.engine_param_snapshot().ok_or("Missing parameter")?.value;
            if current != change.before
                || current == change.value
                || std::mem::discriminant(&current) != std::mem::discriminant(&change.value)
                || node.engine_prepare_param_value(change.value.clone())? != change.value
            {
                return Err("Focused value changed, unchanged or outside its constraints".into());
            }
            values.push((id, change.value));
        }
        Ok(vec![Edit::SetParamsAtomic {
            values,
            behaviour: ParameterEventBehaviour::Append,
        }])
    }
}
