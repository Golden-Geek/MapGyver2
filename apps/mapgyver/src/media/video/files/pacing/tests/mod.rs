use super::deadline;
use golden_io::{BoundedWorker, RetirementPool, WorkerLimits, WorkerWake};
use std::{
    num::NonZeroUsize,
    sync::mpsc,
    time::{Duration, Instant},
};

#[test]
fn overdue_decode_turn_does_not_add_a_sleep_and_paused_turn_stays_wakeable() {
    let pool = RetirementPool::new(NonZeroUsize::MIN);
    let (ready, turns) = mpsc::channel();
    let (resume, resumed) = mpsc::channel();
    let worker = BoundedWorker::<(), ()>::spawn(
        "video-file-pacing",
        &pool,
        WorkerLimits {
            command_items: 1,
            command_weight: 1,
            event_items: 1,
            event_weight: 1,
        },
        move |mut context| {
            context.enable_precise_deadlines().unwrap();
            // Model a decode/conversion that already exceeded both active polling intervals.
            let turn_started = Instant::now() - Duration::from_millis(20);
            for (playing, pending) in [(true, false), (true, true), (false, true)] {
                let checkpoint = context.wake_checkpoint();
                let due = deadline(turn_started, playing, pending);
                assert!(due < Instant::now());
                assert_eq!(context.wait_until(checkpoint, due), WorkerWake::Deadline);
            }
            let checkpoint = context.wake_checkpoint();
            let due = deadline(Instant::now(), false, false);
            assert!(due > Instant::now() + Duration::from_secs(3500));
            ready.send(()).unwrap();
            resumed.recv_timeout(Duration::from_secs(2)).unwrap();
            assert_eq!(context.wait_until(checkpoint, due), WorkerWake::Notified);
            let checkpoint = context.wake_checkpoint();
            ready.send(()).unwrap();
            assert_eq!(context.wait_until(checkpoint, due), WorkerWake::Disconnected);
        },
    )
    .unwrap();
    turns.recv_timeout(Duration::from_secs(2)).unwrap();
    worker.wake_notifier().notify();
    resume.send(()).unwrap();
    turns.recv_timeout(Duration::from_secs(2)).unwrap();
    worker.cancel();
    assert!(pool.wait_for_idle(Duration::from_secs(2)));
}

#[cfg(all(windows, feature = "native-video"))]
#[test]
fn prepared_pts_wakes_decoder_before_eight_ms_poll_at_fractional_and_reverse_rates() {
    use golden_time::{PlaybackRate, ShowPosition, SystemClock, TimeAuthority};
    use golden_video::scheduling::{FramePosition, FrameWindow};

    let epoch = || {
        TimeAuthority::new(
            SystemClock::new(),
            ShowPosition::from_nanos(0),
            PlaybackRate::new(1, 1).unwrap(),
        )
        .unwrap()
        .sample()
        .unwrap()
        .epoch()
    };
    let (epoch, second_epoch) = (epoch(), epoch());
    let position = |nanos, reverse| FramePosition {
        epoch,
        position: ShowPosition::from_nanos(nanos),
        reverse,
    };
    let window = FrameWindow::new(
        epoch,
        ShowPosition::from_nanos(10_000_000),
        Some(ShowPosition::from_nanos(18_333_334)),
        ShowPosition::from_nanos(10_000_000),
    )
    .unwrap();
    let at = Instant::now();
    let wake = |now, n, d| super::ahead_deadline(at, now, PlaybackRate::new(n, d).unwrap(), window);
    assert_eq!(
        wake(position(9_000_001, false), 3, 2),
        Some(at + Duration::from_nanos(666_666))
    );
    assert_eq!(
        wake(position(18_333_334, true), -1, 1),
        Some(at + Duration::from_nanos(1))
    );
    assert_eq!(wake(position(18_333_333, true), -1, 1), None);
    assert_eq!(wake(position(10_000_000, false), 1, 1), None);
    assert_eq!(wake(position(9_000_000, false), 0, 1), None);
    assert_eq!(
        wake(
            FramePosition {
                epoch: second_epoch,
                ..position(9_000_000, false)
            },
            1,
            1
        ),
        None
    );
}
