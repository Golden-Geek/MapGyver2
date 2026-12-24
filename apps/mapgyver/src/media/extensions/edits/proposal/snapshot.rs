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

struct Payload {
    kind: &'static str,
    uuid: NodeUuid,
    identity: AuthoredTypeIdentity,
    item: Option<NodeUuid>,
}

#[derive(Default)]
pub(super) struct Bindings {
    roots: Vec<Payload>,
    handles: BTreeMap<LocalId, NodeUuid>,
    owners: BTreeMap<LocalId, usize>,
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
        let changes = policy.decode(changes, &kinds)?;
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

    pub(super) fn describe(
        &self,
        engine: &AppEngine,
        created: &BTreeMap<LocalId, NodeUuid>,
        prior_addresses: Option<&BTreeMap<NodeUuid, Value>>,
    ) -> Result<Snapshot, String> {
        let mut view = Snapshot {
            handles: self
                .handles
                .iter()
                .chain(created)
                .map(|(h, u)| (*u, h.clone()))
                .collect(),
            ..Default::default()
        };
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
}

impl Snapshot {
    pub fn data(&self) -> Value {
        json!({"items":self.items,"fields":self.fields})
    }

    fn visit(&mut self, engine: &AppEngine, id: NodeId, mut item: Value) -> Result<(), String> {
        let node = engine.nodes.get(id).ok_or("Missing proposal item")?;
        let meta = &node.node_data().meta;
        let handle = self.handles.get(&meta.uuid).ok_or("Unknown proposal item")?.clone();
        item["handle"] = json!(handle);
        item["label"] = json!(meta.label);
        item["enabled"] = json!(meta.enabled);
        self.addresses.insert(meta.uuid, json!({"handle":handle,"fields":[]}));
        self.items.push(item);
        let mut pending = vec![(id, Vec::<String>::new())];
        while let Some((id, path)) = pending.pop() {
            for field in children(engine, id) {
                let meta = &field.node_data().meta;
                let folder = field.as_any().downcast_ref::<Folder>();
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
