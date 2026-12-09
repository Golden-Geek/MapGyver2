use super::sequence::Mix;
use crate::{
    app::{AppEngine, AppNode},
    audio::voice,
    media::{
        protocol::*,
        sequence,
        tests::{apply, create, fixture},
        video::registry,
    },
};
use golden_core::{
    application::apply_project_intent,
    node::{Node, NodeId},
    parameter::{ParamValue, ParameterEventBehaviour},
    ui_sync::UiEditIntent,
};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

fn child(engine: &AppEngine, parent: NodeId, key: &str) -> NodeId {
    engine
        .process_tree_snapshot()
        .find_child_by_decl_id(parent, key)
        .unwrap()
}

fn set(engine: &mut AppEngine, owner: NodeId, key: &str, value: ParamValue) {
    let node = child(engine, owner, key);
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

fn stereo_fixture(path: &std::path::Path) {
    let frames = 24_000u32;
    let size = frames * 4;
    let mut wav = b"RIFF".to_vec();
    wav.extend_from_slice(&(36 + size).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&48_000u32.to_le_bytes());
    wav.extend_from_slice(&192_000u32.to_le_bytes());
    wav.extend_from_slice(&4u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&size.to_le_bytes());
    for i in 0..frames {
        let left: i16 = if i < 9600 { 8192 } else { -24576 };
        wav.extend_from_slice(&left.to_le_bytes());
        wav.extend_from_slice(&(-left).to_le_bytes());
    }
    std::fs::write(path, wav).unwrap();
}

#[test]
fn embedded_movie_audio_follows_sequence_samples_crossfade_routing_and_loop() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("two-levels.wav");
    stereo_fixture(&file);
    let mut engine = fixture();
    let movie = create(&mut engine, MediaKind::Video);
    apply(
        &mut engine,
        MediaEdit::ConfigureVideoFile {
            reference: movie,
            file: file.to_str().unwrap().into(),
        },
    );
    let sequence = create(&mut engine, MediaKind::Sequence);
    let owner = engine.node_id_by_uuid(sequence.media.0).unwrap();
    let timeline = child(&engine, owner, "timeline");
    // Keep the 32/64/96 ms assertions on the authored frame grid.
    set(&mut engine, timeline, "fps", ParamValue::Int(1000));
    let layer = apply_project_intent(
        &mut engine,
        UiEditIntent::CreateUserItem {
            parent: timeline,
            node_type: sequence::MEDIA_LAYER.into(),
            label: None,
            initial_params: vec![],
        },
    )
    .created_node
    .unwrap()
    .node_id;
    let layer_uuid = engine.nodes.get(layer).unwrap().node_data().meta.uuid;
    for (start, offset) in [(0.0, 0.0), (32.0, 250.0)] {
        apply(
            &mut engine,
            MediaEdit::DropSequenceSource {
                layer: layer_uuid,
                source: movie.channel.0,
                start_ms: start,
                copy: false,
            },
        );
        let block = engine.nodes.get(layer).unwrap().node_data().last_child.unwrap();
        let timing = child(&engine, child(&engine, block, "parameters"), "parameters/timing");
        set(&mut engine, timing, "length_ms", ParamValue::Float(64.0));
        set(&mut engine, timing, "offset_ms", ParamValue::Float(offset));
    }
    set(&mut engine, timeline, "duration_ms", ParamValue::Float(96.0));
    set(&mut engine, timeline, "looping", ParamValue::Bool(true));
    set(&mut engine, timeline, "play", ParamValue::Trigger());
    let project = registry::Source::capture(&engine).unwrap();
    let owners = project.registry.sequences();
    assert_eq!(owners, [sequence.media]);
    let outputs = HashMap::from([(voice::LEFT.parse().unwrap(), 0), (voice::RIGHT.parse().unwrap(), 1)]);
    let mut mix = Mix::default();
    let mut render = |engine: &AppEngine| {
        let plans = sequence::audio::capture(engine, &owners).unwrap();
        assert_eq!(plans.len(), 1);
        let now = Instant::now();
        let phase = plans[0].cursor.clone().sample_at(now).unwrap();
        let next_loop = now + Duration::from_nanos(96_000_000 - phase);
        assert!(mix.install(plans, directory.path()));
        let frames = 4608 * 2;
        let mut pcm = vec![0.0f32; frames * 2];
        mix.render(
            &mut pcm,
            next_loop,
            frames,
            48000,
            &outputs,
            2,
            &project.guard,
            &Default::default(),
        );
        for i in 0..frames {
            assert!((pcm[i] + pcm[i + frames]).abs() < 0.0001, "stereo routing at frame {i}");
        }
        pcm.truncate(frames);
        pcm
    };
    let pcm = render(&engine);
    for (i, sample) in pcm.iter().enumerate() {
        let phase = i % 4608;
        let expected = 0.25 - ((phase as f32 - 1536.0) / 1536.0).clamp(0.0, 1.0);
        assert!(
            (sample - expected).abs() < 0.0001,
            "frame {i}: expected {expected}, decoded {sample}"
        );
    }
    let channel = engine.node_id_by_uuid(movie.channel.0).unwrap();
    let audio = child(&engine, child(&engine, channel, "parameters"), "parameters/video_audio");
    let ack = apply_project_intent(
        &mut engine,
        UiEditIntent::PatchMeta {
            node: audio,
            patch: golden_core::node::NodeMetaPatch {
                enabled: Some(false),
                ..Default::default()
            }
            .into(),
        },
    );
    assert!(ack.success, "{ack:?}");
    assert!(sequence::audio::capture(&engine, &owners).unwrap().is_empty());
    set(&mut engine, timeline, "stop", ParamValue::Trigger());
    assert!(sequence::audio::capture(&engine, &owners).unwrap().is_empty());
    let Some(AppNode::Media(media)) = engine.nodes.get(engine.node_id_by_uuid(movie.media.0).unwrap()) else {
        panic!()
    };
    assert_eq!(
        media.video_control().unwrap().sample().unwrap().position,
        Duration::ZERO
    );
}
