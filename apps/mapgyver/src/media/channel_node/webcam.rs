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

const CONTROLS: [(WebcamControl, &str); 16] = [
    (WebcamControl::Brightness, "webcam_brightness"),
    (WebcamControl::Contrast, "webcam_contrast"),
    (WebcamControl::Hue, "webcam_hue"),
    (WebcamControl::Saturation, "webcam_saturation"),
    (WebcamControl::Sharpness, "webcam_sharpness"),
    (WebcamControl::Gamma, "webcam_gamma"),
    (WebcamControl::WhiteBalance, "webcam_white_balance"),
    (WebcamControl::BacklightCompensation, "webcam_backlight_compensation"),
    (WebcamControl::Gain, "webcam_gain"),
    (WebcamControl::Exposure, "webcam_exposure"),
    (WebcamControl::Focus, "webcam_focus"),
    (WebcamControl::Zoom, "webcam_zoom"),
    (WebcamControl::Pan, "webcam_pan"),
    (WebcamControl::Tilt, "webcam_tilt"),
    (WebcamControl::Roll, "webcam_roll"),
    (WebcamControl::Iris, "webcam_iris"),
];

#[derive(Default)]
pub(super) struct Discovery {
    #[cfg(webcam_runtime)]
    select_initial_device: bool,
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
    pub(super) fn webcam_device_options(&self) -> ParameterEnumOptions {
        vec![option("", "No camera selected")].into()
    }

    pub(super) fn webcam_capture_mode_options(&self) -> ParameterEnumOptions {
        vec![option("", "Automatic")].into()
    }

    #[cfg(webcam_runtime)]
    pub(in crate::media) fn select_initial_webcam(&mut self) {
        self.webcam_discovery.select_initial_device = true;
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
        devices.extend(catalog.devices.iter().map(|camera| {
            let mut item = option(&camera.id, &camera.name);
            if camera.id == device {
                item.tags.extend(CONTROLS.iter().filter_map(|&(control, key)| {
                    self.webcam_control_info(control)
                        .is_some_and(|info| info.supports_manual)
                        .then(|| key.to_owned())
                }));
            }
            item
        }));
        if !device.is_empty() && !catalog.devices.iter().any(|camera| camera.id == device) {
            devices.push(option(device, "Selected camera (unavailable)"));
        }
        let mut modes = self.webcam_capture_mode_options().as_slice().to_vec();
        modes.extend(catalog.modes.iter().map(|mode| option(&mode.key(), mode.label())));
        if let Some(mode) = settings.mode.filter(|mode| !catalog.modes.contains(mode)) {
            modes.push(option(&mode.key(), format!("{} (unavailable)", mode.label())));
        }
        let owner = self.id();
        let publish = |ctx: &mut golden_core::process_ctx::ProcessCtx,
                       field: &ParameterHandle<Enum>,
                       mut options: Vec<ParameterEnumOption>,
                       selected_value: Option<ParamValue>| {
            for (index, option) in options.iter_mut().enumerate() {
                option.ordering = Some(index as i32);
            }
            let options = ParameterEnumOptions::from(options);
            let id = field.id();
            if let Some(node) = ctx.tree_snapshot().and_then(|tree| tree.node(id))
                && (selected_value.is_some()
                    || node
                        .param_constraints
                        .as_ref()
                        .is_some_and(|constraints| constraints.enum_options != options))
            {
                ctx.edits.push_from(
                    owner,
                    Edit::SetParamEnumOptions {
                        node: id,
                        expected_uuid: node.uuid,
                        expected_value: ParamValue::Enum(field.get_ref().as_str().into()),
                        selected_value,
                        options,
                    },
                );
            }
        };
        // Only new media get a default. A completed empty scan also consumes the request, so
        // plugging in a camera later will not change an unassigned channel.
        let initial_device = if self.webcam_discovery.select_initial_device
            && (!device.is_empty()
                || (!catalog.loading
                    && ctx
                        .tree_snapshot()
                        .and_then(|tree| tree.node(self.webcam_device.id()))
                        .is_some()))
        {
            self.webcam_discovery.select_initial_device = false;
            catalog
                .devices
                .first()
                .filter(|_| device.is_empty())
                .map(|camera| ParamValue::Enum(camera.id.clone()))
        } else {
            None
        };
        publish(ctx, &self.webcam_device, devices, initial_device);
        publish(ctx, &self.webcam_capture_mode, modes, None);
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
            .find(|&&(control, _)| self.webcam_control(control).id() == change.parameter)?
            .0;
        let info = self.webcam_control_info(control)?;
        let normalized = info.normalize_manual(value);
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
        let mode = self.webcam_capture_mode.id();
        if change.parameter == self.webcam_device.id()
            && self.webcam_device_changing(change)
            && !change.is_proposed(mode)
        {
            // Capture modes are device-specific. A full configuration can supply its own replacement.
            return vec![(mode, ParamValue::Enum(String::new()))];
        }
        Vec::new()
    }

    pub(super) fn validate_webcam_change(&self, change: &ParameterValidationContext<'_>) -> Result<(), String> {
        if [self.webcam_device.id(), self.webcam_capture_mode.id()].contains(&change.parameter) {
            self.webcam_capture_settings(Some(change))?;
        }
        Ok(())
    }

    fn webcam_control(&self, control: WebcamControl) -> &ParameterHandle<i32> {
        match control {
            WebcamControl::Brightness => &self.webcam_brightness,
            WebcamControl::Contrast => &self.webcam_contrast,
            WebcamControl::Hue => &self.webcam_hue,
            WebcamControl::Saturation => &self.webcam_saturation,
            WebcamControl::Sharpness => &self.webcam_sharpness,
            WebcamControl::Gamma => &self.webcam_gamma,
            WebcamControl::WhiteBalance => &self.webcam_white_balance,
            WebcamControl::BacklightCompensation => &self.webcam_backlight_compensation,
            WebcamControl::Gain => &self.webcam_gain,
            WebcamControl::Exposure => &self.webcam_exposure,
            WebcamControl::Focus => &self.webcam_focus,
            WebcamControl::Zoom => &self.webcam_zoom,
            WebcamControl::Pan => &self.webcam_pan,
            WebcamControl::Tilt => &self.webcam_tilt,
            WebcamControl::Roll => &self.webcam_roll,
            WebcamControl::Iris => &self.webcam_iris,
        }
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
            || CONTROLS
                .iter()
                .any(|&(control, _)| parameter == self.webcam_control(control).id())
    }

    pub(super) fn seed_webcam(&mut self, settings: WebcamSettings) {
        self.webcam_device = ParameterHandle::new(Enum::new(settings.device.unwrap_or_default()));
        self.webcam_capture_mode = ParameterHandle::new(Enum::new(
            settings.mode.as_ref().map(WebcamMode::key).unwrap_or_default(),
        ));
        self.webcam_flip = ParameterHandle::new(settings.flip);
        for (control, setting) in settings.controls {
            let WebcamControlValue::Manual { value } = setting else {
                continue;
            };
            self.webcam_initial_controls.insert(control);
            let field = match control {
                WebcamControl::Brightness => &mut self.webcam_brightness,
                WebcamControl::Contrast => &mut self.webcam_contrast,
                WebcamControl::Hue => &mut self.webcam_hue,
                WebcamControl::Saturation => &mut self.webcam_saturation,
                WebcamControl::Sharpness => &mut self.webcam_sharpness,
                WebcamControl::Gamma => &mut self.webcam_gamma,
                WebcamControl::WhiteBalance => &mut self.webcam_white_balance,
                WebcamControl::BacklightCompensation => &mut self.webcam_backlight_compensation,
                WebcamControl::Gain => &mut self.webcam_gain,
                WebcamControl::Exposure => &mut self.webcam_exposure,
                WebcamControl::Focus => &mut self.webcam_focus,
                WebcamControl::Zoom => &mut self.webcam_zoom,
                WebcamControl::Pan => &mut self.webcam_pan,
                WebcamControl::Tilt => &mut self.webcam_tilt,
                WebcamControl::Roll => &mut self.webcam_roll,
                WebcamControl::Iris => &mut self.webcam_iris,
            };
            *field = ParameterHandle::new(value);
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
            for (control, _) in CONTROLS {
                let value = self.webcam_control(control);
                if engine
                    .nodes
                    .get(value.id())
                    .is_some_and(|node| node.node_data().meta.enabled)
                {
                    settings
                        .controls
                        .insert(control, WebcamControlValue::Manual { value: value.get() });
                }
            }
        }
        settings
    }

    pub(super) fn webcam_edits(&self, engine: &AppEngine, settings: WebcamSettings) -> Result<Vec<Edit>, String> {
        settings.validate()?;
        let mut values: Vec<_> = self
            .webcam_capture_ids()
            .into_iter()
            .zip(capture_values(&settings))
            .collect();
        let mut edits = Vec::new();
        for (control, _) in CONTROLS {
            let node = self.webcam_control(control).id();
            let was_enabled = engine
                .nodes
                .get(node)
                .ok_or("Webcam device setting is not bound")?
                .node_data()
                .meta
                .enabled;
            let enabled = if let Some(&WebcamControlValue::Manual { value }) = settings.controls.get(&control) {
                values.push((node, ParamValue::Int(value)));
                true
            } else {
                false
            };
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

fn declaration(record: &ProjectNodeRecord) -> &str {
    record.meta.decl_id.as_ref().map_or("", |id| id.0.as_str())
}

fn legacy_control_key(record: &ProjectNodeRecord) -> Option<&str> {
    let key = declaration(record).strip_prefix("parameters/")?;
    (record.node_type == "folder" && CONTROLS.iter().any(|&(_, name)| name == key)).then_some(key)
}

fn fallback_webcam_parameter_label(record: &ProjectNodeRecord) -> Option<&'static str> {
    let key = declaration(record).strip_prefix("parameters/")?;
    let node_type = record.node_type.as_str();
    // The camera used to be a string before it became a device selector.
    let old_camera_type_label = key == "webcam_device" && record.meta.label.as_deref() == Some("str");
    if record.meta.label.as_deref().is_some_and(|label| label != node_type) && !old_camera_type_label {
        return None;
    }
    match (node_type, key) {
        ("enum", "webcam_device") => Some("Camera"),
        ("enum", "webcam_capture_mode") => Some("Capture Resolution"),
        ("bool", "webcam_flip") => Some("Flip"),
        ("int", _) => CONTROLS
            .iter()
            .find_map(|&(control, name)| (name == key).then(|| control.label())),
        _ => None,
    }
}

pub(super) fn migrate(children: &[ProjectNodeRecord]) -> Result<Cow<'_, [ProjectNodeRecord]>, String> {
    let Some(folder) = children.iter().position(|record| declaration(record) == "parameters") else {
        return Ok(Cow::Borrowed(children));
    };
    let mut children = migrate_settings(children, folder)?;
    // Older projects could save generic type labels instead of the declared names.
    // Repair only those fallbacks, leaving authored names and parameter identities alone.
    for index in 0..children[folder].children.len() {
        if let Some(label) = fallback_webcam_parameter_label(&children[folder].children[index]) {
            children.to_mut()[folder].children[index].meta.label = Some(label.into());
        }
    }
    Ok(children)
}

fn migrate_settings(children: &[ProjectNodeRecord], folder: usize) -> Result<Cow<'_, [ProjectNodeRecord]>, String> {
    let Some(legacy) = children[folder]
        .children
        .iter()
        .position(|record| declaration(record) == "parameters/webcam_settings")
    else {
        let split = migrate_split_capture(children, folder)?;
        if !split[folder]
            .children
            .iter()
            .any(|record| legacy_control_key(record).is_some())
        {
            return Ok(split);
        }
        let mut children = split.into_owned();
        for record in &mut children[folder].children {
            let Some(key) = legacy_control_key(record) else {
                continue;
            };
            let path = format!("parameters/{key}");
            let mode_path = format!("{path}/{key}_mode");
            let mode = record.children.iter().find(|child| declaration(child) == mode_path);
            let manual = match mode.map(record_value).transpose()?.flatten() {
                Some(ParamValue::Enum(mode)) => mode == "Manual",
                None => false,
                _ => return Err(format!("Invalid legacy Webcam control mode for {key}")),
            };
            // Keep the numeric parameter's UUID for saved links and automation.
            let value_path = format!("{path}/{key}_value");
            let mut value = record
                .children
                .iter()
                .find(|child| declaration(child) == value_path)
                .cloned()
                .unwrap_or_else(|| parameter_record(path.clone(), ParamValue::Int(0)));
            value.meta.decl_id = Some(DeclId(path));
            value.meta.label = record.meta.label.clone();
            value.meta.enabled = Some(manual && record.meta.enabled.unwrap_or(false));
            value.meta.can_be_disabled = Some(true);
            *record = value;
        }
        return Ok(Cow::Owned(children));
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
    for (control, key) in CONTROLS {
        if let Some(&WebcamControlValue::Manual { value }) = settings.controls.get(&control) {
            let mut record = parameter_record(format!("parameters/{key}"), ParamValue::Int(value));
            record.meta.enabled = Some(true);
            parameters.push(record);
        }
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
