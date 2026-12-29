use crate::app::AppEngine;
use golden_core::{
    application::apply_project_intent,
    node::{Node, NodeUuid},
    ui_sync::UiEditIntent,
};
use serde_json::{Value, json};

pub(crate) fn edit(engine: &mut AppEngine, payload: Value) -> Value {
    let ack = apply_project_intent(
        engine,
        UiEditIntent::InvokeAppOperation {
            namespace: "golden.presets".into(),
            operation: "edit".into(),
            payload,
        },
    );
    assert!(ack.success, "{ack:?}");
    ack.result.unwrap().value
}

pub(crate) fn new(engine: &mut AppEngine, source: NodeUuid) -> (NodeUuid, NodeUuid) {
    let added = edit(
        engine,
        json!({"kind":"addMember","source":source,"destination":{"kind":"newGroup","label":"Show"}}),
    );
    let member = serde_json::from_value(added["membership"]["member"].clone()).unwrap();
    let group = engine
        .node_id_by_uuid(serde_json::from_value(added["membership"]["group"].clone()).unwrap())
        .unwrap();
    let parent = engine
        .nodes
        .iter()
        .find_map(|(id, node)| {
            (node.node_data().parent == Some(group) && node.node_data().meta.decl_id.0 == "presets").then_some(id)
        })
        .unwrap();
    let ack = apply_project_intent(
        engine,
        UiEditIntent::CreateUserItem {
            parent,
            node_type: "preset".into(),
            label: Some("Scene".into()),
            initial_params: vec![],
        },
    );
    assert!(ack.success, "{ack:?}");
    (ack.created_node.unwrap().uuid, member)
}

pub(crate) fn option(engine: &mut AppEngine, preset: NodeUuid, member: NodeUuid, name: &str, value: Value) {
    edit(
        engine,
        json!({"kind":"setMemberOption","preset":preset,"member":member,
        "option":{"kind":"provider","name":name},"value":value}),
    );
}

pub(crate) fn capture_color(
    engine: &mut AppEngine,
    reference: crate::media::protocol::ChannelReference,
    color: [f32; 4],
) -> NodeUuid {
    super::apply(
        engine,
        super::MediaEdit::ConfigureChannel {
            reference,
            source: super::ChannelSource::SolidColor { rgba: color },
        },
    );
    let parameter = color_parameter(engine, reference);
    let parameter = engine.nodes.get(parameter).unwrap().node_data().meta.uuid;
    let (preset, _) = new(engine, parameter);
    let captured = edit(
        engine,
        json!({"kind":"capture","preset":preset,"mode":{"kind":"includeAll"}}),
    );
    assert_eq!(captured["written"], 1);
    preset
}

pub(crate) fn color_parameter(
    engine: &AppEngine,
    reference: crate::media::protocol::ChannelReference,
) -> golden_core::node::NodeId {
    let channel = engine.node_id_by_uuid(reference.channel.0).unwrap();
    let folder = super::super::source_parameters::parameters(engine, channel).unwrap();
    super::super::source_parameters::children(engine, folder)
        .find(|node| node.node_data().meta.decl_id.0 == "parameters/rgba")
        .unwrap()
        .id()
}

#[test]
fn media_preset_filters_apply_at_group_level_and_survive_reopening() {
    use super::{create, fixture};
    use crate::{
        app::AppNode,
        media::{particle, protocol::MediaKind},
    };
    use golden_core::{
        app::{from_sparse_project_json, prepare_engine_for_runtime, to_sparse_project_json_pretty},
        node::NodeId,
        parameter::{ParamValue, ParameterEventBehaviour},
        presets::PresetTarget,
    };

    let mut engine = fixture();
    let solid = create(&mut engine, MediaKind::SolidColor);
    let particles = create(&mut engine, MediaKind::ParticleSystem);
    let child = |engine: &AppEngine, parent, name| {
        engine
            .process_tree_snapshot()
            .find_child_by_decl_id(parent, name)
            .unwrap()
    };
    let uuid = |engine: &AppEngine, id| engine.nodes.get(id).unwrap().node_data().meta.uuid;
    let create_item = |engine: &mut AppEngine, parent, node_type: &str| {
        let ack = apply_project_intent(
            engine,
            UiEditIntent::CreateUserItem {
                parent,
                node_type: node_type.into(),
                label: None,
                initial_params: vec![],
            },
        );
        assert!(ack.success, "{ack:?}");
        ack.created_node.unwrap().node_id
    };
    let set = |engine: &mut AppEngine, node: NodeId, value| {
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
    let scene = child(
        &engine,
        engine.node_id_by_uuid(particles.media.0).unwrap(),
        "particle_scene",
    );
    let emitter = child(&engine, scene, "emitter");
    let folder = create_item(&mut engine, scene, particle::FOLDER);
    let other = create_item(&mut engine, folder, particle::EMITTER);
    let emission = child(&engine, other, "emission");
    let group = child(&engine, emission, "group");
    set(&mut engine, group, ParamValue::Enum("Group 2".into()));

    let force = create_item(&mut engine, scene, particle::DIRECTIONAL);
    let physics = child(&engine, force, "physics");
    let target = child(&engine, physics, "target");
    set(&mut engine, target, ParamValue::Enum("Group 1".into()));
    let global_force = create_item(&mut engine, scene, particle::DIRECTIONAL);
    let camera = child(&engine, scene, "camera");
    let color = color_parameter(&engine, solid);
    let fx = child(&engine, engine.node_id_by_uuid(solid.media.0).unwrap(), "fx");
    let effect = create_item(&mut engine, fx, "mapgyver.media.fx.color_key");
    let tolerance = engine.process_tree_snapshot().find_child(effect, "tolerance").unwrap();
    let targets = [
        child(&engine, child(&engine, emitter, "emission"), "rate"),
        child(&engine, emission, "rate"),
        child(&engine, physics, "strength"),
        child(&engine, child(&engine, global_force, "physics"), "strength"),
        child(&engine, child(&engine, camera, "positioning"), "pan"),
        color,
        tolerance,
    ]
    .map(|id| uuid(&engine, id));

    let (preset, member) = new(&mut engine, particles.media.0);
    let group = engine
        .resolve_preset(engine.node_id_by_uuid(preset).unwrap())
        .unwrap()
        .group;
    let add = edit(
        &mut engine,
        json!({"kind":"addMember","source":solid.media.0,
        "destination":{"kind":"existingGroup","group":group}}),
    );
    let solid_member = add["membership"]["member"].as_str().unwrap();
    let capture = json!({"kind":"capture","preset":preset,"mode":{"kind":"includeAll"}});
    edit(&mut engine, capture.clone());
    let filter = |member, name: &str, value: Value| {
        json!({"kind":"setMemberOption","preset":null,"member":member,
            "option":{"kind":"provider","name":name},"value":value})
    };
    let group_filter = filter(
        member.0.to_string(),
        "capture_particle_group",
        json!({"Enum":"Group 1"}),
    );
    edit(&mut engine, group_filter.clone());
    edit(
        &mut engine,
        filter(solid_member.into(), "capture_channels", json!({"Bool":false})),
    );

    let mut override_filter = group_filter;
    override_filter["preset"] = json!(preset);
    let ack = apply_project_intent(
        &mut engine,
        UiEditIntent::InvokeAppOperation {
            namespace: "golden.presets".into(),
            operation: "edit".into(),
            payload: override_filter,
        },
    );
    assert!(!ack.success, "capture filters are shared by the group");

    let mut engine = from_sparse_project_json::<AppNode>(&to_sparse_project_json_pretty(&engine).unwrap()).unwrap();
    prepare_engine_for_runtime(&mut engine).unwrap();
    let preset_id = engine.node_id_by_uuid(preset).unwrap();
    let addressed = |engine: &AppEngine| {
        let resolved = engine.resolve_preset(preset_id).unwrap();
        targets.map(|node| resolved.get(&PresetTarget { node, aspect: None }).is_some())
    };
    assert_eq!(addressed(&engine), [true, false, true, false, false, false, true]);

    // Saving with the filters enabled refreshes only included settings.
    let changed = targets.map(|target| engine.node_id_by_uuid(target).unwrap());
    set(&mut engine, changed[0], ParamValue::Float(120.0));
    assert_eq!(edit(&mut engine, capture)["written"], 1);
    set(&mut engine, changed[0], ParamValue::Float(80.0));
    set(&mut engine, changed[1], ParamValue::Float(100.0));
    set(&mut engine, changed[5], ParamValue::Color(0.0, 0.0, 0.0, 1.0));
    set(&mut engine, changed[6], ParamValue::Float(0.25));
    edit(
        &mut engine,
        json!({"kind":"recall","preset":preset,"mode":"immediate","scope":{"kind":"all"}}),
    );
    let value = |id| engine.nodes.get(id).unwrap().engine_param_snapshot().unwrap().value;
    assert_eq!(value(changed[0]), ParamValue::Float(120.0));
    assert_eq!(value(changed[1]), ParamValue::Float(100.0));
    assert_eq!(value(changed[5]), ParamValue::Color(0.0, 0.0, 0.0, 1.0));
    assert_eq!(value(changed[6]), ParamValue::Float(0.16));
    edit(
        &mut engine,
        filter(member.0.to_string(), "capture_forces", json!({"Bool":false})),
    );
    edit(
        &mut engine,
        filter(solid_member.into(), "capture_fx", json!({"Bool":false})),
    );
    assert_eq!(addressed(&engine), [true, false, false, false, false, false, false]);
}

#[test]
fn node_members_restore_media_channels_particle_settings_and_other_authored_controls() {
    use super::{create, fixture};
    use crate::app::AppNode;
    use crate::media::protocol::MediaKind;
    use golden_core::{
        app::{from_sparse_project_json, prepare_engine_for_runtime, to_sparse_project_json_pretty},
        node::{NodeId, NodeMetaPatch},
        parameter::{ParamValue, ParameterEventBehaviour},
    };

    let mut engine = fixture();
    let solid = create(&mut engine, MediaKind::SolidColor);
    let particles = create(&mut engine, MediaKind::ParticleSystem);
    let particle_id = engine.node_id_by_uuid(particles.media.0).unwrap();
    let scene = engine
        .process_tree_snapshot()
        .find_child_by_decl_id(particle_id, "particle_scene")
        .unwrap();
    let emitter = engine
        .process_tree_snapshot()
        .find_child_by_decl_id(scene, "emitter")
        .unwrap();
    let emission = engine
        .process_tree_snapshot()
        .find_child_by_decl_id(emitter, "emission")
        .unwrap();
    let rate = engine
        .process_tree_snapshot()
        .find_child_by_decl_id(emission, "rate")
        .unwrap();
    let quality = engine
        .nodes
        .iter()
        .find(|(_, node)| node.get_type() == "mapgyver.project.render_quality")
        .unwrap()
        .0;
    let precision = engine
        .process_tree_snapshot()
        .find_child_by_decl_id(quality, "color_precision")
        .unwrap();
    let color = color_parameter(&engine, solid);
    let uuid = |engine: &AppEngine, id| engine.nodes.get(id).unwrap().node_data().meta.uuid;
    let (color_uuid, rate_uuid, precision_uuid, emitter_uuid) = (
        uuid(&engine, color),
        uuid(&engine, rate),
        uuid(&engine, precision),
        uuid(&engine, emitter),
    );
    let set = |engine: &mut AppEngine, node: NodeUuid, value| {
        let ack = apply_project_intent(
            engine,
            UiEditIntent::SetParam {
                node: engine.node_id_by_uuid(node).unwrap(),
                value,
                behaviour: ParameterEventBehaviour::Append,
            },
        );
        assert!(ack.success, "{ack:?}");
    };
    let set_emitter = |engine: &mut AppEngine, enabled| {
        let node: NodeId = engine.node_id_by_uuid(emitter_uuid).unwrap();
        let ack = apply_project_intent(
            engine,
            UiEditIntent::PatchMeta {
                node,
                patch: NodeMetaPatch {
                    enabled: Some(enabled),
                    ..Default::default()
                }
                .into(),
            },
        );
        assert!(ack.success, "{ack:?}");
    };
    let saved = [
        (color_uuid, ParamValue::Color(0.25, 0.5, 0.75, 1.0)),
        (rate_uuid, ParamValue::Float(415.0)),
        (precision_uuid, ParamValue::Enum("Economy (8-bit)".into())),
    ];
    for (node, value) in &saved {
        set(&mut engine, *node, value.clone());
    }
    set_emitter(&mut engine, false);

    let (preset, _) = new(&mut engine, solid.media.0);
    for source in [particles.media.0, emitter_uuid, uuid(&engine, quality)] {
        let result = edit(
            &mut engine,
            json!({"kind":"saveSource","preset":preset,"source":source,"add_to_group":true}),
        );
        assert!(result["written"].as_u64().unwrap() > 0);
    }
    edit(
        &mut engine,
        json!({"kind":"capture","preset":preset,"mode":{"kind":"includeAll"}}),
    );

    let document = to_sparse_project_json_pretty(&engine).unwrap();
    let mut engine = from_sparse_project_json::<AppNode>(&document).unwrap();
    prepare_engine_for_runtime(&mut engine).unwrap();
    set_emitter(&mut engine, true);
    let altered = [
        (color_uuid, ParamValue::Color(1.0, 0.0, 0.0, 1.0)),
        (rate_uuid, ParamValue::Float(80.0)),
        (precision_uuid, ParamValue::Enum("High (16-bit float)".into())),
    ];
    for (node, value) in &altered {
        set(&mut engine, *node, value.clone());
    }
    edit(
        &mut engine,
        json!({"kind":"recall","preset":preset,"mode":"immediate","scope":{"kind":"all"}}),
    );
    let assert_values = |engine: &AppEngine, expected: &[(NodeUuid, ParamValue)], emitter_enabled| {
        for (uuid, expected) in expected {
            let node = engine
                .node_id_by_uuid(*uuid)
                .and_then(|id| engine.nodes.get(id))
                .unwrap();
            assert_eq!(node.engine_param_snapshot().unwrap().value, *expected);
        }
        let emitter = engine
            .node_id_by_uuid(emitter_uuid)
            .and_then(|id| engine.nodes.get(id))
            .unwrap();
        assert_eq!(emitter.node_data().meta.enabled, emitter_enabled);
    };
    assert_values(&engine, &saved, false);
    assert!(engine.undo().unwrap());
    assert_values(&engine, &altered, true);
    assert!(engine.redo().unwrap());
    assert_values(&engine, &saved, false);
}
