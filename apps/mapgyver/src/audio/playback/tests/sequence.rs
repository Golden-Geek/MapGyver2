use super::{BlockTime, frame_nanos, sequence::Mix};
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

fn envelope_curve(engine: &AppEngine, lane: NodeId) -> NodeId {
    let tree = engine.process_tree_snapshot();
    tree.child_ids(lane)
        .into_iter()
        .find(|&id| tree.node(id).is_some_and(|node| node.node_type == "animation_curve"))
        .unwrap()
}

fn add_envelope(engine: &mut AppEngine, block: golden_core::node::NodeUuid) -> NodeId {
    let MediaEditResult::SequenceAnimationAdded { lane } =
        apply(engine, MediaEdit::AddSequenceAnimation { block, parameter: None })
    else {
        panic!("expected an envelope lane")
    };
    envelope_curve(engine, engine.node_id_by_uuid(lane).unwrap())
}

fn block_time(start: Instant, frames: usize) -> BlockTime {
    BlockTime {
        start,
        nanos: frame_nanos(frames as u64, 48_000),
        frames: frames as u64,
    }
}

fn file_clip(
    engine: &mut AppEngine,
    timeline: NodeId,
    file: &std::path::Path,
    start_ms: f64,
) -> (NodeId, NodeId, golden_core::node::NodeUuid) {
    let layer = apply_project_intent(
        engine,
        UiEditIntent::CreateUserItem {
            parent: timeline,
            node_type: "mapgyver.sequence.audio_layer".into(),
            label: None,
            initial_params: vec![],
        },
    )
    .created_node
    .unwrap()
    .node_id;
    let MediaEditResult::SequenceAudioBlockCreated { block } = apply(
        engine,
        MediaEdit::DropSequenceFile {
            layer: engine.nodes.get(layer).unwrap().node_data().meta.uuid,
            path: golden_assets::AbsoluteAssetPath::try_from(file.to_str().unwrap().to_owned()).unwrap(),
            start_ms,
        },
    ) else {
        panic!("expected Audio Block")
    };
    (layer, engine.node_id_by_uuid(block).unwrap(), block)
}

fn stereo_fixture(path: &std::path::Path, frames: u32) {
    write_stereo(path, frames, |i| if i < 9600 { 8192 } else { -24576 });
}

fn write_stereo(path: &std::path::Path, frames: u32, sample: impl Fn(u32) -> i16) {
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
        let left = sample(i);
        wav.extend_from_slice(&left.to_le_bytes());
        wav.extend_from_slice(&(-left).to_le_bytes());
    }
    std::fs::write(path, wav).unwrap();
}

#[test]
fn previs_audio_uses_the_restored_timeline_transport() {
    let example = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../extensions/previs/examples/Carriage-100kmh.mapgyver");
    let json = std::fs::read_to_string(example).unwrap();
    let mut engine = golden_core::app::from_sparse_project_json::<AppNode>(&json).unwrap();
    golden_core::app::prepare_engine_for_runtime(&mut engine).unwrap();
    let (owner, media) = engine
        .nodes
        .iter()
        .find_map(|(id, node)| match node {
            AppNode::Media(media) if media.kind() == MediaKind::Extension => {
                Some((id, MediaId(media.node_data().meta.uuid)))
            }
            _ => None,
        })
        .unwrap();
    let timeline = child(&engine, owner, "timeline");

    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("cue-reference.wav");
    write_stereo(&file, 48_000, |_| 8192);
    file_clip(&mut engine, timeline, &file, 1000.0);
    let project = registry::Source::capture(&engine).unwrap();
    let owners = project.registry.sequences();
    assert!(owners.contains(&media));
    assert!(sequence::audio::capture(&engine, &owners).unwrap().plans.is_empty());

    set(&mut engine, timeline, "play", ParamValue::Trigger());
    let mut mix = Mix::default();
    assert!(mix.install(sequence::audio::capture(&engine, &owners).unwrap(), directory.path()));
    let outputs = HashMap::from([(voice::LEFT.parse().unwrap(), 0)]);
    let mut pcm = [0.0f32; 480];
    let mut render = |instant| {
        let frames = pcm.len();
        pcm.fill(0.0);
        mix.render(
            &mut pcm,
            block_time(instant, frames),
            frames,
            48_000,
            &outputs,
            1,
            &project.guard,
            &Default::default(),
        );
        pcm
    };
    let now = Instant::now();
    assert_eq!(render(now + Duration::from_millis(100)), [0.0; 480]);
    assert_eq!(render(now + Duration::from_millis(1200)), [0.25; 480]);
    assert_eq!(render(now + Duration::from_millis(2100)), [0.0; 480]);
    set(&mut engine, timeline, "pause", ParamValue::Trigger());
    assert!(sequence::audio::capture(&engine, &owners).unwrap().plans.is_empty());
}

#[test]
fn sequence_gain_edits_ramp_without_flushing_pcm_or_interrupting_other_clips() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("steady.wav");
    write_stereo(&file, 48_000 * 4, |_| 8192);
    let mut engine = fixture();
    let media = create(&mut engine, MediaKind::Sequence).media;
    let timeline = child(&engine, engine.node_id_by_uuid(media.0).unwrap(), "timeline");
    let (layer, clip, block) = file_clip(&mut engine, timeline, &file, 0.0);
    let (_, _, other) = file_clip(&mut engine, timeline, &file, 5000.0);
    let params = child(&engine, clip, "parameters");
    let envelope = add_envelope(&mut engine, block);
    let tree = engine.process_tree_snapshot();
    let keys = tree
        .child_ids(envelope)
        .into_iter()
        .filter(|&id| tree.node(id).unwrap().node_type == "animation_curve_key")
        .collect::<Vec<_>>();

    set(&mut engine, timeline, "play", ParamValue::Trigger());
    let project = registry::Source::capture(&engine).unwrap();
    let mut mix = Mix::default();
    let capture = |engine: &AppEngine| sequence::audio::capture(engine, &[media]).unwrap();
    assert!(mix.install(capture(&engine), directory.path()));
    let outputs = HashMap::from([(voice::LEFT.parse().unwrap(), 0)]);
    let mut start = Instant::now() + Duration::from_millis(20);
    let mut render = |mix: &mut Mix| {
        let mut pcm = [0.0f32; 480];
        let block = block_time(start, pcm.len());
        let frames = pcm.len();
        mix.render(
            &mut pcm,
            block,
            frames,
            48_000,
            &outputs,
            1,
            &project.guard,
            &Default::default(),
        );
        start = block.at(frames);
        pcm
    };
    let unity = 0.25;
    assert!(render(&mut mix).iter().all(|&sample| sample == unity));
    apply(
        &mut engine,
        MediaEdit::SetSequenceBlockTiming {
            block: other,
            start_ms: Some(5500.0),
            length_ms: None,
            offset_ms: None,
            fade_in_ms: None,
            fade_out_ms: None,
        },
    );
    assert!(
        !mix.install(capture(&engine), directory.path()),
        "moving another block must keep queued audio"
    );
    assert!(render(&mut mix).iter().all(|&sample| sample == unity));

    let half = golden_audio::GainDb::new(-6.0).unwrap().to_linear();
    let mut expect_ramp = |mix: &mut Mix, before: f32, after: f32| {
        let pcm = render(mix);
        for (frame, sample) in pcm.into_iter().enumerate() {
            let expected = before + (after - before) * (frame + 1) as f32 / pcm.len() as f32;
            assert!(
                (sample - expected).abs() < 0.00001,
                "frame {frame}: {sample} vs {expected}"
            );
        }
    };
    set(&mut engine, layer, "gain", ParamValue::Float(-6.0));
    assert!(!mix.install(capture(&engine), directory.path()));
    expect_ramp(&mut mix, unity, unity * half);

    set(&mut engine, params, "parameters/volume", ParamValue::Float(-6.0));
    assert!(!mix.install(capture(&engine), directory.path()));
    expect_ramp(&mut mix, unity * half, unity * half * half);

    for key in keys {
        set(&mut engine, key, "value", ParamValue::Float(-0.5));
        assert!(!mix.install(capture(&engine), directory.path()));
    }
    expect_ramp(&mut mix, unity * half * half, unity * half * half * 0.5);
    let mut presentation = engine.nodes.get(params).unwrap().node_data().meta.presentation.clone();
    for collapsed in [true, false] {
        presentation.collapsed = collapsed;
        let ack = apply_project_intent(
            &mut engine,
            UiEditIntent::PatchMeta {
                node: params,
                patch: golden_core::node::NodeMetaPatch {
                    presentation: Some(presentation.clone()),
                    ..Default::default()
                }
                .into(),
            },
        );
        assert!(ack.success, "{ack:?}");
        let pending = capture(&engine);
        assert_eq!(
            pending.pending_score,
            [media],
            "the Inspector edit invalidates Golden's cached score until the next tick"
        );
        assert!(!mix.install(pending, directory.path()));
        let pcm = render(&mut mix);
        assert!(
            pcm.iter()
                .all(|&sample| (sample - unity * half * half * 0.5).abs() < 0.00001)
        );
        engine.run_tick(Duration::from_millis(17)).unwrap();
        let refreshed = capture(&engine);
        assert_eq!(refreshed.plans.len(), 1);
        assert!(!mix.install(refreshed, directory.path()));
    }
    set(&mut engine, timeline, "position_ms", ParamValue::Float(1000.0));
    assert!(
        mix.install(capture(&engine), directory.path()),
        "seeks still discard queued audio"
    );
    set(&mut engine, timeline, "stop", ParamValue::Trigger());
    assert!(
        mix.install(capture(&engine), directory.path()),
        "stop still discards queued audio"
    );
    set(&mut engine, timeline, "play", ParamValue::Trigger());
    assert!(mix.install(capture(&engine), directory.path()));
    let ack = apply_project_intent(
        &mut engine,
        UiEditIntent::PatchMeta {
            node: timeline,
            patch: golden_core::node::NodeMetaPatch {
                enabled: Some(false),
                ..Default::default()
            }
            .into(),
        },
    );
    assert!(ack.success, "{ack:?}");
    assert!(
        mix.install(capture(&engine), directory.path()),
        "an explicitly disabled timeline must stop"
    );
}

#[test]
fn presentation_clock_keeps_queued_audio_contiguous_across_noisy_device_observations() {
    use super::{PresentationClock, first_frame};
    use golden_audio::{ConfigGeneration, PcmRenderCursor};
    let frames = 128;
    let rate = 48_000;
    let first = first_frame(None, 0, frames);
    assert_eq!(first, 256);
    assert_eq!(
        first_frame(Some(384), 256, frames),
        384,
        "a low queue is not an underrun"
    );
    assert_eq!(first_frame(Some(384), 384, frames), 384);
    assert_eq!(
        first_frame(Some(384), 512, frames),
        768,
        "reprime only after missing the deadline"
    );

    let start = Instant::now();
    let mut cursor = PcmRenderCursor {
        generation: ConfigGeneration::INITIAL,
        next_frame: 0,
        observed_at: start,
        queued_output_frames: 0,
    };
    let mut clock = PresentationClock::default();
    let block = clock.block(cursor, first, frames, rate, 0);
    let next = first + frames;
    clock.commit(next, block);
    cursor.observed_at += Duration::from_millis(6);
    cursor.next_frame = 256;
    cursor.queued_output_frames = 256;
    let second = clock.block(cursor, next, frames, rate, 0);
    assert_eq!(second.start, block.at(frames as usize));
    assert!(
        second.nanos.abs_diff(block.nanos) <= 3000,
        "slew drift; don't jump source position"
    );
    assert!(second.start > block.at(frames as usize - 1));
}

#[test]
fn pcm_producer_keeps_feeding_golden_while_an_authoring_call_holds_the_project_actor() {
    use super::{Layout, Output, QUEUE_BLOCKS, start};
    use golden_audio::{
        AudioCommand, AudioConfiguration, AudioEngineBuilder, AudioRouteId, ConfigGeneration, GainDb, PlaybackRoute,
        VirtualOutputChannel, pcm_playback_bus, virtual_output_tap,
    };
    use golden_core::{application::ProductionRuntime, ui_sync::UiProjectFileSpec};
    use std::{
        num::NonZeroUsize,
        sync::{Arc, mpsc},
        thread,
    };

    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("steady.wav");
    write_stereo(&file, 48_000 * 4, |_| 8192);
    let mut engine = fixture();
    let media = create(&mut engine, MediaKind::Sequence).media;
    let timeline = child(&engine, engine.node_id_by_uuid(media.0).unwrap(), "timeline");
    file_clip(&mut engine, timeline, &file, 0.0);
    set(&mut engine, timeline, "play", ParamValue::Trigger());
    let runtime = ProductionRuntime::new(engine, UiProjectFileSpec::default()).unwrap();

    let builder = AudioEngineBuilder::default();
    let config = builder.config.clone();
    let limits = builder.limits.clone();
    let (writer, reader) = pcm_playback_bus(
        limits.max_virtual_outputs,
        config.internal_block_frames,
        QUEUE_BLOCKS,
        &limits,
    )
    .unwrap();
    let (tap, mut witness) = virtual_output_tap(&config, &limits, 64).unwrap();
    witness.set_enabled(true);
    let audio = builder
        .with_pcm_playback(reader)
        .with_virtual_output_tap(tap)
        .build()
        .unwrap();
    let generation = ConfigGeneration::INITIAL.next();
    let lane = voice::LEFT.parse().unwrap();
    let mut routes = AudioConfiguration::empty();
    routes.virtual_outputs.push(VirtualOutputChannel {
        id: lane,
        label: "Test".into(),
        gain: GainDb::UNITY,
    });
    routes.playback_patch.push(PlaybackRoute {
        id: AudioRouteId::from_uuid(uuid::Uuid::new_v4()),
        source_channel: 0,
        destination: lane,
        gain: GainDb::UNITY,
    });
    audio
        .control()
        .submit(AudioCommand::ApplyConfiguration {
            generation,
            config: Arc::new(routes),
        })
        .unwrap();
    let output = Output::default();
    output.0.lock().unwrap().layout = Some(Arc::new(Layout {
        generation,
        lanes: HashMap::from([(lane, 0)]),
        local_output_ready: true,
        device_buffer_frames: 0,
        #[cfg(any(browser_preview, all(windows, target_arch = "x86_64")))]
        virtual_lanes: HashMap::from([(lane, 0)]),
        #[cfg(browser_preview)]
        virtual_ids: vec![lane],
    }));
    #[cfg(any(browser_preview, all(windows, target_arch = "x86_64")))]
    let (_unused_tap, tap_reader) = virtual_output_tap(&config, &limits, 8).unwrap();
    let pool = golden_io::RetirementPool::new(NonZeroUsize::new(2).unwrap());
    let _playback = start(
        runtime.clone(),
        output,
        writer,
        &config,
        &limits,
        &pool,
        #[cfg(any(browser_preview, all(windows, target_arch = "x86_64")))]
        tap_reader,
        #[cfg(browser_preview)]
        crate::recording::AudioHub::default(),
    )
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    let is_tone = |plane: &[f32]| plane.iter().all(|sample| (*sample - 0.25).abs() < 0.00001);
    let mut ready = false;
    while !ready {
        assert!(
            Instant::now() < deadline,
            "the authored clip never reached Golden's virtual output"
        );
        witness.drain(64, |block| ready |= is_tone(&block.samples[..block.frames]));
        thread::sleep(Duration::from_millis(3));
    }

    let (entered, busy) = mpsc::sync_channel(0);
    let (release, held) = mpsc::channel();
    let author = thread::spawn(move || {
        runtime.capture_app(move |_| {
            entered.send(Instant::now()).unwrap();
            let _ = held.recv_timeout(Duration::from_secs(2));
        })
    });
    let started = busy.recv_timeout(Duration::from_secs(1)).unwrap();
    let from = started + Duration::from_millis(70);
    let until = from + Duration::from_millis(180);
    let (mut measured, mut gaps) = (0, 0);
    loop {
        witness.drain(64, |block| {
            if (from..until).contains(&block.starts_at) {
                measured += 1;
                gaps += usize::from(!is_tone(&block.samples[..block.frames]));
            }
        });
        if Instant::now() >= until {
            break;
        }
        thread::sleep(Duration::from_millis(3));
    }
    release.send(()).unwrap();
    author.join().unwrap().unwrap();
    assert!(
        measured >= 8,
        "the Golden renderer did not supply enough observations ({measured})"
    );
    assert_eq!(
        gaps, 0,
        "{gaps}/{measured} audio blocks interrupted by the busy project actor"
    );
}

#[test]
fn embedded_movie_audio_follows_sequence_samples_crossfade_routing_and_loop() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("two-levels.wav");
    stereo_fixture(&file, 24_000);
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
        assert_eq!(plans.plans.len(), 1);
        let now = Instant::now();
        let phase = plans.plans[0].cursor.clone().sample_at(now).unwrap();
        let next_loop = now + Duration::from_nanos(96_000_000 - phase);
        assert!(mix.install(plans, directory.path()));
        let frames = 4608 * 2;
        let mut pcm = vec![0.0f32; frames * 2];
        mix.render(
            &mut pcm,
            block_time(next_loop, frames),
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
    assert!(sequence::audio::capture(&engine, &owners).unwrap().plans.is_empty());
    set(&mut engine, timeline, "stop", ParamValue::Trigger());
    assert!(sequence::audio::capture(&engine, &owners).unwrap().plans.is_empty());
    let Some(AppNode::Media(media)) = engine.nodes.get(engine.node_id_by_uuid(movie.media.0).unwrap()) else {
        panic!()
    };
    assert_eq!(
        media.video_control().unwrap().sample().unwrap().position,
        Duration::ZERO
    );
}

#[test]
fn file_audio_clips_fit_replace_save_and_mix_with_envelopes_layer_gain_and_channel_mapping() {
    use golden_core::app::{from_sparse_project_json, prepare_engine_for_runtime, to_sparse_project_json_pretty};
    use golden_core::node::curve::curve_from_snapshot;
    let directory = tempfile::tempdir().unwrap();
    let first = directory.path().join("long.wav");
    let short = directory.path().join("short.wav");
    stereo_fixture(&first, 24_000);
    stereo_fixture(&short, 4_800);
    let path =
        |file: &std::path::Path| golden_assets::AbsoluteAssetPath::try_from(file.to_str().unwrap().to_owned()).unwrap();

    let mut engine = fixture();
    let sequence = create(&mut engine, MediaKind::Sequence);
    let owner = engine.node_id_by_uuid(sequence.media.0).unwrap();
    let timeline = child(&engine, owner, "timeline");
    set(&mut engine, timeline, "fps", ParamValue::Int(1000));
    let layer = apply_project_intent(
        &mut engine,
        UiEditIntent::CreateUserItem {
            parent: timeline,
            node_type: "mapgyver.sequence.audio_layer".into(),
            label: None,
            initial_params: vec![],
        },
    )
    .created_node
    .unwrap()
    .node_id;
    let layer_uuid = engine.nodes.get(layer).unwrap().node_data().meta.uuid;
    let history = engine.undo_len();
    let MediaEditResult::SequenceAudioBlockCreated { block } = apply(
        &mut engine,
        MediaEdit::DropSequenceFile {
            layer: layer_uuid,
            path: path(&first),
            start_ms: 0.0,
        },
    ) else {
        panic!("expected an Audio Block")
    };
    assert_eq!(engine.undo_len(), history + 1);
    let id = engine.node_id_by_uuid(block).unwrap();
    let params = child(&engine, id, "parameters");
    let timing = child(&engine, params, "parameters/timing");
    let envelope = add_envelope(&mut engine, block);
    let values = |engine: &AppEngine| {
        ["length_ms", "offset_ms"].map(|key| {
            engine
                .nodes
                .get(child(engine, timing, key))
                .unwrap()
                .engine_param_snapshot()
                .unwrap()
                .value
        })
    };
    assert_eq!(values(&engine), [ParamValue::Float(500.0), ParamValue::Float(0.0)]);
    let tree = engine.process_tree_snapshot();
    let curve = curve_from_snapshot(&tree, envelope).unwrap();
    assert_eq!(curve.sample(0.5), Some(0.0), "the default is unity everywhere");
    let keys = tree
        .child_ids(envelope)
        .into_iter()
        .filter(|id| tree.node(*id).unwrap().node_type == "animation_curve_key")
        .collect::<Vec<_>>();
    assert_eq!(keys.len(), 2);
    set(&mut engine, keys[1], "value", ParamValue::Float(-1.0));
    apply(
        &mut engine,
        MediaEdit::SetSequenceBlockTiming {
            block,
            start_ms: None,
            length_ms: Some(64.0),
            offset_ms: Some(250.0),
            fade_in_ms: Some(8.0),
            fade_out_ms: None,
        },
    );
    let history = engine.undo_len();
    apply(
        &mut engine,
        MediaEdit::ReplaceSequenceFile {
            block,
            path: path(&short),
        },
    );
    assert_eq!(engine.undo_len(), history + 1);
    assert_eq!(values(&engine), [ParamValue::Float(1.0), ParamValue::Float(99.0)]);
    assert!(engine.undo().unwrap());
    assert_eq!(values(&engine), [ParamValue::Float(64.0), ParamValue::Float(250.0)]);
    let history = engine.undo_len();
    set(
        &mut engine,
        params,
        "parameters/file",
        ParamValue::File(short.to_str().unwrap().into()),
    );
    assert_eq!(engine.undo_len(), history + 1);
    assert_eq!(values(&engine), [ParamValue::Float(1.0), ParamValue::Float(99.0)]);
    assert!(engine.undo().unwrap());

    set(&mut engine, layer, "gain", ParamValue::Float(-6.0));
    set(&mut engine, params, "parameters/volume", ParamValue::Float(-6.0));
    set(
        &mut engine,
        params,
        "parameters/left",
        ParamValue::Enum(voice::RIGHT.into()),
    );
    set(
        &mut engine,
        params,
        "parameters/right",
        ParamValue::Enum(voice::UNASSIGNED.into()),
    );
    set(&mut engine, timeline, "duration_ms", ParamValue::Float(64.0));
    set(&mut engine, timeline, "looping", ParamValue::Bool(true));
    let attenuation = golden_audio::GainDb::new(-6.0).unwrap().to_linear();
    set(&mut engine, timeline, "play", ParamValue::Trigger());
    let mut live = sequence::audio::capture(&engine, &[sequence.media])
        .unwrap()
        .plans
        .pop()
        .unwrap();
    let mut live_gain = None;
    live.visit(32_000_000, |_, _, gain| live_gain = Some(gain));
    assert!(
        (live_gain.unwrap() - attenuation * 0.5).abs() < 0.0001,
        "an edited envelope updates the live plan"
    );
    set(&mut engine, timeline, "stop", ParamValue::Trigger());

    let document = to_sparse_project_json_pretty(&engine).unwrap();
    // Older projects stored the same curve as a declared child inside Parameters.
    fn legacy_envelope(node: &mut serde_json::Value) -> Option<serde_json::Value> {
        let is_block = node["type"] == "mapgyver.sequence.audio_block";
        let children = node.get_mut("children")?.as_array_mut()?;
        if !is_block {
            return children.iter_mut().find_map(legacy_envelope);
        }
        let lane = children
            .iter()
            .position(|node| node["type"] == "mapgyver.sequence.animation")?;
        let mut lane = children.remove(lane);
        let mut curve = lane["children"].as_array_mut()?.remove(0);
        curve["meta"]["decl_id"] = "parameters/envelope".into();
        curve["children"]
            .as_array_mut()?
            .retain(|node| node["type"] != "animation_curve_range");
        let folder = children
            .iter_mut()
            .find(|node| node["meta"]["decl_id"] == "parameters")?;
        let uuid = curve["uuid"].clone();
        folder["children"].as_array_mut()?.push(curve);
        Some(uuid)
    }
    let mut legacy: serde_json::Value = serde_json::from_str(&document).unwrap();
    let curve_uuid = serde_json::from_value(legacy_envelope(&mut legacy["root"]).unwrap()).unwrap();
    let mut old = from_sparse_project_json::<AppNode>(&legacy.to_string()).unwrap();
    prepare_engine_for_runtime(&mut old).unwrap();
    let migrated = old.node_id_by_uuid(curve_uuid).unwrap();
    let curve = curve_from_snapshot(&old.process_tree_snapshot(), migrated).unwrap();
    assert!((curve.sample(0.5).unwrap() + 0.5).abs() < 0.0001);

    let mut engine = from_sparse_project_json::<AppNode>(&document).unwrap();
    prepare_engine_for_runtime(&mut engine).unwrap();
    let timeline = child(&engine, engine.node_id_by_uuid(sequence.media.0).unwrap(), "timeline");
    let restored_layer = engine.node_id_by_uuid(layer_uuid).unwrap();
    assert_eq!(
        engine
            .nodes
            .get(child(&engine, restored_layer, "gain"))
            .unwrap()
            .engine_param_snapshot()
            .unwrap()
            .value,
        ParamValue::Float(-6.0),
    );
    let restored_block = engine.node_id_by_uuid(block).unwrap();
    let tree = engine.process_tree_snapshot();
    let lane = tree
        .child_ids(restored_block)
        .into_iter()
        .find(|&id| tree.node(id).unwrap().node_type == "mapgyver.sequence.animation")
        .unwrap();
    let restored_envelope = envelope_curve(&engine, lane);
    let restored_curve = curve_from_snapshot(&engine.process_tree_snapshot(), restored_envelope).unwrap();
    let midpoint = restored_curve.sample(0.5).unwrap();
    assert!(
        (midpoint + 0.5).abs() < 0.0001,
        "restored envelope midpoint: {midpoint}, keys: {:?}",
        restored_curve.keys()
    );
    set(&mut engine, timeline, "play", ParamValue::Trigger());
    let project = registry::Source::capture(&engine).unwrap();
    let mut plans = sequence::audio::capture(&engine, &[sequence.media]).unwrap();
    assert_eq!(plans.plans.len(), 1);
    let now = Instant::now();
    let phase = plans.plans[0].cursor.clone().sample_at(now).unwrap();
    let next_loop = now + Duration::from_nanos(64_000_000 - phase);
    let mut sampled = None;
    plans.plans[0].visit(32_000_000, |file, time, gain| {
        sampled = Some((file.position(time), gain))
    });
    let (position, gain) = sampled.unwrap();
    assert_eq!(position, Some(Duration::from_millis(282)));
    assert!(
        (gain - attenuation * 0.5).abs() < 0.0001,
        "captured gain: {gain}, expected {}",
        attenuation * 0.5
    );

    let mut mix = Mix::default();
    assert!(mix.install(plans, directory.path()));
    let frames = 3072 * 2;
    let mut pcm = vec![0.0; frames * 2];
    let outputs = HashMap::from([(voice::LEFT.parse().unwrap(), 0), (voice::RIGHT.parse().unwrap(), 1)]);
    mix.render(
        &mut pcm,
        block_time(next_loop, frames),
        frames,
        48_000,
        &outputs,
        2,
        &project.guard,
        &Default::default(),
    );
    assert!(pcm[..frames].iter().all(|sample| *sample == 0.0));
    for (cycle, frame, weight) in [(0, 0, 0.0), (0, 192, 0.49438477), (0, 1536, 0.5), (1, 1536, 0.5)] {
        let expected = -0.75 * attenuation * attenuation * weight;
        let actual = pcm[frames + cycle * 3072 + frame];
        assert!(
            (actual - expected).abs() < 0.0002,
            "loop {cycle}, frame {frame}: {actual} instead of {expected}"
        );
    }
}
