use super::*;
use crate::media::tests::preset_tools;
use golden_core::node::Node;
use serde_json::json;

#[test]
fn column_preset_links_follow_column_scope_and_persist() {
    use super::controls::{current, pulse};
    use golden_core::parameter::{NodeReference, ParamValue, ParameterEventBehaviour};

    let mut engine = fixture();
    let matrix = create(&mut engine, MediaKind::Matrix).media;
    let [first, temporary, later] = columns(&mut engine, matrix, 3).try_into().unwrap();
    let source = create(&mut engine, MediaKind::SolidColor);
    let red = preset_tools::capture_color(&mut engine, source, [1.0, 0.0, 0.0, 1.0]);
    let green = preset_tools::capture_color(&mut engine, source, [0.0, 1.0, 0.0, 1.0]);
    let write = |engine: &mut AppEngine, column: ColumnId, field: &str, value| {
        let owner = engine.node_id_by_uuid(column.0).unwrap();
        let node = engine
            .nodes
            .iter()
            .find_map(|(id, node)| {
                (node.node_data().meta.decl_id.0 == format!("preset_link/{field}")
                    && node
                        .node_data()
                        .parent
                        .and_then(|id| engine.nodes.get(id))
                        .is_some_and(|parent| parent.node_data().parent == Some(owner)))
                .then_some(id)
            })
            .unwrap();
        let ack = apply_project_intent(
            engine,
            UiEditIntent::SetParam {
                node,
                value,
                behaviour: ParameterEventBehaviour::Append,
            },
        );
        assert!(ack.success, "{ack:?}");
    };
    for (column, preset) in [(first, red), (temporary, green)] {
        write(
            &mut engine,
            column,
            "preset",
            ParamValue::Reference(NodeReference::new(preset)),
        );
    }
    write(
        &mut engine,
        first,
        "preset_scope",
        ParamValue::Enum("Starting this column".into()),
    );
    let verify = |engine: &mut AppEngine, column: ColumnId, value| {
        pulse(engine, column.0, "cut");
        assert_eq!(current(engine, matrix).desired_column, Some(column));
        let id = preset_tools::color_parameter(engine, source);
        assert_eq!(
            engine.nodes.get(id).unwrap().engine_param_snapshot().unwrap().value,
            value
        );
    };
    let red_value = ParamValue::Color(1.0, 0.0, 0.0, 1.0);
    let green_value = ParamValue::Color(0.0, 1.0, 0.0, 1.0);
    // Jumping straight to a later column still resolves an earlier link.
    verify(&mut engine, later, red_value.clone());
    verify(&mut engine, temporary, green_value.clone());
    verify(&mut engine, later, red_value.clone());

    edit(
        &mut engine,
        matrix,
        MatrixEdit::ConfigureColumn {
            column: temporary,
            definition: ColumnDefinition {
                transition: Some(TransitionDefinition {
                    duration_ms: 800,
                    curve: TransitionCurve::Linear,
                }),
            },
        },
    );
    pulse(&mut engine, temporary.0, "play");
    let id = preset_tools::color_parameter(&engine, source);
    engine.run_tick(std::time::Duration::from_millis(200)).unwrap();
    assert_eq!(
        engine.nodes.get(id).unwrap().engine_param_snapshot().unwrap().value,
        ParamValue::Color(0.75, 0.25, 0.0, 1.0)
    );
    engine.run_tick(std::time::Duration::from_millis(600)).unwrap();
    assert_eq!(
        engine.nodes.get(id).unwrap().engine_param_snapshot().unwrap().value,
        green_value
    );
    verify(&mut engine, later, red_value.clone());

    let row = layer(layers(&mut engine, matrix, None, 1)[0]);
    edit(
        &mut engine,
        matrix,
        MatrixEdit::SetCells {
            assignments: vec![CellAssignment {
                layer: row,
                column: temporary,
                source: Some(source),
            }],
        },
    );
    edit(
        &mut engine,
        matrix,
        MatrixEdit::LaunchCell {
            layer: row,
            column: temporary,
            mode: LaunchMode::Cut,
        },
    );
    let id = preset_tools::color_parameter(&engine, source);
    assert_eq!(
        engine.nodes.get(id).unwrap().engine_param_snapshot().unwrap().value,
        red_value
    );

    let document = to_sparse_project_json_pretty(&engine).unwrap();
    let mut reopened = from_sparse_project_json::<AppNode>(&document).unwrap();
    golden_core::app::prepare_engine_for_runtime(&mut reopened).unwrap();
    verify(&mut reopened, temporary, green_value);
    verify(&mut reopened, later, red_value);
}

#[test]
fn loaded_matrix_recall_restores_scoped_launches_and_reopens_at_play_at_load() {
    use super::{
        controls::{current, pulse},
        layer_settings::write,
    };
    use golden_core::parameter::ParamValue;

    let mut engine = fixture();
    let matrix = create(&mut engine, MediaKind::Matrix).media;
    let [first, saved, override_column] = columns(&mut engine, matrix, 3).try_into().unwrap();
    let [follow, individual, stopped] = layers(&mut engine, matrix, None, 3)
        .into_iter()
        .map(layer)
        .collect::<Vec<_>>()
        .try_into()
        .unwrap();
    let source = create(&mut engine, MediaKind::SolidColor);
    edit(
        &mut engine,
        matrix,
        MatrixEdit::SetCells {
            assignments: vec![
                CellAssignment {
                    layer: follow,
                    column: saved,
                    source: Some(source),
                },
                CellAssignment {
                    layer: individual,
                    column: override_column,
                    source: Some(source),
                },
                CellAssignment {
                    layer: stopped,
                    column: saved,
                    source: Some(source),
                },
            ],
        },
    );
    edit(
        &mut engine,
        matrix,
        MatrixEdit::LaunchColumn {
            column: saved,
            mode: LaunchMode::Cut,
        },
    );
    edit(
        &mut engine,
        matrix,
        MatrixEdit::LaunchCell {
            layer: individual,
            column: override_column,
            mode: LaunchMode::Cut,
        },
    );
    pulse(&mut engine, stopped.0, "stop");
    let snapshot = current(&engine, matrix);
    assert!(
        snapshot
            .layers
            .iter()
            .any(|request| request.layer == stopped && request.column.is_none())
    );

    let (preset, member) = preset_tools::new(&mut engine, matrix.0);
    for (name, value) in [
        ("loaded", json!({"Bool":true})),
        ("ordering", json!({"Bool":false})),
        ("enablement", json!({"Bool":false})),
        ("transitions", json!({"Bool":false})),
        ("appearance", json!({"Bool":false})),
        ("loaded-transition", json!({"Enum":"Cut"})),
    ] {
        preset_tools::option(&mut engine, preset, member, name, value);
    }
    let captured = preset_tools::edit(
        &mut engine,
        json!({"kind":"capture","preset":preset,"mode":{"kind":"includeAll"}}),
    );
    assert_eq!(captured["written"], inspect(&mut engine, matrix).items.len() + 1);
    edit(
        &mut engine,
        matrix,
        MatrixEdit::LaunchColumn {
            column: first,
            mode: LaunchMode::Cut,
        },
    );
    let before = to_sparse_project_json_pretty(&engine).unwrap();
    let history = engine.undo_len();
    preset_tools::edit(
        &mut engine,
        json!({"kind":"recall","preset":preset,"mode":"immediate","scope":{
            "kind":"slot","slot":{"member":member,"target":{"node":individual.0,"aspect":"matrix-loaded-layer"}}
        }}),
    );
    let scoped = current(&engine, matrix);
    assert_eq!(scoped.desired_column, Some(first));
    assert_eq!(scoped.layers.len(), 1);
    assert_eq!(scoped.layers[0].column, Some(override_column));
    preset_tools::edit(
        &mut engine,
        json!({"kind":"recall","preset":preset,"mode":"immediate","scope":{"kind":"all"}}),
    );
    let loaded = current(&engine, matrix);
    assert_eq!(loaded.desired_column, Some(saved));
    assert_eq!(loaded.transition.duration_ms, 0);
    assert!(
        loaded.layers.iter().any(|request| request.layer == individual
            && request.column == Some(override_column)
            && request.individual)
    );
    assert!(
        loaded
            .layers
            .iter()
            .any(|request| request.layer == stopped && request.column.is_none())
    );
    assert_eq!(engine.undo_len(), history);
    assert_eq!(to_sparse_project_json_pretty(&engine).unwrap(), before);
    assert!(write(&mut engine, matrix.0, "matrix_play_at_load", ParamValue::Bool(true)).success);
    let saved_project = to_sparse_project_json_pretty(&engine).unwrap();
    let mut reopened = from_sparse_project_json::<AppNode>(&saved_project).unwrap();
    golden_core::app::configure_loaded_engine(&mut reopened).unwrap();
    golden_core::app::prepare_engine_for_runtime(&mut reopened).unwrap();
    let reopened_state = current(&reopened, matrix);
    assert_ne!(reopened_state.desired_column, loaded.desired_column);
    assert!(reopened_state.desired_column.is_some());
    assert!(
        reopened_state
            .layers
            .iter()
            .all(|request| !request.individual && request.column.is_some())
    );

    edit(
        &mut engine,
        matrix,
        MatrixEdit::LaunchColumn {
            column: first,
            mode: LaunchMode::Cut,
        },
    );
    edit(
        &mut engine,
        matrix,
        MatrixEdit::RemoveCell {
            layer: individual,
            column: override_column,
        },
    );
    let remaining_cells = inspect(&mut engine, matrix).cells;
    preset_tools::edit(
        &mut engine,
        json!({"kind":"recall","preset":preset,"mode":"immediate","scope":{"kind":"all"}}),
    );
    assert_eq!(inspect(&mut engine, matrix).cells, remaining_cells);
    assert!(
        current(&engine, matrix)
            .layers
            .iter()
            .all(|request| request.layer != individual || !request.individual)
    );

    edit(&mut engine, matrix, MatrixEdit::ClearPlayback);
    edit(
        &mut engine,
        matrix,
        MatrixEdit::LaunchCell {
            layer: follow,
            column: saved,
            mode: LaunchMode::Cut,
        },
    );
    for (node, aspect) in [(follow.0, "matrix-loaded-layer"), (matrix.0, "matrix-loaded-column")] {
        preset_tools::edit(
            &mut engine,
            json!({"kind":"recall","preset":preset,"mode":"immediate","scope":{
                "kind":"slot","slot":{"member":member,"target":{"node":node,"aspect":aspect}}
            }}),
        );
    }
    let followed = current(&engine, matrix);
    assert_eq!(followed.desired_column, Some(saved));
    assert!(
        followed
            .layers
            .iter()
            .all(|request| request.layer != follow || request.column == Some(saved))
    );

    preset_tools::option(&mut engine, preset, member, "appearance", json!({"Bool":true}));
    preset_tools::edit(
        &mut engine,
        json!({"kind":"capture","preset":preset,"mode":{"kind":"includeAll"}}),
    );
    let follow_item = MatrixItemId::Layer { id: follow };
    let settings = |engine: &mut AppEngine| {
        inspect(engine, matrix)
            .items
            .into_iter()
            .find(|item| item.id == follow_item)
            .unwrap()
            .settings
    };
    let authored = settings(&mut engine);
    let mut modified = authored.clone();
    modified.opacity = 0.25;
    edit(
        &mut engine,
        matrix,
        MatrixEdit::ConfigureItem {
            item: follow_item,
            settings: modified,
        },
    );
    edit(
        &mut engine,
        matrix,
        MatrixEdit::LaunchColumn {
            column: first,
            mode: LaunchMode::Cut,
        },
    );
    let history = engine.undo_len();
    preset_tools::edit(
        &mut engine,
        json!({"kind":"recall","preset":preset,"mode":"immediate","scope":{"kind":"all"}}),
    );
    assert_eq!(settings(&mut engine), authored);
    assert_eq!(engine.undo_len(), history + 1);
    let launch = current(&engine, matrix);
    assert_eq!(launch.desired_column, Some(saved));
    assert!(engine.undo().unwrap());
    assert_eq!(settings(&mut engine).opacity, 0.25);
    assert_eq!(current(&engine, matrix), launch);
    assert!(engine.redo().unwrap());
    assert_eq!(settings(&mut engine), authored);
    assert_eq!(current(&engine, matrix), launch);
}

#[test]
fn authored_matrix_recall_preserves_current_parents_and_uncaptured_sibling_slots() {
    let mut engine = fixture();
    let matrix = create(&mut engine, MediaKind::Matrix).media;
    let [a, b, c] = layers(&mut engine, matrix, None, 3).try_into().unwrap();
    let MediaEditResult::MatrixCreated { items, .. } = edit(
        &mut engine,
        matrix,
        MatrixEdit::AddGroup {
            parent: None,
            label: Some("Group".into()),
        },
    ) else {
        panic!("expected a row group")
    };
    let MatrixItemId::Group { id: group } = items[0] else {
        panic!("expected a row group")
    };
    let [left, right, removed] = columns(&mut engine, matrix, 3).try_into().unwrap();
    let source = create(&mut engine, MediaKind::SolidColor);
    edit(
        &mut engine,
        matrix,
        MatrixEdit::SetCells {
            assignments: vec![CellAssignment {
                layer: layer(a),
                column: left,
                source: Some(source),
            }],
        },
    );
    let (preset, member) = preset_tools::new(&mut engine, matrix.0);
    preset_tools::option(&mut engine, preset, member, "enablement", json!({"Bool":true}));
    let captured = preset_tools::edit(
        &mut engine,
        json!({"kind":"capture","preset":preset,"mode":{"kind":"includeAll"}}),
    );
    assert!(captured["written"].as_u64().unwrap() > 10);
    edit(
        &mut engine,
        matrix,
        MatrixEdit::MoveItem {
            item: c,
            parent: Some(group),
            after: None,
        },
    );
    edit(
        &mut engine,
        matrix,
        MatrixEdit::MoveItem {
            item: b,
            parent: None,
            after: None,
        },
    );
    let inserted = layers(&mut engine, matrix, None, 1)[0];
    edit(
        &mut engine,
        matrix,
        MatrixEdit::MoveItem {
            item: inserted,
            parent: None,
            after: Some(b),
        },
    );
    edit(&mut engine, matrix, MatrixEdit::RemoveColumn { column: removed });
    edit(
        &mut engine,
        matrix,
        MatrixEdit::ReorderColumn {
            column: right,
            after: None,
        },
    );
    let id = engine.node_id_by_uuid(layer(a).0).unwrap();
    engine.edits.push(golden_core::edit::Edit::PatchMeta {
        node: id,
        patch: golden_core::node::NodeMetaPatch {
            enabled: Some(false),
            ..Default::default()
        },
    });
    engine.apply_edits().unwrap();
    let mut settings = inspect(&mut engine, matrix)
        .items
        .into_iter()
        .find(|item| item.id == a)
        .unwrap()
        .settings;
    settings.opacity = 0.3;
    edit(&mut engine, matrix, MatrixEdit::ConfigureItem { item: a, settings });
    let before = inspect(&mut engine, matrix);
    let history = engine.undo_len();
    preset_tools::edit(
        &mut engine,
        json!({"kind":"recall","preset":preset,"mode":"immediate","scope":{"kind":"all"}}),
    );
    let after = inspect(&mut engine, matrix);
    assert_eq!(
        after
            .items
            .iter()
            .filter(|item| item.parent.is_none())
            .map(|item| item.id)
            .collect::<Vec<_>>(),
        vec![a, inserted, b, MatrixItemId::Group { id: group }],
    );
    assert_eq!(
        after.items.iter().find(|item| item.id == c).unwrap().parent,
        Some(group)
    );
    assert_eq!(
        after.columns.iter().map(|column| column.id).collect::<Vec<_>>(),
        vec![left, right]
    );
    assert_eq!(after.cells, before.cells);
    assert_eq!(
        after.items.iter().find(|item| item.id == a).unwrap().settings.opacity,
        0.3
    );
    assert!(engine.nodes.get(id).unwrap().node_data().meta.enabled);
    assert_eq!(engine.undo_len(), history + 1);
    assert!(engine.undo().unwrap());
    assert_eq!(inspect(&mut engine, matrix), before);
    assert!(!engine.nodes.get(id).unwrap().node_data().meta.enabled);
}
