//! Shared parameter selection for MapGyver's native aggregate preset providers.

use golden_core::{
    node::Node,
    parameter::{ParamValue, ParameterConstraints},
    presets::{PresetContext, PresetOption},
};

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
