//! Resolve structural actions from the installed graph, never client-supplied
//! destinations. The application operation owns the atomic history journal.
use super::{AppEngine, AppNode, Edit, MediaId, Node, NodeId, ParamValue, Value, authoring, children, json, target};
use crate::media::{
    extensions::{
        active_source,
        geometry::{
            MAX_DEPTH,
            pose::{Clock, Sample, Values},
        },
        input::live_field,
        source_contract::Geometry,
    },
    sequence::animation::{MAX_LANES, lanes},
};
use golden_core::{
    app::ProjectNode,
    node::{NodeReference, NodeUuid},
    parameter::ParameterEventBehaviour,
    ui_sync::UiDuplicateNodeSpec,
};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};

mod group;
mod index;
mod keys;

#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "camelCase")]
enum Mode {
    Duplicate,
    Subtree,
    Retain,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    media: MediaId,
    guard: Value,
    at: String,
    row: NodeUuid,
    mode: Mode,
    review: Option<Value>,
}

fn ancestors(engine: &AppEngine, node: NodeId) -> impl Iterator<Item = NodeId> + '_ {
    std::iter::successors(Some(node), |id| engine.nodes.get(*id)?.node_data().parent)
}

// The generic tree must not silently remove a rig via a row or one of its
// folders. Removing the owning media still uses normal media policy.
pub(in crate::media) fn validate_removals(engine: &AppEngine, selected: &HashSet<NodeId>) -> Result<(), String> {
    let mut checked = HashSet::new();
    for &id in selected {
        let Some(media) = ancestors(engine, id).find_map(|p| match engine.nodes.get(p) {
            Some(AppNode::Media(media)) => Some(media),
            _ => None,
        }) else {
            continue;
        };
        if !checked.insert(media.id()) || ancestors(engine, media.id()).any(|p| selected.contains(&p)) {
            continue;
        }
        let Ok((root, source, _)) = active_source(engine, media) else {
            continue;
        };
        let Some(graph) = source.graph.filter(|g| g.spatial.is_some()) else {
            continue;
        };
        let Some(collection) = graph.collection.and_then(|path| live_field(engine, root, &path)) else {
            continue;
        };
        if engine
            .authored_collection_rows(collection)
            .any(|row| ancestors(engine, row.id()).any(|p| selected.contains(&p)))
        {
            return Err("Use Delete in the 3D Editor to review the assembly and its tracks".into());
        }
    }
    Ok(())
}

fn identity(engine: &AppEngine, id: NodeId) -> NodeUuid {
    engine
        .nodes
        .get(id)
        .expect("live assembly member")
        .node_data()
        .meta
        .uuid
}

fn describe(engine: &AppEngine, id: NodeId) -> Value {
    let mut labels = ancestors(engine, id)
        .take_while(|p| *p != engine.root)
        .map(|p| engine.nodes.get(p).unwrap().node_data().meta.label.as_str())
        .collect::<Vec<_>>();
    labels.reverse();
    json!({"id":identity(engine,id),"label":labels.last(),"path":labels.join(" / ")})
}

fn include(engine: &AppEngine, root: NodeId, ids: &mut HashSet<NodeUuid>) {
    include_until(engine, root, ids, |_| false);
}

fn include_until(engine: &AppEngine, root: NodeId, ids: &mut HashSet<NodeUuid>, skip: impl Fn(NodeId) -> bool) {
    let mut pending = vec![root];
    while let Some(node) = pending.pop() {
        ids.insert(identity(engine, node));
        pending.extend(children(engine, node).map(Node::id).filter(|child| !skip(*child)));
    }
}

struct Plan {
    geometry: Geometry,
    media: NodeId,
    at: u64,
    roots: Vec<NodeId>,
    changes: Vec<(NodeId, ParamValue)>,
    moves: Vec<Edit>,
    copy_keys: Vec<(NodeUuid, ParamValue)>,
    copy_index: index::Plan,
    review: Value,
}

impl Request {
    fn plan(&self, engine: &AppEngine) -> Result<Plan, String> {
        let t = target(engine, self.media)?;
        if self.guard != t.guard {
            return Err("The assembly changed. Review it again.".into());
        }
        let geometry = t.graph.ok_or("Missing spatial graph")?;
        let (media, _) = authoring::media(engine, self.media)?;
        let at = geometry.edit_time(engine, media, &self.at)?;
        let graph = geometry.compile_pose(engine, media, MAX_DEPTH)?;
        let root = graph.index(self.row).ok_or("Unknown assembly member")?;
        if graph.rows()[root].spatial.is_none() {
            return Err("This collection has no spatial binding".into());
        }
        let mut selected = HashSet::new();
        let mut pending = vec![root];
        while let Some(i) = pending.pop() {
            selected.insert(graph.rows()[i].uuid);
            if self.mode != Mode::Retain {
                pending.extend(graph.children(i));
            }
        }
        let mut roots = graph
            .rows()
            .iter()
            .filter(|row| selected.contains(&row.uuid))
            .map(|row| row.node)
            .collect::<Vec<_>>();
        let spatial_count = roots.len();
        let rows: Vec<_> = roots.iter().map(|&id| describe(engine, id)).collect();
        let tracks = geometry.assembly_tracks(engine, media, &selected)?;
        let mut clips = HashSet::new();
        for track in &tracks {
            clips.insert(track.clip);
            roots.push(track.row);
        }
        let mut ids = HashSet::new();
        let retained_children = if self.mode == Mode::Retain && graph.node_hierarchy().is_some() {
            graph.children(root).iter().map(|&i| graph.rows()[i].node).collect()
        } else {
            HashSet::new()
        };
        for &id in &roots {
            include_until(engine, id, &mut ids, |child| retained_children.contains(&child));
        }
        let mut motion = Vec::new();
        for track in &tracks {
            let target = engine.node_id_by_uuid(track.target).ok_or("Missing track target")?;
            let mut item = describe(engine, track.row);
            item["target"] = describe(engine, target);
            item["property"] = json!(track.property);
            item["clip"] = describe(engine, track.clip);
            motion.push(item);
        }
        // Correction lanes reference endpoint parameters below the authored tracks.
        let mut clips = clips.into_iter().collect::<Vec<_>>();
        clips.sort_unstable_by_key(|id| id.0);
        for clip in clips {
            let mut count = 0;
            let mut added = 0;
            for lane in lanes(engine, clip) {
                count += 1;
                if lane.target().is_some_and(|id| ids.contains(&id)) {
                    motion.push(describe(engine, lane.id()));
                    roots.push(lane.id());
                    include(engine, lane.id(), &mut ids);
                    added += 1;
                }
            }
            if self.mode == Mode::Duplicate && count + added > MAX_LANES {
                return Err("Too many animation lanes".into());
            }
        }
        if self.mode == Mode::Duplicate {
            include_owned_rows(engine, t.root, &geometry, &mut roots, &mut ids)?;
            let mut keys = keys::plan(
                engine,
                t.root,
                &geometry,
                &roots,
                tracks
                    .iter()
                    .map(|track| (track.row, track.target, track.property.as_str())),
            )?;
            let copy_index = index::plan(engine, t.root, &geometry, &roots[..spatial_count], &roots, &mut keys)?;
            roots.extend(copy_index.roots.iter().copied());
            if graph.node_hierarchy().is_some() {
                let row = graph.rows()[root].node;
                roots.retain(|&id| !ancestors(engine, id).skip(1).any(|parent| parent == row));
            }
            return Ok(Plan {
                geometry,
                media,
                at,
                roots,
                changes: vec![],
                moves: vec![],
                copy_keys: keys.writes,
                copy_index,
                review: Value::Null,
            });
        }
        let parents = graph
            .rows()
            .iter()
            .filter_map(|r| r.spatial.as_ref()?.parent)
            .collect::<HashSet<_>>();
        let native_collection = graph.node_hierarchy();
        let removed_root = graph.rows()[root].node;
        let edits = graph.removal_values(engine, &geometry, t.root, at, &selected)?;
        let mut changes = edits.values;
        let mut links = Vec::new();
        for movement in &edits.moves {
            if let Edit::MoveNode { node, new_parent, .. } = movement {
                links.push(json!({
                    "field": describe(engine, *node),
                    "target": describe(engine, removed_root),
                    "action": "reparent",
                    "next": Some(*new_parent).filter(|p| Some(*p) != native_collection).map(|p| describe(engine, p)),
                }));
            }
        }
        let mut blocked = false;
        let repairs: HashMap<_, _> = changes
            .iter()
            .filter_map(|(id, value)| match value {
                ParamValue::Reference(link) => Some((*id, link.uuid())),
                _ => None,
            })
            .collect();
        for id in engine.nodes.keys() {
            if ids.contains(&identity(engine, id)) {
                continue;
            }
            let node = engine.nodes.get(id).unwrap();
            node.engine_visit_references(&mut |link| {
                if !ids.contains(&link.uuid()) {
                    return;
                }
                let (action, next) = if let Some(&next) = repairs.get(&id) {
                    if parents.contains(&id) {
                        ("reparent", engine.node_id_by_uuid(next).map(|p| describe(engine, p)))
                    } else {
                        ("detach", None)
                    }
                } else if ancestors(engine, id).any(|p| p == t.root)
                    && node
                        .engine_param_snapshot()
                        .is_some_and(|p| !p.read_only && matches!(p.value, ParamValue::Reference(_)))
                {
                    changes.push((id, ParamValue::Reference(NodeReference::empty())));
                    ("clear", None)
                } else {
                    blocked = true;
                    ("blocked", None)
                };
                let target = engine.node_id_by_uuid(link.uuid()).expect("live removal target");
                links.push(json!({
                    "field": describe(engine,id),
                    "target": describe(engine,target),
                    "action": action,
                    "next": next
                }));
            });
        }
        links.sort_by_key(|entry| entry["field"]["id"].as_str().unwrap().to_owned());
        let review = json!({"rows":rows,"tracks":motion,"links":links,"blocked":blocked});
        if self.mode == Mode::Subtree && native_collection.is_some() {
            roots.retain(|&id| !ancestors(engine, id).skip(1).any(|parent| parent == removed_root));
        }
        Ok(Plan {
            geometry,
            media,
            at,
            roots,
            changes,
            moves: edits.moves,
            copy_keys: vec![],
            copy_index: index::Plan::default(),
            review,
        })
    }
}

// Owner references name rows in this copy. Index each declared collection once
// and follow its links from the selected roots, including disabled rows.
fn include_owned_rows(
    engine: &AppEngine,
    settings: NodeId,
    geometry: &Geometry,
    roots: &mut Vec<NodeId>,
    included: &mut HashSet<NodeUuid>,
) -> Result<(), String> {
    let mut by_owner = HashMap::<_, Vec<_>>::new();
    for rule in &geometry.duplicate_rows {
        let collection = live_field(engine, settings, &rule.collection).ok_or("Missing duplicate row collection")?;
        for row in engine.authored_collection_rows(collection) {
            let owner = live_field(engine, row.id(), &rule.owner)
                .and_then(|id| engine.nodes.get(id))
                .and_then(Node::engine_param_snapshot)
                .ok_or("Missing duplicate row owner")?;
            if let ParamValue::Reference(link) = owner.value
                && !link.is_empty()
                && link.projection.is_none()
            {
                by_owner.entry(link.uuid()).or_default().push(row.id());
            }
        }
    }

    let mut index = 0;
    while index < roots.len() {
        if let Some(rows) = by_owner.remove(&identity(engine, roots[index])) {
            for row in rows {
                if !included.contains(&identity(engine, row)) {
                    roots.push(row);
                    include(engine, row, included);
                }
            }
        }
        index += 1;
    }
    Ok(())
}

pub(in crate::media) fn inspect(engine: &AppEngine, payload: &Value) -> Result<Value, String> {
    let request = Request::deserialize(payload).map_err(|e| e.to_string())?;
    if request.mode == Mode::Duplicate {
        return Err("Choose a deletion mode".into());
    }
    Ok(request.plan(engine)?.review)
}

fn copy(
    engine: &mut AppEngine,
    roots: &[NodeId],
    row: NodeUuid,
    keys: Vec<(NodeUuid, ParamValue)>,
    index: index::Plan,
) -> Result<NodeUuid, String> {
    let specs = roots
        .iter()
        .map(|&source| {
            let parent = engine
                .nodes
                .get(source)
                .and_then(|n| n.node_data().parent)
                .ok_or("Missing collection")?;
            Ok(UiDuplicateNodeSpec {
                source,
                new_parent: parent,
                new_prev_sibling: Some(source),
                initial_params: vec![],
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let copies = engine
        .ui_apply_duplicate_nodes_with_dependent_user_items(
            specs,
            vec![],
            vec![],
            Node::project_encode_data,
            AppNode::project_decode_node,
        )
        .map_err(|e| e.to_string())?;
    // Golden remaps links inside each persisted tree. Reconnect links across
    // the copied trees by identity, including nested fields and motion targets.
    let mut pending = roots.iter().copied().zip(copies).collect::<Vec<_>>();
    let mut remap = HashMap::new();
    let mut copied = Vec::new();
    while let Some((old, new)) = pending.pop() {
        remap.insert(identity(engine, old), new);
        copied.push((old, new));
        let before = children(engine, old).map(Node::id).collect::<Vec<_>>();
        let after = children(engine, new).map(Node::id).collect::<Vec<_>>();
        if before.len() != after.len()
            || before.iter().zip(&after).any(|(a, b)| {
                let a = engine.nodes.get(*a).unwrap();
                let b = engine.nodes.get(*b).unwrap();
                a.get_type() != b.get_type() || a.node_data().meta.decl_id != b.node_data().meta.decl_id
            })
        {
            return Err("The copied schema changed".into());
        }
        pending.extend(before.into_iter().zip(after));
    }
    let destination = |field: &NodeUuid| remap.get(field).copied().ok_or("Missing copied node");
    let mut pruned = HashSet::new();
    let removals = index
        .prune
        .iter()
        .map(|old| {
            let source = engine.node_id_by_uuid(*old).ok_or("Missing source index row")?;
            include(engine, source, &mut pruned);
            destination(old)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let backlinks = index.links.into_iter().collect::<HashMap<_, _>>();
    let mut changes = keys
        .into_iter()
        .chain(index.writes)
        .map(|(field, value)| destination(&field).map(|id| (id, value)))
        .collect::<Result<Vec<_>, _>>()?;
    for (old, new) in copied {
        let source = identity(engine, old);
        if pruned.contains(&source) {
            continue;
        }
        let Some(param) = engine.nodes.get(new).and_then(Node::engine_param_snapshot) else {
            continue;
        };
        let ParamValue::Reference(link) = param.value else {
            continue;
        };
        if let Some(target) = backlinks.get(&source) {
            let next = match target {
                Some(target) => NodeReference::new(identity(engine, destination(target)?)),
                None => NodeReference::empty(),
            };
            changes.push((new, ParamValue::Reference(next)));
        } else if let Some(&target) = remap.get(&link.uuid()).filter(|_| !pruned.contains(&link.uuid())) {
            let mut next = NodeReference::new(identity(engine, target));
            next.set_projection(link.projection);
            changes.push((new, ParamValue::Reference(next)));
        } else if !pruned.is_empty()
            && let Some(ParamValue::Reference(original)) = engine
                .nodes
                .get(old)
                .and_then(Node::engine_param_snapshot)
                .map(|param| param.value)
            && pruned.contains(&original.uuid())
            && remap
                .get(&original.uuid())
                .is_some_and(|&target| identity(engine, target) == link.uuid())
        {
            // A reference rewritten within a copied tree can point to an
            // index entry that the copy omits. Keep its original target.
            changes.push((new, ParamValue::Reference(original)));
        }
    }
    assign(engine, changes);
    for node in removals {
        engine.edits.push(Edit::RemoveNode { node });
    }
    if !index.append.is_empty() {
        engine.apply_edits().map_err(|error| error.to_string())?;
        for (collection, fields) in index.append.into_iter().rev() {
            let (_, edit) = engine
                .prepare_authored_collection_append(destination(&collection)?, "Excluded member", fields)
                .map_err(|error| error.to_string())?;
            engine.edits.push(edit);
        }
    }
    Ok(identity(engine, destination(&row)?))
}

fn assign(engine: &mut AppEngine, values: Vec<(NodeId, ParamValue)>) {
    if !values.is_empty() {
        engine.edits.push(Edit::SetParamsAtomic {
            values,
            behaviour: ParameterEventBehaviour::Append,
        });
    }
}

pub(in crate::media) fn apply(engine: &mut AppEngine, payload: Value) -> Result<Value, String> {
    if payload["mode"] == "group" {
        return group::apply(engine, payload);
    }
    let request: Request = serde_json::from_value(payload).map_err(|e| e.to_string())?;
    let plan = request.plan(engine)?;
    let result = if request.mode == Mode::Duplicate {
        json!({"row":copy(engine,&plan.roots,request.row,plan.copy_keys,plan.copy_index)?})
    } else {
        if request.review.as_ref() != Some(&plan.review) {
            return Err("The deletion differs from the review. Review it again.".into());
        }
        if plan.review["blocked"] != false {
            return Err("Resolve outside references and review this deletion again".into());
        }
        assign(engine, plan.changes);
        for movement in plan.moves {
            engine.edits.push(movement);
        }
        for node in plan.roots.into_iter().rev() {
            engine.edits.push(Edit::RemoveNode { node });
        }
        Value::Null
    };
    engine.apply_edits().map_err(|e| e.to_string())?;
    // Reject and roll back the entire operation on a bad link, limit, or pose.
    let graph = plan.geometry.compile_pose(engine, plan.media, MAX_DEPTH)?;
    graph.sample(
        Sample {
            clock: Clock::Draft,
            at_ns: plan.at,
            view: None,
        },
        &Values::new(),
        &Values::new(),
    )?;
    Ok(result)
}
