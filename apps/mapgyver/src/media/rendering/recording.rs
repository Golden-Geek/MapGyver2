use super::ChannelRenderer;
use crate::media::particle;
use golden_time::{Clock, PlaybackRate, ShowPosition};
use golden_video::runtime::RequestId;
use std::sync::Arc;

impl ChannelRenderer {
    pub(crate) fn export_sources_ready(&self) -> Result<bool, String> {
        for channel in &self.channels {
            if let Some(error) = &channel.extension_failure {
                return Err(error.to_string());
            }
            if let Some(error) = &channel.picture_failure {
                return Err(error.to_string());
            }
            #[cfg(feature = "video-files")]
            if channel.block_video_waiting {
                return Ok(false);
            }
            #[cfg(all(windows, feature = "native-video"))]
            if channel.shader_pending.is_some() {
                return Ok(false);
            }
            if channel.preview_waiting
                || channel.resolution.availability == crate::media::resolution::ChannelAvailability::Unavailable
            {
                return Ok(false);
            }
        }
        self.recording_particles_ready()
    }

    pub(crate) fn recording_particles_ready(&self) -> Result<bool, String> {
        if self.channels.iter().any(|channel| channel.particle_program_pending) {
            if let Some(Err(error)) = particle::behavior::compiler::prepared_default() {
                return Err(format!("Built-in particle shader failed: {error}"));
            }
            return Ok(false);
        }
        Ok(true)
    }

    pub(crate) fn use_recording_clock(&mut self, clock: Arc<dyn Clock>) -> Result<RequestId, String> {
        self.runtime
            .replace_clock(clock, ShowPosition::from_nanos(0), PlaybackRate::NORMAL)
            .map_err(|error| error.to_string())
    }

    pub(crate) fn wake_recording_clock(&self) {
        self.runtime.wake();
    }
}
