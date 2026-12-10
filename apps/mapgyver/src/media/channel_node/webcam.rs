//! Webcam capture selection and per-property overrides backed by Golden declarations.
use super::ChannelNode;
use crate::app::AppEngine;
use crate::media::webcam::{WebcamControl, WebcamControlValue, WebcamMode, WebcamSettings};
use golden_core::{
    edit::Edit,
    engine::{ProjectNodeMeta, ProjectNodeRecord},
    node::{DeclId, Node, NodeId, NodeMetaPatch, NodeUuid, ParameterHandle, ParameterValidationContext},
    parameter::{Enum, ParamValue, ParameterEnumOption, ParameterEnumOptions, ParameterEventBehaviour},
};
use std::borrow::Cow;

const DEVICE: &str = "Device setting";
const AUTO: &str = "Auto";
const MANUAL: &str = "Manual";

const CONTROLS: [(WebcamControl, &str, &str); 16] = [
    (WebcamControl::Brightness, "webcam_brightness", "Brightness"),
    (WebcamControl::Contrast, "webcam_contrast", "Contrast"),
    (WebcamControl::Hue, "webcam_hue", "Hue"),
    (WebcamControl::Saturation, "webcam_saturation", "Saturation"),
    (WebcamControl::Sharpness, "webcam_sharpness", "Sharpness"),
    (WebcamControl::Gamma, "webcam_gamma", "Gamma"),
    (WebcamControl::WhiteBalance, "webcam_white_balance", "White Balance"),
    (
        WebcamControl::BacklightCompensation,
        "webcam_backlight_compensation",
        "Backlight Compensation",
    ),
    (WebcamControl::Gain, "webcam_gain", "Gain"),
    (WebcamControl::Exposure, "webcam_exposure", "Exposure"),
    (WebcamControl::Focus, "webcam_focus", "Focus"),
    (WebcamControl::Zoom, "webcam_zoom", "Zoom"),
    (WebcamControl::Pan, "webcam_pan", "Pan"),
    (WebcamControl::Tilt, "webcam_tilt", "Tilt"),
    (WebcamControl::Roll, "webcam_roll", "Roll"),
    (WebcamControl::Iris, "webcam_iris", "Iris"),
];

#[derive(Default)]
pub(super) struct Discovery {
    #[cfg(webcam_runtime)]
    waker: Option<std::sync::Arc<golden_core::engine::NodeWaker>>,
    #[cfg(webcam_runtime)]
    device: String,
    #[cfg(webcam_runtime)]
    controls: Vec<crate::media::webcam::WebcamControlInfo>,
}

fn option(id: &str, label: impl Into<String>) -> ParameterEnumOption {
    ParameterEnumOption {
        variant_id: id.into(),
        value: ParamValue::Enum(id.into()),
        label: label.into(),
        tags: Vec::new(),
        ordering: None,
    }
}

impl ChannelNode {
    pub(super) fn webcam_control_options(&self) -> ParameterEnumOptions {
        crate::parameters::enum_options(&[DEVICE, AUTO, MANUAL]).into()
    }

    pub(super) fn webcam_device_options(&self) -> ParameterEnumOptions {
        vec![option("", "No camera selected")].into()
    }

    pub(super) fn webcam_capture_mode_options(&self) -> ParameterEnumOptions {
        vec![option("", "Automatic")].into()
    }

    #[cfg(webcam_runtime)]
    pub(super) fn start_webcam_discovery(&mut self, ctx: &mut golden_core::process_ctx::ProcessCtx) {
        self.webcam_discovery.waker = ctx.node_waker().ok().map(std::sync::Arc::new);
        if let Some(waker) = &self.webcam_discovery.waker {
            crate::media::webcam::capture::watch_catalog(waker);
        }
        self.sync_webcam_options(ctx);
    }

    #[cfg(webcam_runtime)]
    pub(super) fn sync_webcam_options(&mut self, ctx: &mut golden_core::process_ctx::ProcessCtx) {
        let Ok(settings) = self.webcam_capture_settings(None) else {
            return;
        };
        let catalog = crate::media::webcam::capture::catalog(&settings, false);
        let device = self.webcam_device.get_ref().as_str();
        self.webcam_discovery.device = device.to_owned();
        self.webcam_discovery.controls = catalog.controls;

        let mut devices = self.webcam_device_options().as_slice().to_vec();
        devices.extend(catalog.devices.iter().map(|camera| option(&camera.id, &camera.name)));
        if !device.is_empty() && !catalog.devices.iter().any(|camera| camera.id == device) {
            devices.push(option(device, "Selected camera (unavailable)"));
        }
        let mut modes = self.webcam_capture_mode_options().as_slice().to_vec();
        modes.extend(catalog.modes.iter().map(|mode| option(&mode.key(), mode.label())));
        if let Some(mode) = settings.mode.filter(|mode| !catalog.modes.contains(mode)) {
            modes.push(option(&mode.key(), format!("{} (unavailable)", mode.label())));
        }
        let publish = |ctx: &mut golden_core::process_ctx::ProcessCtx,
                       field: &ParameterHandle<Enum>,
                       mut options: Vec<ParameterEnumOption>| {
            for (index, option) in options.iter_mut().enumerate() {
                option.ordering = Some(index as i32);
            }
            let options = ParameterEnumOptions::from(options);
            let id = field.id();
            if let Some(node) = ctx.tree_snapshot().and_then(|tree| tree.node(id))
                && node
                    .param_constraints
                    .as_ref()
                    .is_some_and(|constraints| constraints.enum_options != options)
            {
                ctx.edits.push_from(
                    self.id(),
                    Edit::SetParamEnumOptions {
                        node: id,
                        expected_uuid: node.uuid,
                        expected_value: ParamValue::Enum(field.get_ref().as_str().into()),
                        selected_value: None,
                        options,
                    },
                );
            }
        };
        publish(ctx, &self.webcam_device, devices);
        publish(ctx, &self.webcam_capture_mode, modes);
        for (control, _, _) in CONTROLS {
            let (field, _) = self.webcam_control(control);
            let selected = field.get_ref().as_str();
            let mut options = vec![option(DEVICE, DEVICE)];
            if let Some(info) = self
                .webcam_discovery
                .controls
                .iter()
                .find(|info| info.control == control)
            {
                options[0].tags.push("webcam-supported".into());
                if info.supports_auto || selected == AUTO {
                    options.push(option(AUTO, AUTO));
                }
                if info.supports_manual || selected == MANUAL {
                    options.push(option(MANUAL, MANUAL));
                }
            } else {
                options.extend([option(AUTO, AUTO), option(MANUAL, MANUAL)]);
            }
            publish(ctx, field, options);
        }
    }

    #[cfg(webcam_runtime)]
    pub(super) fn normalize_webcam_value(&self, change: &ParameterValidationContext<'_>) -> Option<ParamValue> {
        if self.kind() != crate::media::protocol::MediaKind::Webcam || self.webcam_device_changing(change) {
            return None;
        }
        let ParamValue::Int(value) = *change.value else {
            return None;
        };
        let control = CONTROLS
            .iter()
            .find(|&&(control, _, _)| self.webcam_control(control).1.id() == change.parameter)?
            .0;
        let info = self.webcam_control_info(control)?;
        let min = i64::from(info.minimum);
        let step = i64::from(info.step.max(1));
        let max_steps = (i64::from(info.maximum) - min) / step;
        let steps = ((i64::from(value) - min + step / 2) / step).clamp(0, max_steps);
        let normalized = (min + steps * step) as i32;
        (normalized != value).then_some(ParamValue::Int(normalized))
    }

    #[cfg(webcam_runtime)]
    fn webcam_control_info(&self, control: WebcamControl) -> Option<&crate::media::webcam::WebcamControlInfo> {
        (self.webcam_device.get_ref().as_str() == self.webcam_discovery.device)
            .then(|| {
                self.webcam_discovery
                    .controls
                    .iter()
                    .find(|info| info.control == control)
            })
            .flatten()
    }

    fn webcam_device_changing(&self, change: &ParameterValidationContext<'_>) -> bool {
        matches!(change.proposed_value(self.webcam_device.id()),
            Some(ParamValue::Enum(device)) if device != self.webcam_device.get_ref().as_str())
    }

    pub(super) fn webcam_companion_changes(
        &self,
        change: &ParameterValidationContext<'_>,
    ) -> Vec<(NodeId, ParamValue)> {
        if change.parameter == self.webcam_device.id() && self.webcam_device_changing(change) {
            // Plain Camera edits reset the old device's capture selection and overrides in the
            // same history entry. An explicit atomic configuration may supply replacements.
            let reset = std::iter::once((self.webcam_capture_mode.id(), ParamValue::Enum(String::new()))).chain(
                CONTROLS.iter().flat_map(|&(control, _, _)| {
                    let (mode, value) = self.webcam_control(control);
                    [
                        (mode.id(), ParamValue::Enum(DEVICE.into())),
                        (value.id(), ParamValue::Int(0)),
                    ]
                }),
            );
            return reset.filter(|(id, _)| !change.is_proposed(*id)).collect();
        }
        #[cfg(webcam_runtime)]
        if !self.webcam_device_changing(change) && matches!(change.value, ParamValue::Enum(mode) if mode == MANUAL) {
            for (control, _, _) in CONTROLS {
                let (mode, value) = self.webcam_control(control);
                if mode.id() == change.parameter
                    && mode.get_ref().as_str() == DEVICE
                    && !change.is_proposed(value.id())
                    && let Some(info) = self.webcam_control_info(control)
                {
                    return vec![(value.id(), ParamValue::Int(info.value))];
                }
            }
        }
        Vec::new()
    }

    pub(super) fn validate_webcam_change(&self, change: &ParameterValidationContext<'_>) -> Result<(), String> {
        if [self.webcam_device.id(), self.webcam_capture_mode.id()].contains(&change.parameter) {
            self.webcam_capture_settings(Some(change))?;
        }
        if let ParamValue::Enum(value) = change.value
            && !matches!(value.as_str(), DEVICE | AUTO | MANUAL)
            && CONTROLS
                .iter()
                .any(|&(control, _, _)| self.webcam_control(control).0.id() == change.parameter)
        {
            return Err("Invalid Webcam override mode".into());
        }
        Ok(())
    }

    fn webcam_control(&self, control: WebcamControl) -> (&ParameterHandle<Enum>, &ParameterHandle<i32>) {
        match control {
            WebcamControl::Brightness => (&self.webcam_brightness_mode, &self.webcam_brightness_value),
            WebcamControl::Contrast => (&self.webcam_contrast_mode, &self.webcam_contrast_value),
            WebcamControl::Hue => (&self.webcam_hue_mode, &self.webcam_hue_value),
            WebcamControl::Saturation => (&self.webcam_saturation_mode, &self.webcam_saturation_value),
            WebcamControl::Sharpness => (&self.webcam_sharpness_mode, &self.webcam_sharpness_value),
            WebcamControl::Gamma => (&self.webcam_gamma_mode, &self.webcam_gamma_value),
            WebcamControl::WhiteBalance => (&self.webcam_white_balance_mode, &self.webcam_white_balance_value),
            WebcamControl::BacklightCompensation => (
                &self.webcam_backlight_compensation_mode,
                &self.webcam_backlight_compensation_value,
            ),
            WebcamControl::Gain => (&self.webcam_gain_mode, &self.webcam_gain_value),
            WebcamControl::Exposure => (&self.webcam_exposure_mode, &self.webcam_exposure_value),
            WebcamControl::Focus => (&self.webcam_focus_mode, &self.webcam_focus_value),
            WebcamControl::Zoom => (&self.webcam_zoom_mode, &self.webcam_zoom_value),
            WebcamControl::Pan => (&self.webcam_pan_mode, &self.webcam_pan_value),
            WebcamControl::Tilt => (&self.webcam_tilt_mode, &self.webcam_tilt_value),
            WebcamControl::Roll => (&self.webcam_roll_mode, &self.webcam_roll_value),
            WebcamControl::Iris => (&self.webcam_iris_mode, &self.webcam_iris_value),
        }
    }

    fn webcam_control_folder(&self, engine: &AppEngine, control: WebcamControl) -> Option<NodeId> {
        engine
            .nodes
            .get(self.webcam_control(control).0.id())?
            .node_data()
            .parent
    }

    fn webcam_capture_ids(&self) -> [NodeId; 3] {
        [
            self.webcam_device.id(),
            self.webcam_capture_mode.id(),
            self.webcam_flip.id(),
        ]
    }

    pub(super) fn is_webcam_parameter(&self, parameter: NodeId) -> bool {
        self.webcam_capture_ids().contains(&parameter)
            || CONTROLS.iter().any(|&(control, _, _)| {
                let (mode, value) = self.webcam_control(control);
                parameter == mode.id() || parameter == value.id()
            })
    }

    pub(super) fn seed_webcam(&mut self, settings: WebcamSettings) {
        self.webcam_device = ParameterHandle::new(Enum::new(settings.device.unwrap_or_default()));
        self.webcam_capture_mode = ParameterHandle::new(Enum::new(
            settings.mode.as_ref().map(WebcamMode::key).unwrap_or_default(),
        ));
        self.webcam_flip = ParameterHandle::new(settings.flip);
        self.webcam_initial_controls = settings.controls.keys().copied().collect();
        for (control, settings) in settings.controls {
            let (mode, value) = control_values(settings);
            match control {
                WebcamControl::Brightness => {
                    self.webcam_brightness_mode = ParameterHandle::new(Enum::new(mode));
                    self.webcam_brightness_value = ParameterHandle::new(value.unwrap_or_default());
                }
                WebcamControl::Contrast => {
                    self.webcam_contrast_mode = ParameterHandle::new(Enum::new(mode));
                    self.webcam_contrast_value = ParameterHandle::new(value.unwrap_or_default());
                }
                WebcamControl::Hue => {
                    self.webcam_hue_mode = ParameterHandle::new(Enum::new(mode));
                    self.webcam_hue_value = ParameterHandle::new(value.unwrap_or_default());
                }
                WebcamControl::Saturation => {
                    self.webcam_saturation_mode = ParameterHandle::new(Enum::new(mode));
                    self.webcam_saturation_value = ParameterHandle::new(value.unwrap_or_default());
                }
                WebcamControl::Sharpness => {
                    self.webcam_sharpness_mode = ParameterHandle::new(Enum::new(mode));
                    self.webcam_sharpness_value = ParameterHandle::new(value.unwrap_or_default());
                }
                WebcamControl::Gamma => {
                    self.webcam_gamma_mode = ParameterHandle::new(Enum::new(mode));
                    self.webcam_gamma_value = ParameterHandle::new(value.unwrap_or_default());
                }
                WebcamControl::WhiteBalance => {
                    self.webcam_white_balance_mode = ParameterHandle::new(Enum::new(mode));
                    self.webcam_white_balance_value = ParameterHandle::new(value.unwrap_or_default());
                }
                WebcamControl::BacklightCompensation => {
                    self.webcam_backlight_compensation_mode = ParameterHandle::new(Enum::new(mode));
                    self.webcam_backlight_compensation_value = ParameterHandle::new(value.unwrap_or_default());
                }
                WebcamControl::Gain => {
                    self.webcam_gain_mode = ParameterHandle::new(Enum::new(mode));
                    self.webcam_gain_value = ParameterHandle::new(value.unwrap_or_default());
                }
                WebcamControl::Exposure => {
                    self.webcam_exposure_mode = ParameterHandle::new(Enum::new(mode));
                    self.webcam_exposure_value = ParameterHandle::new(value.unwrap_or_default());
                }
                WebcamControl::Focus => {
                    self.webcam_focus_mode = ParameterHandle::new(Enum::new(mode));
                    self.webcam_focus_value = ParameterHandle::new(value.unwrap_or_default());
                }
                WebcamControl::Zoom => {
                    self.webcam_zoom_mode = ParameterHandle::new(Enum::new(mode));
                    self.webcam_zoom_value = ParameterHandle::new(value.unwrap_or_default());
                }
                WebcamControl::Pan => {
                    self.webcam_pan_mode = ParameterHandle::new(Enum::new(mode));
                    self.webcam_pan_value = ParameterHandle::new(value.unwrap_or_default());
                }
                WebcamControl::Tilt => {
                    self.webcam_tilt_mode = ParameterHandle::new(Enum::new(mode));
                    self.webcam_tilt_value = ParameterHandle::new(value.unwrap_or_default());
                }
                WebcamControl::Roll => {
                    self.webcam_roll_mode = ParameterHandle::new(Enum::new(mode));
                    self.webcam_roll_value = ParameterHandle::new(value.unwrap_or_default());
                }
                WebcamControl::Iris => {
                    self.webcam_iris_mode = ParameterHandle::new(Enum::new(mode));
                    self.webcam_iris_value = ParameterHandle::new(value.unwrap_or_default());
                }
            }
        }
    }

    pub(super) fn webcam_capture_settings(
        &self,
        change: Option<&ParameterValidationContext<'_>>,
    ) -> Result<WebcamSettings, String> {
        let selection =
            |field: &ParameterHandle<Enum>| match change.and_then(|change| change.proposed_value(field.id())) {
                Some(ParamValue::Enum(value)) => value.clone(),
                _ => field.get_ref().as_str().into(),
            };
        let device = selection(&self.webcam_device);
        let mode = selection(&self.webcam_capture_mode);
        let settings = WebcamSettings {
            device: (!device.is_empty()).then_some(device),
            mode: if mode.is_empty() {
                None
            } else {
                Some(WebcamMode::from_key(&mode).ok_or("Invalid Webcam capture mode")?)
            },
            flip: self.webcam_flip.get(),
            ..Default::default()
        };
        settings.validate()?;
        Ok(settings)
    }

    pub(super) fn webcam_settings(&self, engine: &AppEngine) -> WebcamSettings {
        let mut settings = self
            .webcam_capture_settings(None)
            .expect("validated Webcam capture settings");
        if settings.device.is_some() {
            for (control, _, _) in CONTROLS {
                if self
                    .webcam_control_folder(engine, control)
                    .and_then(|id| engine.nodes.get(id))
                    .is_some_and(|node| node.node_data().meta.enabled)
                {
                    let (mode, value) = self.webcam_control(control);
                    let setting = match mode.get_ref().as_str() {
                        AUTO => WebcamControlValue::Auto,
                        MANUAL => WebcamControlValue::Manual { value: value.get() },
                        _ => continue,
                    };
                    settings.controls.insert(control, setting);
                }
            }
        }
        settings
    }

    pub(super) fn webcam_edits(&self, engine: &AppEngine, settings: WebcamSettings) -> Result<Vec<Edit>, String> {
        settings.validate()?;
        let device_changed = settings.device.as_deref().unwrap_or_default() != self.webcam_device.get_ref().as_str();
        let mut values: Vec<_> = self
            .webcam_capture_ids()
            .into_iter()
            .zip(capture_values(&settings))
            .collect();
        let mut edits = Vec::new();
        for (control, _, _) in CONTROLS {
            let node = self
                .webcam_control_folder(engine, control)
                .ok_or("Webcam device setting is not bound")?;
            let was_enabled = engine.nodes.get(node).is_some_and(|node| node.node_data().meta.enabled);
            let setting = settings.controls.get(&control);
            let (mode, value) = self.webcam_control(control);
            if let Some(&setting) = setting {
                let (selection, manual) = control_values(setting);
                values.push((mode.id(), ParamValue::Enum(selection.into())));
                if let Some(manual) = manual.or(device_changed.then_some(0)) {
                    values.push((value.id(), ParamValue::Int(manual)));
                }
            } else if device_changed {
                values.push((mode.id(), ParamValue::Enum(DEVICE.into())));
                values.push((value.id(), ParamValue::Int(0)));
            }
            // An enabled control that hasn't been authored yet still uses the device.
            // A capture selection edit must not switch it off as a side effect.
            let enabled = setting.is_some() || (was_enabled && !device_changed && mode.get_ref().as_str() == DEVICE);
            if enabled != was_enabled {
                edits.push(Edit::PatchMeta {
                    node,
                    patch: NodeMetaPatch {
                        enabled: Some(enabled),
                        ..Default::default()
                    },
                });
            }
        }
        edits.insert(
            0,
            Edit::SetParamsAtomic {
                values,
                behaviour: ParameterEventBehaviour::Append,
            },
        );
        Ok(edits)
    }
}

fn capture_values(settings: &WebcamSettings) -> [ParamValue; 3] {
    [
        ParamValue::Enum(settings.device.clone().unwrap_or_default()),
        ParamValue::Enum(settings.mode.as_ref().map(WebcamMode::key).unwrap_or_default()),
        ParamValue::Bool(settings.flip),
    ]
}

fn control_values(setting: WebcamControlValue) -> (&'static str, Option<i32>) {
    match setting {
        WebcamControlValue::Auto => (AUTO, None),
        WebcamControlValue::Manual { value } => (MANUAL, Some(value)),
    }
}

pub(super) fn migrate(children: &[ProjectNodeRecord]) -> Result<Cow<'_, [ProjectNodeRecord]>, String> {
    let decl = |record: &ProjectNodeRecord, name| record.meta.decl_id.as_ref().is_some_and(|id| id.0 == name);
    let Some(folder) = children.iter().position(|record| decl(record, "parameters")) else {
        return Ok(Cow::Borrowed(children));
    };
    let Some(legacy) = children[folder]
        .children
        .iter()
        .position(|record| decl(record, "parameters/webcam_settings"))
    else {
        return migrate_split_capture(children, folder);
    };
    let mut children = children.to_vec();
    let parameters = &mut children[folder].children;
    let legacy = parameters.remove(legacy);
    let settings = match record_value(&legacy)? {
        Some(ParamValue::Str(value)) => WebcamSettings::parse(&value)?,
        None => return Ok(Cow::Owned(children)),
        _ => return Err("Invalid legacy Webcam settings parameter".into()),
    };
    for (name, value) in ["device", "capture_mode", "flip"]
        .into_iter()
        .zip(capture_values(&settings))
    {
        parameters.push(parameter_record(format!("parameters/webcam_{name}"), value));
    }
    for (control, key, label) in CONTROLS {
        let Some(&setting) = settings.controls.get(&control) else {
            continue;
        };
        let (mode, manual) = control_values(setting);
        let path = format!("parameters/{key}");
        parameters.push(ProjectNodeRecord {
            uuid: NodeUuid(uuid::Uuid::new_v4()),
            node_type: "folder".into(),
            user_role: Default::default(),
            meta: ProjectNodeMeta {
                decl_id: Some(DeclId(path.clone())),
                label: Some(label.into()),
                enabled: Some(true),
                can_be_disabled: Some(true),
                ..Default::default()
            },
            data: None,
            children: vec![
                parameter_record(format!("{path}/{key}_mode"), ParamValue::Enum(mode.into())),
                parameter_record(
                    format!("{path}/{key}_value"),
                    ParamValue::Int(manual.unwrap_or_default()),
                ),
            ],
        });
    }
    Ok(Cow::Owned(children))
}

fn record_value(record: &ProjectNodeRecord) -> Result<Option<ParamValue>, String> {
    record
        .data
        .as_ref()
        .and_then(|data| data.get("value"))
        .map(|value| serde_json::from_value(value.clone()))
        .transpose()
        .map_err(|error| error.to_string())
}

fn migrate_split_capture(
    children: &[ProjectNodeRecord],
    folder: usize,
) -> Result<Cow<'_, [ProjectNodeRecord]>, String> {
    let parameters = &children[folder].children;
    let get = |name| {
        parameters
            .iter()
            .find(|node| node.meta.decl_id.as_ref().is_some_and(|id| id.0 == name))
    };
    let Some(device) = get("parameters/webcam_device").filter(|node| node.node_type == "str") else {
        return Ok(Cow::Borrowed(children));
    };
    let format = get("parameters/webcam_format");
    let value = |name| get(name).map(record_value).transpose().map(Option::flatten);
    let mode = match value("parameters/webcam_format")? {
        Some(ParamValue::Str(format)) if !format.is_empty() => {
            let dimension = |name| match value(name)? {
                None => Ok(1),
                Some(ParamValue::Int(value)) => {
                    u32::try_from(value).map_err(|_| "Invalid legacy Webcam capture mode".to_owned())
                }
                _ => Err("Invalid legacy Webcam capture mode".into()),
            };
            let rate = |name| -> Result<u32, String> {
                match value(name)? {
                    None => Ok(1),
                    Some(ParamValue::Float(value))
                        if (1.0..=f64::from(u32::MAX)).contains(&value) && value.fract() == 0.0 =>
                    {
                        Ok(value as u32)
                    }
                    _ => Err("Invalid legacy Webcam capture mode".into()),
                }
            };
            WebcamMode {
                width: dimension("parameters/webcam_width")?,
                height: dimension("parameters/webcam_height")?,
                fps_numerator: rate("parameters/webcam_fps_numerator")?,
                fps_denominator: rate("parameters/webcam_fps_denominator")?,
                format,
            }
            .key()
        }
        _ => String::new(),
    };
    let device_value = match record_value(device)? {
        Some(ParamValue::Str(value)) => value,
        None => String::new(),
        _ => return Err("Invalid legacy Webcam device parameter".into()),
    };
    let mut camera = device.clone();
    camera.node_type = "enum".into();
    camera.data = Some(serde_json::json!({"value": ParamValue::Enum(device_value)}));
    let mut capture_mode = parameter_record("parameters/webcam_capture_mode".into(), ParamValue::Enum(mode));
    if let Some(format) = format {
        capture_mode.uuid = format.uuid;
    }
    let mut children = children.to_vec();
    let parameters = &mut children[folder].children;
    parameters.retain(|node| {
        !matches!(
            node.meta.decl_id.as_ref().map(|id| id.0.as_str()),
            Some(
                "parameters/webcam_device"
                    | "parameters/webcam_width"
                    | "parameters/webcam_height"
                    | "parameters/webcam_fps_numerator"
                    | "parameters/webcam_fps_denominator"
                    | "parameters/webcam_format"
            )
        )
    });
    parameters.extend([camera, capture_mode]);
    Ok(Cow::Owned(children))
}

fn parameter_record(path: String, value: ParamValue) -> ProjectNodeRecord {
    let node_type = match value {
        ParamValue::Str(_) => "str",
        ParamValue::Int(_) => "int",
        ParamValue::Bool(_) => "bool",
        ParamValue::Enum(_) => "enum",
        _ => unreachable!("only Webcam parameter types"),
    };
    ProjectNodeRecord {
        uuid: NodeUuid(uuid::Uuid::new_v4()),
        node_type: node_type.into(),
        user_role: Default::default(),
        meta: ProjectNodeMeta {
            decl_id: Some(DeclId(path)),
            ..Default::default()
        },
        data: Some(serde_json::json!({ "value": value })),
        children: Vec::new(),
    }
}
