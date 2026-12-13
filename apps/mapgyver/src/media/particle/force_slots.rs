use super::{DIRECTIONAL, FOLDER, MAX_ACTIVE_FORCES, VORTEX, forces, groups, optical};
use golden_core::{node::NodeId, parameter::ParamValue, process_ctx::ProcessTreeSnapshot};

#[derive(Default)]
pub(super) struct Selection {
    #[cfg(particle_gpu)]
    pub ids: Vec<NodeId>,
    #[cfg(particle_gpu)]
    pub count: usize,
    pub overflow: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Activity {
    Inactive,
    Active,
    Bypassed,
}

/// Fill the fixed GPU slots in scene tree order. A group is admitted as a unit
/// so its pattern keeps the authored spacing and member count.
pub(super) fn select(
    tree: &ProcessTreeSnapshot,
    scene: NodeId,
    mut watch: impl FnMut(NodeId),
    mut report: impl FnMut(NodeId, Activity),
) -> Selection {
    let mut selection = Selection::default();
    let mut free = MAX_ACTIVE_FORCES;
    let mut remaining: Vec<_> = tree.child_ids_slice(scene).iter().rev().copied().collect();
    while let Some(id) = remaining.pop() {
        let Some(node) = tree.node(id) else { continue };
        let kind = node.node_type.as_str();
        if kind == FOLDER {
            remaining.extend(tree.child_ids_slice(id).iter().rev().copied());
            continue;
        }
        if !matches!(
            kind,
            DIRECTIONAL | VORTEX | forces::FIELD | groups::FORCE_GROUP | optical::FORCE
        ) {
            continue;
        }
        let is_group = kind == groups::FORCE_GROUP;
        let members = if is_group {
            let count = tree
                .child_ids_slice(id)
                .iter()
                .copied()
                .find(|&child| tree.node(child).is_some_and(|node| node.node_type == groups::PATTERN))
                .and_then(|pattern| tree.find_child_by_decl_id(pattern, "count"))
                .and_then(|count| {
                    watch(count);
                    tree.node(count)?.param_value.as_ref()
                });
            match count {
                Some(ParamValue::Int(count)) if (2..=groups::MAX_COUNT).contains(count) => *count as usize,
                _ => 0,
            }
        } else {
            0
        };
        let shared_forces = if is_group {
            let oriented = groups::orientation_pattern(tree, id, &mut watch).is_some();
            tree.child_ids_slice(id)
                .iter()
                .filter_map(|&child| {
                    let force = tree.node(child)?;
                    (force.node_type == forces::FIELD).then(|| {
                        let count = if !force.enabled || !has_effect(tree, child, true, &mut watch) || members == 0 {
                            0
                        } else if is_local(tree, child, &mut watch)
                            || oriented
                                && matches!(
                                    parameter(tree, child, "physics", "field", &mut watch),
                                    Some(ParamValue::Enum(kind)) if forces::uses_rotation(kind.as_str())
                                )
                        {
                            members
                        } else {
                            1
                        };
                        (child, count)
                    })
                })
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        let count = if is_group {
            shared_forces.iter().map(|(_, count)| count).sum()
        } else if node.enabled {
            slot_count(tree, id, kind, &mut watch)
        } else {
            0
        };
        let activity = if count == 0 {
            Activity::Inactive
        } else if count <= free {
            free -= count;
            #[cfg(particle_gpu)]
            selection.ids.push(id);
            Activity::Active
        } else {
            selection.overflow = true;
            Activity::Bypassed
        };
        report(id, activity);
        for (child, count) in shared_forces {
            let activity = if count > 0 { activity } else { Activity::Inactive };
            #[cfg(particle_gpu)]
            if activity == Activity::Active {
                selection.ids.push(child);
            }
            report(child, activity);
        }
    }
    #[cfg(particle_gpu)]
    {
        selection.count = MAX_ACTIVE_FORCES - free;
    }
    selection
}

fn is_local(tree: &ProcessTreeSnapshot, id: NodeId, watch: &mut impl FnMut(NodeId)) -> bool {
    matches!(
        parameter(tree, id, "positioning", "local_force", watch),
        Some(ParamValue::Bool(true))
    )
}

fn slot_count(tree: &ProcessTreeSnapshot, id: NodeId, kind: &str, watch: &mut impl FnMut(NodeId)) -> usize {
    if kind == optical::FORCE {
        let mut read = |key| parameter(tree, id, "flow", key, watch);
        let has_source =
            matches!(read("texture"), Some(ParamValue::Reference(reference)) if !reference.uuid.0.is_nil());
        let has_strength = nonzero(read("motion_strength"));
        return usize::from(has_source && has_strength);
    }
    usize::from(has_effect(tree, id, kind == forces::FIELD, watch))
}

fn has_effect(tree: &ProcessTreeSnapshot, id: NodeId, field: bool, watch: &mut impl FnMut(NodeId)) -> bool {
    let mut read = |folder, key| parameter(tree, id, folder, key, watch);
    let drag = field && matches!(read("physics", "field"), Some(ParamValue::Enum(kind)) if kind.as_str() == "Drag");
    let strength = read("physics", if drag { "damping" } else { "strength" });
    if !nonzero(strength) {
        return false;
    }
    if !matches!(read("positioning", "local_force"), Some(ParamValue::Bool(true))) {
        return true;
    }
    let outside = read("positioning", "outside_factor");
    if matches!(outside, Some(ParamValue::Float(value)) if forces::quantize_weight(*value) > 0) {
        return true;
    }
    let radius = nonzero(read("positioning", "radius"));
    let inside = read("positioning", "inside_factor");
    radius && matches!(inside, Some(ParamValue::Float(value)) if forces::quantize_weight(*value) > 0)
}

fn nonzero(value: Option<&ParamValue>) -> bool {
    matches!(value, Some(ParamValue::Float(value)) if *value as f32 != 0.0)
}

fn parameter<'a>(
    tree: &'a ProcessTreeSnapshot,
    owner: NodeId,
    folder: &str,
    key: &str,
    watch: &mut impl FnMut(NodeId),
) -> Option<&'a ParamValue> {
    let folder = tree.find_child_by_decl_id(owner, folder)?;
    let id = tree.find_child_by_decl_id(folder, key)?;
    watch(id);
    tree.node(id)?.param_value.as_ref()
}
