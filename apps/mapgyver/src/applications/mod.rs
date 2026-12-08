//! App-owned executable definitions and column demand. Golden IO owns OS process mechanisms.
mod authoring;
pub mod configuration;
pub mod demand;
pub mod driver;
mod entries;
pub mod headless;
pub mod logical;
mod node;
pub mod oscquery;
pub mod protocol;
pub mod runtime;
pub(crate) mod scripting;
mod settings;
pub use authoring::inspect;
pub(crate) use authoring::{apply, set_file, validate_project, validate_ui_intent};
pub(crate) use authoring::{automatic_owner, control_node};
pub use entries::{ArgumentNode, EnvironmentNode};
pub use node::AppControlNode;
pub(crate) use node::read as read_parameter;
pub(crate) use settings::configure as configure_node;
#[cfg(test)]
pub(crate) mod tests;
