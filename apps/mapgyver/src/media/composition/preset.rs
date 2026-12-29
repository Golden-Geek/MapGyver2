use crate::media::preset_provider::{parameters, selected, toggle};
use golden_core::presets::{
    NodeEnablementPreset, ParameterPresetProvider, PresetCapture, PresetContext, PresetDeclaration, PresetOption,
    PresetPreparation, PresetPreview, PresetProvider,
};

pub(super) static PLACEMENT_PROVIDER: PlacementProvider = PlacementProvider;
pub(super) struct PlacementProvider;

const TRANSFORM: &[&str] = &[
    "parameters/position",
    "parameters/scale",
    "parameters/rotation_degrees",
    "parameters/pivot",
];
const APPEARANCE: &[&str] = &["parameters/opacity", "parameters/blend"];

fn options() -> [PresetOption; 2] {
    [
        toggle("transform", "Transform", true),
        toggle("appearance", "Appearance", true),
    ]
}

fn selected_parameters(context: PresetContext<'_>) -> impl Iterator<Item = PresetContext<'_>> {
    let [transform, appearance] = options();
    let transform = selected(context, &transform);
    let appearance = selected(context, &appearance);
    parameters(context, context.source())
        .filter(move |parameter| {
            let declaration = parameter.node_data().meta.decl_id.0.as_str();
            (transform && TRANSFORM.contains(&declaration)) || (appearance && APPEARANCE.contains(&declaration))
        })
        .filter_map(move |parameter| context.for_source(parameter.id()))
}

impl PresetProvider for PlacementProvider {
    fn declare(&self, context: PresetContext<'_>) -> Result<PresetDeclaration, String> {
        let mut declaration = PresetDeclaration {
            options: options().into(),
            ..Default::default()
        };
        declaration
            .targets
            .extend(NodeEnablementPreset::declare(context.source(), "Enabled"));
        for context in selected_parameters(context) {
            declaration
                .targets
                .extend(ParameterPresetProvider.declare(context)?.targets);
        }
        Ok(declaration)
    }

    fn capture(&self, context: PresetContext<'_>) -> Result<Vec<PresetCapture>, String> {
        let mut captured = Vec::new();
        captured.extend(NodeEnablementPreset::capture(context.source()));
        for context in selected_parameters(context) {
            captured.extend(ParameterPresetProvider.capture(context)?);
        }
        Ok(captured)
    }

    fn prepare(
        &self,
        context: PresetContext<'_>,
        resolved: &PresetCapture,
    ) -> Result<Option<PresetPreparation>, String> {
        if resolved.target.is_node_enablement() {
            return NodeEnablementPreset::prepare(context.source(), resolved);
        }
        let Some(id) = context.resolve(resolved.target.node) else {
            return Ok(None);
        };
        let Some(parameter) = parameters(context, context.source()).find(|parameter| parameter.id() == id) else {
            return Err("preset target belongs to another placement".into());
        };
        let declaration = parameter.node_data().meta.decl_id.0.as_str();
        if !(TRANSFORM.contains(&declaration) || APPEARANCE.contains(&declaration)) {
            return Err("preset target is outside the placement's exposed settings".into());
        }
        let context = context
            .for_source(id)
            .ok_or("placement preset parameter is unavailable")?;
        ParameterPresetProvider.prepare(context, resolved)
    }

    fn preview(&self, context: PresetContext<'_>, resolved: &PresetCapture) -> PresetPreview {
        ParameterPresetProvider.preview(context, resolved)
    }
}
