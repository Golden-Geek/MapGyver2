//! App-owned mapping authoring. Native outputs and render resources are not project state.

mod authoring;
pub(crate) mod calibration;
pub(crate) mod catalog_runtime;
pub(crate) mod creation;
pub mod display_matching;
mod editor;
mod frame_rate;
mod geometry;
mod handle_candidates;
mod handle_links;
pub(crate) mod host_inventory;
mod inner_warp;
pub(crate) mod mask_node;
mod nodes;
pub mod protocol;
mod queries;
mod related;
pub mod rendering;
mod rows;
mod screen_node;
mod scripting;
mod source_preview;
mod surface_node;
mod surface_pages;
mod target;
mod warp_nodes;

#[cfg(test)]
pub(crate) use authoring::initialize_with_displays;
pub use authoring::{apply_operation, initialize, inspect, validate_project};
pub(crate) use calibration::CalibrationAssets;
pub use mask_node::{MaskNode, MaskPointNode};
pub use nodes::ScreenManagerNode;
pub(crate) use queries::query_operation;
pub use screen_node::ScreenNode;
#[cfg(all(windows, target_arch = "x86_64", feature = "video-files"))]
pub(crate) use screen_node::ndi_audio::{Registry as NdiAudioRegistry, ScreenAudio};
pub use surface_node::SurfaceNode;
pub use warp_nodes::{WarpGridNode, WarpPointNode};

#[cfg(test)]
mod tests;
