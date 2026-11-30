use super::*;
use crate::applications::{
    control_node,
    oscquery::{Advertisement, Connection, Unresolved},
};
use golden_core::{
    node::NodeId,
    parameter::{ParamValue, ParameterEventBehaviour},
    transport::oscquery::Service,
};
use serde_json::{Value, json};
use std::net::SocketAddr;

#[test]
fn connection_edit_roundtrips_without_changing_the_process_definition() {
    let mut engine = fixture();
    let application = create(&mut engine);
    let control = control_node(&engine, application).unwrap();
    assert_eq!(control.oscquery_connection().unwrap(), None);
    let old_project = to_sparse_project_json_pretty(&engine).unwrap();
    assert!(!old_project.contains("parameters/oscquery/oscquery_mode"));
    let mut engine = from_sparse_project_json::<AppNode>(&old_project).unwrap();
    app_edit(
        &mut engine,
        ApplicationEdit::SetFile {
            application,
            executable: Some(r"C:\Show\Fixture Player.exe".into()),
        },
    );
    let control = control_node(&engine, application).unwrap();
    let launch = control.snapshot(&engine).unwrap().definition;
    assert_eq!(
        control.oscquery_connection().unwrap(),
        Some(Connection::Auto("Fixture Player".into()))
    );
    let parameters = declared_child(&engine, control.id(), "parameters");
    let folder = declared_child(&engine, parameters, "parameters/oscquery");
    let mode = declared_child(&engine, folder, "parameters/oscquery/oscquery_mode");
    let port = declared_child(&engine, folder, "parameters/oscquery/oscquery_port");
    for (node, value) in [
        (port, ParamValue::Int(43001)),
        (mode, ParamValue::Enum("LocalPort".into())),
    ] {
        let result = apply_project_intent(
            &mut engine,
            UiEditIntent::SetParam {
                node,
                value,
                behaviour: ParameterEventBehaviour::Append,
            },
        );
        assert!(result.success, "{result:?}");
    }
    let saved = to_sparse_project_json_pretty(&engine).unwrap();
    let loaded = from_sparse_project_json::<AppNode>(&saved).unwrap();
    let control = control_node(&loaded, application).unwrap();
    assert_eq!(control.snapshot(&loaded).unwrap().definition, launch);
    assert_eq!(
        control.oscquery_connection().unwrap().unwrap().addresses(&[]).unwrap(),
        ["127.0.0.1:43001".parse::<SocketAddr>().unwrap()]
    );
    assert!(engine.undo().unwrap());
    assert!(matches!(
        control_node(&engine, application)
            .unwrap()
            .oscquery_connection()
            .unwrap(),
        Some(Connection::Auto(_))
    ));
    assert!(engine.redo().unwrap());
    assert_eq!(to_sparse_project_json_pretty(&engine).unwrap(), saved);
}

#[test]
fn auto_prefers_a_unique_local_name_and_manual_selection_uses_identity() {
    let local = service("Fixture 1", "192.168.1.10:43000", true);
    let remote = service("Fixture 2", "192.168.1.20:43000", false);
    let second_local = service("Fixture 3", "192.168.1.10:43001", true);
    let discovery = [
        Advertisement {
            service: &remote,
            name: Some("éditeur"),
        },
        Advertisement {
            service: &local,
            name: Some("ÉDITEUR"),
        },
        Advertisement {
            service: &second_local,
            name: Some("Éditeur"),
        },
    ];
    let auto = Connection::Auto("Éditeur".into());
    assert_eq!(auto.addresses(&discovery[..1]), Ok(remote.addresses.clone()));
    assert_eq!(auto.addresses(&discovery[..2]), Ok(local.addresses.clone()));
    assert_eq!(auto.addresses(&discovery), Err(Unresolved::Ambiguous));
    assert_eq!(auto.addresses(&[]), Err(Unresolved::Waiting));
    let manual = Connection::Service(second_local.id.clone());
    assert_eq!(manual.addresses(&discovery), Ok(second_local.addresses.clone()));
    assert_eq!(manual.addresses(&discovery[..2]), Err(Unresolved::Waiting));
}

#[test]
fn column_actions_preserve_order_history_and_stale_ancestor_references() {
    let mut engine = fixture();
    let (media, columns) = matrix(&mut engine);
    let owner = columns[0];
    let group = match edit(
        &mut engine,
        MediaEdit::Matrix {
            media,
            edit: MatrixEdit::AddColumnGroup {
                parent: None,
                label: Some("Group".into()),
            },
        },
    ) {
        MediaEditResult::MatrixColumnGroupCreated { group } => group,
        other => panic!("{other:?}"),
    };
    let move_to = |engine: &mut AppEngine, parent| {
        edit(
            engine,
            MediaEdit::Matrix {
                media,
                edit: MatrixEdit::MoveColumnItem {
                    item: ColumnItemId::Column { id: owner },
                    parent,
                    after: None,
                },
            },
        )
    };
    move_to(&mut engine, Some(group));
    let add = |definition| json!({"owner": owner, "edit": {"kind": "Add", "definition": definition}});
    let action = |target: Value, path: &str| {
        json!({
            "target": target, "path": path, "type_tag": "f",
            "operation": {"kind": "Animate", "values": [0.75], "duration_ms": 500, "easing": "EaseInOut"}
        })
    };
    for definition in [
        action(json!({"kind": "Group", "group": group}), "/Outer/Gain"),
        action(json!({"kind": "Own"}), "/Local/Level"),
    ] {
        osc_operation(&mut engine, "edit-actions", add(definition));
    }
    let read = |engine: &mut AppEngine| osc_operation(engine, "actions", json!({"owner": owner}));
    let actions = read(&mut engine);
    let first = actions["actions"][0]["id"].clone();
    let second = actions["actions"][1]["id"].clone();
    assert_eq!(actions["actions"][0]["definition"]["path"], "/Outer/Gain");
    assert_eq!(actions["actions"][0]["target_valid"], true);
    assert_eq!(actions["actions"][1]["definition"]["path"], "/Local/Level");
    osc_operation(
        &mut engine,
        "edit-actions",
        json!({
            "owner": owner, "edit": {"kind": "Move", "action": second, "after": null}
        }),
    );
    assert_eq!(read(&mut engine)["actions"][0]["id"], second);
    assert!(engine.undo().unwrap());
    assert_eq!(read(&mut engine)["actions"][0]["id"], first);
    assert!(engine.redo().unwrap());
    assert_eq!(read(&mut engine)["actions"][0]["id"], second);

    let MediaEditResult::MatrixCreated { columns: copies, .. } = edit(
        &mut engine,
        MediaEdit::Matrix {
            media,
            edit: MatrixEdit::DuplicateColumn { column: owner },
        },
    ) else {
        panic!("Column duplication returned an unexpected result")
    };
    let copied = osc_operation(&mut engine, "actions", json!({"owner": copies[0]}));
    let original = read(&mut engine);
    for (copy, original) in copied["actions"]
        .as_array()
        .unwrap()
        .iter()
        .zip(original["actions"].as_array().unwrap())
    {
        assert_ne!(copy["id"], original["id"]);
        assert_eq!(copy["definition"], original["definition"]);
        assert_eq!(copy["target_valid"], true);
    }

    move_to(&mut engine, None);
    assert_eq!(read(&mut engine)["actions"][1]["target_valid"], false);
    let saved = to_sparse_project_json_pretty(&engine).unwrap();
    let mut loaded = from_sparse_project_json::<AppNode>(&saved).unwrap();
    assert_eq!(read(&mut loaded), read(&mut engine));
}

fn osc_operation(engine: &mut AppEngine, operation: &str, payload: Value) -> Value {
    let ack = apply_project_intent(
        engine,
        UiEditIntent::InvokeAppOperation {
            namespace: crate::applications::oscquery::NAMESPACE.into(),
            operation: operation.into(),
            payload,
        },
    );
    assert!(ack.success, "{ack:?}");
    ack.result.unwrap().value
}

#[test]
fn hosted_column_method_commits_the_same_osc_action_as_headless_playback() {
    use golden_core::{
        application::service_script_app_operations,
        script::{ScriptNode, ScriptNodeConfig, ScriptSource},
    };
    let mut engine = fixture();
    let (media, columns) = matrix(&mut engine);
    let column = columns[0];
    let application = ApplicationId(column.0);
    app_edit(
        &mut engine,
        ApplicationEdit::SetFile {
            application,
            executable: Some("HostedOscFixture.exe".into()),
        },
    );
    osc_operation(
        &mut engine,
        "edit-actions",
        json!({"owner": column, "edit": {"kind": "Add", "definition": {
            "target": {"kind": "Own"}, "path": "/fire", "type_tag": "I", "operation": {"kind": "Trigger"},
        }}}),
    );
    let manager = crate::media::authoring::manager(&engine).unwrap();
    let Some(AppNode::MediaManager(manager_node)) = engine.nodes.get(manager) else {
        panic!("Missing media manager");
    };
    let hub = manager_node.osc_playback.clone();
    assert!(hub.holds(media).is_empty());
    let mut script = ScriptNode::new(
        "Hosted OSCQuery launch",
        ScriptNodeConfig {
            source: ScriptSource::Inline {
                text: format!(
                    "function init() {{local.launchMatrixColumn('osc-cut','{}','{}','Cut');}}",
                    media.0.0, column.0.0
                ),
            },
        },
    );
    script.budgets.max_wall_time_us_per_load = 1_000_000;
    engine.add_node(script.into(), Some(manager));
    engine.apply_edits().unwrap();
    service_script_app_operations(&mut engine).unwrap();
    service_script_app_operations(&mut engine).unwrap();
    engine.run_tick(std::time::Duration::from_millis(1)).unwrap();
    let capture = crate::applications::logical::capture_logical_applications(&engine).unwrap();
    assert!(capture.demand.iter().any(|demand| demand.application == application));
    assert!(
        hub.holds(media)
            .iter()
            .any(|hold| hold.application == application && hold.reason == DemandReason::Preparation)
    );
}

fn service(label: &str, address: &str, local: bool) -> Service {
    Service {
        id: format!("{label}._oscjson._tcp.local."),
        label: label.into(),
        addresses: vec![address.parse().unwrap()],
        local,
    }
}

fn declared_child(engine: &AppEngine, parent: NodeId, declaration: &str) -> NodeId {
    engine
        .nodes
        .iter()
        .find_map(|(id, node)| {
            let data = node.node_data();
            (data.parent == Some(parent) && data.meta.decl_id.0 == declaration).then_some(id)
        })
        .unwrap()
}
