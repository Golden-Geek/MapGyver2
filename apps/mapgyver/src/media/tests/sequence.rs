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
fn golden_preset_blocks_crossfade_to_other_blocks_and_back_to_base() {
    use super::preset_tools;
    use golden_core::{
        node::{DeclId, NodeReference},
        ui_sync::UiCreateUserItemInitialParam,
    };

    let mut engine = fixture();
    let source = create(&mut engine, MediaKind::SolidColor);
    let base = preset_tools::capture_color(&mut engine, source, [0.0, 0.0, 0.0, 1.0]);
    let red = preset_tools::capture_color(&mut engine, source, [1.0, 0.0, 0.0, 1.0]);
    let green = preset_tools::capture_color(&mut engine, source, [0.0, 1.0, 0.0, 1.0]);
    let sequence = create(&mut engine, MediaKind::Sequence);
    let timeline = child(&engine, engine.node_id_by_uuid(sequence.media.0).unwrap(), "timeline");
    let group = add(&mut engine, timeline, "golden.timeline.group");
    let media_layer = add(&mut engine, group, MEDIA_LAYER);
    let preset_layer = add(&mut engine, group, "mapgyver.sequence.golden_preset_layer");
    let set = |engine: &mut AppEngine, node, value| {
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
    let base_parameter = child(&engine, preset_layer, "base_preset");
    set(
        &mut engine,
        base_parameter,
        ParamValue::Reference(NodeReference::new(base)),
    );
    let layer = engine.nodes.get(media_layer).unwrap().node_data().meta.uuid;
    apply(
        &mut engine,
        MediaEdit::DropSequenceSource {
            layer,
            source: source.channel.0,
            start_ms: 0.0,
            copy: false,
        },
    );
    let block = engine.nodes.get(media_layer).unwrap().node_data().last_child.unwrap();
    let block = engine.nodes.get(block).unwrap().node_data().meta.uuid;
    apply(
        &mut engine,
        MediaEdit::SetSequenceBlockTiming {
            block,
            start_ms: None,
            length_ms: Some(5_000.0),
            offset_ms: None,
            fade_in_ms: None,
            fade_out_ms: None,
        },
    );
    for (preset, start) in [(red, 500.0), (green, 2_000.0)] {
        let ack = apply_project_intent(
            &mut engine,
            UiEditIntent::CreateUserItem {
                parent: preset_layer,
                node_type: "mapgyver.sequence.golden_preset_block".into(),
                label: None,
                initial_params: [
                    ("preset", ParamValue::Reference(NodeReference::new(preset))),
                    ("timing/start_ms", ParamValue::Float(start)),
                    ("timing/length_ms", ParamValue::Float(2_000.0)),
                    ("timing/fade_in_ms", ParamValue::Float(500.0)),
                    ("timing/fade_out_ms", ParamValue::Float(500.0)),
                ]
                .into_iter()
                .map(|(decl_id, value)| UiCreateUserItemInitialParam {
                    decl_id: DeclId(decl_id.into()),
                    value,
                })
                .collect(),
            },
        );
        assert!(ack.success, "{ack:?}");
    }

    let check = |engine: &mut AppEngine, time, expected| {
        let owner = engine.node_id_by_uuid(sequence.media.0).unwrap();
        let position = child(engine, child(engine, owner, "timeline"), "position_ms");
        set(engine, position, ParamValue::Float(time));
        let frame = capture_channels(engine, &[sequence, source], 64).unwrap();
        let channel = |reference| {
            frame
                .channels
                .iter()
                .find(|channel| channel.reference == reference)
                .unwrap()
        };
        let mut instance = channel(sequence).instances.as_ref().unwrap()[0].source.unwrap();
        while let ChannelSource::Reference { target: Some(target) } =
            channel(instance).definition.as_ref().unwrap().source
        {
            instance = target;
        }
        assert_ne!(instance, source);
        assert_eq!(
            channel(instance).definition.as_ref().unwrap().source,
            ChannelSource::SolidColor { rgba: expected }
        );
        assert_eq!(
            channel(source).definition.as_ref().unwrap().source,
            ChannelSource::SolidColor {
                rgba: [0.0, 1.0, 0.0, 1.0]
            }
        );
    };
    for (time, color) in [
        (0.0, [0.0, 0.0, 0.0, 1.0]),
        (750.0, [0.5, 0.0, 0.0, 1.0]),
        (1_500.0, [1.0, 0.0, 0.0, 1.0]),
        (2_250.0, [0.5, 0.5, 0.0, 1.0]),
        (3_000.0, [0.0, 1.0, 0.0, 1.0]),
        (3_750.0, [0.0, 0.5, 0.0, 1.0]),
        (4_250.0, [0.0, 0.0, 0.0, 1.0]),
    ] {
        check(&mut engine, time, color);
    }
    let document = to_sparse_project_json_pretty(&engine).unwrap();
    let mut reopened = from_sparse_project_json::<AppNode>(&document).unwrap();
    golden_core::app::prepare_engine_for_runtime(&mut reopened).unwrap();
    check(&mut reopened, 2_250.0, [0.5, 0.5, 0.0, 1.0]);
}

#[cfg(particle_gpu)]
#[test]
fn installed_slime_presets_crossfade_without_changing_the_media() {
    use crate::media::{
        extensions,
        sequence::{capture, instances::PlaybackChannels},
    };
    use golden_core::{extensions::ExtensionStore, node::DeclId, ui_sync::UiCreateUserItemInitialParam};
    use std::{path::Path, sync::Arc};

    let scratch = tempfile::tempdir().unwrap();
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/extensions/slime");
    let package = scratch.path().join("slime");
    std::fs::create_dir(&package).unwrap();
    for asset in ["extension.json", "index.html", "slime.wgsl", "icon.svg"] {
        std::fs::copy(example.join(asset), package.join(asset)).unwrap();
    }
    let mut capabilities = extensions::capabilities();
    capabilities.apis.extend(
        [
            "golden.extensions",
            "golden.extensions.panels",
            "golden.extensions.panel-controls",
            "golden.extensions.records",
        ]
        .into_iter()
        .map(|api| (api.into(), 1)),
    );
    let discovery = Arc::new(
        ExtensionStore::new(scratch.path().join("installed"))
            .discover(&capabilities, &[package])
            .unwrap(),
    );
    assert!(discovery.issues.is_empty(), "{:?}", discovery.issues);
    let configure = |engine: &mut AppEngine| {
        engine.set_extension_discovery(Some(discovery.clone()));
        extensions::configure(engine).unwrap();
    };
    let mut engine = fixture();
    assert!(
        matches!(apply(&mut engine, MediaEdit::InspectSequencePresetLayers), MediaEditResult::SequencePresetLayers { layers } if layers.is_empty())
    );
    configure(&mut engine);
    let MediaEditResult::SequencePresetLayers { layers } = apply(&mut engine, MediaEdit::InspectSequencePresetLayers)
    else {
        panic!("expected extension layers")
    };
    assert_eq!(layers.len(), 1);
    assert_eq!(layers[0].label, "Slime Presets");
    let MediaEditResult::Created { reference: slime } = apply(
        &mut engine,
        MediaEdit::CreateMediaByType {
            media_type: "mapgyver.media.extension:mapgyver.examples.slime:slime".into(),
            folder: None,
            label: None,
        },
    ) else {
        panic!("expected Slime media")
    };

    let sequence = create(&mut engine, MediaKind::Sequence);
    let owner = engine.node_id_by_uuid(sequence.media.0).unwrap();
    let timeline = child(&engine, owner, "timeline");
    let group = add(&mut engine, timeline, "golden.timeline.group");
    let media_layer = add(&mut engine, group, MEDIA_LAYER);
    let layer = engine.nodes.get(media_layer).unwrap().node_data().meta.uuid;
    apply(
        &mut engine,
        MediaEdit::DropSequenceSource {
            layer,
            source: slime.channel.0,
            start_ms: 0.0,
            copy: false,
        },
    );
    let media_block = engine.nodes.get(media_layer).unwrap().node_data().last_child.unwrap();
    let block = engine.nodes.get(media_block).unwrap().node_data().meta.uuid;
    let MediaEditResult::SequenceAnimations { targets } =
        apply(&mut engine, MediaEdit::InspectSequenceAnimations { block })
    else {
        panic!("expected animation targets");
    };
    assert_eq!(
        targets
            .iter()
            .filter(|target| target.path == ["Media Parameters", "Simulation"])
            .map(|target| target.label.as_str())
            .collect::<Vec<_>>(),
        [
            "Speed",
            "Sensing distance",
            "Decay",
            "Paused",
            "Agent count",
            "Agent size",
            "Agent opacity",
            "Sensing angle",
            "Rotate angle",
            "Blur",
        ]
    );
    assert!(targets.iter().all(|target| target.label != "Resolution"));
    apply(
        &mut engine,
        MediaEdit::SetSequenceBlockTiming {
            block,
            start_ms: None,
            length_ms: Some(5_000.0),
            offset_ms: None,
            fade_in_ms: None,
            fade_out_ms: None,
        },
    );

    let parent = engine.nodes.get(group).unwrap().node_data().meta.uuid;
    apply(
        &mut engine,
        MediaEdit::CreateSequencePresetLayer {
            parent,
            contribution: layers[0].id.clone(),
        },
    );
    let preset_layer = engine.nodes.get(group).unwrap().node_data().last_child.unwrap();
    let mut preset_blocks = Vec::new();
    for (start, speed) in [(0.0, 1.0), (1_000.0, 3.0)] {
        let ack = apply_project_intent(
            &mut engine,
            UiEditIntent::CreateUserItem {
                parent: preset_layer,
                node_type: "mapgyver.sequence.preset_block".into(),
                label: None,
                initial_params: [
                    ("timing/start_ms", start),
                    ("timing/length_ms", 2_000.0),
                    ("preset_settings/speed", speed),
                ]
                .into_iter()
                .map(|(decl_id, value)| UiCreateUserItemInitialParam {
                    decl_id: DeclId(decl_id.into()),
                    value: ParamValue::Float(value),
                })
                .collect(),
            },
        );
        assert!(ack.success, "{ack:?}");
        preset_blocks.push(ack.created_node.unwrap().uuid);
    }
    let frame = |engine: &mut AppEngine, time, speed: Option<ParamValue>| {
        let owner = engine.node_id_by_uuid(sequence.media.0).unwrap();
        let timeline = child(engine, owner, "timeline");
        let node = child(engine, timeline, "position_ms");
        let ack = apply_project_intent(
            engine,
            UiEditIntent::SetParam {
                node,
                value: ParamValue::Float(time),
                behaviour: ParameterEventBehaviour::Append,
            },
        );
        assert!(ack.success, "{ack:?}");
        let mut playback = PlaybackChannels::new(engine);
        let capture = capture(
            engine,
            owner,
            None,
            golden_video::Extent2D::new(64, 36).unwrap(),
            None,
            &mut playback,
            &mut 32,
            &mut Vec::new(),
        )
        .unwrap()
        .unwrap();
        assert_eq!(capture.instances.len(), 1);
        let alias = capture.instances[0].source.unwrap();
        let (_, block_time) = playback.resolve(alias);
        let owner = engine.node_id_by_uuid(slime.media.0).unwrap();
        let parameters = child(engine, owner, "parameters");
        let settings = child(engine, parameters, "parameters/extension_settings");
        let parameter = extensions::child_path(engine, settings, "simulation/speed").unwrap();
        let base = engine
            .nodes
            .get(parameter)
            .unwrap()
            .engine_param_snapshot()
            .unwrap()
            .value;
        assert_eq!(base, ParamValue::Float(1.3));
        assert_eq!(playback.values(block_time).get(&parameter), speed.as_ref());
        alias
    };
    let alias = frame(&mut engine, 500.0, Some(ParamValue::Float(1.0)));
    assert_eq!(frame(&mut engine, 1_500.0, Some(ParamValue::Float(2.0))), alias);
    assert_eq!(frame(&mut engine, 2_500.0, Some(ParamValue::Float(3.0))), alias);
    assert_eq!(frame(&mut engine, 3_200.0, None), alias);

    let document = to_sparse_project_json_pretty(&engine).unwrap();
    let mut reopened = from_sparse_project_json::<AppNode>(&document).unwrap();
    golden_core::app::prepare_engine_for_runtime(&mut reopened).unwrap();
    crate::media::validate_project(&reopened).unwrap();
    for uuid in preset_blocks {
        assert!(reopened.node_id_by_uuid(uuid).is_some());
    }
    configure(&mut reopened);
    assert_eq!(frame(&mut reopened, 1_500.0, Some(ParamValue::Float(2.0))), alias);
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
fn clip_animation_projects_typed_values_without_editing_the_source() {
    let mut engine = fixture();
    let library = create(&mut engine, MediaKind::SolidColor);
    let sequence = create(&mut engine, MediaKind::Sequence);
    let owner = engine.node_id_by_uuid(sequence.media.0).unwrap();
    let timeline = child(&engine, owner, "timeline");
    let layer = add(&mut engine, timeline, MEDIA_LAYER);
    let layer = engine.nodes.get(layer).unwrap().node_data().meta.uuid;
    for (layer, start_ms) in [(layer, 0.0), (layer, 400.0)] {
        apply(
            &mut engine,
            MediaEdit::DropSequenceSource {
                layer,
                source: library.channel.0,
                start_ms,
                copy: false,
            },
        );
    }
    let layer = engine.node_id_by_uuid(layer).unwrap();
    let tree = engine.process_tree_snapshot();
    let block = tree
        .child_ids(layer)
        .into_iter()
        .find(|&id| tree.node(id).unwrap().node_type == "mapgyver.sequence.media_block")
        .unwrap();
    let block = tree.node(block).unwrap().uuid;
    let MediaEditResult::SequenceAnimations { targets } =
        apply(&mut engine, MediaEdit::InspectSequenceAnimations { block })
    else {
        panic!("expected animation targets")
    };
    let uuid = |label: &str, group: &str| {
        targets
            .iter()
            .find(|row| row.label == label && row.path.iter().any(|entry| entry == group))
            .unwrap()
            .parameter
    };
    let color = uuid("Color", "Media Parameters");
    let rotation = uuid("Rotation", "Positioning");
    let fit = uuid("Fit Mode", "Positioning");
    assert!(!invoke(&mut engine, MediaEdit::AddSequenceAnimation { block, parameter: None }).success);
    let mut add_lane = |parameter| {
        let history = engine.undo_len();
        let MediaEditResult::SequenceAnimationAdded { lane } =
            apply(&mut engine, MediaEdit::AddSequenceAnimation { block, parameter })
        else {
            panic!("expected animation lane")
        };
        assert_eq!(engine.undo_len(), history + 1);
        lane
    };
    let color_lane = add_lane(color);
    let rotation_lane = add_lane(rotation);
    let fit_lane = add_lane(fit);
    apply(
        &mut engine,
        MediaEdit::InsertSequenceAnimationKey {
            block,
            lane: fit_lane,
            position: 0.25,
        },
    );
    let lane_children = |engine: &AppEngine, lane, kind| {
        let tree = engine.process_tree_snapshot();
        tree.child_ids(engine.node_id_by_uuid(lane).unwrap())
            .into_iter()
            .filter(|&id| tree.node(id).unwrap().node_type == kind)
            .collect::<Vec<_>>()
    };
    let gradient = lane_children(&engine, color_lane, "gradient")[0];
    let stops = engine.process_tree_snapshot().child_ids(gradient);
    assert_eq!(stops.len(), 2);
    let set = |engine: &mut AppEngine, node, value| {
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
    for (stop, color) in stops.into_iter().zip([
        ParamValue::Color(1.0, 0.0, 0.0, 1.0),
        ParamValue::Color(0.0, 0.0, 1.0, 1.0),
    ]) {
        let id = child(&engine, stop, "color");
        set(&mut engine, id, color);
    }
    let curve = lane_children(&engine, rotation_lane, "animation_curve")[0];
    let tree = engine.process_tree_snapshot();
    let keys: Vec<_> = tree
        .child_ids(curve)
        .into_iter()
        .filter(|&id| tree.node(id).unwrap().node_type == "animation_curve_key")
        .collect();
    let rotation_value = child(&engine, keys[1], "value");
    set(&mut engine, rotation_value, ParamValue::Float(1.0));
    let step = lane_children(&engine, fit_lane, "mapgyver.sequence.animation_key")[1];
    let step_value = child(&engine, step, "value");
    set(&mut engine, step_value, ParamValue::Enum("Fill".into()));
    let playhead = child(&engine, timeline, "position_ms");
    set(&mut engine, playhead, ParamValue::Float(500.0));

    let check = |engine: &AppEngine| {
        let capture = capture_channels(engine, &[sequence, library], 32).unwrap();
        let lookup = |reference| {
            capture
                .channels
                .iter()
                .find(|channel| channel.reference == reference)
                .unwrap()
        };
        let channel = lookup(sequence);
        let instances = channel.instances.as_ref().unwrap();
        let placements = channel.sequence_placements.as_ref().unwrap();
        assert_eq!(instances.len(), 2);
        assert_eq!(placements[0].rotation, 0.0);
        assert!((placements[1].rotation - 0.5).abs() < 1e-6);
        assert_eq!(placements[1].fit, MediaFitMode::Fill);
        let color = |mut reference| loop {
            match lookup(reference).definition.as_ref().unwrap().source {
                ChannelSource::Reference { target: Some(target) } => reference = target,
                ChannelSource::SolidColor { rgba } => break rgba,
                ref other => panic!("unexpected source: {other:?}"),
            }
        };
        assert_eq!(color(instances[1].source.unwrap()), [0.5, 0.0, 0.5, 1.0]);
        assert_eq!(color(instances[0].source.unwrap()), [1.0; 4]);
        assert_eq!(color(library), [1.0; 4]);
    };
    check(&engine);
    let capture = capture_channels(&engine, &[sequence], 32).unwrap();
    apply(
        &mut engine,
        MediaEdit::RemoveSequenceAnimation {
            block,
            lane: color_lane,
        },
    );
    assert!(
        !capture.is_current(),
        "a deleted animation invalidates a retained capture"
    );
    assert!(engine.node_id_by_uuid(color_lane).is_none());
    assert!(engine.undo().unwrap());
    check(&engine);
    assert!(engine.redo().unwrap());
    assert!(engine.undo().unwrap());
    let saved = to_sparse_project_json_pretty(&engine).unwrap();
    let mut restored = from_sparse_project_json::<AppNode>(&saved).unwrap();
    golden_core::app::prepare_engine_for_runtime(&mut restored).unwrap();
    let playhead = child(
        &restored,
        restored.node_id_by_uuid(timeline_uuid(&engine, timeline)).unwrap(),
        "position_ms",
    );
    set(&mut restored, playhead, ParamValue::Float(500.0));
    check(&restored);
}

#[cfg(all(windows, feature = "native-video"))]
#[test]
fn shader_clip_animation_paths_follow_the_selected_channel_through_a_reference() {
    let mut engine = fixture();
    let shader = create(&mut engine, MediaKind::Shader);
    let configure = |engine: &mut AppEngine, reference, uniform| {
        apply(
            engine,
            MediaEdit::ConfigureChannel {
                reference,
                source: ChannelSource::Shader {
                    format: golden_video::shader::FragmentFormat::Glsl,
                    input: ShaderInput::Embedded {
                        code: format!(
                            "uniform float {uniform}; //0.5 [0, 1]\nvoid main() {{ fragColor = vec4({uniform}); }}"
                        )
                        .into(),
                    },
                    textures: Default::default(),
                },
            },
        );
    };
    configure(&mut engine, shader, "scale");
    let MediaEditResult::ReferenceCreated { media: linked } = apply(
        &mut engine,
        MediaEdit::CreateReference {
            target: Some(shader.media),
            label: Some("Shader Link".into()),
        },
    ) else {
        panic!("expected Reference output");
    };
    let sequence = create(&mut engine, MediaKind::Sequence);
    let owner = engine.node_id_by_uuid(sequence.media.0).unwrap();
    let timeline = child(&engine, owner, "timeline");
    let layer = add(&mut engine, timeline, MEDIA_LAYER);
    let layer_uuid = engine.nodes.get(layer).unwrap().node_data().meta.uuid;
    apply(
        &mut engine,
        MediaEdit::DropSequenceSource {
            layer: layer_uuid,
            source: linked.0,
            start_ms: 0.0,
            copy: false,
        },
    );
    let block = engine.nodes.get(layer).unwrap().node_data().last_child.unwrap();
    let block = engine.nodes.get(block).unwrap().node_data().meta.uuid;
    let inspect = |engine: &mut AppEngine| {
        let MediaEditResult::SequenceAnimations { targets } =
            apply(engine, MediaEdit::InspectSequenceAnimations { block })
        else {
            panic!("expected animation targets");
        };
        assert!(targets.iter().all(|row| row.label != "Resolution"));
        targets
    };
    let targets = inspect(&mut engine);
    let scale = targets.iter().find(|row| row.label == "scale").unwrap();
    assert!(scale.path.is_empty());
    let parameter = scale.parameter;
    let MediaEditResult::SequenceAnimationAdded { lane } =
        apply(&mut engine, MediaEdit::AddSequenceAnimation { block, parameter })
    else {
        panic!("expected animation lane");
    };
    let MediaEditResult::Created { reference: alternate } = apply(
        &mut engine,
        MediaEdit::AddChannel {
            media: shader.media,
            label: Some("Alternate".into()),
        },
    ) else {
        panic!("expected second shader channel");
    };
    configure(&mut engine, alternate, "brightness");
    let targets = inspect(&mut engine);
    let scale = targets.iter().find(|row| row.label == "scale").unwrap();
    assert_eq!(scale.path, ["Channel 1"]);
    assert_eq!(scale.parameter, parameter);
    assert_eq!(scale.lane, Some(lane));
    assert!(targets.iter().all(|row| row.label != "brightness"));

    apply(
        &mut engine,
        MediaEdit::SelectReferenceChannel {
            media: linked,
            channel: Some(alternate.channel),
        },
    );
    let targets = inspect(&mut engine);
    let brightness = targets.iter().find(|row| row.label == "brightness").unwrap();
    assert_eq!(brightness.path, ["Alternate"]);
    let scale = targets.iter().find(|row| row.label == "scale").unwrap();
    assert_eq!(scale.path, ["Unavailable"]);
    assert_eq!(scale.lane, Some(lane));
}

fn timeline_uuid(engine: &AppEngine, timeline: NodeId) -> golden_core::node::NodeUuid {
    engine.nodes.get(timeline).unwrap().node_data().meta.uuid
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
