//! Map a particle scene's authored types and simulation groups to capture filters.

use super::{DIRECTIONAL, EMITTER, FOLDER, LIGHT, PARTICLES, TARGETS, VORTEX, behavior, forces, groups, optical};
use crate::media::preset_provider::{enabled, toggle};
use golden_core::{
    node::Node,
    parameter::{ParamValue, Parameter, ParameterConstraints},
    presets::{PresetContext, PresetOption, PresetSubtreeSelection},
};

use PresetSubtreeSelection::{Descendants, Exclude, Include};

const GROUP: &str = "capture_particle_group";

const EMITTERS: &str = "capture_emitters";
const FORCES: &str = "capture_forces";
const CAMERAS: &str = "capture_cameras";
const LIGHTS: &str = "capture_lights";
const BEHAVIORS: &str = "capture_behaviors";
const SETTINGS: &str = "capture_particles";
const CATEGORIES: [(&str, &str); 6] = [
    (EMITTERS, "Emitters"),
    (FORCES, "Forces"),
    (CAMERAS, "Cameras"),
    (LIGHTS, "Lights"),
    (BEHAVIORS, "Behaviors"),
    (SETTINGS, "Particle Settings"),
];

pub(in crate::media) fn options() -> Vec<PresetOption> {
    let mut options: Vec<_> = CATEGORIES
        .into_iter()
        .map(|(name, label)| toggle(name, label, true))
        .collect();
    options.push(PresetOption {
        name: GROUP,
        label: "Group",
        default: ParamValue::Enum(TARGETS[0].into()),
        constraints: ParameterConstraints {
            enum_options: crate::parameters::enum_options(TARGETS).into(),
            ..Default::default()
        },
    });
    options
}

fn matches_group(context: PresetContext<'_>, node: &dyn Node, folder: Option<&str>, field: &str, group: &str) -> bool {
    let parent = match folder {
        Some(folder) => context
            .children(node.id())
            .find(|child| child.node_data().meta.decl_id.0 == folder),
        None => Some(node),
    };
    parent
        .into_iter()
        .flat_map(|parent| context.children(parent.id()))
        .any(|child| {
            child.node_data().meta.decl_id.0.rsplit('/').next() == Some(field)
                && child
                    .as_any()
                    .downcast_ref::<Parameter>()
                    .is_some_and(|parameter| matches!(&parameter.value, ParamValue::Enum(value) if value == group))
        })
}

fn force(kind: &str) -> bool {
    matches!(kind, DIRECTIONAL | VORTEX | forces::FIELD | optical::FORCE)
}

pub(in crate::media) fn selection(context: PresetContext<'_>, node: &dyn Node) -> PresetSubtreeSelection {
    let group = match context.option(GROUP) {
        Some(ParamValue::Enum(group)) if group != TARGETS[0] => Some(group.as_str()),
        _ => None,
    };
    let kind = node.get_type();
    let (category, field) = match kind {
        EMITTER | optical::EMITTER => (EMITTERS, Some((Some("emission"), "group"))),
        groups::EMITTER_GROUP => {
            let matches = group.is_none_or(|group| {
                context.children(node.id()).any(|child| {
                    child.node_data().meta.decl_id.0 == "template"
                        && matches_group(context, child, Some("emission"), "group", group)
                })
            });
            return if enabled(context, EMITTERS, true) && matches {
                Include
            } else {
                Exclude
            };
        }
        groups::FORCE_GROUP => {
            return if !enabled(context, FORCES, true) {
                Exclude
            } else if group.is_none_or(|group| all_forces_match(context, node, group)) {
                Include
            } else {
                Descendants
            };
        }
        kind if force(kind) => (FORCES, Some((Some("physics"), "target"))),
        "mapgyver.particle.camera" => (CAMERAS, None),
        LIGHT | groups::LIGHT_GROUP => (LIGHTS, None),
        behavior::INSTANCE => (BEHAVIORS, Some((None, "target"))),
        behavior::DEFINITION => (BEHAVIORS, None),
        PARTICLES => (SETTINGS, None),
        FOLDER => {
            return if group.is_none() && CATEGORIES.iter().all(|(name, _)| enabled(context, name, true)) {
                Include
            } else {
                Descendants
            };
        }
        groups::PATTERN | groups::PATTERN_LAYER => {
            // A Force Group's shared layout also affects forces outside the selected group.
            if let Some(group) = group
                && let Some(parent) = node.node_data().parent.and_then(|id| context.node(id))
                && parent.get_type() == groups::FORCE_GROUP
                && !all_forces_match(context, parent, group)
            {
                return Exclude;
            }
            return Include;
        }
        _ => return Include,
    };
    if enabled(context, category, true)
        && group
            .is_none_or(|group| field.is_some_and(|(folder, field)| matches_group(context, node, folder, field, group)))
    {
        Include
    } else {
        Exclude
    }
}

fn all_forces_match(context: PresetContext<'_>, group_node: &dyn Node, group: &str) -> bool {
    context
        .children(group_node.id())
        .filter(|child| force(child.get_type()))
        .all(|child| matches_group(context, child, Some("physics"), "target", group))
}
