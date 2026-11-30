use super::{
    cell_playback::{capture, time},
    video::{cut, tick},
    *,
};

#[test]
fn extension_routes_one_owned_media_around_overrides_and_uses_current_column_order() {
    let mut engine = fixture();
    let matrix = create(&mut engine, MediaKind::Matrix);
    let media = matrix.media;
    let row = layer(layers(&mut engine, media, None, 1)[0]);
    let [first, inherited, occupied, resumed, outside] = columns(&mut engine, media, 5).try_into().unwrap();
    let a = create(&mut engine, MediaKind::SolidColor);
    let b = create(&mut engine, MediaKind::SolidColor);
    edit(
        &mut engine,
        media,
        MatrixEdit::SetCells {
            assignments: vec![
                CellAssignment {
                    layer: row,
                    column: first,
                    source: Some(a),
                },
                CellAssignment {
                    layer: row,
                    column: occupied,
                    source: Some(b),
                },
            ],
        },
    );
    let legacy = to_sparse_project_json_pretty(&engine).unwrap();
    let mut loaded = from_sparse_project_json::<AppNode>(&legacy).unwrap();
    loaded.apply_edits().unwrap();
    assert!(
        inspect(&mut loaded, media)
            .cells
            .iter()
            .all(|cell| cell.definition.settings.extend == 0)
    );

    edit(
        &mut engine,
        media,
        MatrixEdit::ConfigureCell {
            layer: row,
            column: first,
            settings: CellSettings {
                position: [7.0, 2.0],
                extend: 3,
                ..Default::default()
            },
        },
    );
    assert!(engine.undo().unwrap());
    assert!(engine.redo().unwrap());
    let authored = inspect(&mut engine, media);
    let saved = to_sparse_project_json_pretty(&engine).unwrap();
    let mut loaded = from_sparse_project_json::<AppNode>(&saved).unwrap();
    loaded.apply_edits().unwrap();
    assert_eq!(inspect(&mut loaded, media), authored);
    let cell = |column| {
        authored
            .cells
            .iter()
            .find(|cell| cell.definition.column == column)
            .unwrap()
    };
    let original = cell(first);
    let original_source = original.definition.source;
    let override_source = cell(occupied).definition.source;
    let viewport = MatrixViewport {
        row_start: 0,
        row_count: 1,
        row_layout: None,
        axis_start: 1,
        axis_count: 4,
    };
    let MediaEditResult::MatrixViewport { snapshot } = edit(
        &mut engine,
        media,
        MatrixEdit::InspectViewport {
            viewport,
            selection: None,
        },
    ) else {
        panic!()
    };
    assert_eq!(
        snapshot.cells.len(),
        1,
        "only the authored override is present on the page"
    );
    assert_eq!(
        snapshot
            .cell_extensions
            .iter()
            .map(|extension| (extension.column, extension.origin))
            .collect::<Vec<_>>(),
        [
            (inherited, original.id),
            (occupied, original.id),
            (resumed, original.id)
        ]
    );

    cut(&mut engine, media, inherited);
    let now = time();
    let ChannelSource::Matrix { output } = snapshot.final_output.definition.source else {
        panic!()
    };
    let final_capture = crate::matrix::capture::capture(
        &engine,
        matrix,
        &output,
        &mut 4096,
        &mut Default::default(),
        &mut Vec::new(),
        Some(now),
    )
    .unwrap()
    .unwrap();
    assert_eq!(final_capture.observation.playback.desired_column, Some(inherited));
    assert_eq!(final_capture.inputs.len(), 1);
    let inputs = capture(&engine, media, row, now).inputs;
    assert_eq!(Some(inputs[0].source), original_source);
    assert_eq!(inputs[0].placement.as_ref().unwrap().position, [7.0, 2.0]);

    for (column, expected) in [(occupied, override_source), (resumed, original_source)] {
        edit(
            &mut engine,
            media,
            MatrixEdit::LaunchCell {
                layer: row,
                column,
                mode: LaunchMode::Cut,
            },
        );
        tick(&mut engine);
        assert_eq!(
            capture(&engine, media, row, now)
                .inputs
                .first()
                .map(|input| input.source),
            expected
        );
    }
    cut(&mut engine, media, outside);
    assert!(capture(&engine, media, row, now).inputs.is_empty());
    edit(
        &mut engine,
        media,
        MatrixEdit::DropColumn {
            column: outside,
            target: inherited,
            before: true,
        },
    );
    cut(&mut engine, media, outside);
    assert_eq!(
        Some(capture(&engine, media, row, now).inputs[0].source),
        original_source
    );
    assert_eq!(inspect(&mut engine, media).cells.len(), 2);
}

#[test]
fn moving_between_extension_columns_keeps_the_video_clock_running() {
    use super::video::{assign, clock, policy};
    use crate::media::video::protocol::VideoEdit;
    use std::time::Duration;

    let mut engine = fixture();
    let video = create(&mut engine, MediaKind::Video);
    let control = clock(&engine, video.media);
    control.prepare(Duration::from_secs(10)).unwrap();
    policy(&mut engine, video.media, VideoEdit::Speed { speed: 0.0 });
    let matrix = create(&mut engine, MediaKind::Matrix).media;
    let row = layer(layers(&mut engine, matrix, None, 1)[0]);
    let [first, second, third] = columns(&mut engine, matrix, 3).try_into().unwrap();
    assign(&mut engine, matrix, row, first, video.media);
    edit(
        &mut engine,
        matrix,
        MatrixEdit::ConfigureCell {
            layer: row,
            column: first,
            settings: CellSettings {
                extend: 2,
                ..Default::default()
            },
        },
    );
    cut(&mut engine, matrix, first);
    policy(&mut engine, video.media, VideoEdit::Seek { position_ms: 1250.0 });
    for column in [second, third] {
        cut(&mut engine, matrix, column);
        assert!(control.sample().unwrap().playing);
        assert_eq!(control.sample().unwrap().position, Duration::from_millis(1250));
    }
    cut(&mut engine, matrix, third);
    assert_eq!(control.sample().unwrap().position, Duration::ZERO);
}
