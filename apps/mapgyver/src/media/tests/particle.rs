use super::*;
use crate::app::AppNode;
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
