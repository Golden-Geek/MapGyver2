use super::*;
use std::collections::HashSet;

fn live(engine: &AppEngine) -> HashSet<MediaId> {
    let value = crate::media::query_operation(engine, MEDIA_ACTIVITY_OPERATION, &serde_json::Value::Null)
        .unwrap()
        .unwrap();
    let snapshot: MediaActivitySnapshot = serde_json::from_value(value).unwrap();
    let live: HashSet<_> = snapshot.live_media.iter().copied().collect();
    assert_eq!(
        live.len(),
        snapshot.live_media.len(),
        "one status per media, not per route"
    );
    live
}

fn publish(owner: &mut ChannelRenderer, engine: &AppEngine, channels: &[ChannelReference]) -> RequestId {
    owner
        .publish(
            capture_channels(engine, channels, 16).unwrap(),
            channels
                .iter()
                .enumerate()
                .map(|(index, &channel)| ChannelRoute {
                    output: OutputId::new(index as u64 + 1).unwrap(),
                    channel,
                })
                .collect(),
        )
        .unwrap()
}

fn expect_live(engine: &AppEngine, owner: &ChannelRenderer, expected: &[MediaId]) {
    let expected: HashSet<_> = expected.iter().copied().collect();
    wait(|| {
        owner.drain_outcomes(&mut Vec::new(), NonZeroUsize::new(16).unwrap());
        live(engine) == expected
    });
}

#[test]
fn media_activity_follows_installed_work_and_unions_independent_render_owners() {
    let mut project = engine();
    let source = create(&mut project, MediaKind::SolidColor);
    let another = create(&mut project, MediaKind::SolidColor);
    let unavailable = create(&mut project, MediaKind::Picture);
    let MediaEditResult::ReferenceCreated { media } = edit(
        &mut project,
        MediaEdit::CreateReference {
            target: Some(source.media),
            label: None,
        },
    ) else {
        panic!()
    };
    let alias = crate::media::resolve_source_node(&project, media.0).unwrap();
    for channel in [source, another, unavailable] {
        resize(&mut project, channel, 4);
    }
    let mut preview = renderer();
    let mut output = renderer();
    let request = publish(&mut preview, &project, &[alias, alias, unavailable]);
    assert!(live(&project).is_empty(), "a desired plan is not live yet");
    installed(&preview, request);
    expect_live(&project, &preview, &[source.media, alias.media]);

    let request = publish(&mut output, &project, &[source, another]);
    installed(&output, request);
    expect_live(&project, &output, &[source.media, alias.media, another.media]);
    assert!(live(&engine()).is_empty(), "the read belongs to its own project");

    let request = publish(&mut preview, &project, &[]);
    installed(&preview, request);
    expect_live(&project, &preview, &[source.media, another.media]);
    close(output);
    assert!(live(&project).is_empty());
    close(preview);
}
