//! App-owned source resolution and shared preview preparation; Golden owns presentation.

#[cfg(browser_preview)]
pub(crate) mod browser;
pub mod capture;
pub mod config;
#[cfg(all(windows, feature = "native-video"))]
mod editor_cadence;
#[cfg(all(windows, feature = "native-video"))]
pub(crate) mod host;
pub mod layout;
pub mod protocol;
pub(crate) mod runtime_status;

#[cfg(test)]
mod tests;

#[cfg(browser_preview)]
mod live_recording;
#[cfg(browser_preview)]
pub(crate) mod recording;
