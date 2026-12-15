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
