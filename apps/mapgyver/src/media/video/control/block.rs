use super::VideoControl;
use crate::media::protocol::{AssetLocator, ChannelReference};
use golden_io::RevisionGuard;
use std::{
    collections::HashMap,
    sync::{Arc, Weak},
    time::Duration,
};

#[cfg(feature = "video-files")]
use crate::media::{
    protocol::ChannelId,
    video::{TransportSample, frames::Neighbours},
};

#[cfg(feature = "video-files")]
#[derive(Default)]
pub(super) struct Presentation {
    frame: Option<(TransportSample, Neighbours)>,
    waiting: bool,
    wake: bool,
}

#[cfg(feature = "video-files")]
fn covers(decoded: TransportSample, frame: Neighbours, target: TransportSample, duration: Duration) -> bool {
    if target.source_range.is_none() {
        return false;
    }
    // Epochs also advance on ordinary Sequence frames. A completed decode from the
    // preceding request is still exact if its source PTS interval covers this one.
    let position = target.channel_position(duration);
    decoded.channel_position(duration) == position
        || (frame.position <= position && frame.next.is_none_or(|next| position < next))
}

pub(super) type Controls = HashMap<ChannelReference, Entry>;

pub(super) struct Entry {
    binding: uuid::Uuid,
    contents: RevisionGuard,
    control: Weak<VideoControl>,
}

impl VideoControl {
    #[cfg(feature = "video-files")]
    pub(crate) fn is_block(&self) -> bool {
        self.0.lock().is_ok_and(|state| state.block_position.is_some())
    }

    #[cfg(feature = "video-files")]
    pub(in crate::media::video) fn block_frame_pending(&self, stream_ready: bool) -> Result<bool, String> {
        let mut state = self.0.lock().map_err(|_| "Video control poisoned")?;
        let now = state.transport.sample().map_err(|error| error.to_string())?;
        let pending = !(now.source_range.is_none() && !state.source_duration.is_zero())
            && (!stream_ready
                || !state
                    .block_presentation
                    .frame
                    .is_some_and(|(sample, frame)| covers(sample, frame, now, state.source_duration)));
        state.block_presentation.waiting = pending;
        Ok(pending)
    }

    #[cfg(feature = "video-files")]
    pub(in crate::media::video) fn take_block_ready_wake(&self) -> bool {
        self.0
            .lock()
            .is_ok_and(|mut state| std::mem::take(&mut state.block_presentation.wake))
    }

    #[cfg(feature = "video-files")]
    pub(in crate::media::video) fn publish_block_frame<T>(
        &self,
        channel: ChannelId,
        owner: uuid::Uuid,
        decoded: TransportSample,
        frame: Neighbours,
        publish: impl FnOnce() -> Result<T, &'static str>,
    ) -> Result<bool, String> {
        let mut state = self.0.lock().map_err(|_| "Video control poisoned")?;
        let now = state.transport.sample().map_err(|error| error.to_string())?;
        if !state.frames.owns(channel, owner) || !covers(decoded, frame, now, state.source_duration) {
            return Ok(false);
        }
        let retired = publish().map_err(str::to_owned)?;
        state.frames.observe(channel, owner, now, frame);
        state.frames.ready(channel, owner);
        let presentation = &mut state.block_presentation;
        presentation.frame = Some((decoded, frame));
        presentation.wake |= std::mem::take(&mut presentation.waiting);
        drop(state);
        drop(retired);
        Ok(true)
    }

    /// Each active block path owns a decoder clock and frame claims. The library transport
    /// stays independently playable. Only demanded consumers keep an instance alive.
    pub(crate) fn block_control(
        &self,
        output: ChannelReference,
        file: &AssetLocator,
        position_ns: u64,
    ) -> Result<(Arc<Self>, RevisionGuard), String> {
        let mut state = self.0.lock().map_err(|_| "Video control poisoned")?;
        let source = state
            .files
            .get(&output.channel)
            .filter(|source| source.locator.as_ref() == Some(file))
            .ok_or("Timeline Video no longer matches its authored File")?;
        let owner = source.owner;
        let reader = source.contents.reader();
        let guard = reader.guard_at(reader.current());
        let crop = (state.settings.start_ms, state.settings.end_ms);
        let duration = source.duration;
        let cached = state
            .block_controls
            .get(&output)
            .filter(|entry| entry.binding == owner && entry.contents.is_current())
            .and_then(|entry| entry.control.upgrade());
        let control = if let Some(control) = cached {
            control
        } else {
            let control = Arc::new(Self::default());
            control.bind_file_with_settings(
                output.channel,
                owner,
                Some(file.clone()),
                Arc::default(),
                Arc::default(),
                Default::default(),
            )?;
            {
                let mut isolated = control.0.lock().map_err(|_| "Video control poisoned")?;
                let binding = isolated.files.get_mut(&output.channel).unwrap();
                binding.subtitles = source.subtitles.clone();
                binding.duration = duration;
                isolated.duration_changed(None, duration)?;
            }
            state.block_controls.retain(|_, entry| entry.control.strong_count() > 0);
            state.block_controls.insert(
                output,
                Entry {
                    binding: owner,
                    contents: guard.clone(),
                    control: Arc::downgrade(&control),
                },
            );
            control
        };
        drop(state);
        control.set_block_time(Duration::from_nanos(position_ns), Some(crop))?;
        Ok((control, guard))
    }

    pub(crate) fn set_block_time(&self, position: Duration, crop: Option<(f64, Option<f64>)>) -> Result<(), String> {
        let mut state = self.0.lock().map_err(|_| "Video control poisoned")?;
        let (start, end) = crop.unwrap_or((state.settings.start_ms, state.settings.end_ms));
        if state.block_position == Some(position) && (start, end) == (state.settings.start_ms, state.settings.end_ms) {
            return Ok(());
        }
        state.block_position = Some(position);
        state.settings.start_ms = start;
        state.settings.end_ms = end;
        state.apply(false)?;
        self.transport_changed(&state);
        Ok(())
    }
}
