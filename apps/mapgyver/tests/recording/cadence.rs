use super::{Frames, realtime_due};
use std::time::{Duration, Instant};

#[test]
fn realtime_take_preserves_order_through_readback_jitter_and_stop() {
    let epoch = Instant::now();
    let mut frames = Frames::new(1);
    frames.slots[0].push(vec![99], epoch, frames.capacity, None);
    frames.slots[0].push(vec![0], epoch, frames.capacity, None);
    let delay = frames.begin(true, 60, 1920 * 1080 * 4);
    assert_eq!(delay, Duration::from_nanos(33_333_333));

    let mut written = 0;
    let mut recorded = Vec::new();
    let arrival = [
        (0, None),
        (21, Some(1)),
        (30, Some(2)),
        (37, None),
        (46, Some(3)),
        (61, None),
    ];
    for (ms, readback) in arrival {
        let elapsed = Duration::from_millis(ms);
        if let Some(frame) = readback {
            frames.slots[0].push(vec![frame], epoch + elapsed, frames.capacity, None);
        }
        let due = realtime_due(elapsed, 60, delay, ms == 61);
        if due > written {
            let repeats = frames.slots[0]
                .emit(due - written, |frame, count, repeated| {
                    assert!(!repeated);
                    recorded.extend(std::iter::repeat_n(frame.pixels[0], count as usize));
                    Ok(())
                })
                .unwrap();
            assert_eq!(repeats, 0);
            written = due;
        }
    }
    assert_eq!(recorded, [0, 1, 2, 3]);
    assert_eq!(frames.slots[0].received, 4);
    assert_eq!(frames.slots[0].discarded, 0);
}

#[test]
fn realtime_take_counts_queue_pressure_and_missing_readbacks_separately() {
    let mut frames = Frames::new(1);
    assert_eq!(frames.begin(true, 60, 3840 * 2160 * 4 * 2), Duration::ZERO);
    let now = Instant::now();
    frames.slots[0].push(vec![0], now, frames.capacity, None);
    frames.slots[0].push(vec![1], now, frames.capacity, None);

    let mut recorded = Vec::new();
    let repeats = frames.slots[0]
        .emit(3, |frame, count, repeated| {
            assert_eq!(repeated, count > 1);
            recorded.extend(std::iter::repeat_n(frame.pixels[0], count as usize));
            Ok(())
        })
        .unwrap();
    assert_eq!(recorded, [1, 1, 1]);
    assert_eq!(repeats, 2);
    assert_eq!(frames.slots[0].received, 2);
    assert_eq!(frames.slots[0].discarded, 1);
}
