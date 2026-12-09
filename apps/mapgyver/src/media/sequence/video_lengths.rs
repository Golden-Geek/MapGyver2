//! Resolve probe results on the control thread, independently of preview demand.
use super::{MediaKind, block_layers};
use crate::app::{AppEngine, AppNode};
use golden_core::{
    edit::Edit,
    node::{Node, NodeId},
    parameter::{ParamValue, ParameterEventBehaviour},
};
use std::collections::BTreeMap;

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
    let mut extensions = BTreeMap::<u64, f64>::new();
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
        let Some(sequence) = block
            .node_data()
            .parent
            .and_then(|parent| block_layers::sequence(parent, |id| engine.nodes.get(id).map(|node| node as &dyn Node)))
        else {
            continue;
        };
        let (next_offset, maximum) = block_layers::fit_source(duration, offset, f64::from(sequence.fps()));
        let pending = block.fit_imported_video.get();
        let next_length = if pending { maximum } else { length.min(maximum) };
        if next_offset != offset {
            values.push((offset_node, ParamValue::Float(next_offset)));
        }
        if next_length != length {
            values.push((length_node, ParamValue::Float(next_length)));
        }
        if pending {
            if let Some((_, start)) = field("start_ms")
                && let Some((id, end)) = block_layers::duration_extension(engine, sequence, start, next_length)
            {
                // Multiple clips can resolve in the same probe batch for this Sequence.
                let furthest = extensions.entry(id.0).or_insert(end);
                *furthest = furthest.max(end);
            }
            values.push((block.fit_imported_video.id(), ParamValue::Bool(false)));
        }
    }
    values.extend(
        extensions
            .into_iter()
            .map(|(id, end)| (NodeId(id), ParamValue::Float(end))),
    );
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
