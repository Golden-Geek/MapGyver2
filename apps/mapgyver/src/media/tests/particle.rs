use super::*;
use crate::app::AppNode;
use crate::media::{
    capture_channels,
    particle::{DIRECTIONAL, EMITTER, FOLDER, VORTEX},
};
use golden_core::{
    app::{from_sparse_project_json, to_sparse_project_json_pretty},
    node::{Node, NodeId},
    parameter::{ParamValue, ParameterEventBehaviour},
};

fn child(engine: &AppEngine, parent: NodeId, declaration: &str) -> NodeId {
    let tree = engine.process_tree_snapshot();
    tree.find_child_by_decl_id(parent, declaration)
        .or_else(|| {
            tree.child_ids(parent).into_iter().find_map(|folder| {
                (engine.nodes.get(folder)?.get_type() == "folder")
                    .then(|| tree.find_child_by_decl_id(folder, declaration))
                    .flatten()
            })
        })
        .unwrap_or_else(|| panic!("missing {declaration}"))
}

#[test]
fn particle_values_request_another_sample_and_pool_resize_invalidates_admission() {
    let mut engine = fixture();
    let reference = create(&mut engine, MediaKind::ParticleSystem);
    let media = engine.node_id_by_uuid(reference.media.0).unwrap();
    let scene = child(&engine, media, "particle_scene");
    let camera = child(&engine, scene, "camera");
    let particles = child(&engine, scene, "particles");
    let preview_revision = |engine: &AppEngine| {
        let Some(AppNode::Media(media)) = engine.nodes.get(media) else {
            panic!("expected a Particle System");
        };
        media.preview_revision()
    };
    let set = |engine: &mut AppEngine, owner, field, value| {
        let node = child(engine, owner, field);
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
    let captured = capture_channels(&engine, &[reference], 64).unwrap();
    let revision = preview_revision(&engine);
    set(&mut engine, camera, "position", ParamValue::Vec3(1.0, 2.0, -5.0));
    assert!(captured.is_current());
    assert!(captured.needs_particle_sample());
    assert!(preview_revision(&engine) > revision);

    let recaptured = capture_channels(&engine, &[reference], 64).unwrap();
    assert!(!recaptured.needs_particle_sample());
    set(&mut engine, particles, "capacity", ParamValue::Int(1000));
    assert!(!recaptured.is_current());
}

#[test]
fn particle_folders_roundtrip_typed_fields_and_preserve_ids() {
    let mut engine = fixture();
    let reference = create(&mut engine, MediaKind::ParticleSystem);
    let media = engine.node_id_by_uuid(reference.media.0).unwrap();
    let scene = child(&engine, media, "particle_scene");
    let camera = child(&engine, scene, "camera");
    let emitter = child(&engine, scene, "emitter");
    let read = |engine: &AppEngine, id| engine.nodes.get(id).unwrap().engine_param_snapshot().unwrap().value;
    assert_eq!(
        read(&engine, child(&engine, camera, "position")),
        ParamValue::Vec3(0.0, 0.5, -6.0)
    );
    for (node, field, value) in [
        (camera, "position", ParamValue::Vec3(1.0, 2.0, 9.0)),
        (emitter, "position", ParamValue::Vec3(-3.0, 1.0, -4.0)),
        (camera, "pan", ParamValue::Float(37.0)),
    ] {
        let node = child(&engine, node, field);
        assert!(
            apply_project_intent(
                &mut engine,
                UiEditIntent::SetParam {
                    node,
                    value,
                    behaviour: ParameterEventBehaviour::Append,
                }
            )
            .success
        );
    }
    let positioning = child(&engine, camera, "positioning");
    assert_eq!(engine.nodes.get(positioning).unwrap().get_type(), "folder");
    let pan = child(&engine, camera, "pan");
    let pan = engine.nodes.get(pan).unwrap();
    assert_eq!(pan.node_data().parent, Some(positioning));
    let pan_uuid = pan.node_data().meta.uuid;
    let mut json = to_sparse_project_json_pretty(&engine).unwrap();
    for _ in 0..2 {
        let mut loaded = from_sparse_project_json::<AppNode>(&json).unwrap();
        loaded.apply_edits().unwrap();
        let media = loaded.node_id_by_uuid(reference.media.0).unwrap();
        let scene = child(&loaded, media, "particle_scene");
        let camera = child(&loaded, scene, "camera");
        let emitter = child(&loaded, scene, "emitter");
        assert_eq!(
            read(&loaded, child(&loaded, camera, "position")),
            ParamValue::Vec3(1.0, 2.0, 9.0)
        );
        assert_eq!(
            read(&loaded, child(&loaded, emitter, "position")),
            ParamValue::Vec3(-3.0, 1.0, -4.0)
        );
        let pan = child(&loaded, camera, "pan");
        assert_eq!(read(&loaded, pan), ParamValue::Float(37.0));
        assert_eq!(loaded.nodes.get(pan).unwrap().node_data().meta.uuid, pan_uuid);
        json = to_sparse_project_json_pretty(&loaded).unwrap();
    }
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
    let first = child(&engine, scene(&engine, reference), "particles");
    let second = child(&engine, scene(&engine, other), "particles");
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
    assert!(write(&mut engine, capacity, ParamValue::Int(5_000_001)).success);
    assert_eq!(read(&engine, capacity), ParamValue::Int(5_000_000));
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
    assert!(!write(&mut engine, capacity, ParamValue::Int(5_000_001)).success);
    assert_eq!(read(&engine, capacity), ParamValue::Int(5_000_000));
    assert!(write(&mut engine, capacity, ParamValue::Int(1)).success);
    assert!(write(&mut engine, capacity, ParamValue::Int(5_000_000)).success);
    assert!(write(&mut engine, pause, ParamValue::Bool(true)).success);
    assert!(write(&mut engine, reset, ParamValue::Trigger()).success);
    assert_eq!(read(&engine, pause), ParamValue::Bool(true));
    assert_eq!(read(&engine, other_pause), ParamValue::Bool(false));
    let saved = to_sparse_project_json_pretty(&engine).unwrap();
    let mut loaded = from_sparse_project_json::<AppNode>(&saved).unwrap();
    loaded.apply_edits().unwrap();
    crate::media::validate_project(&loaded).unwrap();
    assert_eq!(
        read(
            &loaded,
            child(
                &loaded,
                child(&loaded, scene(&loaded, reference), "particles"),
                "paused"
            )
        ),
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
    // The ninth force crosses the inline parameter block into the extended GPU data.
    assert!(add(&mut engine, scene, DIRECTIONAL, None).success);
    assert!(add(&mut engine, scene, VORTEX, None).success);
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

#[test]
fn nested_particle_folders_inherit_enablement_without_editing_the_emitter() {
    let mut engine = fixture();
    let reference = create(&mut engine, MediaKind::ParticleSystem);
    let scene = child(
        &engine,
        engine.node_id_by_uuid(reference.media.0).unwrap(),
        "particle_scene",
    );
    let add_folder = |engine: &mut AppEngine, parent| {
        apply_project_intent(
            engine,
            UiEditIntent::CreateUserItem {
                parent,
                node_type: FOLDER.into(),
                label: None,
                initial_params: vec![],
            },
        )
        .created_node
        .unwrap()
        .node_id
    };
    let folder = add_folder(&mut engine, scene);
    let nested = add_folder(&mut engine, folder);
    let emitter = child(&engine, scene, "emitter");
    assert!(
        apply_project_intent(
            &mut engine,
            UiEditIntent::MoveNode {
                node: emitter,
                new_parent: nested,
                new_prev_sibling: None
            },
        )
        .success
    );
    assert!(
        apply_project_intent(
            &mut engine,
            UiEditIntent::PatchMeta {
                node: folder,
                patch: golden_core::ui_sync::NodeMetaPatch {
                    enabled: Some(false),
                    ..Default::default()
                },
            },
        )
        .success
    );
    let data = engine.nodes.get(emitter).unwrap().node_data();
    assert!(data.meta.enabled);
    assert!(!data.effective_enabled);
    assert!(engine.undo().unwrap());
    assert!(engine.nodes.get(emitter).unwrap().node_data().effective_enabled);
}

#[test]
fn glsl_behavior_inputs_reload_with_stable_identity_and_independent_values() {
    let mut engine = fixture();
    let media = create(&mut engine, MediaKind::ParticleSystem).media;
    let scene = child(&engine, engine.node_id_by_uuid(media.0).unwrap(), "particle_scene");
    let definition = apply_project_intent(
        &mut engine,
        UiEditIntent::CreateUserItem {
            parent: scene,
            node_type: crate::media::particle::behavior::DEFINITION.into(),
            label: Some("Attractor".into()),
            initial_params: vec![],
        },
    )
    .created_node
    .unwrap();
    let apply = |engine: &mut AppEngine, edit: MediaEdit| {
        let ack = apply_project_intent(
            engine,
            UiEditIntent::InvokeAppOperation {
                namespace: MEDIA_NAMESPACE.into(),
                operation: MEDIA_OPERATION.into(),
                payload: serde_json::to_value(edit).unwrap(),
            },
        );
        assert!(ack.success, "{ack:?}");
        serde_json::from_value::<MediaEditResult>(ack.result.unwrap().value).unwrap()
    };
    let instantiate = |engine: &mut AppEngine| {
        let MediaEditResult::ParticleBehaviorInstantiated { instance } = apply(
            engine,
            MediaEdit::InstantiateParticleBehavior {
                definition: definition.uuid,
            },
        ) else {
            panic!()
        };
        instance
    };
    let first = instantiate(&mut engine);
    apply(
        &mut engine,
        MediaEdit::DeclareParticleBehaviorInput {
            definition: definition.uuid,
            symbol: "center".into(),
            input_type: ParticleInputType::Vec3,
            role: ParticleInputRole::Center,
        },
    );
    let second = instantiate(&mut engine);
    let center = |engine: &AppEngine, instance| child(engine, engine.node_id_by_uuid(instance).unwrap(), "glsl/center");
    let first_input = center(&engine, first);
    let stable = engine.nodes.get(first_input).unwrap().node_data().meta.uuid;
    assert!(
        apply_project_intent(
            &mut engine,
            UiEditIntent::SetParam {
                node: first_input,
                value: ParamValue::Vec3(1., 2., 3.),
                behaviour: ParameterEventBehaviour::Append
            }
        )
        .success
    );
    let source = child(&engine, definition.node_id, "source");
    assert!(
        apply_project_intent(
            &mut engine,
            UiEditIntent::SetParam {
                node: source,
                value: ParamValue::Str("// authored draft".into()),
                behaviour: ParameterEventBehaviour::Append
            }
        )
        .success
    );
    let mut loaded = from_sparse_project_json::<AppNode>(&to_sparse_project_json_pretty(&engine).unwrap()).unwrap();
    loaded.apply_edits().unwrap();
    crate::media::validate_project(&loaded).unwrap();
    let loaded_first = loaded.nodes.get(center(&loaded, first)).unwrap();
    assert_eq!(loaded_first.node_data().meta.uuid, stable);
    assert!(
        loaded_first
            .node_data()
            .meta
            .tags
            .iter()
            .any(|tag| tag == "mapgyver.spatial.translation")
    );
    assert_eq!(
        loaded_first.engine_param_snapshot().unwrap().value,
        ParamValue::Vec3(1., 2., 3.)
    );
    assert_eq!(
        loaded
            .nodes
            .get(center(&loaded, second))
            .unwrap()
            .engine_param_snapshot()
            .unwrap()
            .value,
        ParamValue::Vec3(0., 0., 0.)
    );
}
