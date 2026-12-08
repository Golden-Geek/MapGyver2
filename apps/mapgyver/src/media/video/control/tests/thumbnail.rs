use super::*;
use crate::media::protocol::{AssetLocator, ChannelId};
use golden_core::node::NodeUuid;

#[test]
fn still_decode_does_not_replace_the_live_matrix_video_producer() {
    let live = Arc::new(VideoControl::default());
    let channel = ChannelId(NodeUuid(uuid::Uuid::new_v4()));
    let registration = uuid::Uuid::new_v4();
    let file = AssetLocator::ProjectRelative {
        path: "matrix-video.mp4".to_owned().try_into().unwrap(),
    };
    live.bind_file(channel, registration, Some(file.clone())).unwrap();
    live.initialize(VideoTransportSettings {
        start_ms: 500.0,
        looping: true,
        ..Default::default()
    })
    .unwrap();
    let live_owner = uuid::Uuid::new_v4();
    live.claim_channel(channel, live_owner, file.clone()).unwrap();
    live.channel_duration(channel, live_owner, seconds(3)).unwrap();
    let _active = live.activate_for_matrix(uuid::Uuid::new_v4()).unwrap();
    let before = live.sample().unwrap();
    assert!(before.playing && before.looping);

    let (still, contents) = live.thumbnail_control(channel, &file).unwrap();
    let still_owner = uuid::Uuid::new_v4();
    still.claim_channel(channel, still_owner, file.clone()).unwrap();
    still.channel_duration(channel, still_owner, seconds(3)).unwrap();
    let sample = still.sample().unwrap();
    assert!(!sample.playing && !sample.looping);
    assert_eq!(sample.position, Duration::ZERO);
    assert_eq!(sample.channel_position(seconds(3)), Duration::from_millis(500));
    still.release_channel(channel, still_owner);
    drop(still);

    let after = live.sample().unwrap();
    assert!(after.playing && after.looping);
    assert_eq!(after.epoch, before.epoch);
    assert!(live.0.lock().unwrap().frames.owns(channel, live_owner));
    assert!(contents.is_current());
    let (_, generation, _) = &live.metadata_files().unwrap()[0];
    live.invalidate_file_contents(channel, *generation, None).unwrap();
    assert!(!contents.is_current());
    live.bind_file(channel, registration, None).unwrap();
    assert!(live.thumbnail_control(channel, &file).is_err());
}
