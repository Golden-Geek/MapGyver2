//! Bind opaque handles only to the declared settings and timeline payloads.
//! A field path stops at a collection. Each row or group starts a new path.
use super::*;
use golden_core::{
    extensions::{
        AuthoredTypeIdentity,
        structural::{Change, Root, Scope},
    },
    node::Folder,
};
use golden_timeline::nodes::{BlockNode, ClipLayerNode, ClipNode, CueNode, SequenceNode};
use std::collections::BTreeSet;

#[derive(Clone)]
struct Payload {
    kind: &'static str,
    uuid: NodeUuid,
    identity: AuthoredTypeIdentity,
    item: Option<NodeUuid>,
}

#[derive(Clone, Default)]
pub(super) struct Bindings {
    roots: Vec<Payload>,
    handles: BTreeMap<LocalId, NodeUuid>,
    owners: BTreeMap<LocalId, usize>,
    appended: BTreeSet<LocalId>,
}

impl Bindings {
    pub(super) fn capture(
        engine: &AppEngine,
        policy: &Policy,
        settings: NodeId,
        sequence: Option<&SequenceNode>,
    ) -> Result<Self, String> {
        let mut result = Self::default();
        let mut root = |kind, id: NodeId, item| -> Result<(), String> {
            let node = engine.nodes.get(id).ok_or("Missing proposal root")?;
            let identity = engine
                .authored_extension_type(id)
                .ok_or("Missing authored schema")?
                .clone();
            let index = result.roots.len();
            result.roots.push(Payload {
                kind,
                uuid: node.node_data().meta.uuid,
                identity,
                item,
            });
            let mut queue = vec![id];
            while let Some(next) = queue.pop() {
                let n = engine.nodes.get(next).ok_or("Missing proposal item")?;
                let Some(folder) = n.as_any().downcast_ref::<Folder>() else {
                    continue;
                };
                if next == id || folder.is_authored_row() || folder.is_authored_row_folder() {
                    let handle: LocalId = if next == settings {
                        "settings".to_owned()
                    } else {
                        format!("i{}", result.handles.len())
                    }
                    .parse()
                    .map_err(|_| "Invalid host handle")?;
                    result.owners.insert(handle.clone(), index);
                    result.handles.insert(handle, n.node_data().meta.uuid);
                    if result.handles.len() > 4096 {
                        return Err("Too many proposal handles".into());
                    }
                }
                queue.extend(children(engine, next).map(Node::id));
            }
            Ok(())
        };
        let allowed = |name: &str| policy.roots.iter().any(|r| r == name);
        if allowed("settings") {
            root("settings", settings, None)?;
        }
        if let Some(seq) = sequence {
            let binding = seq.timeline_binding().ok_or("Missing timeline binding")?;
            let mut queue = vec![seq.id()];
            while let Some(id) = queue.pop() {
                for n in children(engine, id) {
                    let kind = if n.as_any().is::<ClipNode>() {
                        "clip"
                    } else if n.as_any().is::<ClipLayerNode>() {
                        "layer"
                    } else if n.as_any().is::<CueNode>() {
                        "cue"
                    } else if engine.authored_extension_type(n.id()).is_some() {
                        continue;
                    } else {
                        queue.push(n.id());
                        continue;
                    };
                    if allowed(kind) {
                        root(kind, binding.fields(engine, n.id())?, Some(n.node_data().meta.uuid))?;
                    }
                    if kind == "layer" {
                        queue.push(n.id());
                    }
                }
            }
        }
        Ok(result)
    }

    pub(super) fn decode(&self, policy: &Policy, changes: &Value) -> Result<(Scope, Vec<Change>), String> {
        let kinds = self
            .owners
            .iter()
            .map(|(h, &i)| (h.clone(), self.roots[i].kind.to_owned()))
            .collect();
        let changes = policy.decode_checked(changes, &kinds)?;
        // Limit Golden's editable scope to roots actually used by this change.
        // The enclosing review context retains the other clips for evaluation.
        let mut ids = BTreeSet::new();
        let mut handles = BTreeMap::new();
        let mut use_handle = |h: &LocalId| {
            if let Some(&i) = self.owners.get(h) {
                ids.insert(i);
                handles.insert(h.clone(), self.handles[h]);
            }
        };
        for change in &changes {
            match change {
                Change::Create { parent, .. } => use_handle(&parent.handle),
                Change::Delete(handle) | Change::Rename(handle, _) => use_handle(handle),
                Change::Move { handle, parent, after } => {
                    use_handle(handle);
                    use_handle(&parent.handle);
                    if let Some(h) = after {
                        use_handle(h);
                    }
                }
                Change::Reference(at, to) => {
                    use_handle(&at.handle);
                    if let Some(path) = to {
                        use_handle(&path.handle);
                    }
                }
                Change::Bind { anchor, member } => {
                    use_handle(&anchor.handle);
                    use_handle(&member.handle);
                }
                Change::Set(at, _) | Change::Enable(at, _) => use_handle(&at.handle),
            }
        }
        let existing_roots = self.roots.len() - self.appended.len();
        if ids.range(..existing_roots).count() > 32 {
            return Err("Too many existing proposal roots".into());
        }
        for handle in &self.appended {
            ids.insert(self.owners[handle]);
            handles.insert(handle.clone(), self.handles[handle]);
        }
        let roots = ids
            .into_iter()
            .map(|i| {
                let p = &self.roots[i];
                Root {
                    uuid: p.uuid,
                    identity: p.identity.clone(),
                    writable: true,
                }
            })
            .collect();
        Ok((Scope { roots, handles }, changes))
    }

    pub(super) fn append_root(
        &mut self,
        kind: &'static str,
        handle: LocalId,
        uuid: NodeUuid,
        identity: AuthoredTypeIdentity,
        item: NodeUuid,
    ) -> Result<(), String> {
        if self.handles.contains_key(&handle) {
            return Err(format!("Duplicate timeline handle {handle}"));
        }
        if self.handles.len() >= 4096 {
            return Err("Too many proposal handles".into());
        }
        self.owners.insert(handle.clone(), self.roots.len());
        self.handles.insert(handle.clone(), uuid);
        self.appended.insert(handle);
        self.roots.push(Payload {
            kind,
            uuid,
            identity,
            item: Some(item),
        });
        Ok(())
    }

    pub(super) fn describe(
        &self,
        engine: &AppEngine,
        created: &BTreeMap<LocalId, NodeUuid>,
        prior_addresses: Option<&BTreeMap<NodeUuid, Value>>,
        include_effective_enabled: bool,
    ) -> Result<Snapshot, String> {
        let mut view = Snapshot {
            handles: self
                .handles
                .iter()
                .chain(created)
                .map(|(h, u)| (*u, h.clone()))
                .collect(),
            include_effective_enabled,
            ..Default::default()
        };
        view.used_handles.extend(view.handles.values().cloned());
        for root in &self.roots {
            let id = engine.node_id_by_uuid(root.uuid).ok_or("Missing proposal root")?;
            let mut item = json!({"root":root.kind,"branch":"root","schema":root.identity.id});
            if let Some(owner) = root.item {
                let node = engine
                    .node_id_by_uuid(owner)
                    .and_then(|id| engine.nodes.get(id))
                    .ok_or("Missing timeline item")?;
                item["ownerLabel"] = json!(node.node_data().meta.label);
                if let Some(cue) = node.as_any().downcast_ref::<CueNode>() {
                    item["timeNs"] = json!(cue.cue().time.to_string());
                }
                if let Some(clip) = node.as_any().downcast_ref::<ClipNode>() {
                    if view
                        .handles
                        .get(&root.uuid)
                        .is_some_and(|handle| self.appended.contains(handle))
                        && let Some(layer) = node.node_data().parent.and_then(|id| engine.nodes.get(id))
                    {
                        item["layerLabel"] = json!(layer.node_data().meta.label);
                    }
                    let timing = clip
                        .timing_id()
                        .and_then(|id| engine.nodes.get(id))
                        .and_then(|n| n.as_any().downcast_ref::<BlockNode>())
                        .ok_or("Missing clip timing")?
                        .block();
                    item["startNs"] = json!(timing.start.to_string());
                    item["lengthNs"] = json!(timing.length.to_string());
                }
            }
            view.visit(engine, id, item)?;
        }
        for (index, target) in view.links.drain(..) {
            // A rejected removal can leave the same reference on a surviving
            // row. Preserve its captured address so it reads as a conflict
            // rather than as an assignment to the reference field.
            let address = view.addresses.get(&target).or_else(|| prior_addresses?.get(&target));
            let value = match address {
                Some(at) => json!({"kind":"reference","target":at}),
                None => json!({"kind":"reference","unavailable":true}),
            };
            view.fields[index]["value"] = value;
        }
        Ok(view)
    }
}

#[derive(Default)]
pub(super) struct Snapshot {
    pub handles: BTreeMap<NodeUuid, LocalId>,
    pub(super) addresses: BTreeMap<NodeUuid, Value>,
    links: Vec<(usize, NodeUuid)>,
    items: Vec<Value>,
    fields: Vec<Value>,
    used_handles: BTreeSet<LocalId>,
    next_default: usize,
    include_effective_enabled: bool,
}

impl Snapshot {
    pub fn data(&self) -> Value {
        json!({"items":self.items,"fields":self.fields})
    }

    pub(super) fn pose_selection<'a>(&'a self, selected: &[NodeUuid]) -> Vec<(NodeUuid, &'a LocalId)> {
        let mut seen = BTreeSet::new();
        selected
            .iter()
            .filter(|&&id| seen.insert(id))
            .filter_map(|id| self.handles.get(id).map(|handle| (*id, handle)))
            .collect()
    }

    fn visit(&mut self, engine: &AppEngine, id: NodeId, mut item: Value) -> Result<(), String> {
        let node = engine.nodes.get(id).ok_or("Missing proposal item")?;
        let meta = &node.node_data().meta;
        let handle = self.handles.get(&meta.uuid).ok_or("Unknown proposal item")?.clone();
        item["handle"] = json!(handle);
        item["label"] = json!(meta.label);
        item["enabled"] = json!(meta.enabled);
        if self.include_effective_enabled {
            item["effectiveEnabled"] = json!(node.node_data().effective_enabled);
        }
        self.addresses.insert(meta.uuid, json!({"handle":handle,"fields":[]}));
        self.items.push(item);
        let mut pending = vec![(id, Vec::<String>::new())];
        while let Some((id, path)) = pending.pop() {
            for field in children(engine, id) {
                let meta = &field.node_data().meta;
                let folder = field.as_any().downcast_ref::<Folder>();
                if folder.is_some_and(|folder| folder.is_authored_row() || folder.is_authored_row_folder())
                    && !self.handles.contains_key(&meta.uuid)
                {
                    // Minimum and initial rows in a new payload are visible
                    // in the review. Their handles are presentation-only.
                    loop {
                        let alias = format!("default-row-{}", self.next_default)
                            .parse::<LocalId>()
                            .map_err(|error| error.to_string())?;
                        self.next_default += 1;
                        if self.used_handles.insert(alias.clone()) {
                            self.handles.insert(meta.uuid, alias);
                            break;
                        }
                    }
                }
                if self.handles.contains_key(&meta.uuid) {
                    let branch = if folder.is_some_and(Folder::is_authored_row_folder) {
                        "folder"
                    } else {
                        "row"
                    };
                    self.visit(
                        engine,
                        field.id(),
                        json!({"branch":branch,"parent":{"handle":handle,"fields":path}}),
                    )?;
                    continue;
                }
                let mut next = path.clone();
                next.push(meta.decl_id.0.to_string());
                let at = json!({"handle":handle,"fields":next});
                self.addresses.insert(meta.uuid, at.clone());
                if folder.is_some() {
                    pending.push((field.id(), next));
                }
                let Some(param) = field.engine_param_snapshot() else {
                    continue;
                };
                let value = match param.value {
                    ParamValue::Reference(link) => {
                        if !link.is_empty() {
                            self.links.push((self.fields.len(), link.uuid()));
                        }
                        json!({"kind":"reference"})
                    }
                    ParamValue::Bytes(_) | ParamValue::File(_) | ParamValue::CssValue(_) | ParamValue::Trigger() => {
                        continue;
                    }
                    v => {
                        let tagged = json!(v);
                        let (key, value) = tagged
                            .as_object()
                            .and_then(|o| o.iter().next())
                            .ok_or("Invalid field value")?;
                        json!({"kind":key.to_ascii_lowercase(),"value":value})
                    }
                };
                self.fields
                    .push(json!({"at":at,"label":meta.label,"value":value,"readOnly":param.read_only}));
            }
        }
        Ok(())
    }
}

pub(super) fn sample_frames(sampling: PoseSampling, at: u64, timing: Option<(u32, u64)>) -> Vec<(Option<u64>, u64)> {
    let Some((fps, duration)) = timing else {
        return vec![(None, at)];
    };
    const NANOS: u128 = 1_000_000_000;
    let fps = u128::from(fps);
    let frame_at = |time| ((u128::from(time) * fps + NANOS / 2) / NANOS) as u64;
    let last = frame_at(duration);
    let start = frame_at(at).min(last);
    let span = (u64::from(sampling.span_seconds) * fps as u64).min(last - start);
    let segments = u64::from(sampling.count - 1).min(span);
    let divisor = segments.max(1);
    (0..=segments)
        .map(|index| {
            let frame = start + (span * index + divisor / 2) / divisor;
            let nanos = (u128::from(frame) * NANOS + fps / 2) / fps;
            (Some(frame), nanos.min(u128::from(duration)) as u64)
        })
        .collect()
}

pub(super) fn omit_empty_pose_fields(samples: &mut Value) {
    fn omit(object: &mut Value, key: &str) {
        if object[key].is_null()
            && let Some(object) = object.as_object_mut()
        {
            object.remove(key);
        }
    }
    for sample in samples.as_array_mut().into_iter().flatten() {
        omit(sample, "frame");
        if let Some(camera) = sample.get_mut("camera") {
            omit(camera, "fov");
        }
        for selected in sample["selection"].as_array_mut().into_iter().flatten() {
            omit(selected, "bounds");
        }
    }
}

pub(super) fn tool_input(before: &Value, tracks: Option<(&LocalId, &[crate::media::source_contract::Path])>) -> Value {
    let mut input = before.clone();
    let Some((collection, paths)) = tracks else {
        return input;
    };
    let Some(items) = before["items"].as_array() else {
        return input;
    };
    let mut clips = BTreeSet::new();
    let mut track_items = BTreeSet::new();
    // The captured items are ordered parent-first. Track groups and nested
    // authored rows inherit the input projection of their owning track.
    for item in items {
        let Some(handle) = item["handle"].as_str() else {
            continue;
        };
        if item["root"] == "clip" {
            clips.insert(handle);
        } else if let Some(parent) = item["parent"]["handle"].as_str()
            && (track_items.contains(parent)
                || (clips.contains(parent) && item["parent"]["fields"][0] == collection.as_str()))
        {
            track_items.insert(handle);
        }
    }
    if let Some(fields) = input["fields"].as_array_mut() {
        fields.retain(|field| {
            let at = &field["at"];
            if !at["handle"].as_str().is_some_and(|handle| track_items.contains(handle)) {
                return true;
            }
            at["fields"].as_array().is_some_and(|fields| {
                paths.iter().any(|path| {
                    path.len() == fields.len()
                        && path
                            .iter()
                            .zip(fields)
                            .all(|(id, field)| field.as_str() == Some(id.as_str()))
                })
            })
        });
    }
    input
}
