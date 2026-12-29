use super::protocol::{VideoEdit, VideoPlaybackMode};
use crate::media::{
    MediaNode,
    preset_provider::{
        OUTPUT_SETTINGS, output_options, parameters, resolve_output_exclusions, resolve_outputs, selected, toggle,
    },
};
use golden_core::{
    edit::Edit,
    parameter::{ParamValue, ParameterEventBehaviour},
    presets::{
        NodeEnablementPreset, ParameterPresetProvider, PresetAction, PresetActionKey, PresetActionTime, PresetCapture,
        PresetContext, PresetDeclaration, PresetOption, PresetPreparation, PresetPreview, PresetProvider,
        PresetRecallTransition, PresetTarget, PresetTargetDeclaration, ResolvedPresetTarget,
    },
};

pub(in crate::media) static VIDEO_PROVIDER: VideoProvider = VideoProvider;
pub(in crate::media) struct VideoProvider;

const POSITION: &str = "video-position";
const MODE: &str = "video-playback";
const SETTINGS: &[&str] = &[
    "parameters/video_start_ms",
    "parameters/video_end_ms",
    "parameters/video_speed",
    "parameters/video_looping",
    "parameters/video_loop_start_ms",
    "parameters/video_auto_smooth_loop_ms",
];
const POLICY: &[&str] = &[
    "parameters/video_play_at_load",
    "parameters/video_on_activate",
    "parameters/video_on_deactivate",
];

fn options() -> [PresetOption; 3] {
    [
        toggle("transport", "Transport settings", true),
        toggle("activation", "Activation policy", false),
        toggle("playback", "Playback state", false),
    ]
}

fn media(context: PresetContext<'_>) -> Result<&MediaNode, String> {
    context
        .source()
        .as_any()
        .downcast_ref::<MediaNode>()
        .ok_or("Video source is missing".into())
}

fn selected_parameters(context: PresetContext<'_>) -> impl Iterator<Item = PresetContext<'_>> {
    let [settings, policy, _] = options();
    let settings = selected(context, &settings);
    let policy = selected(context, &policy);
    parameters(context, context.source())
        .filter(move |parameter| {
            let declaration = parameter.node_data().meta.decl_id.0.as_str();
            (settings && SETTINGS.contains(&declaration)) || (policy && POLICY.contains(&declaration))
        })
        .filter_map(move |parameter| context.for_source(parameter.id()))
}

fn playback_target(context: PresetContext<'_>, aspect: &'static str) -> PresetTarget {
    PresetTarget {
        node: context.source().node_data().meta.uuid,
        aspect: Some(aspect.into()),
    }
}

fn playback_action_key(target: PresetTarget) -> PresetActionKey {
    PresetActionKey {
        target,
        name: "video-transport".into(),
    }
}

fn prepare_video(
    context: PresetContext<'_>,
    resolved: &PresetCapture,
    after_seek: bool,
) -> Result<Option<PresetPreparation>, String> {
    if OUTPUT_SETTINGS.includes(context, &resolved.target) {
        return OUTPUT_SETTINGS.prepare(context, resolved);
    }
    if resolved.target.is_node_enablement() {
        return NodeEnablementPreset::prepare(context.source(), resolved);
    }
    let source = media(context)?;
    let Some(aspect) = resolved.target.aspect.as_deref() else {
        let Some(id) = context.resolve(resolved.target.node) else {
            return Ok(None);
        };
        let exposed = parameters(context, context.source()).any(|parameter| {
            let declaration = parameter.node_data().meta.decl_id.0.as_str();
            parameter.id() == id && (SETTINGS.contains(&declaration) || POLICY.contains(&declaration))
        });
        if !exposed {
            return Err("target is outside the Video's exposed preset parameters".into());
        }
        return ParameterPresetProvider.prepare(context, resolved);
    };
    if resolved.target.node != context.source().node_data().meta.uuid {
        return Err("playback target belongs to another Video".into());
    }
    let edit = match (aspect, resolved.value.value()) {
        (POSITION, ParamValue::Float(position_ms)) if (0.0..=9_000_000_000_000.0).contains(position_ms) => {
            VideoEdit::Seek {
                position_ms: *position_ms,
            }
        }
        (MODE, ParamValue::Enum(mode)) => match mode.as_str() {
            "Playing" => VideoEdit::Play,
            "Paused" => VideoEdit::Pause,
            "Stopped" => VideoEdit::Stop,
            _ => return Err("unknown recalled Video playback mode".into()),
        },
        _ => return Err("invalid Video playback state".into()),
    };
    let values = source.video_parameter_values(&edit);
    let after = if after_seek && aspect == MODE {
        vec![playback_action_key(playback_target(context, POSITION))]
    } else {
        Vec::new()
    };
    Ok(Some(PresetPreparation::Actions {
        authored: Vec::new(),
        timed: vec![PresetAction {
            key: playback_action_key(resolved.target.clone()),
            after,
            time: PresetActionTime::Start,
            execute: Box::new(move |_, edits| {
                edits.extend(values.iter().map(|(node, value)| Edit::SetParam {
                    node: *node,
                    value: value.clone(),
                    behaviour: ParameterEventBehaviour::Append,
                }));
            }),
        }],
    }))
}

impl PresetProvider for VideoProvider {
    fn group_options(&self, _: PresetContext<'_>) -> Vec<PresetOption> {
        output_options(false)
    }

    fn declare(&self, context: PresetContext<'_>) -> Result<PresetDeclaration, String> {
        let mut declaration = PresetDeclaration {
            options: options().into(),
            ..Default::default()
        };
        declaration
            .targets
            .extend(NodeEnablementPreset::declare(context.source(), "Enabled"));
        for parameter in selected_parameters(context) {
            declaration
                .targets
                .extend(ParameterPresetProvider.declare(parameter)?.targets);
        }
        declaration.targets.extend(OUTPUT_SETTINGS.declare(context)?.targets);
        if selected(context, &options()[2]) {
            for (aspect, label) in [(POSITION, "Playback position"), (MODE, "Playback mode")] {
                declaration.targets.push(PresetTargetDeclaration {
                    target: playback_target(context, aspect),
                    label: label.into(),
                    default: None,
                });
            }
        }
        Ok(declaration)
    }

    fn capture(&self, context: PresetContext<'_>) -> Result<Vec<PresetCapture>, String> {
        let mut captured = Vec::new();
        captured.extend(NodeEnablementPreset::capture(context.source()));
        for parameter in selected_parameters(context) {
            captured.extend(ParameterPresetProvider.capture(parameter)?);
        }
        captured.extend(OUTPUT_SETTINGS.capture(context)?);
        if selected(context, &options()[2]) {
            let (position, mode) = media(context)?.video_preset_observation()?;
            let mode = match mode {
                VideoPlaybackMode::Playing => "Playing",
                VideoPlaybackMode::Paused => "Paused",
                VideoPlaybackMode::Stopped => "Stopped",
            };
            for (aspect, value) in [
                (POSITION, ParamValue::Float(position)),
                (MODE, ParamValue::Enum(mode.into())),
            ] {
                captured.push(PresetCapture {
                    target: playback_target(context, aspect),
                    value: value.into(),
                });
            }
        }
        Ok(captured)
    }

    fn resolve(
        &self,
        context: PresetContext<'_>,
        captured: &[PresetCapture],
        emit: &mut dyn FnMut(&PresetTarget, &PresetCapture) -> Result<(), String>,
    ) -> Result<(), String> {
        resolve_outputs(context, captured, emit)
    }

    fn resolve_exclusions(
        &self,
        context: PresetContext<'_>,
        excluded: &[PresetTarget],
        emit: &mut dyn FnMut(&PresetTarget, &PresetTarget) -> Result<(), String>,
    ) -> Result<(), String> {
        resolve_output_exclusions(context, excluded, emit)
    }

    fn prepare(
        &self,
        context: PresetContext<'_>,
        resolved: &PresetCapture,
    ) -> Result<Option<PresetPreparation>, String> {
        prepare_video(context, resolved, false)
    }

    fn prepare_member(
        &self,
        context: PresetContext<'_>,
        _transition: PresetRecallTransition<'_>,
        rows: &[&ResolvedPresetTarget],
        emit: &mut dyn FnMut(PresetPreparation) -> Result<(), String>,
    ) -> Result<(), String> {
        let after_seek = rows.iter().any(|row| row.target == playback_target(context, POSITION));
        for row in rows {
            let capture = PresetCapture {
                target: row.target.clone(),
                value: row
                    .entry
                    .value()
                    .expect("live preset destination supplies a value")
                    .clone(),
            };
            emit(prepare_video(context, &capture, after_seek)?.ok_or("Video preset destination is missing")?)?;
        }
        Ok(())
    }

    fn preview(&self, context: PresetContext<'_>, resolved: &PresetCapture) -> PresetPreview {
        if resolved.target.aspect.is_none() || resolved.target.is_node_enablement() {
            return ParameterPresetProvider.preview(context, resolved);
        }
        let summary = match (resolved.target.aspect.as_deref(), resolved.value.value()) {
            (Some(POSITION), ParamValue::Float(ms)) => Some(format!("Seek to {:.3} s", ms / 1000.0)),
            (Some(MODE), ParamValue::Enum(mode)) => Some(format!("Playback {mode}")),
            _ => None,
        };
        PresetPreview { value: None, summary }
    }
}
