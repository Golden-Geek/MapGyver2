use super::VideoControl;
use crate::media::protocol::{AssetLocator, ChannelReference};
use golden_io::RevisionGuard;
use std::{
    collections::HashMap,
    sync::{Arc, Weak},
    time::Duration,
};

pub(super) type Controls = HashMap<ChannelReference, Entry>;

pub(super) struct Entry {
    binding: uuid::Uuid,
    contents: RevisionGuard,
    control: Weak<VideoControl>,
}

impl VideoControl {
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
        self.1.advance();
        Ok(())
    }
}
