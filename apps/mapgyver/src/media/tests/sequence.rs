use super::*;
use crate::{
    app::AppNode,
    media::{capture_channels, sequence::MEDIA_LAYER},
};
use golden_core::{
    app::{from_sparse_project_json, to_sparse_project_json_pretty},
    node::{Node, NodeId},
    parameter::{ParamValue, ParameterEventBehaviour},
};

fn child(engine: &AppEngine, parent: NodeId, key: &str) -> NodeId {
    let mut next = engine.nodes.get(parent).unwrap().node_data().first_child;
    while let Some(id) = next {
        let node = engine.nodes.get(id).unwrap();
        if node.node_data().meta.decl_id.0 == key {
            return id;
        }
        next = node.node_data().next_sibling;
    }
    panic!("missing {key}")
}

fn add(engine: &mut AppEngine, parent: NodeId, kind: &str) -> NodeId {
    let ack = apply_project_intent(
        engine,
        UiEditIntent::CreateUserItem {
            parent,
            node_type: kind.into(),
            label: None,
            initial_params: vec![],
        },
    );
    assert!(ack.success, "{ack:?}");
    ack.created_node.unwrap().node_id
}

#[test]
fn media_blocks_capture_references_and_independent_copies_in_authored_time() {
    let mut engine = fixture();
    let library = create(&mut engine, MediaKind::SolidColor);
    let sequence = create(&mut engine, MediaKind::Sequence);
    let owner = engine.node_id_by_uuid(sequence.media.0).unwrap();
    let timeline = child(&engine, owner, "timeline");
    let group = add(&mut engine, timeline, "golden.timeline.group");
    let layer = add(&mut engine, group, MEDIA_LAYER);
    let layer_uuid = engine.nodes.get(layer).unwrap().node_data().meta.uuid;
    let group_uuid = engine.nodes.get(group).unwrap().node_data().meta.uuid;
    for (start_ms, copy) in [(0.0, false), (500.0, true)] {
        let history = engine.undo_len();
        apply(
            &mut engine,
            MediaEdit::DropSequenceSource {
                layer: layer_uuid,
                source: library.channel.0,
                start_ms,
                copy,
            },
        );
        assert_eq!(engine.undo_len(), history + 1);
    }
    let get_sources = |engine: &AppEngine| {
        crate::media::sequence::sources(engine, engine.node_id_by_uuid(sequence.media.0).unwrap()).unwrap()
    };
    let sources = get_sources(&engine);
    assert_eq!(sources.len(), 2);
    assert!(engine.undo().unwrap());
    assert_eq!(get_sources(&engine), sources[..1]);
    assert!(engine.node_id_by_uuid(sources[1].media.0).is_none());
    assert!(engine.redo().unwrap());
    assert_eq!(get_sources(&engine), sources);
    assert!(
        matches!(engine.nodes.get(engine.node_id_by_uuid(sources[0].media.0).unwrap()), Some(AppNode::ReferenceMedia(reference)) if reference.source(&engine) == Some(library))
    );
    assert!(
        matches!(engine.nodes.get(engine.node_id_by_uuid(sources[1].media.0).unwrap()), Some(AppNode::Media(media)) if media.kind() == MediaKind::SolidColor)
    );
    assert_ne!(sources[1].channel, library.channel);
    let initial = capture_channels(&engine, &[sequence], 16).unwrap();
    let parameter = child(&engine, timeline, "position_ms");
    let ack = apply_project_intent(
        &mut engine,
        UiEditIntent::SetParam {
            node: parameter,
            value: ParamValue::Float(750.0),
            behaviour: ParameterEventBehaviour::Append,
        },
    );
    assert!(ack.success, "{ack:?}");
    assert!(!initial.is_current(), "a seek wakes subscribed renderers");
    let capture = capture_channels(&engine, &[sequence], 16).unwrap();
    let channel = capture.channels.iter().find(|c| c.reference == sequence).unwrap();
    let instances = channel.instances.as_ref().unwrap();
    assert_eq!(
        instances
            .iter()
            .map(|instance| (instance.source, instance.opacity))
            .collect::<Vec<_>>(),
        vec![(Some(sources[1]), 0.5), (Some(sources[0]), 1.0)]
    );
    let before = to_sparse_project_json_pretty(&engine).unwrap();
    assert!(
        !invoke(
            &mut engine,
            MediaEdit::DropSequenceSource {
                layer: layer_uuid,
                source: sequence.media.0,
                start_ms: 0.0,
                copy: false
            }
        )
        .success
    );
    assert_eq!(to_sparse_project_json_pretty(&engine).unwrap(), before);
    let mut reopened = from_sparse_project_json::<AppNode>(&before).unwrap();
    reopened.apply_edits().unwrap();
    crate::media::validate_project(&reopened).unwrap();
    assert_eq!(get_sources(&reopened), sources);
    let group = reopened.node_id_by_uuid(group_uuid).unwrap();
    assert!(
        reopened
            .catalog_creatable_items(group)
            .iter()
            .any(|entry| entry.node_type == MEDIA_LAYER)
    );
    add(&mut reopened, group, MEDIA_LAYER);
}

#[test]
fn movie_block_seek_survives_late_metadata_and_relink() {
    use crate::media::protocol::{ChannelSource, MediaId};
    use golden_core::node::NodeUuid;
    use std::{sync::Arc, time::Duration};

    let mut engine = fixture();
    let movie = create(&mut engine, MediaKind::Video);
    let relink = |engine: &mut AppEngine, path: &str| {
        apply(
            engine,
            MediaEdit::ConfigureVideoFile {
                reference: movie,
                file: path.into(),
            },
        );
        let channel = crate::media::authoring::channel(engine, movie).unwrap();
        let ChannelSource::Video { file: Some(file) } = channel.definition.source else {
            panic!()
        };
        file
    };
    let file = relink(&mut engine, "first.mp4");
    let Some(AppNode::Media(media)) = engine.nodes.get(engine.node_id_by_uuid(movie.media.0).unwrap()) else {
        panic!()
    };
    let library = media.video_control().unwrap();
    let output = ChannelReference {
        media: MediaId(NodeUuid(uuid::Uuid::new_v4())),
        ..movie
    };
    let (control, guard) = library.block_control(output, &file, 700_123_456).unwrap();
    let decoder = uuid::Uuid::new_v4();
    control.claim_channel(movie.channel, decoder, file.clone()).unwrap();
    control
        .channel_duration(movie.channel, decoder, Duration::from_secs(3))
        .unwrap();
    let sample = control.sample().unwrap();
    assert_eq!(sample.position, Duration::from_nanos(700_123_456));
    let (same, _) = library.block_control(output, &file, 700_123_456).unwrap();
    assert!(Arc::ptr_eq(&control, &same));
    assert_eq!(same.sample().unwrap().epoch, sample.epoch);
    library.block_control(output, &file, 9_000_000_000).unwrap();
    assert_eq!(control.sample().unwrap().position, Duration::from_secs(3));
    assert_eq!(library.sample().unwrap().position, Duration::ZERO);

    let second = relink(&mut engine, "second.mp4");
    assert!(!guard.is_current());
    let (replacement, _) = library.block_control(output, &second, 20).unwrap();
    assert!(!Arc::ptr_eq(&control, &replacement));
}

#[cfg(feature = "video-files")]
#[test]
fn upcoming_sequence_video_reuses_its_decoder_binding_at_the_cut() {
    let mut engine = fixture();
    let movie = create(&mut engine, MediaKind::Video);
    apply(
        &mut engine,
        MediaEdit::ConfigureVideoFile {
            reference: movie,
            file: "next.mp4".into(),
        },
    );
    let sequence = create(&mut engine, MediaKind::Sequence);
    let timeline = child(&engine, engine.node_id_by_uuid(sequence.media.0).unwrap(), "timeline");
    let layer = add(&mut engine, timeline, MEDIA_LAYER);
    let layer = engine.nodes.get(layer).unwrap().node_data().meta.uuid;
    apply(
        &mut engine,
        MediaEdit::DropSequenceSource {
            layer,
            source: movie.channel.0,
            start_ms: 1000.,
            copy: false,
        },
    );
    let position = child(&engine, timeline, "position_ms");
    let seek = |engine: &mut AppEngine, ms| {
        let ack = apply_project_intent(
            engine,
            UiEditIntent::SetParam {
                node: position,
                value: ParamValue::Float(ms),
                behaviour: ParameterEventBehaviour::Append,
            },
        );
        assert!(ack.success, "{ack:?}");
    };
    assert!(
        capture_channels(&engine, &[sequence], 16)
            .unwrap()
            .video_warmups
            .is_empty()
    );
    seek(&mut engine, 600.);
    let preroll = capture_channels(&engine, &[sequence], 16).unwrap();
    let [(demand, upcoming)] = preroll.video_warmups.as_slice() else {
        panic!("expected one preroll")
    };
    assert_eq!((*demand, upcoming.delay), (sequence, 400_000_000));
    assert_eq!(preroll.channels.len(), 1, "preroll must not enter the render graph");
    seek(&mut engine, 1050.);
    let playing = capture_channels(&engine, &[sequence], 16).unwrap();
    assert!(playing.video_warmups.is_empty());
    let active = playing
        .channels
        .iter()
        .find(|channel| channel.reference == upcoming.reference)
        .unwrap();
    assert!(std::sync::Arc::ptr_eq(
        active.video.as_ref().unwrap(),
        &upcoming.control
    ));
}

#[test]
fn legacy_clip_timing_moves_under_parameters_with_its_identity_and_values() {
    let mut engine = fixture();
    let source = create(&mut engine, MediaKind::SolidColor);
    let sequence = create(&mut engine, MediaKind::Sequence);
    let owner = engine.node_id_by_uuid(sequence.media.0).unwrap();
    let timeline = child(&engine, owner, "timeline");
    let layer = add(&mut engine, timeline, MEDIA_LAYER);
    let layer = engine.nodes.get(layer).unwrap().node_data().meta.uuid;
    apply(
        &mut engine,
        MediaEdit::DropSequenceSource {
            layer,
            source: source.channel.0,
            start_ms: 6250.0,
            copy: false,
        },
    );
    let mut document: serde_json::Value =
        serde_json::from_str(&to_sparse_project_json_pretty(&engine).unwrap()).unwrap();

    fn legacy_shape(node: &mut serde_json::Value) -> Option<serde_json::Value> {
        let is_block = node["type"] == "mapgyver.sequence.media_block";
        let children = node.get_mut("children")?.as_array_mut()?;
        if !is_block {
            return children.iter_mut().find_map(legacy_shape);
        }
        let position = children
            .iter()
            .position(|node| node["meta"]["decl_id"] == "parameters")?;
        let folder = children[position]["children"].as_array_mut()?;
        let timing = folder
            .iter()
            .position(|node| node["meta"]["decl_id"] == "parameters/timing")?;
        let mut timing = folder.remove(timing);
        timing["meta"]["decl_id"] = "timing".into();
        timing["meta"]["label"] = "Timing".into();
        let id = timing["uuid"].clone();
        if folder.is_empty() {
            children.remove(position);
        }
        children.push(timing);
        Some(id)
    }

    let timing = legacy_shape(&mut document["root"]).expect("saved Block Timing");
    let mut reopened = from_sparse_project_json::<AppNode>(&document.to_string()).unwrap();
    reopened.apply_edits().unwrap();
    crate::media::validate_project(&reopened).unwrap();
    let uuid = serde_json::from_value(timing).unwrap();
    let id = reopened.node_id_by_uuid(uuid).unwrap();
    let Some(AppNode::SequenceBlock(node)) = reopened.nodes.get(id) else {
        panic!("missing migrated timing")
    };
    assert_eq!(node.block().start, 6_250_000_000);
    let parent = reopened.nodes.get(node.node_data().parent.unwrap()).unwrap();
    assert_eq!(parent.node_data().meta.label, "Parameters");
    assert_eq!(node.node_data().meta.label, "Block Timing");
}

#[test]
fn legacy_audio_placeholders_keep_clip_identity_and_timing() {
    use golden_core::edit::{Edit, NodeTree};
    use golden_timeline::nodes::{AudioLayerNode, BlockNode};
    let mut engine = fixture();
    let media = create(&mut engine, MediaKind::Sequence);
    let owner = engine.node_id_by_uuid(media.media.0).unwrap();
    let timeline = child(&engine, owner, "timeline");
    let group = add(&mut engine, timeline, "golden.timeline.group");
    let legacy = BlockNode::new();
    let block_uuid = legacy.node_data().meta.uuid;
    let layer = AudioLayerNode::new();
    let layer_uuid = layer.node_data().meta.uuid;
    engine.edits.push(Edit::AddUserItemTree {
        parent: group,
        prev_sibling: None,
        tree: NodeTree::new(layer).with_child(NodeTree::new(legacy).as_user_item()),
    });
    engine.settle_edit_notifications(64).unwrap();
    let start = child(&engine, engine.node_id_by_uuid(block_uuid).unwrap(), "start_ms");
    assert!(
        apply_project_intent(
            &mut engine,
            UiEditIntent::SetParam {
                node: start,
                value: ParamValue::Float(1750.0),
                behaviour: ParameterEventBehaviour::Append,
            }
        )
        .success
    );
    let start_uuid = engine.nodes.get(start).unwrap().node_data().meta.uuid;
    let document = to_sparse_project_json_pretty(&engine).unwrap();
    let mut reopened = from_sparse_project_json::<AppNode>(&document).unwrap();
    golden_core::app::prepare_engine_for_runtime(&mut reopened).unwrap();
    crate::media::validate_project(&reopened).unwrap();
    assert!(matches!(
        reopened.nodes.get(reopened.node_id_by_uuid(layer_uuid).unwrap()),
        Some(AppNode::SequenceFileAudioLayer(_))
    ));
    let Some(AppNode::SequenceAudioBlock(block)) = reopened.nodes.get(reopened.node_id_by_uuid(block_uuid).unwrap())
    else {
        panic!("missing migrated Audio Block");
    };
    let timing = block.timing_id().unwrap();
    assert_eq!(
        reopened.node_id_by_uuid(start_uuid),
        Some(child(&reopened, timing, "start_ms"))
    );
    let Some(AppNode::SequenceBlock(timing)) = reopened.nodes.get(timing) else {
        panic!("missing Block Timing")
    };
    assert_eq!(timing.block().start, 1_750_000_000);
}
