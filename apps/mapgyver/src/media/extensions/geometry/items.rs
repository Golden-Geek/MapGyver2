//! A package-defined palette for a spatial collection. The client can select
//! a preset or a live row, never supply arbitrary initializers or addresses.
use super::{
    AppEngine, AuthoredDefinition, AuthoredField, Binding, Field, LocalId, Node, NodeId, Path, Schema, declared_field,
    field, live_field, string,
};
use golden_core::{
    edit::Edit,
    extensions::{AuthoredFieldValue, AuthoredRowValues},
    node::NodeUuid,
    parameter::{ParamValue, ParameterEventBehaviour},
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Catalog {
    pub(super) key: Option<LocalId>,
    visibility: Option<LocalId>,
    minimum: u32,
    presets: Vec<Preset>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Preset {
    id: LocalId,
    label: String,
    #[serde(skip_serializing)]
    values: Vec<Initial>,
    #[serde(default, skip_serializing)]
    folders: Vec<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Initial {
    field: LocalId,
    value: ParamValue,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::media::extensions) enum Action {
    Add(LocalId),
    Remove(NodeUuid),
    Visibility { row: NodeUuid, visible: bool },
}

pub(super) fn schema() -> Schema {
    let optional = |name, ty| Field {
        required: false,
        ..field(name, ty)
    };
    let list = |min_items, max_items, item| Schema::List {
        min_items,
        max_items,
        item: Box::new(item),
    };
    let number = || Schema::Number { min: None, max: None };
    let value = Schema::Record {
        fields: vec![
            optional(
                "Int",
                Schema::Integer {
                    min: i32::MIN.into(),
                    max: i32::MAX.into(),
                },
            ),
            optional("Float", number()),
            optional("Bool", Schema::Boolean),
            optional("Str", string(256)),
            optional("Vec3", list(3, 3, number())),
            optional("Color", list(4, 4, number())),
        ],
    };
    let initial = Schema::Record {
        fields: vec![field("field", string(64)), field("value", value)],
    };
    let preset = Schema::Record {
        fields: vec![
            field("id", string(64)),
            field("label", string(96)),
            field("values", list(0, 32, initial)),
            optional("folders", list(1, 12, string(128))),
        ],
    };
    Schema::Record {
        fields: vec![
            optional("key", string(64)),
            optional("visibility", string(64)),
            field("minimum", Schema::Integer { min: 0, max: 65535 }),
            field("presets", list(1, 64, preset)),
        ],
    }
}

impl Catalog {
    pub(super) fn validate(&self, fields: &[AuthoredField], path: &Path) -> Result<(), &'static str> {
        let Some(AuthoredDefinition::Collection {
            fields,
            min_rows,
            folder_depth,
            ..
        }) = declared_field(fields, path)
        else {
            return Err("Missing scene item collection");
        };
        if *min_rows != self.minimum {
            return Err("Scene item minimum differs from its collection");
        }
        let parameter = |id: &LocalId| match declared_field(fields, std::slice::from_ref(id)) {
            Some(AuthoredDefinition::Parameter { default, .. }) => Some(default),
            _ => None,
        };
        if self
            .key
            .as_ref()
            .is_some_and(|id| !matches!(parameter(id), Some(ParamValue::Str(_))))
            || self
                .visibility
                .as_ref()
                .is_some_and(|id| !matches!(parameter(id), Some(ParamValue::Bool(_))))
        {
            return Err("Scene item key and visibility must bind required text and Boolean parameters");
        }
        let mut ids = HashSet::new();
        for preset in &self.presets {
            if preset.label.trim().is_empty() || !ids.insert(&preset.id) {
                return Err("Scene presets require distinct IDs and labels");
            }
            if preset.folders.len() > usize::from(folder_depth.unwrap_or_default())
                || preset
                    .folders
                    .iter()
                    .any(|label| label.trim().is_empty() || label.chars().any(char::is_control))
            {
                return Err("Invalid scene preset folder path");
            }
            let mut used = HashSet::new();
            for entry in &preset.values {
                if !used.insert(&entry.field)
                    || self.key.as_ref() == Some(&entry.field)
                    || parameter(&entry.field)
                        .is_none_or(|value| std::mem::discriminant(value) != std::mem::discriminant(&entry.value))
                {
                    return Err("Scene preset must initialize distinct declared fields of the correct type");
                }
            }
        }
        Ok(())
    }
}

impl Binding {
    fn catalog(&self, engine: &AppEngine, root: NodeId) -> Option<(&Catalog, NodeId)> {
        Some((
            self.spatial.as_ref()?.items.as_ref()?,
            live_field(engine, root, self.collection.as_ref()?)?,
        ))
    }
    pub(in crate::media::extensions) fn item_edit(
        &self,
        engine: &AppEngine,
        root: NodeId,
        action: Action,
        mut reserved: HashSet<String>,
    ) -> Result<Edit, String> {
        let (catalog, parent) = self.catalog(engine, root).ok_or("Scene item editing unavailable")?;
        let row = |uuid| {
            engine
                .authored_collection_rows(parent)
                .find(|r| r.node_data().meta.uuid == uuid)
                .map(Node::id)
                .ok_or("Unknown scene item")
        };
        match action {
            Action::Add(id) => {
                let preset = catalog
                    .presets
                    .iter()
                    .find(|p| p.id == id)
                    .ok_or("Unknown scene preset")?;
                let mut values: AuthoredRowValues = preset
                    .values
                    .iter()
                    .map(|v| (v.field.clone(), AuthoredFieldValue::Parameter(v.value.clone())))
                    .collect();
                for child in engine.authored_collection_rows(parent) {
                    reserved.insert(child.node_data().meta.label.to_lowercase());
                    if let Some(key) = &catalog.key {
                        let key = live_field(engine, child.id(), std::slice::from_ref(key))
                            .ok_or("Missing scene item key")?;
                        if let Some(ParamValue::Str(name)) = engine
                            .nodes
                            .get(key)
                            .and_then(|n| n.engine_param_snapshot())
                            .map(|p| p.value)
                        {
                            reserved.insert(name.to_lowercase());
                        }
                    }
                }
                let index = (1..)
                    .find(|n| {
                        !reserved.contains(&format!("{}{n}", id.as_str()).to_lowercase())
                            && !reserved.contains(&format!("{} {n}", preset.label).to_lowercase())
                    })
                    .unwrap();
                if let Some(key) = &catalog.key {
                    values.insert(
                        key.clone(),
                        AuthoredFieldValue::Parameter(ParamValue::Str(format!("{}{index}", id.as_str()))),
                    );
                }
                engine
                    .prepare_authored_grouped_append(
                        parent,
                        &preset.folders,
                        &format!("{} {index}", preset.label),
                        values,
                    )
                    .map(|(_, edit)| edit)
            }
            Action::Remove(uuid) => {
                let node = row(uuid)?;
                if engine.authored_collection_rows(parent).count() <= catalog.minimum as usize {
                    return Err("The collection requires its minimum row count".into());
                }
                Ok(Edit::RemoveNode { node })
            }
            Action::Visibility { row: uuid, visible } => {
                let field = catalog.visibility.as_ref().ok_or("No visibility binding")?;
                let id =
                    live_field(engine, row(uuid)?, std::slice::from_ref(field)).ok_or("Missing visibility control")?;
                Ok(Edit::SetParamsAtomic {
                    values: vec![(id, ParamValue::Bool(visible))],
                    behaviour: ParameterEventBehaviour::Append,
                })
            }
        }
    }

    pub(in crate::media::extensions) fn name_rows(&self, engine: &AppEngine, root: NodeId, edits: &mut [Edit]) {
        let Some((catalog, parent)) = self.catalog(engine, root) else {
            return;
        };
        let Some(key) = &catalog.key else { return };
        fn name(tree: &mut golden_core::edit::NodeTree, key: &LocalId) {
            if tree
                .node
                .as_any()
                .downcast_ref::<golden_core::node::Folder>()
                .is_some_and(|f| f.is_authored_row_folder())
            {
                for child in &mut tree.children {
                    name(child, key);
                }
                return;
            }
            let field = tree
                .children
                .iter()
                .find(|c| c.node.node_data().meta.decl_id.0.as_str() == key.as_str());
            if let Some(ParamValue::Str(text)) = field.and_then(|c| c.node.engine_param_snapshot()).map(|p| p.value)
                && !text.trim().is_empty()
            {
                tree.node.node_data_mut().meta.label = text.trim().to_owned();
            }
        }
        for edit in edits {
            match edit {
                Edit::AddUserItemTrees { items } => {
                    for item in items.iter_mut().filter(|i| i.parent == parent) {
                        name(&mut item.tree, key);
                    }
                }
                Edit::AddNodeTree { tree, parent: p, .. } if *p == parent => name(tree, key),
                _ => {}
            }
        }
    }
}
