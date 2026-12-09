//! Resolve probe results on the control thread, independently of preview demand.
use super::{MediaKind, SequenceNode};
use crate::app::{AppEngine, AppNode};
use golden_core::{
    edit::Edit,
    node::Node,
    parameter::{ParamValue, ParameterEventBehaviour},
};

pub(crate) fn settle_video_lengths(engine: &mut AppEngine) -> Result<(), String> {
    let Ok(manager) = super::super::authoring::manager(engine) else {
        return Ok(());
    };
    let Some(AppNode::MediaManager(manager)) = engine.nodes.get(manager) else {
        return Ok(());
    };
    let Some(mut work) = manager.videos.take_sequence_length_work() else {
        return Ok(());
    };
    work.blocks.sort_unstable_by_key(|block| block.0);
    let mut values = Vec::new();
    for uuid in work.blocks {
        let Some(AppNode::SequenceMediaBlock(block)) = engine.node_id_by_uuid(uuid).and_then(|id| engine.nodes.get(id))
        else {
            continue;
        };
        let (source, duration) = block.source_duration(engine)?;
        let (Some((source, MediaKind::Video)), Some(duration)) = (source, duration) else {
            continue;
        };
        if !work.new_blocks.contains(&uuid) && !work.changed_channels.contains(&source.channel) {
            continue;
        }
        let Some(timing) = block.timing.current_id() else {
            continue;
        };
        let children = crate::parameters::domain_children(engine, timing)?;
        let field = |key| {
            children.iter().copied().find_map(|id| {
                let node = engine.nodes.get(id)?;
                if node.node_data().meta.decl_id.0 != key {
                    return None;
                }
                let ParamValue::Float(value) = node.engine_param_snapshot()?.value else {
                    return None;
                };
                Some((id, value))
            })
        };
        let (Some((length_node, length)), Some((offset_node, offset))) = (field("length_ms"), field("offset_ms"))
        else {
            continue;
        };
        let mut parent = block.node_data().parent;
        let fps = loop {
            let Some(node) = parent.and_then(|id| engine.nodes.get(id)) else {
                break None;
            };
            if let Some(sequence) = node.as_any().downcast_ref::<SequenceNode>() {
                break Some(f64::from(sequence.fps()));
            }
            parent = node.node_data().parent;
        };
        let Some(fps) = fps else { continue };
        let frame = 1000.0 / fps;
        let down = |ms: f64| (ms.max(0.0) * fps / 1000.0 + 1e-8).floor() * 1000.0 / fps;
        let next_offset = offset.min(down(duration - frame));
        let maximum = down(duration - next_offset).max(frame);
        let pending = block.fit_imported_video.get();
        let next_length = if pending { maximum } else { length.min(maximum) };
        if next_offset != offset {
            values.push((offset_node, ParamValue::Float(next_offset)));
        }
        if next_length != length {
            values.push((length_node, ParamValue::Float(next_length)));
        }
        if pending {
            values.push((block.fit_imported_video.id(), ParamValue::Bool(false)));
        }
    }
    if !values.is_empty() {
        engine.edits.push(Edit::SetParamsAtomic {
            values,
            behaviour: ParameterEventBehaviour::Append,
        });
        engine
            .settle_edit_notifications(64)
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}
