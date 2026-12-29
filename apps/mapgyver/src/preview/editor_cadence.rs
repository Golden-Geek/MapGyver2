//! Protect live delivery by changing only the particle editor's raster rate.

use golden_video::runtime::{DeviceGeneration, ProjectEpoch, RuntimeSnapshot, RuntimeState};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum EditorRate {
    #[default]
    Fps60,
    Fps30,
    Fps20,
    Fps15,
}

impl EditorRate {
    pub(crate) fn fps(self) -> u32 {
        match self {
            Self::Fps60 => 60,
            Self::Fps30 => 30,
            Self::Fps20 => 20,
            Self::Fps15 => 15,
        }
    }

    fn slower(self) -> Self {
        match self {
            Self::Fps60 => Self::Fps30,
            Self::Fps30 => Self::Fps20,
            Self::Fps20 | Self::Fps15 => Self::Fps15,
        }
    }

    fn faster(self) -> Self {
        match self {
            Self::Fps15 => Self::Fps20,
            Self::Fps20 => Self::Fps30,
            Self::Fps30 | Self::Fps60 => Self::Fps60,
        }
    }
}

#[derive(Default)]
pub(super) struct EditorCadence {
    rate: EditorRate,
    healthy_intervals: u8,
    previous: Option<DeadlineCounter>,
}

#[derive(Clone, Copy)]
struct DeadlineCounter {
    project: ProjectEpoch,
    device: DeviceGeneration,
    submitted: u64,
    missed: u64,
}

impl EditorCadence {
    pub(super) fn rate(&self) -> EditorRate {
        self.rate
    }

    /// Take one sample with the one-second video status observation. Compare only
    /// observations of the same installed runtime with an active particle editor.
    pub(super) fn sample(
        &mut self,
        editor_open: bool,
        snapshot: Option<&RuntimeSnapshot>,
        screen_under_pressure: bool,
    ) {
        let current = snapshot
            .filter(|s| editor_open && s.state == RuntimeState::Running)
            .and_then(|s| {
                let resources = s.resources.filter(|r| r.active.is_some() && !r.device_lost)?;
                Some(DeadlineCounter {
                    project: s.project,
                    device: resources.last_submitted.device,
                    submitted: s.frames_submitted,
                    missed: s.missed_frames,
                })
            });
        self.observe(current, screen_under_pressure);
    }

    fn observe(&mut self, current: Option<DeadlineCounter>, screen_under_pressure: bool) {
        let Some(current) = current else {
            *self = Self::default();
            return;
        };
        let Some(previous) = self.previous.replace(current).filter(|old| {
            old.project == current.project
                && old.device == current.device
                && old.missed <= current.missed
                && old.submitted <= current.submitted
        }) else {
            self.rate = EditorRate::default();
            self.healthy_intervals = 0;
            return;
        };
        if current.missed - previous.missed >= 2 || screen_under_pressure {
            self.rate = self.rate.slower();
            self.healthy_intervals = 0;
        } else if current.missed == previous.missed && current.submitted > previous.submitted {
            self.healthy_intervals += 1;
            if self.healthy_intervals == 6 {
                self.rate = self.rate.faster();
                self.healthy_intervals = 0;
            }
        } else {
            self.healthy_intervals = 0;
        }
    }
}

#[cfg(test)]
mod tests;
