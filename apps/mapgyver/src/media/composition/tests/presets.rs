use super::*;
use golden_core::{
    application::apply_project_intent,
    node::{Node, NodeUuid},
    ui_sync::{NodeMetaPatch, UiEditIntent},
};
use serde_json::{Value, json};

fn preset_operation(engine: &mut AppEngine, operation: &str, payload: Value) -> Value {
    let ack = apply_project_intent(
        engine,
        UiEditIntent::InvokeAppOperation {
            namespace: "golden.presets".into(),
            operation: operation.into(),
            payload,
        },
    );
    assert!(ack.success, "{ack:?}");
    ack.result.unwrap().value
}

#[test]
fn placement_presets_capture_selectively_and_recall_through_golden() {
    let mut engine = fixture();
    let source = create(&mut engine, MediaKind::SolidColor);
    let composition = create(&mut engine, MediaKind::Composition);
    let reference = add(&mut engine, composition, vec![source])[0];
    let instance = engine.node_id_by_uuid(reference.instance.0).unwrap();
    let placement = super::super::children::placement(&engine, instance)
        .unwrap()
        .node_data()
        .meta
        .uuid;
    let initial = inspect(&mut engine, composition).instances.remove(0).definition;
    let added = preset_operation(
        &mut engine,
        "edit",
        json!({
            "kind":"addMember","source":placement,"destination":{"kind":"newGroup","label":"Layout"}
        }),
    );
    let group: NodeUuid = serde_json::from_value(added["membership"]["group"].clone()).unwrap();
    let member = &added["membership"]["member"];
    let group = engine.node_id_by_uuid(group).unwrap();
    let folder = engine
        .nodes
        .iter()
        .find_map(|(id, node)| {
            (node.node_data().parent == Some(group) && node.node_data().meta.decl_id.0 == "presets").then_some(id)
        })
        .unwrap();
    let created = apply_project_intent(
        &mut engine,
        UiEditIntent::CreateUserItem {
            parent: folder,
            node_type: "preset".into(),
            label: Some("Opening layout".into()),
            initial_params: vec![],
        },
    );
    assert!(created.success, "{created:?}");
    let preset = created.created_node.unwrap().uuid;
    preset_operation(
        &mut engine,
        "edit",
        json!({
            "kind":"setMemberOption","preset":preset,"member":member,
            "option":{"kind":"provider","name":"appearance"},"value":{"Bool":false}
        }),
    );
    let capture = preset_operation(
        &mut engine,
        "edit",
        json!({
            "kind":"capture","preset":preset,"mode":{"kind":"includeAll"}
        }),
    );
    assert_eq!(capture["written"], 5);
    let placement_id = engine.node_id_by_uuid(placement).unwrap();
    let disabled = apply_project_intent(
        &mut engine,
        UiEditIntent::PatchMeta {
            node: placement_id,
            patch: NodeMetaPatch {
                enabled: Some(false),
                ..Default::default()
            }
            .into(),
        },
    );
    assert!(disabled.success, "{disabled:?}");
    let mut changed = initial.clone();
    changed.transform.position = [31.0, 62.0];
    changed.transform.rotation_degrees = 25.0;
    changed.opacity = 0.4;
    edit(
        &mut engine,
        composition,
        CompositionEdit::ConfigureInstance {
            instance: reference.instance,
            definition: changed.clone(),
        },
    );
    let history = engine.undo_len();
    let recall = preset_operation(
        &mut engine,
        "edit",
        json!({
            "kind":"recall","preset":preset,"mode":"immediate","scope":{"kind":"all"}
        }),
    );
    assert_eq!(recall["parameters"], 4);
    assert_eq!(engine.undo_len(), history + 1);
    let restored = inspect(&mut engine, composition).instances.remove(0).definition;
    assert_eq!(restored.transform, initial.transform);
    assert_eq!(restored.opacity, changed.opacity);
    assert_eq!(restored.source, initial.source);
    assert!(engine.nodes.get(placement_id).unwrap().node_data().meta.enabled);
    assert!(engine.undo().unwrap());
    assert!(!engine.nodes.get(placement_id).unwrap().node_data().meta.enabled);
    assert_eq!(
        inspect(&mut engine, composition).instances.remove(0).definition,
        changed
    );
}
