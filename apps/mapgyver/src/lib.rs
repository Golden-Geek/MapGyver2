//! MapGyver-owned authoring systems and thin Golden host composition.

pub mod app;
pub mod applications;
mod audio;
pub mod matrix;
pub mod media;
mod omt;
mod parameters;
pub mod preferences;
pub mod preview;
pub mod recording;
pub mod screens;

#[cfg(test)]
pub(crate) mod tests;
