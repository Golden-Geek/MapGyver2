//! Persistent media/channel authoring; native resources remain owned by Golden Video.

mod assets;
pub(crate) mod authoring;
mod capture;
mod catalog;
mod channel_node;
pub mod commands;
pub mod composition;
pub(crate) mod creation;
pub(crate) mod dependencies;
pub(crate) mod explorer;
pub(crate) mod extensions;
#[cfg(particle_gpu)]
pub use extensions::source_contract;
pub(crate) mod folders;
pub(crate) mod importing;
mod kinect;
mod media_node;
mod nodes;
mod persistence;
pub mod picture;
mod picture_file;
pub(crate) mod prepared_color;
pub(crate) mod preset_provider;
mod preview_capture;
mod preview_selection;
mod webcam;
pub(crate) use preview_capture::capture_editor_channels;
pub(crate) mod particle;
pub mod protocol;
mod queries;
pub(crate) mod reference;
pub mod rendering;
pub mod resolution;
pub(crate) mod retention;
mod script_templates;
mod scripting;
pub(crate) mod sender_catalog;
pub(crate) mod sequence;
pub(crate) mod shader;
mod source_api;
mod source_identity;
mod source_node;
mod source_parameters;
pub mod spatial;
pub(crate) mod structure;
mod target_picker;
pub(crate) mod targeting;
pub(crate) mod text;
pub mod video;
mod visibility;
mod web;
#[cfg(portable_web)]
pub(crate) use web::runtime::Adapter as WebAdapter;
#[cfg(web_runtime)]
pub(crate) use web::runtime::{
    MAX_PAGES as WEB_TEXTURE_SLOTS, PreviewState as WebPreviewState, Project as WebProject, texture_project,
};
#[cfg(web_runtime)]
pub(crate) use web::service::InputService as WebInputService;
#[cfg(all(windows, feature = "native-video"))]
pub(crate) use web::service::start_headless as start_headless_web;

pub use assets::{AssetNode, asset};
pub(crate) use assets::{locator_path, parse_file};
pub use authoring::{apply_operation, channel, initialize, validate_project};
pub(crate) use capture::CaptureTime;
pub use capture::{CapturedChannels, capture_channels, capture_channels_at};
#[cfg(browser_preview)]
pub(crate) use capture::{ExportSample, capture_export_channels};
pub use channel_node::ChannelNode;
pub(crate) mod channels;
pub(crate) mod fx;
pub use commands::MediaCommandNode;
pub use folders::MediaFolderNode;
pub use fx::FxManagerNode;
pub use media_node::MediaNode;
pub use nodes::MediaManagerNode;
pub(crate) use persistence::validate_project_file;
pub(crate) use queries::query_operation;
pub use reference::ReferenceNode;
pub use reference::ReferenceOutputNode;
pub(crate) use source_identity::SourceIdentity;
pub use source_node::resolve_source_node;
pub(crate) use source_node::{MediaSource, VideoRoute, routing_enabled, source_selection};

#[cfg(test)]
pub(crate) mod tests;
