//! Product schema admission before Golden's recoverable node codec can skip records.
use crate::app::AppNode;
use golden_core::{app::ProjectNode, engine::ProjectFile};

pub(crate) fn validate_project_file(project: &ProjectFile) -> Result<(), String> {
    let mut verified_types = std::collections::HashSet::new();
    let mut pending = vec![(&project.root, None)];
    while let Some((record, parent_type)) = pending.pop() {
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
        if (record.node_type.starts_with("mapgyver.") || record.node_type.starts_with("mapgyver_"))
            && verified_types.insert(record.node_type.as_str())
            && AppNode::project_create_node(&record.node_type).is_none()
        {
            return Err(format!(
                "Unsupported MapGyver node type '{}'. Create a new MapGyver project.",
                record.node_type
            ));
        }
        pending.extend(
            record
                .children
                .iter()
                .map(|child| (child, Some(record.node_type.as_str()))),
        );
    }
    Ok(())
}
