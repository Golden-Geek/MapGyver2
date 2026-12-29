use super::{Frames, RealtimeFrames, VideoFrame, realtime_due};
use std::time::{Duration, Instant};

fn frame(colors: &[u8]) -> VideoFrame {
    VideoFrame {
        tracks: colors.iter().map(|&color| vec![color].into()).collect(),
        source: None,
    }
}

#[test]
fn realtime_take_preserves_order_through_readback_jitter_and_stop() {
    let epoch = Instant::now();
    let mut frames = Frames::new(1);
    frames.push(frame(&[99]), epoch);
    frames.push(frame(&[0]), epoch);
    let delay = frames.begin(true, 60, 1920 * 1080 * 4);
    assert_eq!(delay, Duration::from_nanos(33_333_333));

    let mut written = 0;
    let mut recorded = Vec::new();
    let mut realtime = RealtimeFrames::new(1920 * 1080 * 4, 1);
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
        if let Some(color) = readback {
            frames.push(frame(&[color]), epoch + elapsed);
        }
        let due = realtime_due(elapsed, 60, delay, ms == 61);
        if due > written {
            realtime.sample(&mut frames, due);
            written += realtime
                .emit(written, |frame, _, count, repeated| {
                    assert!(!repeated);
                    recorded.extend(std::iter::repeat_n(frame.tracks[0].as_ref()[0], count as usize));
                    Ok(true)
                })
                .unwrap();
        }
    }
    assert_eq!(recorded, [0, 1, 2, 3]);
    assert_eq!(frames.received, 4);
    assert_eq!(frames.discarded, 0);
    assert_eq!(realtime.repeats, 0);
}

#[test]
fn realtime_take_counts_queue_pressure_and_missing_readbacks_separately() {
    let mut frames = Frames::new(1);
    assert_eq!(
        frames.begin(true, 60, 3840 * 2160 * 4 * 2),
        Duration::from_nanos(16_666_666)
    );
    let now = Instant::now();
    frames.push(frame(&[0]), now);
    frames.push(frame(&[1]), now);
    frames.push(frame(&[2]), now);

    let mut recorded = Vec::new();
    let mut realtime = RealtimeFrames::new(3840 * 2160 * 4 * 2, 1);
    realtime.sample(&mut frames, 4);
    let written = realtime
        .emit(0, |frame, _, count, repeated| {
            assert_eq!(repeated, count > 1);
            recorded.extend(std::iter::repeat_n(frame.tracks[0].as_ref()[0], count as usize));
            Ok(true)
        })
        .unwrap();
    assert_eq!(recorded, [1, 2, 2, 2]);
    assert_eq!(written, 4);
    assert_eq!(realtime.repeats, 2);
    assert_eq!(frames.received, 3);
    assert_eq!(frames.discarded, 1);
}

#[test]
fn temporary_encoder_pressure_holds_the_complete_frame_set_until_all_tracks_accept_it() {
    let mut frames = Frames::new(2);
    frames.begin(true, 60, 2 * 1920 * 1080 * 4);
    let now = Instant::now();
    frames.push(frame(&[0, 10]), now);
    frames.push(frame(&[1, 11]), now);

    let mut realtime = RealtimeFrames::new(2 * 1920 * 1080 * 4, 2);
    realtime.sample(&mut frames, 2);
    let mut recorded = Vec::new();
    assert_eq!(
        realtime
            .emit(0, |frame, _, copies, repeated| {
                if !recorded.is_empty() {
                    return Ok(false);
                }
                assert_eq!(copies, 1);
                assert!(!repeated);
                recorded.push([frame.tracks[0].as_ref()[0], frame.tracks[1].as_ref()[0]]);
                Ok(true)
            })
            .unwrap(),
        1
    );
    assert_eq!(realtime.emit(1, |_, _, _, _| Ok(false)).unwrap(), 0);
    assert_eq!(
        realtime
            .emit(1, |frame, _, copies, repeated| {
                assert_eq!(copies, 1);
                assert!(!repeated);
                recorded.push([frame.tracks[0].as_ref()[0], frame.tracks[1].as_ref()[0]]);
                Ok(true)
            })
            .unwrap(),
        1
    );
    assert_eq!(recorded, [[0, 10], [1, 11]]);
    assert_eq!(realtime.repeats, 0);
}

#[test]
fn sustained_encoder_pressure_preserves_sample_times_across_the_take() {
    let bytes = 3840 * 2160 * 4 * 2;
    let mut frames = Frames::new(2);
    frames.begin(true, 60, bytes);
    let mut realtime = RealtimeFrames::new(bytes, 2);
    let now = Instant::now();
    for index in 0..12 {
        frames.push(frame(&[index, index + 20]), now);
        realtime.sample(&mut frames, u32::from(index) + 1);
    }

    let mut fresh = Vec::new();
    let mut received = Vec::new();
    let all = realtime
        .emit(0, |frame, index, copies, repeated| {
            let source = frame.tracks[0].as_ref()[0];
            assert_eq!(frame.tracks[1].as_ref()[0], source + 20);
            if !repeated {
                assert_eq!(u32::from(source), index);
                fresh.push(index);
            }
            received.extend(std::iter::repeat_n(source, copies as usize));
            Ok(true)
        })
        .unwrap();
    assert_eq!(all, 12);
    assert_eq!(fresh.first(), Some(&0));
    assert_eq!(fresh.last(), Some(&11));
    assert!(fresh.windows(2).all(|pair| pair[1] - pair[0] <= 5));
    assert_eq!(received[11], 11);
}
