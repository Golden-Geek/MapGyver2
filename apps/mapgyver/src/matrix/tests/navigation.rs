use super::{
    cell_playback::{at, capture, time},
    column_enabled::enabled,
    column_groups::{group, nested_columns},
    controls::{current, pulse},
    *,
};
use MatrixNavigationDirection::{Next, Previous};

fn cut(engine: &mut AppEngine, media: MediaId, column: ColumnId) {
    edit(
        engine,
        media,
        MatrixEdit::LaunchColumn {
            column,
            mode: LaunchMode::Cut,
        },
    );
}

#[test]
fn matrix_column_navigation_uses_enabled_flattened_order_and_authored_transition() {
    let mut engine = fixture();
    let media = create(&mut engine, MediaKind::Matrix).media;
    let row = layer(layers(&mut engine, media, None, 1)[0]);
    let first = columns(&mut engine, media, 1)[0];
    let outer = group(&mut engine, media, None);
    let direct = nested_columns(&mut engine, media, outer, 1)[0];
    let inner = group(&mut engine, media, Some(outer));
    let nested = nested_columns(&mut engine, media, inner, 2);
    let last = columns(&mut engine, media, 1)[0];
    enabled(&mut engine, nested[0].0, false);
    edit(
        &mut engine,
        media,
        MatrixEdit::ConfigureColumn {
            column: nested[1],
            definition: ColumnDefinition {
                transition: Some(TransitionDefinition {
                    duration_ms: 700,
                    curve: TransitionCurve::Smooth,
                }),
            },
        },
    );
    let source = create(&mut engine, MediaKind::SolidColor);
    edit(
        &mut engine,
        media,
        MatrixEdit::SetCells {
            assignments: [first, last]
                .map(|column| CellAssignment {
                    layer: row,
                    column,
                    source: Some(source),
                })
                .into(),
        },
    );
    let first_cell = inspect(&mut engine, media)
        .cells
        .into_iter()
        .find(|cell| cell.layer == row && cell.definition.column == first)
        .unwrap()
        .definition
        .source
        .unwrap();
    let now = time();
    let history = engine.undo_len();
    let authored = to_sparse_project_json_pretty(&engine).unwrap();

    pulse(&mut engine, media.0, "previous_column");
    let tail = current(&engine, media);
    assert_eq!(tail.desired_column, Some(last));
    edit(&mut engine, media, MatrixEdit::NavigateColumn { direction: Next });
    assert_eq!(current(&engine, media), tail);

    edit(&mut engine, media, MatrixEdit::NavigateColumn { direction: Previous });
    let inner = current(&engine, media);
    assert_eq!(inner.desired_column, Some(nested[1]));
    assert_eq!(inner.transition.duration_ms, 700);
    pulse(&mut engine, media.0, "previous_column");
    assert_eq!(current(&engine, media).desired_column, Some(direct));
    edit(&mut engine, media, MatrixEdit::NavigateColumn { direction: Previous });
    let head = current(&engine, media);
    assert_eq!(head.desired_column, Some(first));
    // The Matrix anchor carries its inherited Layer requests.
    assert!(head.layers.is_empty());
    assert!(
        capture(&engine, media, row, now)
            .inputs
            .iter()
            .any(|input| input.source == first_cell)
    );
    pulse(&mut engine, media.0, "previous_column");
    assert_eq!(current(&engine, media), head);
    pulse(&mut engine, media.0, "next_column");
    assert_eq!(current(&engine, media).desired_column, Some(direct));

    edit(&mut engine, media, MatrixEdit::ClearPlayback);
    let stopped = current(&engine, media);
    assert_eq!(stopped.desired_column, None);
    assert!(stopped.layers.is_empty());
    edit(&mut engine, media, MatrixEdit::NavigateColumn { direction: Next });
    assert_eq!(current(&engine, media).desired_column, Some(first));
    pulse(&mut engine, media.0, "stop_all");
    let stopped = current(&engine, media);
    assert_eq!(stopped.desired_column, None);
    assert!(stopped.layers.is_empty());
    assert!(capture(&engine, media, row, at(now, 1000)).inputs.is_empty());
    assert_eq!(engine.undo_len(), history);
    assert_eq!(to_sparse_project_json_pretty(&engine).unwrap(), authored);
}

#[test]
fn matrix_group_navigation_steps_through_enabled_top_level_columns_and_groups() {
    let mut engine = fixture();
    let media = create(&mut engine, MediaKind::Matrix).media;
    let before = columns(&mut engine, media, 1)[0];
    let outer = group(&mut engine, media, None);
    let disabled = nested_columns(&mut engine, media, outer, 1)[0];
    enabled(&mut engine, disabled.0, false);
    let inner = group(&mut engine, media, Some(outer));
    let deep = nested_columns(&mut engine, media, inner, 2);
    group(&mut engine, media, None); // Empty groups do not consume a navigation step.
    let disabled_root = columns(&mut engine, media, 1)[0];
    enabled(&mut engine, disabled_root.0, false);
    let between = columns(&mut engine, media, 1)[0];
    let second = group(&mut engine, media, None);
    let second_first = nested_columns(&mut engine, media, second, 2)[0];
    let history = engine.undo_len();
    let authored = to_sparse_project_json_pretty(&engine).unwrap();

    pulse(&mut engine, media.0, "next_column_group");
    assert_eq!(current(&engine, media).desired_column, Some(before));
    pulse(&mut engine, media.0, "next_column_group");
    assert_eq!(current(&engine, media).desired_column, Some(deep[0]));
    cut(&mut engine, media, deep[1]);
    edit(&mut engine, media, MatrixEdit::NavigateColumnGroup { direction: Next });
    assert_eq!(current(&engine, media).desired_column, Some(between));
    pulse(&mut engine, media.0, "next_column_group");
    let tail = current(&engine, media);
    assert_eq!(tail.desired_column, Some(second_first));
    pulse(&mut engine, media.0, "next_column_group");
    assert_eq!(current(&engine, media), tail);
    pulse(&mut engine, media.0, "previous_column_group");
    assert_eq!(current(&engine, media).desired_column, Some(between));
    edit(
        &mut engine,
        media,
        MatrixEdit::NavigateColumnGroup { direction: Previous },
    );
    assert_eq!(current(&engine, media).desired_column, Some(deep[0]));

    pulse(&mut engine, media.0, "previous_column_group");
    let start = current(&engine, media);
    assert_eq!(start.desired_column, Some(before));
    pulse(&mut engine, media.0, "previous_column_group");
    assert_eq!(current(&engine, media), start);
    pulse(&mut engine, media.0, "stop_all");
    edit(
        &mut engine,
        media,
        MatrixEdit::NavigateColumnGroup { direction: Previous },
    );
    assert_eq!(current(&engine, media).desired_column, Some(second_first));
    assert_eq!(engine.undo_len(), history);
    assert_eq!(to_sparse_project_json_pretty(&engine).unwrap(), authored);
}

#[test]
fn matrix_group_depth_navigation_steps_through_groups_and_columns_in_axis_order() {
    let mut engine = fixture();
    let media = create(&mut engine, MediaKind::Matrix).media;
    let left = group(&mut engine, media, None);
    let left_inner = group(&mut engine, media, Some(left));
    let left_columns = nested_columns(&mut engine, media, left_inner, 2);
    group(&mut engine, media, Some(left)); // Empty Group at the requested depth.
    let standalone = columns(&mut engine, media, 1)[0];
    let right = group(&mut engine, media, None);
    let skipped = group(&mut engine, media, Some(right));
    let skipped_column = nested_columns(&mut engine, media, skipped, 1)[0];
    enabled(&mut engine, skipped_column.0, false);
    let right_inner = group(&mut engine, media, Some(right));
    let leaf_group = group(&mut engine, media, Some(right_inner));
    let right_column = nested_columns(&mut engine, media, leaf_group, 1)[0];
    let authored = to_sparse_project_json_pretty(&engine).unwrap();
    let history = engine.undo_len();
    let step = |engine: &mut AppEngine, depth, direction| {
        edit(
            engine,
            media,
            MatrixEdit::NavigateColumnGroupAtDepth { depth, direction },
        );
        current(engine, media).desired_column
    };

    cut(&mut engine, media, left_columns[1]);
    assert_eq!(step(&mut engine, 1, Next), Some(standalone));
    assert_eq!(step(&mut engine, 1, Next), Some(right_column));
    assert_eq!(step(&mut engine, 1, Next), Some(right_column)); // No wrap.
    assert_eq!(step(&mut engine, 1, Previous), Some(standalone));
    assert_eq!(step(&mut engine, 1, Previous), Some(left_columns[0]));
    assert_eq!(step(&mut engine, 2, Next), Some(left_columns[1]));
    assert_eq!(step(&mut engine, 2, Next), Some(standalone));
    assert_eq!(step(&mut engine, 2, Next), Some(right_column));
    assert_eq!(step(&mut engine, 3, Previous), Some(right_column)); // Missing depth is a no-op.
    assert_eq!(engine.undo_len(), history);
    assert_eq!(to_sparse_project_json_pretty(&engine).unwrap(), authored);
}

#[test]
fn a_single_intermediate_group_is_one_step_among_its_ungrouped_neighbours() {
    let mut engine = fixture();
    let media = create(&mut engine, MediaKind::Matrix).media;
    let outer = group(&mut engine, media, None);
    let before = nested_columns(&mut engine, media, outer, 1)[0];
    let inner = group(&mut engine, media, Some(outer));
    let inside = nested_columns(&mut engine, media, inner, 2);
    let after = nested_columns(&mut engine, media, outer, 1)[0];
    let tail = columns(&mut engine, media, 1)[0];
    let step = |engine: &mut AppEngine, direction| {
        edit(
            engine,
            media,
            MatrixEdit::NavigateColumnGroupAtDepth { depth: 1, direction },
        );
        current(engine, media).desired_column
    };

    cut(&mut engine, media, before);
    assert_eq!(step(&mut engine, Next), Some(inside[0]));
    assert_eq!(step(&mut engine, Next), Some(after));
    assert_eq!(step(&mut engine, Next), Some(tail));
    assert_eq!(step(&mut engine, Previous), Some(after));
    assert_eq!(step(&mut engine, Previous), Some(inside[0]));
    cut(&mut engine, media, inside[1]);
    assert_eq!(step(&mut engine, Previous), Some(before));
}
