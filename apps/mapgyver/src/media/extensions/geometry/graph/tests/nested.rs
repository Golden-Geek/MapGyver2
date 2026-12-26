use super::*;
use crate::media::{
    protocol::{MediaEditResult, MediaKind},
    sequence::{MEDIA_BLOCK, MEDIA_LAYER},
};

fn media_edit(rig: &Rig, edit: MediaEdit) -> MediaEditResult {
    let ack = rig
        .host
        .apply_ui_transaction(
            UiEditIntent::InvokeAppOperation {
                namespace: MEDIA_NAMESPACE.into(),
                operation: MEDIA_OPERATION.into(),
                payload: serde_json::to_value(edit).unwrap(),
            },
            None,
        )
        .unwrap()
        .acknowledgement;
    assert!(ack.success, "{ack:?}");
    serde_json::from_value(ack.result.unwrap().value).unwrap()
}

fn timeline_field(rig: &Rig, media: MediaId, field: &'static str) -> NodeId {
    rig.host
        .capture_app(move |engine| {
            let owner = engine.node_id_by_uuid(media.0).unwrap();
            let timeline = sequence::sequence_node(engine, owner).unwrap();
            children(engine, timeline.id())
                .find(|node| node.node_data().meta.decl_id.0 == field)
                .unwrap()
                .id()
        })
        .unwrap()
}

fn set(rig: &Rig, node: NodeId, value: ParamValue) {
    rig.edit(UiEditIntent::SetParam {
        node,
        value,
        behaviour: ParameterEventBehaviour::Append,
    });
}

fn wrap(rig: &Rig, input: ChannelReference, offset_ms: f64) -> ChannelReference {
    let MediaEditResult::Created { reference } = media_edit(
        rig,
        MediaEdit::CreateMedia {
            media_kind: MediaKind::Sequence,
            label: None,
        },
    ) else {
        panic!("Expected a Sequence");
    };
    let timeline = rig
        .host
        .capture_app(move |engine| {
            sequence::sequence_node(engine, engine.node_id_by_uuid(reference.media.0).unwrap())
                .unwrap()
                .id()
        })
        .unwrap();
    let ack = rig
        .host
        .apply_ui_transaction(
            UiEditIntent::CreateUserItem {
                parent: timeline,
                node_type: MEDIA_LAYER.into(),
                label: None,
                initial_params: vec![],
            },
            None,
        )
        .unwrap()
        .acknowledgement;
    assert!(ack.success, "{ack:?}");
    let layer = ack.created_node.unwrap().node_id;
    let layer_uuid = rig
        .host
        .capture_app(move |engine| engine.nodes.get(layer).unwrap().node_data().meta.uuid)
        .unwrap();
    media_edit(
        rig,
        MediaEdit::DropSequenceSource {
            layer: layer_uuid,
            source: input.channel.0,
            start_ms: 0.,
            copy: false,
        },
    );
    let block = rig
        .host
        .capture_app(move |engine| {
            children(engine, layer)
                .find(|node| node.get_type() == MEDIA_BLOCK)
                .unwrap()
                .node_data()
                .meta
                .uuid
        })
        .unwrap();
    media_edit(
        rig,
        MediaEdit::SetSequenceBlockTiming {
            block,
            start_ms: Some(0.),
            length_ms: Some(800.),
            offset_ms: Some(offset_ms),
            fade_in_ms: Some(0.),
            fade_out_ms: Some(0.),
        },
    );
    reference
}

fn nested_source(rig: &Rig, reference: ChannelReference) -> Source {
    let capture = rig
        .host
        .capture_app(move |engine| capture_channels_with_time(engine, &[reference], 32, None, &[]))
        .unwrap()
        .unwrap();
    let nested = capture
        .channels
        .iter()
        .find(|item| item.reference.channel == rig.color.channel)
        .unwrap();
    source(&capture, nested.reference)
}

#[test]
fn nested_playback_uses_each_render_sample_and_keeps_source_transports_parked() {
    let rig = Rig::new();
    let inner = wrap(&rig, rig.color, 100.);
    let outer = wrap(&rig, inner, 200.);
    let leaf_position = timeline_field(&rig, rig.color.media, "position_ms");
    let inner_position = timeline_field(&rig, inner.media, "position_ms");
    set(&rig, leaf_position, ParamValue::Float(700.));
    set(&rig, inner_position, ParamValue::Float(600.));
    set(&rig, timeline_field(&rig, outer.media, "play"), ParamValue::Trigger());
    let prepared = nested_source(&rig, outer).prepare(&rig.host).unwrap();
    assert!(prepared.source.motion.is_some());
    let rows = prepared.texture.unwrap().1;
    let time = TimeAuthority::new(SystemClock::new(), ShowPosition::from_nanos(0), PlaybackRate::NORMAL)
        .unwrap()
        .sample()
        .unwrap();
    let frame_ns = |frame: u64| (frame * 1_000_000_000 + 30) / 60;
    let mut previous = None;
    for frame in 0..16 {
        let at = time
            .at_monotonic(golden_time::MonotonicTime::from_nanos(
                time.monotonic().as_nanos() + frame_ns(frame),
            ))
            .unwrap();
        let sample = rows.sample_at(at).unwrap();
        if let Some(prior) = previous {
            assert_eq!(sample.sequence, prior + 1);
        } else {
            assert!(sample.sequence >= 19, "The two block offsets must add 300 ms");
        }
        previous = Some(sample.sequence);
        let packed = sample.image.unwrap();
        let values = packed
            .pixels()
            .chunks_exact(16)
            .map(|p| std::array::from_fn(|i| f32::from_le_bytes(p[i * 4..i * 4 + 4].try_into().unwrap())))
            .collect::<Vec<_>>();
        assert_pin(&values);
        let exported = rig.export(rig.color, frame_ns(sample.sequence - 1));
        assert_eq!(values, exported.data.values);
    }
    set(&rig, timeline_field(&rig, outer.media, "pause"), ParamValue::Trigger());
    assert!(nested_source(&rig, outer).motion.is_none());
    rig.host
        .capture_app(move |engine| {
            for (field, expected) in [(leaf_position, 700.), (inner_position, 600.)] {
                let node = engine.nodes.get(field).unwrap();
                let actual = node.engine_param_snapshot().unwrap().value;
                assert_eq!(actual, ParamValue::Float(expected));
            }
        })
        .unwrap();
}
