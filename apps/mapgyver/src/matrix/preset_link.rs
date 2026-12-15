use super::{
    configuration::Configuration,
    protocol::{ColumnId, TransitionCurve, TransitionDefinition},
};
use crate::{
    app::{AppEngine, AppNode},
    media::protocol::MediaId,
};
use golden_core::{
    logger::{LogLevel, log_message},
    node::{Curve, CurveEasing, CurveKey, Node, NodeId},
    presets::{PRESET_TYPE, PresetRecallScope, PresetRecallTransition, PresetTarget},
};
use std::{sync::LazyLock, time::Duration};

static LINEAR: LazyLock<Curve> = LazyLock::new(|| {
    Curve::new(vec![
        CurveKey::new(0.0, 0.0, CurveEasing::Linear),
        CurveKey::new(1.0, 1.0, CurveEasing::Linear),
    ])
});

fn linked_preset(engine: &AppEngine, column: ColumnId) -> Option<NodeId> {
    let node = engine.nodes.get(engine.node_id_by_uuid(column.0)?)?;
    let AppNode::MatrixColumn(column) = node else {
        return None;
    };
    if !crate::media::routing_enabled(engine, node) {
        return None;
    }
    let (uuid, _) = column.preset_link()?;
    let id = engine.node_id_by_uuid(uuid)?;
    (engine.nodes.get(id)?.get_type() == PRESET_TYPE).then_some(id)
}

pub(super) fn recall(
    engine: &mut AppEngine,
    media: MediaId,
    index: &Configuration,
    column: ColumnId,
    transition: TransitionDefinition,
) -> Result<(), String> {
    let preset = linked_preset(engine, column).or_else(|| {
        let position = index.column_positions[&column];
        let earlier = index.preset_columns.partition_point(|(ordinal, _)| *ordinal < position);
        index.preset_columns[..earlier]
            .iter()
            .rev()
            .find_map(|&(_, column)| linked_preset(engine, column))
    });
    let Some(preset) = preset else {
        return Ok(());
    };
    // The column launch owns this Matrix's loaded state, even when the linked
    // preset contains a capture of that same Matrix.
    let launches_this_matrix = |target: &PresetTarget| {
        super::preset::loaded_target(target)
            && (target.node == media.0
                || engine
                    .node_id_by_uuid(target.node)
                    .and_then(|id| super::controls::matrix_owner(engine, id))
                    == Some(media))
    };
    let resolution = engine.resolve_preset(preset)?;
    let scope_targets;
    let scope = if resolution
        .page(None, usize::MAX)
        .any(|row| launches_this_matrix(&row.target))
    {
        scope_targets = resolution
            .page(None, usize::MAX)
            .filter(|row| !launches_this_matrix(&row.target))
            .map(|row| row.target.clone())
            .collect::<Vec<_>>();
        PresetRecallScope::Targets(&scope_targets)
    } else {
        PresetRecallScope::All
    };
    let report = engine.recall_preset_with_transition(
        preset,
        scope,
        PresetRecallTransition {
            duration: Duration::from_millis(transition.duration_ms.into()),
            curve: (transition.curve == TransitionCurve::Linear).then(|| &*LINEAR),
        },
    )?;
    for failure in report.action_failures {
        log_message(LogLevel::Warning, "preset".into(), Some(preset), failure.message);
    }
    Ok(())
}
