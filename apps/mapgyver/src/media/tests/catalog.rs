use super::*;
use golden_core::app::{from_sparse_project_json, to_sparse_project_json_pretty};
use golden_video::Extent2D;

fn inspect(engine: &mut AppEngine) -> MediaManagerSnapshot {
    let MediaEditResult::Manager { snapshot } = apply(engine, MediaEdit::InspectManager) else {
        panic!("manager result")
    };
    snapshot
}

#[test]
fn ordinary_and_named_solid_color_creation_use_one_registered_tree() {
    use golden_core::blueprints::BlueprintId;

    const TYPE: &str = "mapgyver.media.solid_color";
    let mut engine = fixture();
    let manager = crate::media::authoring::manager(&engine).unwrap();
    let MediaEditResult::FolderCreated { folder } = apply(
        &mut engine,
        MediaEdit::CreateFolder {
            parent: None,
            label: Some("Generators".into()),
        },
    ) else {
        panic!()
    };
    for parent in [manager, engine.node_id_by_uuid(folder).unwrap()] {
        let items: Vec<_> = engine
            .catalog_creatable_items(parent)
            .into_iter()
            .filter(|item| item.node_type == TYPE)
            .collect();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].menu_path, ["Generators"]);
        assert!(items[0].icon.as_deref().unwrap().starts_with("data:image/svg+xml;"));
    }

    let rgba = [0.25, 0.5, 0.75, 0.5];
    let declaration = engine.blueprint_decl(&BlueprintId::new(TYPE)).unwrap().clone();
    engine.register_blueprint(declaration.with_catalog_tree(move || {
        crate::media::authoring::media_tree(
            "Solid Color".into(),
            ChannelDefinition {
                source: ChannelSource::SolidColor { rgba },
                ..ChannelDefinition::default()
            },
        )
        .0
    }));

    let parent = engine.node_id_by_uuid(folder).unwrap();
    let ack = apply_project_intent(
        &mut engine,
        UiEditIntent::CreateUserItem {
            parent,
            node_type: TYPE.into(),
            label: Some("From Add Media".into()),
            initial_params: Vec::new(),
        },
    );
    assert!(ack.success, "{ack:?}");
    apply(
        &mut engine,
        MediaEdit::CreateMediaByType {
            media_type: TYPE.into(),
            folder: None,
            label: Some("From automation".into()),
        },
    );
    let snapshot = inspect(&mut engine);
    assert_eq!(snapshot.media.len(), 2);
    for media in &snapshot.media {
        assert_eq!(media.media_kind, MediaKind::SolidColor);
        let [channel] = media.channels.as_slice() else {
            panic!("expected one authored channel");
        };
        assert_eq!(channel.definition.source, ChannelSource::SolidColor { rgba });
    }
}

#[test]
fn catalog_inspection_is_read_only_and_retains_channel_order_across_history_and_reload() {
    let mut engine = fixture();
    assert!(inspect(&mut engine).media.is_empty());
    let first = create(&mut engine, MediaKind::SolidColor);
    let MediaEditResult::Created { reference: second } = apply(
        &mut engine,
        MediaEdit::AddChannel {
            media: first.media,
            label: None,
        },
    ) else {
        panic!("created result")
    };
    let size = SizePolicy::Fixed {
        extent: Extent2D::new(640, 360).unwrap(),
    };
    apply(
        &mut engine,
        MediaEdit::ConfigureMediaResolution {
            media: first.media,
            size,
        },
    );
    let mut definition = crate::media::channel(&engine, second).unwrap().definition;
    definition.source = ChannelSource::SolidColor {
        rgba: [0.2, 0.4, 0.6, 0.5],
    };
    apply(
        &mut engine,
        MediaEdit::ConfigureChannel {
            reference: second,
            source: definition.source.clone(),
        },
    );
    let before = to_sparse_project_json_pretty(&engine).unwrap();
    let history = engine.undo_len();
    let snapshot = inspect(&mut engine);
    assert_eq!(engine.undo_len(), history);
    assert_eq!(to_sparse_project_json_pretty(&engine).unwrap(), before);
    assert_eq!(snapshot.media.len(), 1);
    assert_eq!(snapshot.media[0].channels[0].reference, first);
    assert_eq!(snapshot.media[0].channels[1].reference, second);
    assert_eq!(snapshot.media[0].channels[1].definition, definition);
    apply(
        &mut engine,
        MediaEdit::ReorderChannel {
            reference: second,
            after: None,
        },
    );
    assert_eq!(inspect(&mut engine).media[0].channels[0].reference, second);
    assert!(engine.undo().unwrap());
    assert_eq!(inspect(&mut engine), snapshot);
    assert!(engine.redo().unwrap());
    let reordered = inspect(&mut engine);
    let json = to_sparse_project_json_pretty(&engine).unwrap();
    let mut loaded = from_sparse_project_json::<crate::app::AppNode>(&json).unwrap();
    loaded.apply_edits().unwrap();
    assert_eq!(inspect(&mut loaded), reordered);
}

#[test]
fn catalog_lists_media_kinds_without_exposing_assets_as_media() {
    let mut engine = fixture();
    for kind in [MediaKind::SolidColor, MediaKind::Picture, MediaKind::SharedTexture] {
        create(&mut engine, kind);
    }
    apply(
        &mut engine,
        MediaEdit::ImportAsset {
            locator: AssetLocator::ProjectRelative {
                path: "image.png".to_owned().try_into().unwrap(),
            },
            label: None,
        },
    );
    let snapshot = inspect(&mut engine);
    assert_eq!(snapshot.media.len(), 3);
    assert_eq!(snapshot.media[2].media_kind, MediaKind::SharedTexture);
    assert!(snapshot.media.iter().all(|media| media.channels.len() == 1));
    assert_eq!(snapshot.assets.len(), 1);
    assert_eq!(snapshot.assets[0].label, "image.png");
    assert!(snapshot.assets[0].locator.is_some());
}
