//! Product schema admission before Golden's recoverable node codec can skip records.
use golden_core::{
    engine::{ProjectFile, ProjectNodeMeta, ProjectNodeRecord},
    node::Node,
};
use std::borrow::Cow;

const RETIRED_COLLECTION: &str = "mapgyver.matrix.presets";
const RETIRED_CONFIGURATION: &str = "This project contains retired Matrix Configurations. Use the original MapGyver version to remove them before opening the project with Golden Presets.";
const RETIRED_COMMAND: &str = "This project contains a retired Matrix Configuration command. Use the original MapGyver version to remove it before opening the project with Golden Presets.";

fn declaration(record: &ProjectNodeRecord, id: &str) -> bool {
    record.meta.decl_id.as_ref().is_some_and(|decl| decl.0 == id)
}

fn is_parameter_folder(record: &ProjectNodeRecord) -> bool {
    record.node_type == "folder" && declaration(record, "parameters")
}

pub(super) fn move_extension_settings(children: &mut Cow<'_, [ProjectNodeRecord]>) -> Result<(), String> {
    let Some(index) = children
        .iter()
        .position(|node| declaration(node, super::extensions::SETTINGS))
    else {
        return Ok(());
    };
    let mut records = std::mem::take(children).into_owned();
    let settings = records.remove(index);
    if let Some(folder) = records.iter_mut().find(|node| is_parameter_folder(node)) {
        folder.children.push(settings);
    } else {
        let folder = super::MediaNode::parameters_folder();
        let meta = &folder.node_data().meta;
        records.insert(
            index,
            ProjectNodeRecord {
                uuid: meta.uuid,
                node_type: folder.get_type().into(),
                user_role: Default::default(),
                meta: ProjectNodeMeta {
                    decl_id: Some(meta.decl_id.clone()),
                    label: Some(meta.label.clone()),
                    short_name: Some(meta.short_name.clone()),
                    presentation: Some(meta.presentation.clone()),
                    ..Default::default()
                },
                data: Some(folder.project_encode_data()?),
                children: vec![settings],
            },
        );
    }
    *children = Cow::Owned(records);
    Ok(())
}

fn retired_command(parameter: &ProjectNodeRecord) -> bool {
    declaration(parameter, "parameters/command_kind")
        && parameter.data.as_ref().is_some_and(|data| {
            ["value", "default_value"].into_iter().any(|key| {
                matches!(
                    data.get(key)
                        .and_then(|value| value.get("Enum"))
                        .and_then(serde_json::Value::as_str),
                    Some(
                        "CaptureMatrixPreset"
                            | "UpdateMatrixPreset"
                            | "RecallMatrixPreset"
                            | "RenameMatrixPreset"
                            | "DeleteMatrixPreset"
                    )
                )
            })
        })
}

fn empty_intrinsic_collection(record: &ProjectNodeRecord) -> bool {
    record.node_type == RETIRED_COLLECTION
        && declaration(record, "parameters/matrix_presets")
        && record.children.is_empty()
        && record.data.as_ref().is_none_or(serde_json::Value::is_null)
}

pub(super) fn remove_retired_matrix_collection(children: &mut Cow<'_, [ProjectNodeRecord]>) -> Result<(), String> {
    edit_parameter_folder(children, |parameter| {
        if parameter.node_type != RETIRED_COLLECTION {
            return Ok(false);
        }
        if !empty_intrinsic_collection(parameter) {
            return Err(RETIRED_CONFIGURATION.into());
        }
        Ok(true)
    })
}

pub(super) fn remove_retired_matrix_command_field(children: &mut Cow<'_, [ProjectNodeRecord]>) -> Result<(), String> {
    edit_parameter_folder(children, |parameter| {
        if retired_command(parameter) {
            return Err(RETIRED_COMMAND.into());
        }
        Ok(declaration(parameter, "parameters/matrix_preset"))
    })
}

fn edit_parameter_folder(
    children: &mut Cow<'_, [ProjectNodeRecord]>,
    remove: impl Fn(&ProjectNodeRecord) -> Result<bool, String>,
) -> Result<(), String> {
    for index in 0..children.len() {
        let folder = &children[index];
        if is_parameter_folder(folder) {
            let mut removed = Vec::new();
            for (position, parameter) in folder.children.iter().enumerate() {
                if remove(parameter)? {
                    removed.push(position);
                }
            }
            if !removed.is_empty() {
                let parameters = &mut children.to_mut()[index].children;
                for position in removed.into_iter().rev() {
                    parameters.remove(position);
                }
            }
        }
    }
    Ok(())
}

pub(crate) fn validate_project_file(project: &ProjectFile) -> Result<(), String> {
    let mut pending = vec![(&project.root, None, false)];
    while let Some((record, parent_type, in_media_parameters)) = pending.pop() {
        if matches!(
            record.node_type.as_str(),
            "mapgyver.matrix.preset" | "mapgyver.matrix.preset_entry"
        ) || (record.node_type == RETIRED_COLLECTION && !(in_media_parameters && empty_intrinsic_collection(record)))
        {
            return Err(RETIRED_CONFIGURATION.into());
        }
        if record.node_type == super::commands::NODE_TYPE
            && record
                .children
                .iter()
                .filter(|folder| is_parameter_folder(folder))
                .flat_map(|folder| &folder.children)
                .any(retired_command)
        {
            return Err(RETIRED_COMMAND.into());
        }
        if record.node_type == "mapgyver.media"
            && record
                .children
                .iter()
                .flat_map(|folder| &folder.children)
                .any(|parameter| {
                    parameter
                        .meta
                        .decl_id
                        .as_ref()
                        .is_some_and(|id| id.0 == "parameters/video_position_ms")
                })
        {
            return Err("Video position requires runtime Current Position; saved Seek To is unsupported".into());
        }
        if [
            crate::matrix::column_node::COLUMN_TYPE,
            crate::matrix::cell_node::CELL_TYPE,
        ]
        .contains(&record.node_type.as_str())
            && record.children.iter().any(|folder| {
                folder.children.iter().any(|parameter| {
                    parameter
                        .meta
                        .decl_id
                        .as_ref()
                        .is_some_and(|id| id.0 == "parameters/transition_override")
                })
            })
        {
            return Err("Transition override belongs to Transition Time enabled metadata; boolean override Parameters are unsupported".into());
        }
        if record.node_type == super::protocol::ASSET_NODE_TYPE {
            if record.children.iter().any(|folder| {
                folder.children.iter().any(|parameter| {
                    parameter.meta.decl_id.as_ref().is_some_and(|id| {
                        matches!(
                            id.0.as_str(),
                            "parameters/locator_kind" | "parameters/project_path" | "parameters/absolute_path"
                        )
                    })
                })
            }) {
                return Err("Picture assets require one File; retired location/path Parameters are unsupported".into());
            }
        }
        if matches!(
            record.node_type.as_str(),
            "mapgyver.media" | "mapgyver.media.reference" | super::commands::NODE_TYPE
        ) && record.children.iter().any(|folder| {
            folder.children.iter().any(|parameter| {
                parameter
                    .meta
                    .decl_id
                    .as_ref()
                    .is_some_and(|id| matches!(id.0.as_str(), "parameters/filter" | "parameters/sampling"))
            })
        }) {
            return Err("Media sampling is fixed to Linear; authored sampling Parameters are unsupported".into());
        }
        if record.meta.decl_id.as_ref().is_some_and(|id| {
            matches!(
                id.0.as_str(),
                "parameters/transition_ms" | "parameters/transition_curve"
            )
        }) {
            return Err("Retired Matrix transition fields are unsupported; use the typed Transition Time".into());
        }
        if matches!(
            record.node_type.as_str(),
            crate::matrix::node::LAYER_TYPE | crate::matrix::node::GROUP_TYPE
        ) && record.data.as_ref().is_some_and(|data| !data.is_null())
        {
            return Err("Matrix row settings require Parameter children; opaque row data is unsupported".into());
        }
        if record.node_type == "mapgyver.app_control"
            && !matches!(
                parent_type,
                Some("mapgyver.matrix.column" | "mapgyver.matrix.column_group" | "mapgyver.matrix.cell")
            )
            && !(parent_type == Some("mapgyver.media")
                && record.meta.decl_id.as_ref().is_some_and(|id| id.0 == "app_control"))
        {
            return Err(
                "Standalone app-control records are unsupported; settings require a Matrix, Column, Column Group or Cell"
                    .into(),
            );
        }
        if record.node_type == crate::matrix::cell_node::CELL_TYPE
            && record.data.as_ref().is_some_and(|data| !data.is_null())
        {
            return Err("Matrix Cell settings require Parameter children; opaque Cell data is unsupported".into());
        }
        let media_parameters = parent_type == Some("mapgyver.media") && is_parameter_folder(record);
        pending.extend(
            record
                .children
                .iter()
                .map(|child| (child, Some(record.node_type.as_str()), media_parameters)),
        );
    }
    Ok(())
}
