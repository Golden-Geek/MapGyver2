//! File-owner polling cadence. Decode/conversion consumes the turn's time budget.
use std::time::{Duration, Instant};

#[cfg(all(windows, feature = "native-video"))]
use golden_video::scheduling::{FramePosition, FrameWindow};

pub(super) fn deadline(turn_started: Instant, playing: bool, pending: bool) -> Instant {
    let interval = if pending {
        Duration::from_millis(1)
    } else if playing {
        Duration::from_millis(8)
    } else {
        Duration::from_secs(3600)
    };
    // An overrun has no extra sleep; WorkerContext still checks control/cancellation first.
    turn_started + interval
}

/// When the resident decoder already prepared one frame ahead, start the next turn as soon
/// as that frame becomes eligible. Waiting for the next 8 ms poll can consume almost the
/// entire decode budget at 120 fps, even when the previous image was ready on time.
#[cfg(all(windows, feature = "native-video"))]
pub(super) fn ahead_deadline(
    observed_at: Instant,
    now: FramePosition,
    rate: golden_time::PlaybackRate,
    window: FrameWindow,
) -> Option<Instant> {
    if window.epoch() != now.epoch || rate.numerator() == 0 {
        return None;
    }
    let position = i128::from(now.position.as_nanos());
    let distance = if now.reverse {
        // Reverse playback enters the half-open interval one nanosecond below its end.
        position - i128::from(window.end()?.as_nanos()) + 1
    } else {
        i128::from(window.start().as_nanos()) - position
    };
    if distance <= 0 {
        return None;
    }
    let nanos =
        (distance as u128 * u128::from(rate.denominator())).div_ceil(u128::from(rate.numerator().unsigned_abs()));
    observed_at.checked_add(Duration::from_nanos(u64::try_from(nanos).ok()?))
}

#[cfg(test)]
mod tests;
