use super::*;
use crate::media::{
    protocol::{AssetLocator, ChannelId},
    video::frames::Neighbours,
};
use golden_core::node::NodeUuid;
use uuid::Uuid;

#[test]
fn timeline_handoff_keeps_last_frame_until_the_latest_absolute_pts_is_ready() {
    let ms = Duration::from_millis;
    let control = VideoControl::default();
    let channel = ChannelId(NodeUuid(Uuid::new_v4()));
    let owner = Uuid::new_v4();
    let file = AssetLocator::ProjectRelative {
        path: "block.mp4".to_owned().try_into().unwrap(),
    };
    control.bind_file(channel, Uuid::new_v4(), Some(file.clone())).unwrap();
    control.set_block_time(ms(100), Some((5000.0, Some(6000.0)))).unwrap();
    control.claim_channel(channel, owner, file.clone()).unwrap();
    control.channel_duration(channel, owner, ms(10000)).unwrap();
    let request = control.sample().unwrap();
    let frame = Neighbours {
        position: ms(5080),
        previous: None,
        previous_ready: false,
        next: Some(ms(5120)),
    };
    assert!(control.block_frame_pending(false).unwrap());
    control.set_block_time(ms(110), None).unwrap();
    assert_ne!(request.epoch, control.sample().unwrap().epoch);
    assert!(
        control
            .publish_block_frame(channel, owner, request, frame, || Ok(()))
            .unwrap()
    );
    assert!(control.take_block_ready_wake());
    assert!(!control.take_block_ready_wake());
    assert!(!control.block_frame_pending(true).unwrap());

    // At the exclusive frame end, neither a stale completion nor an old in-point
    // rebased onto a new crop can satisfy the new target.
    control.set_block_time(ms(120), None).unwrap();
    assert!(control.block_frame_pending(true).unwrap());
    assert!(
        !control
            .publish_block_frame::<()>(channel, owner, request, frame, || panic!("stale pixels"))
            .unwrap()
    );
    control.set_block_time(ms(100), Some((7000.0, Some(8000.0)))).unwrap();
    assert!(
        !control
            .publish_block_frame::<()>(channel, owner, request, frame, || panic!("old crop pixels"))
            .unwrap()
    );
    assert!(control.block_frame_pending(true).unwrap());
    let latest = control.sample().unwrap();
    let latest_frame = Neighbours {
        position: ms(7080),
        next: Some(ms(7120)),
        ..frame
    };
    assert!(
        control
            .publish_block_frame(channel, owner, latest, latest_frame, || Ok(()))
            .unwrap()
    );
    assert!(!control.block_frame_pending(true).unwrap());
    let replacement = Uuid::new_v4();
    control.claim_channel(channel, replacement, file).unwrap();
    assert!(control.block_frame_pending(false).unwrap());
    assert!(
        !control
            .publish_block_frame::<()>(channel, owner, latest, latest_frame, || panic!("retired worker pixels"))
            .unwrap()
    );
}
