//! Resolve a reviewed timeline append against the captured media's binding.
use super::*;
use golden_core::{edit::NodeTree, extensions::structural::ReviewInsertion};
use golden_timeline::{
    extensions::{ClipDraft, LayerDraft, TIMELINE_FIELDS, TimelineBinding, prepare_layer_append},
    nodes::{CLIP, CLIP_LAYER},
};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Layer {
    handle: LocalId,
    label: String,
    clips: Vec<Clip>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Clip {
    handle: LocalId,
    label: String,
    start_frame: u64,
    end_frame: u64,
}

fn bind(
    bindings: &mut Bindings,
    timeline: &TimelineBinding,
    kind: &'static str,
    node_type: &str,
    handle: LocalId,
    tree: &NodeTree,
) -> Result<(), String> {
    let fields = tree
        .children
        .iter()
        .find(|child| child.node.node_data().meta.decl_id.0.as_str() == TIMELINE_FIELDS)
        .ok_or("Missing prepared timeline payload")?;
    let identity = timeline
        .identity_for(node_type)
        .ok_or("Missing authored timeline type")?;
    bindings.append_root(
        kind,
        handle,
        fields.node.node_data().meta.uuid,
        identity.clone(),
        tree.node.node_data().meta.uuid,
    )
}

pub(super) fn prepare(
    engine: &AppEngine,
    capture: &Capture,
    layers: Vec<Layer>,
) -> Result<(Bindings, Vec<ReviewInsertion>), String> {
    engine.check_authored_review_context(&capture.context)?;
    if layers.iter().map(|layer| layer.clips.len()).sum::<usize>() > schema::MAX_TIMELINE_CLIPS as usize {
        return Err("Too many clips in one timeline append".into());
    }
    let context = target(engine, capture.media)?;
    let sequence = context.sequence.ok_or("Timeline append requires a bound sequence")?;
    if sequence.playback_cursor().is_some_and(|cursor| cursor.is_playing()) {
        return Err("Pause playback to review a timeline append".into());
    }
    let timeline = sequence.timeline_binding().ok_or("Missing timeline binding")?;
    let drafts = layers
        .iter()
        .map(|layer| LayerDraft {
            label: layer.label.clone(),
            fields: Default::default(),
            clips: layer
                .clips
                .iter()
                .map(|clip| ClipDraft {
                    label: clip.label.clone(),
                    start_frame: clip.start_frame,
                    end_frame: clip.end_frame,
                    fields: Default::default(),
                })
                .collect(),
        })
        .collect();
    let insertions = prepare_layer_append(engine, sequence.id(), drafts)?;
    let mut bindings = capture.bindings.clone();
    for (layer, insertion) in layers.into_iter().zip(&insertions) {
        bind(
            &mut bindings,
            timeline,
            "layer",
            CLIP_LAYER.node_type,
            layer.handle,
            &insertion.tree,
        )?;
        let clips = insertion.tree.children.iter().filter(|tree| tree.node_type() == CLIP);
        for (clip, tree) in layer.clips.into_iter().zip(clips) {
            bind(&mut bindings, timeline, "clip", CLIP, clip.handle, tree)?;
        }
    }
    Ok((bindings, insertions))
}
