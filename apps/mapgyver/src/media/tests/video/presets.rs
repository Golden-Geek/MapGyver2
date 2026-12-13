use super::*;
use crate::media::tests::preset_tools;
use golden_core::presets::{PresetRecallMode, PresetRecallScope};
use serde_json::json;

#[test]
fn video_presets_seek_before_play_and_keep_transport_out_of_history() {
    let mut engine = fixture();
    let video = create(&mut engine, MediaKind::Video).media;
    let owner = engine.node_id_by_uuid(video.0).unwrap();
    let AppNode::Media(media) = engine.nodes.get(owner).unwrap() else {
        panic!("expected Video media")
    };
    let control = media.video_control().unwrap();
    control.prepare(Duration::from_secs(12)).unwrap();
    edit(&mut engine, video, VideoEdit::Seek { position_ms: 3500.0 });
    edit(&mut engine, video, VideoEdit::Play);
    let (preset, member) = preset_tools::new(&mut engine, video.0);
    preset_tools::option(&mut engine, preset, member, "playback", json!({"Bool":true}));
    let captured = preset_tools::edit(
        &mut engine,
        json!({"kind":"capture","preset":preset,"mode":{"kind":"includeAll"}}),
    );
    assert_eq!(captured["written"], 8);

    edit(&mut engine, video, VideoEdit::Stop);
    edit(&mut engine, video, VideoEdit::Speed { speed: 0.5 });
    edit(
        &mut engine,
        video,
        VideoEdit::OnActivate {
            policy: VideoOnActivate::Resume,
        },
    );
    let history = engine.undo_len();
    let id = engine.node_id_by_uuid(preset).unwrap();
    let plan = engine
        .prepare_preset_recall(id, PresetRecallMode::Immediate, PresetRecallScope::All)
        .unwrap();
    assert_eq!(plan.actions.len(), 2);
    assert_eq!(plan.actions[0].key.target.aspect.as_deref(), Some("video-position"));
    assert_eq!(plan.actions[1].after, vec![plan.actions[0].key.clone()]);
    assert_eq!(control.settings().unwrap().mode, VideoPlaybackMode::Stopped);
    let report = preset_tools::edit(
        &mut engine,
        json!({"kind":"recall","preset":preset,"mode":"immediate","scope":{"kind":"all"}}),
    );
    assert_eq!(report["warnings"], json!([]));
    let snapshot = state(&mut engine, video);
    assert_eq!(snapshot.settings.mode, VideoPlaybackMode::Playing);
    assert_eq!(snapshot.settings.speed, 1.0);
    assert_eq!(snapshot.settings.on_activate, VideoOnActivate::Resume);
    assert!(snapshot.position_ms >= 3500.0 && snapshot.position_ms < 6000.0);
    assert_eq!(engine.undo_len(), history + 1);

    edit(&mut engine, video, VideoEdit::Stop);
    assert!(engine.undo().unwrap());
    assert_eq!(state(&mut engine, video).settings.mode, VideoPlaybackMode::Stopped);
    assert_eq!(state(&mut engine, video).settings.speed, 0.5);
    assert!(engine.redo().unwrap());
    assert_eq!(state(&mut engine, video).settings.mode, VideoPlaybackMode::Stopped);
}
