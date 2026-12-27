//! Trusted media operations for preparing package-owned changes. The host
//! resolves all write destinations from one bound source and its own timeline.
use crate::{
    app::{AppEngine, AppNode},
    media::{
        authoring,
        protocol::{ChannelId, ChannelReference, MediaId, SizePolicy},
        resolution,
        source_parameters::children,
    },
};
use golden_core::{
    edit::Edit,
    extensions::{AuthoredFieldValue, AuthoredRowValues, LocalId},
    node::{Node, NodeId},
    parameter::ParamValue,
};
use golden_timeline::{
    extensions::{ClipDraft, LayerDraft, prepare_layer_replacement},
    nodes::{CueNode, SequenceNode},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub(in crate::media) mod assembly;
pub(super) mod focus;
#[cfg(browser_preview)]
pub(in crate::media::extensions) mod proposal;
#[cfg(browser_preview)]
pub(crate) mod review;
#[cfg(browser_preview)]
mod reviewed_inputs;
#[cfg(browser_preview)]
pub(in crate::media) use reviewed_inputs::edit as edit_generation_inputs;

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Inputs {
    media: MediaId,
    #[serde(default)]
    settings: Vec<Vec<LocalId>>,
    #[serde(default)]
    cue_fields: Vec<Vec<LocalId>>,
}

struct Target<'a> {
    root: NodeId,
    graph: Option<super::source_contract::Geometry>,
    proposals: Option<super::source_contract::Policy>,
    geometry: Option<super::geometry::Binding>,
    sequence: Option<&'a SequenceNode>,
    generation: Option<super::generation::Binding>,
    #[cfg(particle_gpu)]
    reviewed_generation: Option<super::source_contract::Generation>,
    guard: Value,
}

fn target(engine: &AppEngine, media: MediaId) -> Result<Target<'_>, String> {
    let (id, _) = authoring::media(engine, media)?;
    let Some(AppNode::Media(node)) = engine.nodes.get(id) else {
        return Err("Expected extension media".into());
    };
    let (root, source, _) = super::active_source(engine, node)?;
    let lease = engine.authored_extension_lease(root).map_err(|e| e.to_string())?;
    let sequence = if source.timeline.is_some() {
        let seq = children(engine, id)
            .find_map(|n| n.as_any().downcast_ref::<SequenceNode>())
            .ok_or("Missing source timeline")?;
        let owner = node.extension_source().ok_or("Missing package source")?;
        seq.timeline_binding()
            .filter(|binding| binding.belongs_to(&owner))
            .ok_or("Source timeline binding changed")?;
        Some(seq)
    } else {
        None
    };
    let (epoch, membership) = engine.nodes.membership_revision();
    let guard = json!({
        "media":media,
        "project":authoring::project_instance(engine)?,
        "owner":lease.identity(),
        "source":node.extension_source(),
        "epoch":epoch,"membership":membership.to_string(),
        "history":engine.current_history_state_id().to_string(),
        "settings":engine.nodes.get(root).unwrap().node_data().meta.uuid,
        "sequence":sequence.map(|s|s.node_data().meta.uuid),
    });
    Ok(Target {
        root,
        graph: source.graph,
        proposals: source.proposals,
        geometry: source.geometry,
        sequence,
        guard,
        generation: source.generation,
        #[cfg(particle_gpu)]
        reviewed_generation: source.reviewed_generation,
    })
}

fn read(engine: &AppEngine, parent: NodeId, paths: &[Vec<LocalId>]) -> Result<Vec<ParamValue>, String> {
    if paths.len() > 64 {
        return Err("Too many field paths".into());
    }
    paths
        .iter()
        .map(|path| {
            if path.is_empty() || path.len() > 16 {
                return Err("Invalid field path".into());
            }
            let field = super::input::live_field(engine, parent, path).ok_or("Missing input field")?;
            let value = engine
                .nodes
                .get(field)
                .and_then(|n| n.engine_param_snapshot())
                .ok_or("Input must name a parameter")?
                .value;
            match value {
                ParamValue::Float(_)
                | ParamValue::Int(_)
                | ParamValue::Bool(_)
                | ParamValue::Vec2(..)
                | ParamValue::Vec3(..)
                | ParamValue::Color(..)
                | ParamValue::Str(_)
                | ParamValue::Enum(_) => Ok(value),
                _ => Err("Unsupported input type".into()),
            }
        })
        .collect()
}

pub(in crate::media) fn inspect(engine: &AppEngine, payload: &Value) -> Result<Value, String> {
    if engine.has_active_edit_session() {
        return Err("Finish the current edit before taking a media snapshot".into());
    }
    let input = Inputs::deserialize(payload).map_err(|e| e.to_string())?;
    let target = target(engine, input.media)?;
    snapshot(engine, target, input)
}

pub(in crate::media) fn edit_graph(engine: &AppEngine, payload: Value) -> Result<Vec<Edit>, String> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Request {
        media: MediaId,
        guard: Value,
        at: String,
        action: super::geometry::pose::Action,
    }
    let request: Request = serde_json::from_value(payload).map_err(|e| e.to_string())?;
    let t = target(engine, request.media)?;
    if request.guard != t.guard {
        return Err("The scene changed. Refresh the spatial editor.".into());
    }
    let graph = t.graph.ok_or("Source has no spatial graph")?;
    let (id, _) = authoring::media(engine, request.media)?;
    graph.edit(engine, id, &request.at, request.action)
}

pub(super) fn spatial_snapshot(
    engine: &AppEngine,
    node: &crate::media::MediaNode,
    geometry: &super::source_contract::Geometry,
) -> Result<Value, String> {
    let media = MediaId(node.node_data().meta.uuid);
    let t = target(engine, media)?;
    let (_, mut result) = geometry.snapshot(engine, node.id(), None)?;
    if geometry.spatial.as_ref().is_some_and(|spatial| spatial.node_hierarchy) {
        result["nodeHierarchy"] = json!(true);
    }
    result["guard"] = t.guard;
    result["extent"] = json!(frame_size(engine, media, Some(&geometry.review_view))?);
    Ok(result)
}

fn frame_size(engine: &AppEngine, media: MediaId, review: Option<&LocalId>) -> Result<golden_video::Extent2D, String> {
    let (id, _) = authoring::media(engine, media)?;
    let Some(AppNode::Media(node)) = engine.nodes.get(id) else {
        return Err("Expected media".into());
    };
    let channel = children(engine, node.channels_node().ok_or("Missing channels")?)
        .find(|child| {
            review.is_none_or(|id| child.node_data().meta.decl_id.0.strip_prefix("view/") == Some(id.as_str()))
        })
        .ok_or("Missing review output")?;
    resolution::channel_extent(
        engine,
        ChannelReference {
            media,
            channel: ChannelId(channel.node_data().meta.uuid),
        },
    )
}

#[cfg(particle_gpu)]
pub(super) fn check_frame(engine: &AppEngine, media: MediaId, expected: &Value) -> Result<(), String> {
    let source = target(engine, media)?;
    // Like a focused patch, this runs inside the gesture's own edit session.
    if source.guard != *expected
        || !(source.generation.is_some_and(|g| g.frame_guides)
            || source.reviewed_generation.is_some_and(|g| g.frame_guides))
    {
        return Err("The scene changed. Capture a new frame.".into());
    }
    Ok(())
}

pub(in crate::media) fn generation(engine: &AppEngine, payload: &Value, describe: bool) -> Result<Value, String> {
    let media = MediaId::deserialize(&payload["media"]).map_err(|e| e.to_string())?;
    let mut target = target(engine, media)?;
    #[cfg(browser_preview)]
    if target.reviewed_generation.is_some() {
        return if describe {
            Ok(Value::Bool(true))
        } else {
            reviewed_inputs::describe(engine, media, &target)
        };
    }
    if describe {
        return Ok(Value::Bool(target.generation.is_some()));
    }
    if engine.has_active_edit_session() {
        return Err("Finish the current edit before generating".into());
    }
    let binding = target.generation.take().ok_or("This media has no generation action")?;
    let input = Inputs {
        media,
        settings: binding.settings.clone(),
        cue_fields: binding.cue_fields.clone(),
    };
    let root = target.root;
    let rows = if payload["focus"] == true {
        Some(binding.focus.as_ref().ok_or("Focused edits unavailable")?.snapshot(
            engine,
            root,
            target.sequence,
            target.geometry.as_ref(),
        )?)
    } else {
        None
    };
    let mut request = binding.request(engine, snapshot(engine, target, input)?)?;
    if let Some(focus) = binding.focus {
        request["focusService"] = json!(focus.service);
        if let Some(keys) = focus.baseline(engine, root)? {
            request["sceneBaseline"] = json!(keys);
        }
        if let Some(rows) = rows {
            request["focusRows"] = rows;
        }
    }
    if binding.frame_size {
        request["input"]["frameSize"] = json!(frame_size(engine, media, None)?);
    }
    // Keep write paths and display labels in the trusted UI, outside the provider input.
    let mut text_fields = Vec::new();
    for path in &binding.settings {
        let key = path.last().ok_or("Missing generation path")?.as_str();
        if request["input"][key].is_string() {
            let id = super::input::live_field(engine, root, path).ok_or("Missing input field")?;
            let node = engine.nodes.get(id).ok_or("Missing input field")?;
            if matches!(node.engine_param_snapshot().map(|p| p.value), Some(ParamValue::Str(_))) {
                text_fields.push(json!({"key": key, "path": path, "label": node.node_data().meta.label}));
            }
        }
    }
    request["textFields"] = Value::Array(text_fields);
    Ok(request)
}

fn snapshot(engine: &AppEngine, target: Target<'_>, input: Inputs) -> Result<Value, String> {
    let settings = read(engine, target.root, &input.settings)?;
    let timeline = if let Some(seq) = target.sequence {
        let binding = seq.timeline_binding().ok_or("Missing timeline binding")?;
        let manager = seq.cue_manager_id().ok_or("Missing cue manager")?;
        let mut cues = Vec::new();
        for cue in children(engine, manager).filter_map(|n| n.as_any().downcast_ref::<CueNode>()) {
            if cues.len() >= 1024 {
                return Err("Too many input cues".into());
            }
            let values = read(engine, binding.fields(engine, cue.id())?, &input.cue_fields)?;
            let info = cue.cue();
            cues.push((info.time, info.id, values));
        }
        cues.sort_by_key(|(time, id, _)| (*time, *id));
        let cues = cues
            .into_iter()
            .map(|(time, id, values)| json!({"id":id,"seconds":time as f64/1e9,"values":values}))
            .collect::<Vec<_>>();
        json!({"duration":seq.compile(Vec::new())?.duration() as f64/1e9,"fps":seq.fps(),"cues":cues})
    } else if !input.cue_fields.is_empty() {
        return Err("Source has no timeline".into());
    } else {
        Value::Null
    };
    Ok(json!({"guard":target.guard,"settings":settings,"timeline":timeline}))
}

type Fields = BTreeMap<LocalId, Initializer>;
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum Initializer {
    Parameter(ParamValue),
    Folder(Fields),
    Collection(Vec<Fields>),
    Grouped(Vec<GroupedRow>),
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GroupedRow {
    path: Vec<String>,
    fields: Fields,
}
fn values(fields: Fields) -> AuthoredRowValues {
    fields
        .into_iter()
        .map(|(key, value)| {
            (
                key,
                match value {
                    Initializer::Parameter(v) => AuthoredFieldValue::Parameter(v),
                    Initializer::Folder(fields) => AuthoredFieldValue::Folder(values(fields)),
                    Initializer::Grouped(grouped) => AuthoredFieldValue::Grouped(
                        grouped.into_iter().map(|row| (row.path, values(row.fields))).collect(),
                    ),
                    Initializer::Collection(rows) => {
                        AuthoredFieldValue::Collection(rows.into_iter().map(values).collect())
                    }
                },
            )
        })
        .collect()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Clip {
    label: String,
    start_frame: u64,
    end_frame: u64,
    fields: Fields,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Layer {
    label: String,
    fields: Fields,
    clips: Vec<Clip>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Patch {
    media: MediaId,
    guard: Value,
    settings: Fields,
    focus: Option<focus::Patch>,
    #[cfg(particle_gpu)]
    item: Option<super::geometry::items::Action>,
    #[serde(rename = "frameSize")]
    frame_size: Option<golden_video::Extent2D>,
    layers: Option<Vec<Layer>>,
}
pub(in crate::media) fn validate(engine: &AppEngine, payload: &Value) -> Result<Value, String> {
    prepare(engine, payload)?;
    Ok(json!({"valid":true}))
}

pub(in crate::media) fn prepare(engine: &AppEngine, payload: &Value) -> Result<Vec<Edit>, String> {
    let patch = Patch::deserialize(payload).map_err(|e| e.to_string())?;
    let target = target(engine, patch.media)?;
    if target.proposals.is_some() {
        return Err("Use a reviewed proposal for this source".into());
    }
    if patch.guard != target.guard {
        return Err("Extension inputs changed. Prepare the patch again.".into());
    }
    #[cfg(particle_gpu)]
    if let Some(item) = patch.item {
        if !patch.settings.is_empty() || patch.layers.is_some() || patch.frame_size.is_some() || patch.focus.is_some() {
            return Err("Scene item actions must be independent edits".into());
        }
        let geometry = target.geometry.as_ref().ok_or("Missing spatial source")?;
        let mut reserved = std::collections::HashSet::new();
        if matches!(item, super::geometry::items::Action::Add(_))
            && let Some(binding) = target.generation.as_ref().and_then(|b| b.focus.as_ref())
        {
            let rows = binding.snapshot(engine, target.root, target.sequence, target.geometry.as_ref())?;
            for entry in rows.as_array().ok_or("Missing item snapshot")? {
                if let Some(name) = entry["name"].as_str() {
                    reserved.insert(name.to_lowercase());
                }
            }
        }
        return Ok(vec![geometry.item_edit(engine, target.root, item, reserved)?]);
    }
    if let Some(focus) = patch.focus {
        if !patch.settings.is_empty() || patch.layers.is_some() || patch.frame_size.is_some() {
            return Err("Focused edits cannot replace settings or layers".into());
        }
        let binding = target
            .generation
            .as_ref()
            .and_then(|b| b.focus.as_ref())
            .ok_or("Focused edits unavailable")?;
        return binding.prepare(engine, target.root, target.sequence, target.geometry.as_ref(), focus);
    }
    let mut edits = Vec::new();
    if !patch.settings.is_empty() {
        edits.extend(engine.prepare_authored_patch(target.root, values(patch.settings))?);
        #[cfg(particle_gpu)]
        if let Some(geometry) = &target.geometry {
            geometry.name_rows(engine, target.root, &mut edits);
        }
    }
    if let Some(extent) = patch.frame_size {
        if !target.generation.as_ref().is_some_and(|binding| binding.frame_size) {
            return Err("This source does not support generation sizing".into());
        }
        edits.extend(authoring::resolution_edits(
            engine,
            patch.media,
            SizePolicy::Fixed { extent },
        )?);
    }
    if let Some(layers) = patch.layers {
        let seq = target.sequence.ok_or("Source has no timeline")?;
        if let Some(binding) = target.generation.as_ref().filter(|binding| binding.cue_titles) {
            let timeline = seq.timeline_binding().ok_or("Missing timeline binding")?;
            let manager = seq.cue_manager_id().ok_or("Missing cue manager")?;
            for cue in children(engine, manager).filter_map(|n| n.as_any().downcast_ref::<CueNode>()) {
                let label = &cue.node_data().meta.label;
                let Some(suffix) = label.strip_prefix("Cue") else {
                    continue;
                };
                if !suffix.is_empty()
                    && (!suffix.starts_with(' ') || !suffix.trim().chars().all(|c| c.is_ascii_digit()))
                {
                    continue;
                }
                let input = read(engine, timeline.fields(engine, cue.id())?, &binding.cue_fields)?;
                let Some(text) = input.iter().find_map(|value| match value {
                    ParamValue::Str(s) if !s.trim().is_empty() => Some(s.trim()),
                    _ => None,
                }) else {
                    continue;
                };
                let title = text
                    .split(". ")
                    .next()
                    .unwrap_or(text)
                    .split(['\n', '!', '?', ';'])
                    .next()
                    .unwrap_or(text)
                    .trim_end_matches('.')
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ");
                let title = if title.chars().count() > 44 {
                    format!("{}…", title.chars().take(43).collect::<String>().trim_end())
                } else {
                    title
                };
                if !title.is_empty() {
                    edits.push(Edit::PatchMeta {
                        node: cue.id(),
                        patch: golden_core::node::NodeMetaPatch {
                            label: Some(title),
                            ..Default::default()
                        },
                    });
                }
            }
        }
        if layers.len() > 256 || layers.iter().map(|l| l.clips.len()).sum::<usize>() > 2048 {
            return Err("Too many layers or clips".into());
        }
        let drafts = layers
            .into_iter()
            .map(|layer| LayerDraft {
                label: layer.label,
                fields: values(layer.fields),
                clips: layer
                    .clips
                    .into_iter()
                    .map(|clip| ClipDraft {
                        label: clip.label,
                        start_frame: clip.start_frame,
                        end_frame: clip.end_frame,
                        fields: values(clip.fields),
                    })
                    .collect(),
            })
            .collect();
        edits.extend(prepare_layer_replacement(engine, seq.id(), drafts)?);
    }
    if edits.is_empty() {
        return Err("Empty media patch".into());
    }
    Ok(edits)
}
