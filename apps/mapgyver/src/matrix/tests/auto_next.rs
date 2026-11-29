use super::{
    column_enabled::enabled,
    controls::{current, parameter, pulse},
    video::{assign, clock, configured, cut, policy, tick},
    *,
};
use crate::media::video::protocol::VideoEdit;
use golden_core::{
    application::service_script_app_operations,
    node::NodeUuid,
    parameter::{ParamValue, ParameterEventBehaviour},
};
use std::time::{Duration, Instant};

fn setting(engine: &mut AppEngine, owner: NodeUuid, field: &str, value: ParamValue) {
    let node = parameter(engine, owner, field);
    let result = apply_project_intent(
        engine,
        UiEditIntent::SetParam {
            node,
            value,
            behaviour: ParameterEventBehaviour::Append,
        },
    );
    assert!(result.success, "{result:?}");
}

fn settle(engine: &mut AppEngine) {
    tick(engine);
    service_script_app_operations(engine).unwrap();
}

fn wait_for(engine: &mut AppEngine, span: Duration, mut condition: impl FnMut(&AppEngine) -> bool) -> bool {
    let until = Instant::now() + span;
    loop {
        settle(engine);
        if condition(engine) {
            return true;
        }
        if Instant::now() >= until {
            return false;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn fixture_with_cells(source_kind: MediaKind) -> (AppEngine, MediaId, MediaId, LayerId, [ColumnId; 2], CellId) {
    let mut engine = fixture();
    let media = create(&mut engine, MediaKind::Matrix).media;
    let source = create(&mut engine, source_kind).media;
    let next = create(&mut engine, MediaKind::SolidColor).media;
    let row = layer(layers(&mut engine, media, None, 1)[0]);
    let columns: [ColumnId; 2] = columns(&mut engine, media, 2).try_into().unwrap();
    assign(&mut engine, media, row, columns[0], source);
    assign(&mut engine, media, row, columns[1], next);
    let cell = inspect(&mut engine, media)
        .cells
        .into_iter()
        .find(|cell| cell.definition.column == columns[0])
        .unwrap()
        .id;
    (engine, media, source, row, columns, cell)
}

fn has_cell(engine: &AppEngine, media: MediaId, row: LayerId, column: ColumnId) -> bool {
    current(engine, media)
        .layers
        .iter()
        .any(|request| request.layer == row && request.column == Some(column))
}

#[test]
fn auto_next_timed_respects_disabled_mode_and_stop_without_authoring_history() {
    let (mut engine, media, _, row, [first, next], cell) = fixture_with_cells(MediaKind::SolidColor);
    setting(&mut engine, cell.0, "auto_next_time_ms", ParamValue::Float(30.0));
    cut(&mut engine, media, first);
    assert!(!wait_for(&mut engine, Duration::from_millis(80), |engine| has_cell(
        engine, media, row, next
    )));

    setting(
        &mut engine,
        cell.0,
        "auto_next",
        ParamValue::Enum("Specific Time".into()),
    );
    let history = engine.undo_len();
    assert!(wait_for(&mut engine, Duration::from_secs(2), |engine| has_cell(
        engine, media, row, next
    )));
    assert_eq!(current(&engine, media).desired_column, Some(first));
    assert_eq!(engine.undo_len(), history);

    setting(&mut engine, cell.0, "auto_next_time_ms", ParamValue::Float(250.0));
    cut(&mut engine, media, first);
    settle(&mut engine);
    edit(&mut engine, media, MatrixEdit::ClearPlayback);
    assert!(!wait_for(&mut engine, Duration::from_millis(350), |engine| has_cell(
        engine, media, row, next
    )));
    assert!(current(&engine, media).desired_column.is_none());
}

#[test]
fn layer_auto_next_wraps_playable_cells_and_respects_persisted_cell_overrides() {
    let (mut engine, media, source, row, [first, disabled], first_cell) = fixture_with_cells(MediaKind::SolidColor);
    let [empty, last]: [ColumnId; 2] = columns(&mut engine, media, 2).try_into().unwrap();
    enabled(&mut engine, disabled.0, false);
    edit(
        &mut engine,
        media,
        MatrixEdit::EnsureCell {
            layer: row,
            column: empty,
        },
    );
    assign(&mut engine, media, row, last, source);
    let last_cell = inspect(&mut engine, media)
        .cells
        .into_iter()
        .find(|cell| cell.definition.column == last)
        .unwrap()
        .id;
    setting(
        &mut engine,
        row.0,
        "auto_next",
        ParamValue::Enum("Specific Time".into()),
    );
    setting(&mut engine, row.0, "auto_next_time_ms", ParamValue::Float(100.0));
    setting(&mut engine, last_cell.0, "auto_next", ParamValue::Enum("None".into()));

    let authored = to_sparse_project_json_pretty(&engine).unwrap();
    let mut engine = from_sparse_project_json::<AppNode>(&authored).unwrap();
    golden_core::app::prepare_engine_for_runtime(&mut engine).unwrap();
    assert_eq!(current(&engine, media), MatrixPlaybackSnapshot::default());
    let history = engine.undo_len();
    cut(&mut engine, media, first);
    assert!(wait_for(&mut engine, Duration::from_secs(2), |engine| has_cell(
        engine, media, row, last
    )));
    let at_last = current(&engine, media);
    assert!(!wait_for(&mut engine, Duration::from_millis(180), |engine| current(
        &engine, media
    )
        != at_last));
    assert_eq!(engine.undo_len(), history);

    setting(
        &mut engine,
        last_cell.0,
        "auto_next",
        ParamValue::Enum("Inherit".into()),
    );
    assert!(wait_for(&mut engine, Duration::from_secs(2), |engine| has_cell(
        engine, media, row, first
    )));
    assert_eq!(current(&engine, media).desired_column, Some(first));
    assert!(wait_for(&mut engine, Duration::from_secs(2), |engine| has_cell(
        engine, media, row, last
    )));

    setting(&mut engine, row.0, "auto_next_time_ms", ParamValue::Float(10_000.0));
    setting(&mut engine, first_cell.0, "auto_next_time_ms", ParamValue::Float(30.0));
    setting(
        &mut engine,
        first_cell.0,
        "auto_next",
        ParamValue::Enum("Specific Time".into()),
    );
    cut(&mut engine, media, first);
    assert!(wait_for(&mut engine, Duration::from_secs(2), |engine| has_cell(
        engine, media, row, last
    )));
    setting(&mut engine, row.0, "auto_next_time_ms", ParamValue::Float(100.0));
    pulse(&mut engine, row.0, "stop");
    assert_eq!(current(&engine, media).layers[0].column, None);
    assert!(!wait_for(&mut engine, Duration::from_millis(180), |engine| has_cell(
        engine, media, row, first
    )));

    enabled(&mut engine, last.0, false);
    cut(&mut engine, media, first);
    let only_cell = current(&engine, media);
    assert!(!wait_for(&mut engine, Duration::from_millis(100), |engine| current(
        &engine, media
    )
        != only_cell));
}

#[test]
fn auto_next_crop_endpoint_and_transition_lead_use_the_live_video_clock() {
    for include_transition in [false, true] {
        let (mut engine, media, video, row, [first, next], cell) = fixture_with_cells(MediaKind::Video);
        let clock = clock(&engine, video);
        clock.prepare(Duration::from_secs(10)).unwrap();
        policy(
            &mut engine,
            video,
            VideoEdit::Crop {
                start_ms: 2000.0,
                end_ms: Some(2600.0),
            },
        );
        policy(&mut engine, video, VideoEdit::Speed { speed: 0.0 });
        configured(&mut engine, media, next, 1200);
        setting(
            &mut engine,
            cell.0,
            "auto_next",
            ParamValue::Enum("End of Media".into()),
        );
        setting(
            &mut engine,
            cell.0,
            "auto_next_lead",
            ParamValue::Bool(include_transition),
        );
        let history = engine.undo_len();
        cut(&mut engine, media, first);
        assert!(!wait_for(&mut engine, Duration::from_millis(80), |engine| has_cell(
            engine, media, row, next
        )));
        policy(&mut engine, video, VideoEdit::Speed { speed: 1.0 });
        assert!(wait_for(&mut engine, Duration::from_secs(2), |engine| has_cell(
            engine, media, row, next
        )));
        let sampled = clock.sample().unwrap();
        assert_eq!(sampled.duration, Duration::from_millis(600));
        assert_eq!(sampled.playing, include_transition);
        if !include_transition {
            assert_eq!(sampled.position, sampled.duration);
        }
        let snapshot = current(&engine, media);
        assert_eq!(snapshot.desired_column, Some(first));
        assert_eq!(
            snapshot
                .layers
                .iter()
                .find(|request| request.layer == row)
                .unwrap()
                .transition
                .duration_ms,
            1200
        );
        assert_eq!(
            engine.undo_len(),
            history + 1,
            "Only the authored Video Speed edit changes history"
        );
    }
}
