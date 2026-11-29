use super::protocol::{AssetLocator, WebSource};
use super::protocol::{ChannelReference, MediaEditResult};

const CONTROL_PREFIX: &str = "parameters/web_page/";

#[cfg(web_runtime)]
pub(super) mod declarations;
#[cfg(web_runtime)]
pub(super) mod input;
#[cfg(web_runtime)]
mod provisioning;
#[cfg(web_runtime)]
pub(super) mod runtime;
#[cfg(web_runtime)]
pub(super) mod service;

#[cfg(web_runtime)]
pub(super) type ChannelInput = std::sync::Arc<input::Controls>;
#[cfg(not(web_runtime))]
pub(super) type ChannelInput = ();

pub(super) fn is_control(decl_id: &str) -> bool {
    decl_id.starts_with(CONTROL_PREFIX)
}

pub(super) fn inspect_controls(
    engine: &crate::app::AppEngine,
    reference: ChannelReference,
) -> Result<MediaEditResult, String> {
    #[cfg(web_runtime)]
    return declarations::inspect(engine, reference);
    #[cfg(not(web_runtime))]
    {
        let _ = (engine, reference);
        Ok(MediaEditResult::WebControls {
            document: None,
            rows: Vec::new(),
        })
    }
}

pub(super) fn discover_controls(engine: &crate::app::AppEngine, reference: ChannelReference) -> Result<(), String> {
    #[cfg(web_runtime)]
    return declarations::discover(engine, reference);
    #[cfg(not(web_runtime))]
    {
        let _ = (engine, reference);
        Err("Page controls require a live Web runtime".into())
    }
}

pub(super) fn add_controls(
    engine: &mut crate::app::AppEngine,
    reference: ChannelReference,
    document: uuid::Uuid,
    id: Option<&str>,
) -> Result<(), String> {
    #[cfg(web_runtime)]
    return declarations::add(engine, reference, document, id);
    #[cfg(not(web_runtime))]
    {
        let _ = (engine, reference, document, id);
        Err("Page controls require a live Web runtime".into())
    }
}

pub(super) fn runtime_status() -> super::protocol::WebRuntimeStatus {
    #[cfg(web_runtime)]
    {
        provisioning::status()
    }
    #[cfg(all(target_os = "linux", target_arch = "arm"))]
    {
        super::protocol::WebRuntimeStatus::Unavailable {
            message: "Web playback is unavailable on 32-bit ARM Linux".into(),
        }
    }
    #[cfg(not(any(web_runtime, all(target_os = "linux", target_arch = "arm"))))]
    {
        super::protocol::WebRuntimeStatus::Idle
    }
}

pub(super) fn input_operation(
    engine: &crate::app::AppEngine,
    payload: serde_json::Value,
) -> Result<serde_json::Value, String> {
    #[cfg(web_runtime)]
    {
        use golden_core::node::Node;
        use golden_video::web::Input;

        #[derive(serde::Deserialize)]
        struct PanelInput {
            reference: super::protocol::ChannelReference,
            sender: uuid::Uuid,
            inputs: Vec<Input>,
        }

        let batch: PanelInput = serde_json::from_value(payload).map_err(|error| error.to_string())?;
        let id = super::authoring::channel_id(engine, batch.reference)?;
        let Some(crate::app::AppNode::MediaChannel(channel)) = engine.nodes.get(id) else {
            return Err("Choose a Web Channel".into());
        };
        if channel.kind() != super::protocol::MediaKind::Web || !channel.node_data().effective_enabled {
            return Err("Choose an enabled Web Channel".into());
        }
        channel.web_controls().panel(batch.sender, batch.inputs)?;
        Ok(serde_json::json!({}))
    }
    #[cfg(not(web_runtime))]
    {
        let _ = (engine, payload);
        Err("Interactive Web playback is unavailable on this build".into())
    }
}

pub(super) fn validate_url(value: &str) -> Result<(), String> {
    if value.is_empty() {
        return Ok(());
    }
    if value.len() <= 8192
        && !value.bytes().any(|byte| byte.is_ascii_control())
        && reqwest::Url::parse(value).is_ok_and(|url| matches!(url.scheme(), "http" | "https") && url.has_host())
    {
        Ok(())
    } else {
        Err("Web URL must be an absolute HTTP or HTTPS address".into())
    }
}

pub(super) fn parse_file(value: &str) -> Result<Option<AssetLocator>, String> {
    let file = super::assets::parse_file(value)?;
    if let Some(locator) = &file {
        validate_file(locator)?;
    }
    Ok(file)
}

fn validate_file(file: &AssetLocator) -> Result<(), String> {
    if std::path::Path::new(super::assets::locator_path(file))
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("html") || extension.eq_ignore_ascii_case("htm"))
    {
        return Ok(());
    }
    Err("Choose an .html or .htm file".into())
}

impl WebSource {
    pub(super) fn validate(&self) -> Result<(), String> {
        match self {
            Self::Url { url } => validate_url(url),
            Self::LocalHtml { file: Some(file) } => validate_file(file),
            Self::LocalHtml { file: None } => Ok(()),
        }
    }

    pub(super) fn configured(&self) -> bool {
        match self {
            Self::Url { url } => !url.is_empty(),
            Self::LocalHtml { file } => file.is_some(),
        }
    }
}
