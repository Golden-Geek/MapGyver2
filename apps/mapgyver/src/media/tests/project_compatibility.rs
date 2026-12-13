use super::{apply, create, fixture};
use crate::{
    app::AppNode,
    media::{
        commands::MediaCommandKind,
        protocol::{MediaEdit, MediaEditResult, MediaKind},
    },
};
use golden_core::{
    app::from_sparse_project_json,
    engine::{ProjectFile, ProjectNodeRecord},
    node::{DeclId, Node, NodeUuid},
    persistence::ApplicationProjectDocument,
};
use serde_json::json;

fn record(kind: &str, declaration: Option<&str>) -> ProjectNodeRecord {
    ProjectNodeRecord {
        uuid: NodeUuid(uuid::Uuid::new_v4()),
        node_type: kind.into(),
        user_role: Default::default(),
        meta: golden_core::engine::ProjectNodeMeta {
            decl_id: declaration.map(|name| DeclId(name.into())),
            ..Default::default()
        },
        data: None,
        children: Vec::new(),
    }
}

fn find(record: &mut ProjectNodeRecord, uuid: NodeUuid) -> Option<&mut ProjectNodeRecord> {
    if record.uuid == uuid {
        return Some(record);
    }
    record.children.iter_mut().find_map(|child| find(child, uuid))
}

fn parameters(project: &mut ProjectFile, owner: NodeUuid) -> &mut Vec<ProjectNodeRecord> {
    &mut find(&mut project.root, owner)
        .unwrap()
        .children
        .iter_mut()
        .find(|child| child.meta.decl_id.as_ref().is_some_and(|id| id.0 == "parameters"))
        .unwrap()
        .children
}

fn document(project: ProjectFile) -> String {
    serde_json::to_string(&ApplicationProjectDocument {
        application_id: "mapgyver".into(),
        project,
    })
    .unwrap()
}

fn assert_rejected(source: &str, message: &str) {
    let standard = from_sparse_project_json::<AppNode>(source).err().unwrap().to_string();
    assert!(standard.contains(message), "{standard}");
}

#[test]
fn legacy_empty_collection_is_discarded_and_authored_configurations_are_rejected() {
    let mut engine = fixture();
    let matrix = create(&mut engine, MediaKind::Matrix).media;
    let mut project = engine.to_project_file_with(Node::project_encode_data).unwrap();
    let collection = record("mapgyver.matrix.presets", Some("parameters/matrix_presets"));
    let legacy_identity = collection.uuid;
    parameters(&mut project, matrix.0).push(collection);
    let source = document(project.clone());
    let loaded = from_sparse_project_json::<AppNode>(&source).unwrap();
    assert!(loaded.node_id_by_uuid(matrix.0).is_some());
    assert!(loaded.node_id_by_uuid(legacy_identity).is_none());
    assert!(
        loaded
            .nodes
            .iter()
            .all(|(_, node)| node.get_type() != "mapgyver.matrix.presets")
    );

    let collection = find(&mut project.root, legacy_identity).unwrap();
    collection.children.push(record("mapgyver.matrix.preset", None));
    assert_rejected(&document(project), "retired Matrix Configurations");
}

#[test]
fn retired_command_kinds_are_rejected_during_project_admission() {
    let mut engine = fixture();
    let MediaEditResult::CommandCreated { command } = apply(
        &mut engine,
        MediaEdit::CreateCommand {
            command_kind: MediaCommandKind::LaunchMatrixColumn,
            label: None,
        },
    ) else {
        panic!("expected a media command");
    };
    let mut project = engine.to_project_file_with(Node::project_encode_data).unwrap();
    let params = parameters(&mut project, command);
    let retired_field = record("parameter", Some("parameters/matrix_preset"));
    let field_uuid = retired_field.uuid;
    params.push(retired_field);
    let loaded = from_sparse_project_json::<AppNode>(&document(project.clone())).unwrap();
    assert!(loaded.node_id_by_uuid(command).is_some());
    assert!(loaded.node_id_by_uuid(field_uuid).is_none());

    for kind in [
        "CaptureMatrixPreset",
        "UpdateMatrixPreset",
        "RecallMatrixPreset",
        "RenameMatrixPreset",
        "DeleteMatrixPreset",
    ] {
        let mut candidate = project.clone();
        let parameter = parameters(&mut candidate, command)
            .iter_mut()
            .find(|parameter| {
                parameter
                    .meta
                    .decl_id
                    .as_ref()
                    .is_some_and(|id| id.0 == "parameters/command_kind")
            })
            .unwrap();
        parameter.data = Some(json!({ "value": { "Enum": kind } }));
        assert_rejected(&document(candidate), "retired Matrix Configuration command");
    }
}
