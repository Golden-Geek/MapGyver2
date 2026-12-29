//! Capture filters for owned media settings and shared helpers for specialized providers.

use golden_core::{
    node::Node,
    parameter::{ParamValue, ParameterConstraints},
    presets::{
        AuthoredSettingsPreset, PresetCapture, PresetContext, PresetOption, PresetSubtreeSelection, PresetTarget,
    },
};

use PresetSubtreeSelection::{Descendants, Exclude, Include};

const CHANNELS: &str = "capture_channels";
const EFFECTS: &str = "capture_fx";
const SETTINGS: &str = "capture_media_parameters";
const ENABLEMENT: &str = "capture_media_enablement";
const TIMELINE: &str = "capture_timeline";

pub(super) fn enabled(context: PresetContext<'_>, name: &str, default: bool) -> bool {
    context
        .option(name)
        .map_or(default, |value| *value == ParamValue::Bool(true))
}

fn section(enabled: bool) -> PresetSubtreeSelection {
    if enabled { Include } else { Exclude }
}

pub(crate) fn output_options(default: bool) -> Vec<PresetOption> {
    vec![toggle(CHANNELS, "Channels", default), toggle(EFFECTS, "FX", default)]
}

fn media_selection(context: PresetContext<'_>, node: &dyn Node) -> PresetSubtreeSelection {
    if node.id() == context.source().id() {
        return if enabled(context, ENABLEMENT, true) {
            Include
        } else {
            Descendants
        };
    }
    if node.node_data().parent == Some(context.source().id()) {
        match node.node_data().meta.decl_id.0.as_str() {
            "channels" => return section(enabled(context, CHANNELS, true)),
            "fx" => return section(enabled(context, EFFECTS, true)),
            "parameters" => return section(enabled(context, SETTINGS, true)),
            "timeline" => return section(enabled(context, TIMELINE, true)),
            _ => {}
        }
    }
    super::particle::preset::selection(context, node)
}

pub(super) static MEDIA_PROVIDER: AuthoredSettingsPreset =
    AuthoredSettingsPreset::new(media_selection).with_group_options(media_options);

/// Supplemental channel and FX slots for providers that own their main media behavior.
pub(crate) static OUTPUT_SETTINGS: AuthoredSettingsPreset = AuthoredSettingsPreset::new(output_selection);

fn output_selection(context: PresetContext<'_>, node: &dyn Node) -> PresetSubtreeSelection {
    let source = context.source().id();
    if node.id() == source {
        return Descendants;
    }
    if node.node_data().parent == Some(source) {
        return section(match node.node_data().meta.decl_id.0.as_str() {
            "channels" => enabled(context, CHANNELS, false),
            "fx" => enabled(context, EFFECTS, false),
            _ => false,
        });
    }
    section(!crate::matrix::preset::owns_element(node))
}

/// Keep pre-existing specialized slots and apply the group filters to the supplemental slots.
fn output_slot_enabled(context: PresetContext<'_>, target: &PresetTarget) -> bool {
    let Some(mut node) = context.resolve(target.node).and_then(|id| context.node(id)) else {
        return true;
    };
    let source = context.source().id();
    let mut matrix_element = false;
    while node.id() != source {
        matrix_element |= crate::matrix::preset::owns_element(node);
        let Some(parent) = node.node_data().parent else {
            return false;
        };
        if parent == source {
            return match node.node_data().meta.decl_id.0.as_str() {
                "channels" if matrix_element => true,
                "channels" | "fx" => OUTPUT_SETTINGS.includes(context, target),
                _ => true,
            };
        }
        let Some(parent) = context.node(parent) else {
            return false;
        };
        node = parent;
    }
    true
}

pub(crate) fn resolve_outputs(
    context: PresetContext<'_>,
    captured: &[PresetCapture],
    emit: &mut dyn FnMut(&PresetTarget, &PresetCapture) -> Result<(), String>,
) -> Result<(), String> {
    for value in captured
        .iter()
        .filter(|value| output_slot_enabled(context, &value.target))
    {
        emit(&value.target, value)?;
    }
    Ok(())
}

pub(crate) fn resolve_output_exclusions(
    context: PresetContext<'_>,
    excluded: &[PresetTarget],
    emit: &mut dyn FnMut(&PresetTarget, &PresetTarget) -> Result<(), String>,
) -> Result<(), String> {
    for target in excluded.iter().filter(|target| output_slot_enabled(context, target)) {
        emit(target, target)?;
    }
    Ok(())
}

fn media_options(context: PresetContext<'_>) -> Vec<PresetOption> {
    let reference = context.source().get_type() == "mapgyver.media.reference";
    let mut options = if reference {
        vec![
            toggle(EFFECTS, "FX", true),
            toggle(SETTINGS, "Reference Parameters", true),
        ]
    } else {
        let mut options = output_options(true);
        options.push(toggle(SETTINGS, "Media Parameters", true));
        options
    };
    if context.source().node_data().meta.can_be_disabled {
        options.push(toggle(ENABLEMENT, "Media Enablement", true));
    }
    for child in context.children(context.source().id()) {
        match child.node_data().meta.decl_id.0.as_str() {
            "particle_scene" => options.extend(super::particle::preset::options()),
            "timeline" => options.push(toggle(TIMELINE, "Timeline", true)),
            _ => {}
        }
    }
    options
}

pub(crate) fn toggle(name: &'static str, label: &'static str, default: bool) -> PresetOption {
    PresetOption {
        name,
        label,
        default: ParamValue::Bool(default),
        constraints: ParameterConstraints::default(),
    }
}

pub(crate) fn selected(context: PresetContext<'_>, option: &PresetOption) -> bool {
    matches!(
        context.option(option.name).unwrap_or(&option.default),
        ParamValue::Bool(true)
    )
}

pub(crate) fn parameters<'a>(
    context: PresetContext<'a>,
    owner: &dyn Node,
) -> impl Iterator<Item = &'a dyn Node> + use<'a> {
    let mut child = context
        .children(owner.id())
        .find(|child| child.node_data().meta.decl_id.0 == "parameters")
        .and_then(|folder| folder.node_data().first_child);
    std::iter::from_fn(move || {
        let parameter = context.node(child?)?;
        child = parameter.node_data().next_sibling;
        Some(parameter)
    })
}
