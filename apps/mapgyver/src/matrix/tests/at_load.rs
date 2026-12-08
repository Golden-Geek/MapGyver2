use super::{controls::current, layer_settings::write, *};
use golden_core::parameter::ParamValue;

#[test]
fn saved_play_at_load_uses_first_enabled_column_without_editing_history() {
    let mut engine = fixture();
    let matrix = create(&mut engine, MediaKind::Matrix).media;
    let [disabled, first, last]: [ColumnId; 3] = columns(&mut engine, matrix, 3).try_into().unwrap();
    let disabled = engine.node_id_by_uuid(disabled.0).unwrap();
    assert!(
        apply_project_intent(
            &mut engine,
            UiEditIntent::PatchMeta {
                node: disabled,
                patch: golden_core::ui_sync::NodeMetaPatch {
                    enabled: Some(false),
                    ..Default::default()
                },
            }
        )
        .success
    );
    let MediaEditResult::MatrixColumnGroupCreated { group } = edit(
        &mut engine,
        matrix,
        MatrixEdit::AddColumnGroup {
            parent: None,
            label: Some("First group".into()),
        },
    ) else {
        panic!()
    };
    edit(
        &mut engine,
        matrix,
        MatrixEdit::MoveColumnItem {
            item: ColumnItemId::Column { id: first },
            parent: Some(group),
            after: None,
        },
    );
    // Whichever top-level item was last, put it after the nested first playable Column.
    edit(
        &mut engine,
        matrix,
        MatrixEdit::MoveColumnItem {
            item: ColumnItemId::Column { id: last },
            parent: None,
            after: Some(ColumnItemId::Group { id: group }),
        },
    );
    let disabled_matrix = create(&mut engine, MediaKind::Matrix).media;
    columns(&mut engine, disabled_matrix, 1);
    assert!(write(&mut engine, matrix.0, "matrix_play_at_load", ParamValue::Bool(true)).success);
    assert!(current(&engine, matrix).desired_column.is_none());

    let saved = to_sparse_project_json_pretty(&engine).unwrap();
    let mut loaded = from_sparse_project_json::<AppNode>(&saved).unwrap();
    golden_core::app::configure_loaded_engine(&mut loaded).unwrap();
    golden_core::app::prepare_engine_for_runtime(&mut loaded).unwrap();
    assert_eq!(current(&loaded, matrix).desired_column, Some(first));
    assert!(current(&loaded, disabled_matrix).desired_column.is_none());
    let launch = current(&loaded, matrix).launch_id;
    golden_core::app::configure_loaded_engine(&mut loaded).unwrap();
    assert_eq!(current(&loaded, matrix).launch_id, launch);
    assert_eq!(loaded.undo_len(), 0);
    edit(&mut loaded, matrix, MatrixEdit::ClearPlayback);
    assert!(current(&loaded, matrix).desired_column.is_none());
}
