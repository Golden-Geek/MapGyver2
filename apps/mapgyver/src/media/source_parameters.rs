use std::collections::{HashMap, HashSet};

use golden_core::{
    edit::{Edit, NodeTree},
    node::{DeclId, Folder, Node, NodeId, NodeMetaPatch},
    parameter::Parameter,
    process_ctx::{ProcessCtx, ProcessTreeNodeSnapshot, ProcessTreeSnapshot},
};

use crate::app::{AppEngine, AppNode};

pub(super) fn children(engine: &AppEngine, parent: NodeId) -> impl Iterator<Item = &AppNode> {
    std::iter::successors(
        engine.nodes.get(parent).and_then(|node| node.node_data().first_child),
        |&id| engine.nodes.get(id).and_then(|node| node.node_data().next_sibling),
    )
    .filter_map(|id| engine.nodes.get(id))
}

pub(super) fn parameters(engine: &AppEngine, channel: NodeId) -> Option<NodeId> {
    children(engine, channel)
        .find(|node| crate::parameters::is_parameter_folder(*node))
        .map(|node| node.id())
}

/// A declaration owns the label path and type, but not a compatible parameter's identity.
pub(super) struct Declared {
    pub label: String,
    pub parameter: Parameter,
}

enum Entry {
    Group {
        key: String,
        label: String,
        children: Vec<Entry>,
    },
    Value(Parameter),
}

impl Entry {
    fn key(&self) -> &str {
        match self {
            Self::Group { key, .. } => key,
            Self::Value(parameter) => &parameter.node_data().meta.decl_id.0,
        }
    }

    fn label(&self) -> &str {
        match self {
            Self::Group { label, .. } => label,
            Self::Value(parameter) => &parameter.node_data().meta.label,
        }
    }

    fn into_tree(self) -> NodeTree {
        match self {
            Self::Group { key, label, children } => {
                let mut tree = folder(&key, &label);
                tree.children = children.into_iter().map(Self::into_tree).collect();
                tree
            }
            Self::Value(parameter) => NodeTree::new(parameter),
        }
    }
}

fn folder(key: &str, label: &str) -> NodeTree {
    let mut folder = Folder::new_schema_owned(label);
    let meta = &mut folder.node_data_mut().meta;
    meta.decl_id = DeclId(key.into());
    meta.presentation.default_color = Some(crate::parameters::folder_colors::MEDIA);
    NodeTree::new(folder)
}

fn insert(entries: &mut Vec<Entry>, folder_key: &str, path: &[&str], mut parameter: Parameter) {
    if let Some((group, tail)) = path.split_first().filter(|(_, tail)| !tail.is_empty()) {
        // Keep group keys separate from source identifiers and stable across sibling reordering.
        let key = format!("{folder_key}/@{group}");
        let index = entries
            .iter()
            .position(|entry| matches!(entry, Entry::Group { key: existing, .. } if existing == &key))
            .unwrap_or_else(|| {
                entries.push(Entry::Group {
                    key: key.clone(),
                    label: (*group).into(),
                    children: Vec::new(),
                });
                entries.len() - 1
            });
        if let Entry::Group { children, .. } = &mut entries[index] {
            insert(children, &key, tail, parameter);
        }
    } else {
        parameter.node_data_mut().meta.label = path[0].to_owned();
        entries.push(Entry::Value(parameter));
    }
}

fn unique_labels(entries: &mut [Entry]) {
    let mut used = HashSet::new();
    for entry in entries {
        let base = entry.label().to_owned();
        let mut label = base.clone();
        let mut index = 2;
        while !used.insert(label.clone()) {
            label = format!("{base} {index}");
            index += 1;
        }
        match entry {
            Entry::Group {
                label: group_label,
                children,
                ..
            } => {
                *group_label = label;
                unique_labels(children);
            }
            Entry::Value(parameter) => parameter.node_data_mut().meta.label = label,
        }
    }
}

pub(super) fn descendants<'a>(
    tree: &'a ProcessTreeSnapshot,
    parent: NodeId,
    owned: fn(&str) -> bool,
) -> impl Iterator<Item = &'a ProcessTreeNodeSnapshot> {
    let mut pending = tree.child_ids_slice(parent).iter().rev().collect::<Vec<_>>();
    std::iter::from_fn(move || {
        while let Some(node) = pending.pop().and_then(|id| tree.node(*id)) {
            if owned(&node.decl_id) {
                if node.node_type == "folder" {
                    pending.extend(tree.child_ids_slice(node.id).iter().rev());
                }
                return Some(node);
            }
        }
        None
    })
}

/// Reconcile one schema in declaration order. New folders are inserted on a
/// first pass if retained children need moving into them. The resulting child
/// events rerun reconciliation with the new Golden IDs.
pub(super) fn sync(
    ctx: &mut ProcessCtx,
    channel: NodeId,
    root_key: &str,
    root_label: &str,
    owned: fn(&str) -> bool,
    declared: impl IntoIterator<Item = Declared>,
    refresh_defaults: bool,
) -> bool {
    let Some(tree) = ctx.tree_snapshot() else { return true };
    let Some(parent) = tree.find_child_by_decl_id(channel, "parameters") else {
        return true;
    };
    let mut entries = Vec::new();
    for Declared { label, parameter } in declared {
        let path = label.split('/').map(str::trim).collect::<Vec<_>>();
        let fallback = [label.as_str()];
        let path = if path.len() <= 7 && path.iter().all(|part| !part.is_empty()) {
            &path[..]
        } else {
            &fallback
        };
        insert(&mut entries, root_key, path, parameter);
    }
    unique_labels(&mut entries);
    let mut current = descendants(tree, parent, owned)
        .map(|node| (node.decl_id.as_str(), node))
        .collect::<HashMap<_, _>>();
    let mut edits = Vec::new();
    let mut configurations = Vec::new();
    if let Some(root) = current.remove(root_key) {
        if entries.is_empty() {
            edits.push(Edit::RemoveNode { node: root.id });
            for node in current.values().filter(|node| node.parent == Some(parent)) {
                edits.push(Edit::RemoveNode { node: node.id });
            }
        } else {
            add_missing_groups(root.id, &entries, &current, &mut edits);
            if edits.is_empty() {
                reconcile(tree, root.id, entries, &mut current, &mut edits, &mut configurations);
                // Moves out of an obsolete group precede its removal.
                edits.extend(
                    current
                        .values()
                        .filter(|node| {
                            node.parent
                                .and_then(|id| tree.node(id))
                                .is_none_or(|parent| !current.contains_key(parent.decl_id.as_str()))
                        })
                        .map(|node| Edit::RemoveNode { node: node.id }),
                );
            }
        }
    } else if !entries.is_empty() {
        let mut root = folder(root_key, root_label);
        // Existing Web Parameters in older projects are direct children.
        if current.is_empty() {
            root.children = entries.into_iter().map(Entry::into_tree).collect();
        }
        edits.push(Edit::AddNodeTree {
            parent,
            prev_sibling: None,
            tree: root,
        });
    } else {
        edits.extend(
            current
                .values()
                .filter(|node| node.parent == Some(parent))
                .map(|node| Edit::RemoveNode { node: node.id }),
        );
    }
    let structural = !edits.is_empty();
    for edit in edits {
        ctx.edits.push(edit);
    }
    for (node, parameter) in configurations
        .into_iter()
        .filter(|(_, _, changed)| refresh_defaults || *changed)
        .map(|(node, p, _)| (node, p))
    {
        ctx.call_node_mutation_without_snapshot(node, move |target, ctx| {
            let existing = target
                .as_any()
                .downcast_ref::<Parameter>()
                .ok_or("Expected source parameter")?;
            if existing.default_value == parameter.default_value && existing.constraints == parameter.constraints {
                return Ok(());
            }
            // Replace the value payload through Golden so its value cache, listeners and
            // editor all see the new defaults, including for non-history file/page updates.
            // ReplaceNode retains the engine ID and children. Copy the persistent ID and
            // authored control state as well so references and automation stay attached.
            let mut parameter = parameter;
            *parameter.node_data_mut() = existing.node_data().clone();
            parameter.change_check = existing.change_check.clone();
            parameter.event_behaviour = existing.event_behaviour;
            parameter.control = existing.control.clone();
            parameter.control_modes_enabled = existing.control_modes_enabled;
            parameter.ui_hints = existing.ui_hints.clone();
            if existing.value != existing.default_value {
                parameter.value = parameter
                    .engine_prepare_param_value(existing.value.clone())
                    .unwrap_or_else(|_| parameter.default_value.clone());
            }
            ctx.edits.push(Edit::ReplaceNode {
                node,
                new_node: Box::new(parameter),
            });
            Ok(())
        });
    }
    structural
}

type Configuration = (NodeId, Parameter, bool);

fn reconcile(
    tree: &ProcessTreeSnapshot,
    parent: NodeId,
    entries: Vec<Entry>,
    current: &mut HashMap<&str, &ProcessTreeNodeSnapshot>,
    edits: &mut Vec<Edit>,
    configurations: &mut Vec<Configuration>,
) {
    let mut order = tree.child_ids_slice(parent).to_vec();
    let mut previous = None;
    for entry in entries {
        let found = current.remove(entry.key());
        let Some(existing) = found else {
            edits.push(Edit::AddNodeTree {
                parent,
                prev_sibling: previous,
                tree: entry.into_tree(),
            });
            continue;
        };
        if let Entry::Value(parameter) = &entry
            && existing
                .param_value
                .as_ref()
                .is_none_or(|value| std::mem::discriminant(value) != std::mem::discriminant(&parameter.value))
        {
            edits.push(Edit::RemoveNode { node: existing.id });
            edits.push(Edit::AddNodeTree {
                parent,
                prev_sibling: previous,
                tree: entry.into_tree(),
            });
            continue;
        }
        if existing.label != entry.label() {
            edits.push(Edit::PatchMeta {
                node: existing.id,
                patch: NodeMetaPatch {
                    label: Some(entry.label().into()),
                    ..Default::default()
                },
            });
        }
        let expected = previous.map_or(0, |id| order.iter().position(|child| *child == id).unwrap() + 1);
        if order.get(expected) != Some(&existing.id) {
            edits.push(Edit::MoveNode {
                node: existing.id,
                new_parent: parent,
                new_prev_sibling: previous,
            });
            order.retain(|id| *id != existing.id);
            let index = previous.map_or(0, |id| order.iter().position(|child| *child == id).unwrap() + 1);
            order.insert(index, existing.id);
        }
        previous = Some(existing.id);
        match entry {
            Entry::Group { children, .. } => reconcile(tree, existing.id, children, current, edits, configurations),
            Entry::Value(parameter) => {
                let changed = existing.param_constraints.as_ref() != Some(&parameter.constraints);
                configurations.push((existing.id, parameter, changed));
            }
        }
    }
}

// A folder must be attached before an edit can address it as a new parent.
fn add_missing_groups(
    parent: NodeId,
    entries: &[Entry],
    current: &HashMap<&str, &ProcessTreeNodeSnapshot>,
    edits: &mut Vec<Edit>,
) {
    for entry in entries {
        let Entry::Group { key, label, children } = entry else {
            continue;
        };
        if let Some(node) = current.get(key.as_str()) {
            add_missing_groups(node.id, children, current, edits);
        } else {
            edits.push(Edit::AddNodeTree {
                parent,
                prev_sibling: None,
                tree: folder(key, label),
            });
        }
    }
}
