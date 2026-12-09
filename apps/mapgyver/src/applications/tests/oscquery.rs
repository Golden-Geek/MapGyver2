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
    let server = declared_child(&engine, folder, "parameters/oscquery/oscquery_server");
    let connected = declared_child(&engine, folder, "parameters/oscquery/oscquery_connected");
    let enabled = |engine: &AppEngine, node| engine.nodes.get(node).unwrap().node_data().meta.enabled;
    assert!(!enabled(&engine, port));
    assert!(!enabled(&engine, server));
    let feedback = engine.nodes.get(connected).unwrap().engine_param_snapshot().unwrap();
    assert!(feedback.read_only);
    assert_eq!(feedback.value, ParamValue::Bool(false));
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
    assert!(enabled(&engine, port));
    assert!(!enabled(&engine, server));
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
    assert!(!enabled(&engine, port));
    assert!(!enabled(&engine, server));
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

    let remote = remote_parameter(&mut engine, ApplicationId(group.0), "/Outer/Gain");
    let local = remote_parameter(&mut engine, ApplicationId(owner.0), "/Local/Level");
    let unrelated = remote_parameter(&mut engine, ApplicationId(columns[1].0), "/Other/Gain");
    let outer_action = add_control(&mut engine, owner, &[]);
    let local_action = add_control(&mut engine, owner, &[]);
    for (_, update) in crate::matrix::oscquery_actions::target_menu_updates(&engine, &[outer_action, local_action]) {
        engine.edits.push(update);
    }
    engine.apply_edits().unwrap();
    let app_uuid = |engine: &AppEngine, owner| {
        control_node(engine, ApplicationId(owner))
            .unwrap()
            .node_data()
            .meta
            .uuid
    };
    let group_app = app_uuid(&engine, group.0);
    let own_app = app_uuid(&engine, owner.0);
    let unrelated_app = app_uuid(&engine, columns[1].0);
    let choose_app = |engine: &mut AppEngine, action, app: golden_core::node::NodeUuid| {
        let parent = declared_child(engine, action, "parameters");
        apply_project_intent(
            engine,
            UiEditIntent::SetParam {
                node: declared_child(engine, parent, "parameters/target_app"),
                value: ParamValue::Enum(app.0.to_string()),
                behaviour: ParameterEventBehaviour::Append,
            },
        )
    };
    let reference = |engine: &AppEngine, action| {
        declared_child(
            engine,
            declared_child(engine, action, "parameters"),
            "parameters/target_parameter",
        )
    };
    let select = |engine: &mut AppEngine, action, uuid| {
        apply_project_intent(
            engine,
            UiEditIntent::SetParam {
                node: reference(engine, action),
                value: ParamValue::Reference(golden_core::node::NodeReference::new(uuid)),
                behaviour: ParameterEventBehaviour::Append,
            },
        )
    };
    assert!(!choose_app(&mut engine, outer_action, unrelated_app).success);
    assert!(!select(&mut engine, outer_action, remote).success);
    let chosen = choose_app(&mut engine, outer_action, group_app);
    assert!(chosen.success, "{chosen:?}");
    let chosen = choose_app(&mut engine, local_action, own_app);
    assert!(chosen.success, "{chosen:?}");
    let picker_root = |engine: &AppEngine, action| {
        engine
            .nodes
            .get(reference(engine, action))
            .unwrap()
            .engine_param_snapshot()
            .unwrap()
            .constraints
            .reference
            .root
    };
    let remote_root = |owner| {
        golden_core::parameter::ReferenceRoot::Uuid(
            engine
                .nodes
                .get(remote_folder(&engine, ApplicationId(owner)))
                .unwrap()
                .node_data()
                .meta
                .uuid,
        )
    };
    let group_root = remote_root(group.0);
    let own_root = remote_root(owner.0);
    assert_eq!(picker_root(&engine, outer_action), group_root);
    assert_eq!(picker_root(&engine, local_action), own_root);
    assert_eq!(
        engine
            .ui_reference_targets_for_param(reference(&engine, outer_action))
            .allowed_targets,
        [engine.node_id_by_uuid(remote).unwrap()]
    );
    assert!(!select(&mut engine, outer_action, unrelated).success);
    assert!(!select(&mut engine, outer_action, local).success);
    let allowed = select(&mut engine, outer_action, remote);
    assert!(allowed.success, "{allowed:?}");
    let allowed = select(&mut engine, local_action, local);
    assert!(allowed.success, "{allowed:?}");
    let paths = |engine: &AppEngine, column: ColumnId| {
        crate::matrix::oscquery_actions::for_playback(engine, column.0)
            .into_iter()
            .map(|(_, _, definition)| definition.path)
            .collect::<Vec<_>>()
    };
    assert_eq!(paths(&engine, owner), ["/Outer/Gain", "/Local/Level"]);
    let chosen = choose_app(&mut engine, outer_action, own_app);
    assert!(chosen.success, "{chosen:?}");
    assert_eq!(picker_root(&engine, outer_action), own_root);
    assert_eq!(paths(&engine, owner), ["/Local/Level"]);
    assert!(engine.undo().unwrap());
    assert_eq!(picker_root(&engine, outer_action), group_root);
    assert_eq!(paths(&engine, owner), ["/Outer/Gain", "/Local/Level"]);

    let control = control_node(&engine, ApplicationId(owner.0)).unwrap().id();
    assert!(
        apply_project_intent(
            &mut engine,
            UiEditIntent::MoveNode {
                node: local_action,
                new_parent: control,
                new_prev_sibling: None,
            }
        )
        .success
    );
    assert_eq!(paths(&engine, owner), ["/Local/Level", "/Outer/Gain"]);
    assert!(engine.undo().unwrap());
    assert_eq!(paths(&engine, owner), ["/Outer/Gain", "/Local/Level"]);
    assert!(engine.redo().unwrap());

    let MediaEditResult::MatrixCreated { columns: copies, .. } = edit(
        &mut engine,
        MediaEdit::Matrix {
            media,
            edit: MatrixEdit::DuplicateColumn { column: owner },
        },
    ) else {
        panic!("Column duplication returned an unexpected result")
    };
    assert_eq!(paths(&engine, copies[0]), ["/Local/Level", "/Outer/Gain"]);
    move_to(&mut engine, None);
    assert_eq!(paths(&engine, owner), ["/Local/Level"]);
    let saved = to_sparse_project_json_pretty(&engine).unwrap();
    let loaded = from_sparse_project_json::<AppNode>(&saved).unwrap();
    assert_eq!(paths(&loaded, owner), ["/Local/Level"]);

    // Losing the remote projection at startup must not drop an already authored action.
    engine.edits.push(golden_core::edit::Edit::RemoveNode {
        node: engine.node_id_by_uuid(local).unwrap(),
    });
    engine.apply_edits().unwrap();
    let saved = to_sparse_project_json_pretty(&engine).unwrap();
    let loaded = from_sparse_project_json::<AppNode>(&saved).unwrap();
    assert!(loaded.node_id_by_uuid(local).is_none());
    assert_eq!(paths(&loaded, owner), ["/Local/Level"]);
}

fn add_control(engine: &mut AppEngine, owner: ColumnId, fields: &[(&str, ParamValue)]) -> NodeId {
    use golden_core::{node::DeclId, ui_sync::UiCreateUserItemInitialParam};
    let parent = control_node(engine, ApplicationId(owner.0)).unwrap().id();
    let ack = apply_project_intent(
        engine,
        UiEditIntent::CreateUserItem {
            parent,
            node_type: crate::matrix::oscquery_actions::ACTION_TYPE.into(),
            label: None,
            initial_params: fields
                .iter()
                .map(|(key, value)| UiCreateUserItemInitialParam {
                    decl_id: DeclId(format!("parameters/{key}")),
                    value: value.clone(),
                })
                .collect(),
        },
    );
    assert!(ack.success, "{ack:?}");
    ack.created_node.unwrap().node_id
}

fn remote_folder(engine: &AppEngine, app: ApplicationId) -> NodeId {
    let control = control_node(engine, app).unwrap().id();
    let folder = declared_child(
        engine,
        declared_child(engine, control, "parameters"),
        "parameters/oscquery",
    );
    declared_child(engine, folder, "parameters/oscquery/remote")
}

fn remote_parameter(engine: &mut AppEngine, app: ApplicationId, path: &str) -> golden_core::node::NodeUuid {
    use golden_core::{
        edit::{Edit, NodeTree},
        node::DeclId,
        parameter::{Parameter, ParameterChangeCheck},
    };
    app_edit(
        engine,
        ApplicationEdit::SetFile {
            application: app,
            executable: Some("Fixture.exe".into()),
        },
    );
    let parent = remote_folder(engine, app);
    let mut param = Parameter::new(
        path.rsplit('/').next().unwrap(),
        ParamValue::Float(0.5),
        ParameterChangeCheck::None,
    );
    param.node_data_mut().meta.decl_id = DeclId(format!("oscquery:f:{path}"));
    let uuid = param.node_data().meta.uuid;
    engine.edits.push(Edit::AddNodeTree {
        parent,
        prev_sibling: None,
        tree: NodeTree::new(param),
    });
    engine.apply_edits().unwrap();
    uuid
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
    add_control(
        &mut engine,
        column,
        &[
            ("path", ParamValue::Str("/fire".into())),
            ("tags", ParamValue::Str("I".into())),
            ("operation", ParamValue::Enum("Trigger".into())),
        ],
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
