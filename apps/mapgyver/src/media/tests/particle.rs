use super::*;
use crate::app::AppNode;
use crate::media::particle::{DIRECTIONAL, EMITTER, VORTEX};
use golden_core::{
    app::{from_sparse_project_json, to_sparse_project_json_pretty},
    node::{Node, NodeId},
    parameter::{ParamValue, ParameterEventBehaviour},
};

fn child(engine: &AppEngine, parent: NodeId, declaration: &str) -> NodeId {
    let mut next = engine.nodes.get(parent).unwrap().node_data().first_child;
    while let Some(id) = next {
        let node = engine.nodes.get(id).unwrap().node_data();
        if node.meta.decl_id.0 == declaration {
            return id;
        }
        next = node.next_sibling;
    }
    panic!("missing {declaration}");
}

#[test]
fn particle_system_owns_typed_defaults_and_reloads_an_edited_emitter() {
    let mut engine = fixture();
    let reference = create(&mut engine, MediaKind::ParticleSystem);
    let media = engine.node_id_by_uuid(reference.media.0).unwrap();
    assert_eq!(
        crate::media::channel(&engine, reference).unwrap().definition.source,
        ChannelSource::ParticleSystem
    );
    let scene = child(&engine, media, "particle_scene");
    let emitter = child(&engine, scene, "emitter");
    let camera = child(&engine, scene, "camera");
    assert!(matches!(engine.nodes.get(scene), Some(AppNode::ParticleScene(_))));
    assert!(matches!(engine.nodes.get(emitter), Some(AppNode::ParticleEmitter(_))));
    assert!(matches!(engine.nodes.get(camera), Some(AppNode::ParticleCamera(_))));
    let rate = child(&engine, emitter, "rate");
    let value = |engine: &AppEngine, id| engine.nodes.get(id).unwrap().engine_param_snapshot().unwrap().value;
    assert_eq!(value(&engine, rate), ParamValue::Float(240.0));
    let ack = apply_project_intent(
        &mut engine,
        UiEditIntent::SetParam {
            node: rate,
            value: ParamValue::Float(123.0),
            behaviour: ParameterEventBehaviour::Append,
        },
    );
    assert!(ack.success, "{ack:?}");
    assert!(engine.undo().unwrap());
    assert_eq!(value(&engine, rate), ParamValue::Float(240.0));
    assert!(engine.redo().unwrap());
    let saved = to_sparse_project_json_pretty(&engine).unwrap();
    let mut loaded = from_sparse_project_json::<AppNode>(&saved).unwrap();
    loaded.apply_edits().unwrap();
    crate::media::validate_project(&loaded).unwrap();
    let media = loaded.node_id_by_uuid(reference.media.0).unwrap();
    let scene = child(&loaded, media, "particle_scene");
    let emitter = child(&loaded, scene, "emitter");
    assert_eq!(
        value(&loaded, child(&loaded, emitter, "rate")),
        ParamValue::Float(123.0)
    );
}

#[test]
fn particle_transport_parameters_enforce_capacity_and_keep_an_independent_pause() {
    let mut engine = fixture();
    let reference = create(&mut engine, MediaKind::ParticleSystem);
    let other = create(&mut engine, MediaKind::ParticleSystem);
    let scene = |engine: &AppEngine, reference: ChannelReference| {
        child(
            engine,
            engine.node_id_by_uuid(reference.media.0).unwrap(),
            "particle_scene",
        )
    };
    let first = scene(&engine, reference);
    let second = scene(&engine, other);
    let pause = child(&engine, first, "paused");
    let other_pause = child(&engine, second, "paused");
    let capacity = child(&engine, first, "capacity");
    let reset = child(&engine, first, "reset");
    let write = |engine: &mut AppEngine, node, value| {
        apply_project_intent(
            engine,
            UiEditIntent::SetParam {
                node,
                value,
                behaviour: ParameterEventBehaviour::Append,
            },
        )
    };
    let read = |engine: &AppEngine, id| engine.nodes.get(id).unwrap().engine_param_snapshot().unwrap().value;
    assert_eq!(read(&engine, capacity), ParamValue::Int(768));
    // The standard UI write adapts to range metadata. Even if that metadata is relaxed,
    // the owner must still enforce the physical pool limit.
    assert!(write(&mut engine, capacity, ParamValue::Int(65_537)).success);
    assert_eq!(read(&engine, capacity), ParamValue::Int(65_536));
    assert!(
        apply_project_intent(
            &mut engine,
            UiEditIntent::SetParamConstraints {
                node: capacity,
                constraints: Default::default(),
            }
        )
        .success
    );
    assert!(!write(&mut engine, capacity, ParamValue::Int(65_537)).success);
    assert_eq!(read(&engine, capacity), ParamValue::Int(65_536));
    assert!(write(&mut engine, capacity, ParamValue::Int(1)).success);
    assert!(write(&mut engine, capacity, ParamValue::Int(65_536)).success);
    assert!(write(&mut engine, pause, ParamValue::Bool(true)).success);
    assert!(write(&mut engine, reset, ParamValue::Trigger()).success);
    assert_eq!(read(&engine, pause), ParamValue::Bool(true));
    assert_eq!(read(&engine, other_pause), ParamValue::Bool(false));
    let saved = to_sparse_project_json_pretty(&engine).unwrap();
    let mut loaded = from_sparse_project_json::<AppNode>(&saved).unwrap();
    loaded.apply_edits().unwrap();
    crate::media::validate_project(&loaded).unwrap();
    assert_eq!(
        read(&loaded, child(&loaded, scene(&loaded, reference), "paused")),
        ParamValue::Bool(true)
    );
}

#[test]
fn particle_scene_admits_named_emitters_and_forces_with_bounded_group_membership() {
    let mut engine = fixture();
    let reference = create(&mut engine, MediaKind::ParticleSystem);
    let media = engine.node_id_by_uuid(reference.media.0).unwrap();
    let scene = child(&engine, media, "particle_scene");
    let add = |engine: &mut AppEngine, parent, kind: &str, label| {
        apply_project_intent(
            engine,
            UiEditIntent::CreateUserItem {
                parent,
                node_type: kind.into(),
                label,
                initial_params: vec![],
            },
        )
    };
    assert!(!add(&mut engine, media, EMITTER, None).success);
    let first = add(&mut engine, scene, EMITTER, Some("Green stream".into()));
    assert!(first.success, "{first:?}");
    let green = first.created_node.unwrap();
    let group = child(&engine, green.node_id, "group");
    let edit = apply_project_intent(
        &mut engine,
        UiEditIntent::SetParam {
            node: group,
            value: ParamValue::Enum("Group 2".into()),
            behaviour: ParameterEventBehaviour::Append,
        },
    );
    assert!(edit.success, "{edit:?}");
    for _ in 0..6 {
        assert!(add(&mut engine, scene, EMITTER, None).success);
    }
    assert!(!add(&mut engine, scene, EMITTER, None).success);
    for _ in 0..4 {
        assert!(add(&mut engine, scene, DIRECTIONAL, None).success);
        assert!(add(&mut engine, scene, VORTEX, None).success);
    }
    assert!(!add(&mut engine, scene, DIRECTIONAL, None).success);
    assert!(!add(&mut engine, scene, VORTEX, None).success);
    let saved = to_sparse_project_json_pretty(&engine).unwrap();
    let mut loaded = from_sparse_project_json::<AppNode>(&saved).unwrap();
    loaded.apply_edits().unwrap();
    crate::media::validate_project(&loaded).unwrap();
    let group = child(&loaded, loaded.node_id_by_uuid(green.uuid).unwrap(), "group");
    assert_eq!(
        loaded.nodes.get(group).unwrap().engine_param_snapshot().unwrap().value,
        ParamValue::Enum("Group 2".into())
    );
}
