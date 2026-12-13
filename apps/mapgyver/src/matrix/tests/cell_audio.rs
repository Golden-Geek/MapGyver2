use super::*;
use crate::matrix::audio::Mix;
use golden_core::{
    node::{Node, NodeId},
    parameter::{ParamValue, ParameterEventBehaviour},
};
use std::time::{Duration, Instant};

fn audio_parameter(engine: &AppEngine, cell: CellId, name: &str) -> NodeId {
    let owner = engine.node_id_by_uuid(cell.0).unwrap();
    let tree = engine.process_tree_snapshot();
    let parameters = tree.find_child_by_decl_id(owner, "parameters").unwrap();
    let audio = tree.find_child_by_decl_id(parameters, "parameters/audio").unwrap();
    tree.find_child_by_decl_id(audio, &format!("parameters/audio/{name}"))
        .unwrap()
}

fn author(engine: &mut AppEngine, cell: CellId, file: &str) {
    for (name, value) in [
        ("audio_mode", ParamValue::Enum("File".into())),
        ("audio_file", ParamValue::File(file.into())),
    ] {
        let node = audio_parameter(engine, cell, name);
        let ack = apply_project_intent(
            engine,
            UiEditIntent::SetParam {
                node,
                value,
                behaviour: ParameterEventBehaviour::Append,
            },
        );
        assert!(ack.success, "{ack:?}");
    }
}

#[test]
fn matrix_recall_uses_configured_or_preset_timing_and_shares_the_custom_fade_with_audio() {
    use super::{
        cell_playback::{at, capture, time},
        controls::current,
    };
    use crate::media::tests::preset_tools;
    use golden_core::{
        node::{
            DeclId, PARAMETER_ANIMATION_KEY_NODE_TYPE, PARAMETER_ANIMATION_KEY_POSITION_DECL_ID,
            PARAMETER_ANIMATION_KEY_VALUE_DECL_ID,
        },
        ui_sync::{NodeMetaPatch, UiCreateUserItemInitialParam},
    };
    use serde_json::json;

    let mut engine = fixture();
    let matrix = create(&mut engine, MediaKind::Matrix).media;
    let row = layer(layers(&mut engine, matrix, None, 1)[0]);
    let [first, second] = columns(&mut engine, matrix, 2).try_into().unwrap();
    let old_source = create(&mut engine, MediaKind::SolidColor);
    let new_source = create(&mut engine, MediaKind::SolidColor);
    edit(
        &mut engine,
        matrix,
        MatrixEdit::SetCells {
            assignments: vec![
                CellAssignment {
                    layer: row,
                    column: first,
                    source: Some(old_source),
                },
                CellAssignment {
                    layer: row,
                    column: second,
                    source: Some(new_source),
                },
            ],
        },
    );
    for cell in inspect(&mut engine, matrix)
        .cells
        .into_iter()
        .filter(|cell| cell.layer == row && [first, second].contains(&cell.definition.column))
    {
        author(&mut engine, cell.id, "preset-fade.wav");
    }
    edit(
        &mut engine,
        matrix,
        MatrixEdit::ConfigureColumn {
            column: second,
            definition: ColumnDefinition {
                transition: Some(TransitionDefinition {
                    duration_ms: 413,
                    curve: TransitionCurve::Linear,
                }),
            },
        },
    );
    edit(
        &mut engine,
        matrix,
        MatrixEdit::LaunchColumn {
            column: second,
            mode: LaunchMode::Cut,
        },
    );
    let incoming_source = capture(&engine, matrix, row, time()).inputs[0].source;
    let (preset, member) = preset_tools::new(&mut engine, matrix.0);
    for (name, value) in [
        ("loaded", true),
        ("ordering", false),
        ("enablement", false),
        ("transitions", false),
        ("appearance", false),
    ] {
        preset_tools::option(&mut engine, preset, member, name, json!({"Bool":value}));
    }
    preset_tools::edit(
        &mut engine,
        json!({"kind":"capture","preset":preset,"mode":{"kind":"includeAll"}}),
    );
    let recall = |engine: &mut AppEngine, mode| {
        preset_tools::edit(
            engine,
            json!({"kind":"recall","preset":preset,"mode":mode,"scope":{"kind":"all"}}),
        )
    };
    edit(
        &mut engine,
        matrix,
        MatrixEdit::LaunchColumn {
            column: first,
            mode: LaunchMode::Cut,
        },
    );
    recall(&mut engine, "immediate");
    assert_eq!(current(&engine, matrix).transition.duration_ms, 413);

    let preset_node = engine.node_id_by_uuid(preset).unwrap();
    let parent = engine.nodes.get(preset_node).unwrap().node_data().parent.unwrap();
    let group = engine.nodes.get(parent).unwrap().node_data().parent.unwrap();
    let tree = engine.process_tree_snapshot();
    let transition = tree.find_child_by_decl_id(group, "transition").unwrap();
    let duration = tree.find_child_by_decl_id(transition, "duration").unwrap();
    let curve = tree.find_child_by_decl_id(transition, "curve").unwrap();
    for intent in [
        UiEditIntent::SetParam {
            node: duration,
            value: ParamValue::Float(1.0),
            behaviour: ParameterEventBehaviour::Append,
        },
        UiEditIntent::PatchMeta {
            node: curve,
            patch: NodeMetaPatch {
                enabled: Some(true),
                ..Default::default()
            },
        },
    ] {
        let ack = apply_project_intent(&mut engine, intent);
        assert!(ack.success, "{ack:?}");
    }
    for (position, value) in [(0.25, 0.8), (0.50, 0.2)] {
        let ack = apply_project_intent(
            &mut engine,
            UiEditIntent::CreateUserItem {
                parent: curve,
                node_type: PARAMETER_ANIMATION_KEY_NODE_TYPE.into(),
                label: None,
                initial_params: vec![
                    UiCreateUserItemInitialParam {
                        decl_id: DeclId(PARAMETER_ANIMATION_KEY_POSITION_DECL_ID.into()),
                        value: ParamValue::Float(position),
                    },
                    UiCreateUserItemInitialParam {
                        decl_id: DeclId(PARAMETER_ANIMATION_KEY_VALUE_DECL_ID.into()),
                        value: ParamValue::Float(value),
                    },
                ],
            },
        );
        assert!(ack.success, "{ack:?}");
    }
    preset_tools::option(
        &mut engine,
        preset,
        member,
        "loaded-transition",
        json!({"Enum":"Preset transition"}),
    );
    edit(
        &mut engine,
        matrix,
        MatrixEdit::LaunchColumn {
            column: first,
            mode: LaunchMode::Cut,
        },
    );
    let anchor = time();
    capture(&engine, matrix, row, anchor);
    recall(&mut engine, "timed");
    let state = current(&engine, matrix);
    assert_eq!(state.transition.duration_ms, 1000);
    let launch = state.launch_id.unwrap();
    let video = capture(&engine, matrix, row, anchor);
    assert_eq!(video.inputs.len(), 2);
    let incoming = video
        .inputs
        .iter()
        .find(|input| input.source == incoming_source)
        .unwrap()
        .weight
        .as_ref()
        .unwrap();
    let now = Instant::now();
    let mut audio = Mix::default();
    video.control.as_ref().unwrap().capture_audio(now, &mut audio).unwrap();
    let incoming_audio = audio.files.iter().find(|source| source.id == (row, launch)).unwrap();
    for (millis, expected) in [(250, 0.8), (500, 0.2)] {
        let video = incoming.sample(at(anchor, millis)).get();
        let audio = incoming_audio.weight.at(now + Duration::from_millis(millis));
        assert!((video - expected).abs() < 0.001, "video {video}");
        assert!((audio - expected).abs() < 0.03, "audio {audio}");
    }
    edit(
        &mut engine,
        matrix,
        MatrixEdit::LaunchColumn {
            column: first,
            mode: LaunchMode::Configured,
        },
    );
    let interrupted_at = at(anchor, 500);
    let interrupted = capture(&engine, matrix, row, interrupted_at);
    let outgoing = interrupted
        .inputs
        .iter()
        .find(|input| input.source == incoming_source)
        .unwrap()
        .weight
        .as_ref()
        .unwrap();
    assert!((outgoing.sample(interrupted_at).get() - 0.2).abs() < 0.001);
}

#[test]
fn create_audio_only_on_a_prepared_address_reuses_the_cell_and_is_undoable() {
    let mut engine = fixture();
    let matrix = create(&mut engine, MediaKind::Matrix).media;
    let layer = layer(layers(&mut engine, matrix, None, 1)[0]);
    let column = columns(&mut engine, matrix, 1)[0];
    let MediaEditResult::MatrixCellPrepared { cell, .. } =
        edit(&mut engine, matrix, MatrixEdit::EnsureCell { layer, column })
    else {
        panic!()
    };
    let before = to_sparse_project_json_pretty(&engine).unwrap();
    let history = engine.undo_len();
    let MediaEditResult::MatrixCellPrepared { cell: audio, .. } = edit(
        &mut engine,
        matrix,
        MatrixEdit::CreateCellAudio {
            layer,
            column,
            file: Some("prepared.wav".into()),
        },
    ) else {
        panic!()
    };
    assert_eq!(audio, cell);
    let Some(AppNode::MatrixCell(node)) = engine.node_id_by_uuid(cell.0).and_then(|id| engine.nodes.get(id)) else {
        panic!()
    };
    assert_eq!(node.audio_label().as_deref(), Some("prepared.wav"));
    assert_eq!(engine.undo_len(), history + 1);
    let after = to_sparse_project_json_pretty(&engine).unwrap();
    assert!(engine.undo().unwrap());
    assert_eq!(to_sparse_project_json_pretty(&engine).unwrap(), before);
    assert!(engine.redo().unwrap());
    assert_eq!(to_sparse_project_json_pretty(&engine).unwrap(), after);
}

#[test]
fn matrix_cell_audio_inherits_overrides_crossfades_and_reloads_without_visual_media() {
    let mut engine = fixture();
    let matrix = create(&mut engine, MediaKind::Matrix);
    let layer = layer(layers(&mut engine, matrix.media, None, 1)[0]);
    let columns = columns(&mut engine, matrix.media, 2);
    let video = create(&mut engine, MediaKind::Video);
    edit(
        &mut engine,
        matrix.media,
        MatrixEdit::SetCells {
            assignments: vec![CellAssignment {
                layer,
                column: columns[0],
                source: Some(video),
            }],
        },
    );
    let cells = columns
        .iter()
        .map(|&column| {
            let operation = if column == columns[1] {
                MatrixEdit::CreateCellAudio {
                    layer,
                    column,
                    file: Some("audio-only.wav".into()),
                }
            } else {
                MatrixEdit::EnsureCell { layer, column }
            };
            let MediaEditResult::MatrixCellPrepared { cell, .. } = edit(&mut engine, matrix.media, operation) else {
                panic!("Cell")
            };
            cell
        })
        .collect::<Vec<_>>();
    let audio_only = inspect(&mut engine, matrix.media)
        .cells
        .into_iter()
        .find(|cell| cell.id == cells[1])
        .unwrap();
    assert_eq!(audio_only.media, None);
    assert_eq!(audio_only.definition.source, None);
    assert_eq!(
        engine
            .nodes
            .get(audio_parameter(&engine, cells[1], "audio_mode"))
            .unwrap()
            .engine_param_snapshot()
            .unwrap()
            .value,
        ParamValue::Enum("File".into())
    );
    let root = super::super::playback::root(&engine, matrix.media).unwrap();
    let Some(AppNode::MediaChannel(root)) = engine.nodes.get(root) else {
        panic!("Matrix root")
    };
    let control = root.matrix_playback().unwrap().clone();
    let launch = |engine: &mut AppEngine, column, mode| {
        edit(engine, matrix.media, MatrixEdit::LaunchCell { layer, column, mode })
    };
    let capture = || {
        let mut mix = Mix::default();
        let now = Instant::now();
        control.capture_audio(now, &mut mix).unwrap();
        (mix, now)
    };

    launch(&mut engine, columns[0], LaunchMode::Cut);
    let (mix, now) = capture();
    assert_eq!(mix.media[&video.channel][0].at(now), 1.0);
    assert!(mix.files.is_empty());
    author(&mut engine, cells[0], "override.wav");
    let (mix, now) = capture();
    assert!(mix.media[&video.channel].is_empty());
    assert_eq!(mix.files.len(), 1);
    assert_eq!(mix.files[0].weight.at(now), 1.0);

    assert!(
        super::super::configuration::index(&engine, matrix.media, &control)
            .unwrap()
            .playable
            .contains(&(layer, columns[1]))
    );
    launch(&mut engine, columns[1], LaunchMode::Configured);
    let (mix, now) = capture();
    assert_eq!(mix.files.len(), 2);
    let mid = now + Duration::from_millis(125);
    assert!(mix.files.iter().all(|source| (source.weight.at(mid) - 0.5).abs() < 0.1));
    edit(&mut engine, matrix.media, MatrixEdit::ClearPlayback);
    let (mix, _) = capture();
    assert!(mix.files.is_empty());
    assert!(mix.media.is_empty());

    let json = to_sparse_project_json_pretty(&engine).unwrap();
    let mut reloaded = from_sparse_project_json::<AppNode>(&json).unwrap();
    reloaded.apply_edits().unwrap();
    reloaded.settle_edit_notifications(16).unwrap();
    let Some(AppNode::MatrixCell(reloaded)) = reloaded
        .node_id_by_uuid(cells[1].0)
        .and_then(|id| reloaded.nodes.get(id))
    else {
        panic!("reloaded Audio Cell")
    };
    assert_eq!(reloaded.audio_label().as_deref(), Some("audio-only.wav"));
}
