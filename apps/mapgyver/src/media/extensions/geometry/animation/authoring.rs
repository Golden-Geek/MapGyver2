use super::{AppEngine, AuthoredDefinition, AuthoredField, Binding, Lanes, Node, NodeId, Output, ParamValue};
use super::{convert, live_field, read, selector, sequence};
use crate::{
    app::AppNode,
    media::extensions::{LocalId, active_source},
};
use golden_timeline::nodes::{ClipNode, SequenceNode};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};

pub(super) fn optional_parameter<'a>(fields: &'a [AuthoredField], path: &[LocalId]) -> Option<&'a ParamValue> {
    let [id] = path else { return None };
    let field = fields
        .iter()
        .find(|field| field.id == *id && field.compatible_addition == Some(true))?;
    match &field.definition {
        AuthoredDefinition::Parameter { default, .. } => Some(default),
        _ => None,
    }
}

impl Binding {
    pub(super) fn output(&self, target: &str, property: &str) -> Option<&Output> {
        self.outputs
            .iter()
            .find(|output| output.property == property && output.target.as_deref().is_none_or(|id| id == target))
    }

    pub(super) fn endpoint_ids(&self, engine: &AppEngine, row: NodeId, output: &Output) -> Result<[NodeId; 2], String> {
        if let Some([from, to]) = &output.endpoints
            && let (Some(from), Some(to)) = (live_field(engine, row, from), live_field(engine, row, to))
        {
            return Ok([from, to]);
        }
        Ok([
            live_field(engine, row, &self.from).ok_or("Missing track origin")?,
            live_field(engine, row, &self.to).ok_or("Missing track destination")?,
        ])
    }
}

impl super::Layout {
    pub(in crate::media::extensions) fn track_field(
        &self,
        engine: &AppEngine,
        row: NodeId,
        field: &LocalId,
    ) -> Option<NodeId> {
        let animation = self.animation.as_ref()?;
        let index = [&animation.from, &animation.to]
            .iter()
            .position(|path| path.as_slice() == std::slice::from_ref(field))?;
        let target = selector(engine, row, &animation.target).ok()?;
        let property = selector(engine, row, &animation.property).ok()?;
        let output = animation.output(&target, &property)?;
        Some(animation.endpoint_ids(engine, row, output).ok()?[index])
    }

    pub(in crate::media::extensions) fn track_blend(&self, engine: &AppEngine, row: NodeId) -> Option<String> {
        let path = self.animation.as_ref()?.blend.as_ref()?;
        selector(engine, row, path).ok().map(|value| value.to_ascii_lowercase())
    }

    fn output_scope(&self, engine: &AppEngine, root: NodeId, output: &Output, target: &str) -> Option<NodeId> {
        if output.target.is_some() {
            return Some(root);
        }
        let collection = live_field(engine, root, self.collection.as_ref()?)?;
        let key = self.animation.as_ref()?.row_key.as_ref()?;
        engine
            .authored_collection_rows(collection)
            .find(|row| selector(engine, row.id(), key).ok().as_deref() == Some(target))
            .map(Node::id)
    }
}

fn media_for(engine: &AppEngine, id: NodeId) -> Option<&crate::media::MediaNode> {
    let mut node = engine.nodes.get(id)?;
    loop {
        if let AppNode::Media(media) = node {
            return Some(media);
        }
        node = engine.nodes.get(node.node_data().parent?)?;
    }
}

/// A regular track has authored selectors. The app supplies their Inspector title
/// and keeps only the selected destination's endpoints visible.
pub(in crate::media) fn inspect(engine: &AppEngine, payload: &Value) -> Result<Value, String> {
    let row = NodeId::deserialize(&payload["row"]).map_err(|error| error.to_string())?;
    let Some(media) = media_for(engine, row) else {
        return Ok(Value::Null);
    };
    let Ok((root, source, _)) = active_source(engine, media) else {
        return Ok(Value::Null);
    };
    let Some(layout) = source.geometry else {
        return Ok(Value::Null);
    };
    let Some(animation) = &layout.animation else {
        return Ok(Value::Null);
    };
    if animation.blend.is_none() && animation.outputs.iter().all(|output| output.endpoints.is_none()) {
        return Ok(Value::Null);
    }
    let timeline = sequence::sequence_node(engine, media.id())?;
    let binding = timeline.timeline_binding().ok_or("Missing timeline binding")?;
    let parent = |id| engine.nodes.get(id).and_then(|node| node.node_data().parent);
    let Some(collection) = parent(row) else {
        return Ok(Value::Null);
    };
    let Some(clip) = parent(collection).and_then(parent) else {
        return Ok(Value::Null);
    };
    if binding.tracks(engine, clip).ok() != Some(collection) {
        return Ok(Value::Null);
    }
    let target = selector(engine, row, &animation.target)?;
    let property = selector(engine, row, &animation.property)?;
    let mut hidden = Vec::new();
    let endpoint_paths = [&animation.from, &animation.to].into_iter().chain(
        animation
            .outputs
            .iter()
            .flat_map(|output| output.endpoints.iter().flatten()),
    );
    let output = animation.output(&target, &property);
    let endpoints = output
        .map(|output| animation.endpoint_ids(engine, row, output))
        .transpose()?;
    for path in endpoint_paths {
        if let Some(id) = live_field(engine, row, path)
            && endpoints.is_none_or(|ids| !ids.contains(&id))
            && !hidden.contains(&id)
        {
            hidden.push(id);
        }
    }
    let destination = output
        .and_then(|output| {
            live_field(
                engine,
                layout.output_scope(engine, root, output, &target)?,
                &output.path,
            )
        })
        .and_then(|id| engine.nodes.get(id));
    let destination_label = destination.map_or(property.as_str(), |node| node.node_data().meta.label.as_str());
    let target_label = output
        .filter(|output| output.target.is_some())
        .and_then(|_| destination)
        .and_then(|node| parent(node.id()))
        .filter(|id| *id != root)
        .and_then(|id| engine.nodes.get(id))
        .map_or(target.as_str(), |node| node.node_data().meta.label.as_str());
    Ok(json!({
        "label": format!("{target_label} · {destination_label}"),
        "selectors": [live_field(engine, row, &animation.target), live_field(engine, row, &animation.property)],
        "hidden": hidden,
    }))
}

pub(crate) fn prepare_project(engine: &mut AppEngine) -> Result<(), String> {
    let mut edits = Vec::new();
    let mut sources = HashMap::new();
    for (_, node) in engine.nodes.iter() {
        let Some(clip) = node.as_any().downcast_ref::<ClipNode>() else {
            continue;
        };
        let Some(media) = media_for(engine, clip.id()) else {
            continue;
        };
        let source = sources.entry(media.id()).or_insert_with(|| {
            let binding = sequence::sequence_node(engine, media.id())
                .ok()
                .and_then(SequenceNode::timeline_binding)?;
            let (root, source, _) = active_source(engine, media).ok()?;
            let layout = source.geometry?;
            let animation = layout.animation.as_ref()?;
            (animation.blend.is_some() || animation.outputs.iter().any(|output| output.endpoints.is_some()))
                .then_some((root, layout, binding))
        });
        let Some((root, layout, binding)) = source else {
            continue;
        };
        let animation = layout.animation.as_ref().unwrap();
        let Ok(collection) = binding.tracks(engine, clip.id()) else {
            continue;
        };
        for row in engine.authored_collection_rows(collection) {
            let row = row.id();
            let target = selector(engine, row, &animation.target)?;
            let property = selector(engine, row, &animation.property)?;
            let mut initial = BTreeMap::new();
            if let Some(output) = animation.output(&target, &property)
                && let Some(paths) = &output.endpoints
                && paths.iter().any(|path| live_field(engine, row, path).is_none())
            {
                let base = layout
                    .output_scope(engine, *root, output, &target)
                    .and_then(|scope| live_field(engine, scope, &output.path))
                    .and_then(|id| read(engine, id));
                for (path, old) in paths.iter().zip([&animation.from, &animation.to]) {
                    let default = base
                        .as_ref()
                        .or_else(|| engine.authored_row_addition_default(row, &path[0]))
                        .ok_or("Missing animation endpoint declaration")?;
                    let old = live_field(engine, row, old)
                        .and_then(|id| read(engine, id))
                        .and_then(|value| Lanes::from_value(&value))
                        .ok_or("Missing legacy animation endpoint")?;
                    let mut lanes = Lanes::from_value(default)
                        .ok_or("Invalid animation destination")?
                        .values;
                    lanes[..old.count].copy_from_slice(&old.values[..old.count]);
                    initial.insert(path[0].clone(), convert(default, lanes)?);
                }
            }
            edits.extend(engine.prepare_authored_row_additions(row, initial)?);
        }
    }
    if !edits.is_empty() {
        for edit in edits {
            engine.edits.push(edit);
        }
        engine.apply_project_load_edits().map_err(|error| error.to_string())?;
    }
    Ok(())
}
