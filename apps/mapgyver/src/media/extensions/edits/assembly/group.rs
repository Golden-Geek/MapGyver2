use super::*;
use crate::media::extensions::source_contract::Path;
use glam::DVec3;
use golden_core::extensions::{AuthoredFieldValue, AuthoredRowValues};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    media: MediaId,
    guard: Value,
    #[serde(rename = "mode")]
    _mode: GroupMode,
    rows: Vec<NodeUuid>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum GroupMode {
    Group,
}

fn initialize(values: &mut AuthoredRowValues, path: &Path, value: ParamValue) -> Result<(), String> {
    let (leaf, parents) = path.split_last().ok_or("Missing rig field path")?;
    let mut fields = values;
    for folder in parents {
        let next = fields
            .entry(folder.clone())
            .or_insert_with(|| AuthoredFieldValue::Folder(AuthoredRowValues::new()));
        let AuthoredFieldValue::Folder(next) = next else {
            return Err("Invalid rig field path".into());
        };
        fields = next;
    }
    fields.insert(leaf.clone(), AuthoredFieldValue::Parameter(value));
    Ok(())
}

pub(super) fn apply(engine: &mut AppEngine, payload: Value) -> Result<Value, String> {
    let request: Request = serde_json::from_value(payload).map_err(|error| error.to_string())?;
    let context = target(engine, request.media)?;
    if request.guard != context.guard {
        return Err("The assembly changed. Refresh the spatial editor.".into());
    }
    let geometry = context.graph.ok_or("Missing spatial graph")?;
    let spatial = geometry.spatial.as_ref().ok_or("Missing transform bindings")?;
    if spatial.parent.is_none() && !spatial.node_hierarchy {
        return Err("This collection does not allow attachments".into());
    }
    let collection = geometry
        .collection
        .as_ref()
        .and_then(|path| live_field(engine, context.root, path))
        .ok_or("Missing transform collection")?;
    let (media, _) = authoring::media(engine, request.media)?;
    let at = geometry.paused_time(engine, media)?;
    let sample = Sample {
        clock: Clock::Draft,
        at_ns: at,
        view: None,
    };
    let graph = geometry.compile_pose(engine, media, MAX_DEPTH)?;
    if request.rows.len() < 2 || request.rows.len() > graph.rows().len() {
        return Err("Select two or more sibling transforms".into());
    }
    let selected: HashSet<_> = request
        .rows
        .iter()
        .map(|&uuid| graph.index(uuid).ok_or("Selection is outside this assembly"))
        .collect::<Result<_, _>>()?;
    let parent = graph.rows()[graph.index(request.rows[0]).ok_or("Missing selection")?].parent;
    if selected.len() != request.rows.len() || selected.iter().any(|&i| graph.rows()[i].parent != parent) {
        return Err("Select distinct transforms with the same attachment parent".into());
    }
    let parent_uuid = parent.map(|i| graph.rows()[i].uuid);
    let pose = graph.sample(sample, &Values::new(), &Values::new())?;
    let mut center = DVec3::ZERO;
    let mut parents = Vec::with_capacity(selected.len());
    for (i, row) in graph.rows().iter().enumerate() {
        if !selected.contains(&i) {
            continue;
        }
        let fields = row.spatial.as_ref().ok_or("Missing transform fields")?;
        let Some(ParamValue::Vec3(x, y, z)) = pose.fields.get(&fields.position) else {
            return Err("Missing sampled pivot position".into());
        };
        center += DVec3::new(*x, *y, *z) / selected.len() as f64;
        if let Some(field) = fields.parent {
            parents.push(field);
        }
    }
    let mut values = AuthoredRowValues::new();
    // Equal position and pivot leave the new local frame at identity.
    // Every existing local pose and track stays in the same frame.
    let point = if spatial.pivot.is_some() {
        ParamValue::Vec3(center.x, center.y, center.z)
    } else {
        ParamValue::Vec3(0., 0., 0.)
    };
    initialize(&mut values, &spatial.position, point.clone())?;
    if let Some(path) = &spatial.pivot {
        initialize(&mut values, path, point)?;
    }
    initialize(&mut values, &spatial.rotation, ParamValue::Vec3(0., 0., 0.))?;
    initialize(&mut values, &spatial.scale, ParamValue::Float(1.))?;
    initialize(&mut values, &spatial.drawable, ParamValue::Bool(false))?;
    let container = graph
        .node_hierarchy()
        .and_then(|_| parent)
        .map_or(collection, |i| graph.rows()[i].node);
    let (rig, create) = engine
        .prepare_authored_collection_append(container, "Rig", values)
        .map_err(|error| error.to_string())?;
    engine.edits.push(create);
    engine.apply_edits().map_err(|error| error.to_string())?;
    let rig_node = engine.node_id_by_uuid(rig).ok_or("Missing new rig")?;
    if spatial.node_hierarchy {
        let mut previous = engine.nodes.get(rig_node).and_then(|node| node.node_data().last_child);
        for (_, row) in graph.rows().iter().enumerate().filter(|(i, _)| selected.contains(i)) {
            engine.edits.push(Edit::MoveNode {
                node: row.node,
                new_parent: rig_node,
                new_prev_sibling: previous,
            });
            previous = Some(row.node);
        }
    } else {
        let parent_path = spatial.parent.as_ref().ok_or("Missing parent binding")?;
        let rig_field = live_field(engine, rig_node, parent_path).ok_or("Missing rig attachment field")?;
        let mut changes: Vec<_> = parents
            .into_iter()
            .map(|id| (id, ParamValue::Reference(NodeReference::new(rig))))
            .collect();
        if let Some(parent) = parent_uuid {
            changes.push((rig_field, ParamValue::Reference(NodeReference::new(parent))));
        }
        assign(engine, changes);
    }
    engine.apply_edits().map_err(|error| error.to_string())?;

    let after = geometry.compile_pose(engine, media, MAX_DEPTH)?;
    let rig_index = after.index(rig).ok_or("Missing rig in spatial graph")?;
    let actual_parent = after.rows()[rig_index].parent.map(|i| after.rows()[i].uuid);
    if actual_parent != parent_uuid {
        return Err("The rig attachment was rejected".into());
    }
    for (i, row) in graph.rows().iter().enumerate() {
        let next = after.index(row.uuid).ok_or("Missing assembly member after grouping")?;
        let parent = if selected.contains(&i) {
            Some(rig)
        } else {
            row.parent.map(|p| graph.rows()[p].uuid)
        };
        if after.rows()[next].parent.map(|p| after.rows()[p].uuid) != parent {
            return Err("An attachment was changed unexpectedly".into());
        }
    }
    after.sample(sample, &Values::new(), &Values::new())?;
    Ok(json!({"row":rig}))
}
