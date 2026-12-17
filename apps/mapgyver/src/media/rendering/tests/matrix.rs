use super::*;
use crate::matrix::protocol::*;
use golden_video::plan::{BlendMode, LayerSource, RenderOperation};

#[test]
fn shader_and_web_are_demanded_through_the_full_matrix_crossfade() {
    let mut engine = engine();
    let shader = create(&mut engine, MediaKind::Shader);
    let web = create(&mut engine, MediaKind::Web);
    let matrix = create(&mut engine, MediaKind::Matrix);
    matrix_edit(
        &mut engine,
        matrix.media,
        MatrixEdit::AddLayers { parent: None, count: 1 },
    );
    matrix_edit(
        &mut engine,
        matrix.media,
        MatrixEdit::AddColumns { parent: None, count: 2 },
    );
    let authored = inspect(&mut engine, matrix.media);
    let MatrixItemId::Layer { id: layer } = authored.items[0].id else {
        panic!("expected a Layer");
    };
    let columns = [authored.columns[0].id, authored.columns[1].id];
    matrix_edit(
        &mut engine,
        matrix.media,
        MatrixEdit::SetCells {
            assignments: columns
                .into_iter()
                .zip([shader, web])
                .map(|(column, source)| CellAssignment {
                    layer,
                    column,
                    source: Some(source),
                })
                .collect(),
        },
    );
    let renderer = renderer();
    let clock = renderer.read_time().unwrap();
    let at = |millis| {
        clock
            .at_monotonic(clock.monotonic().checked_add(Duration::from_millis(millis)).unwrap())
            .unwrap()
    };
    let launch = |engine: &mut AppEngine, column, mode| {
        matrix_edit(engine, matrix.media, MatrixEdit::LaunchColumn { column, mode });
    };
    let demand = |capture: &CapturedChannels| {
        let ordered = super::super::derived::ordered(capture, &[matrix], 128, 128, 24, |_| (0, 0)).unwrap();
        assert!(ordered.rejected.is_empty());
        (ordered.references.contains(&shader), ordered.references.contains(&web))
    };
    launch(&mut engine, columns[0], LaunchMode::Cut);
    let capture = crate::media::capture_channels_at(&engine, &[matrix], 24, at(0)).unwrap();
    assert_eq!(demand(&capture), (true, false));
    launch(&mut engine, columns[1], LaunchMode::Configured);
    let mut capture = crate::media::capture_channels_at(&engine, &[matrix], 24, at(100)).unwrap();
    assert_eq!(demand(&capture), (true, true), "prepare incoming Web at zero weight");
    capture.settle_transitions(at(101)).unwrap();
    assert_eq!(demand(&capture), (true, true), "retain outgoing Shader during the fade");
    capture.settle_transitions(at(1000)).unwrap();
    assert_eq!(demand(&capture), (false, true));
    launch(&mut engine, columns[0], LaunchMode::Configured);
    let mut capture = crate::media::capture_channels_at(&engine, &[matrix], 24, at(1100)).unwrap();
    assert_eq!(demand(&capture), (true, true), "prepare incoming Shader at zero weight");
    capture.settle_transitions(at(1101)).unwrap();
    assert_eq!(demand(&capture), (true, true), "retain outgoing Web during the fade");
    capture.settle_transitions(at(2000)).unwrap();
    assert_eq!(demand(&capture), (true, false));
    close(renderer);
}

#[test]
fn layer_canvas_and_position_map_automatically_sized_cells_and_survive_output_resolution_override() {
    let mut engine = engine();
    let source = create(&mut engine, MediaKind::SolidColor);
    edit(
        &mut engine,
        MediaEdit::ConfigureMediaResolution {
            media: source.media,
            size: SizePolicy::Fixed {
                extent: Extent2D::new(4, 4).unwrap(),
            },
        },
    );
    let matrix = create(&mut engine, MediaKind::Matrix);
    let MediaEditResult::MatrixCreated { items, .. } = matrix_edit(
        &mut engine,
        matrix.media,
        MatrixEdit::AddLayers { parent: None, count: 1 },
    ) else {
        panic!()
    };
    let MatrixItemId::Layer { id: row } = items[0] else {
        panic!()
    };
    let MediaEditResult::MatrixCreated { columns, .. } = matrix_edit(
        &mut engine,
        matrix.media,
        MatrixEdit::AddColumns { parent: None, count: 1 },
    ) else {
        panic!()
    };
    matrix_edit(
        &mut engine,
        matrix.media,
        MatrixEdit::ConfigureLayer {
            layer: row,
            settings: LayerSettings {
                position: [2.0, 1.0],
                size: Extent2D::new(8, 4).unwrap(),
                ..Default::default()
            },
        },
    );
    matrix_edit(
        &mut engine,
        matrix.media,
        MatrixEdit::DropSource {
            layer: row,
            column: columns[0],
            source: source.media.0,
            copy: false,
        },
    );
    matrix_edit(
        &mut engine,
        matrix.media,
        MatrixEdit::LaunchColumn {
            column: columns[0],
            mode: LaunchMode::Cut,
        },
    );
    let layer = inspect(&mut engine, matrix.media).items[0].channel;
    matrix_edit(
        &mut engine,
        matrix.media,
        MatrixEdit::ConfigureItem {
            item: MatrixItemId::Layer { id: row },
            settings: CompositeSettings {
                expose_channel: true,
                ..Default::default()
            },
        },
    );
    let first = prepare(&engine, &[matrix, layer]);
    assert_eq!(
        first
            .channels
            .iter()
            .find(|channel| channel.reference == layer)
            .unwrap()
            .resolution
            .extent,
        Some(Extent2D::new(8, 4).unwrap())
    );
    let pass = first
        .submission
        .plan
        .passes
        .iter()
        .find(|pass| pass.output == first.entries[&layer].target)
        .unwrap();
    let RenderOperation::Composite { layers } = &pass.operation else {
        panic!()
    };
    let mapping = layers[0].mapping.as_ref().unwrap();
    assert_eq!(
        mapping.source_coordinate(golden_video::plan::Point { x: 0.5, y: 0.5 }),
        Some([0.5, 0.5])
    );
    assert_eq!(
        mapping.source_coordinate(golden_video::plan::Point { x: 0.125, y: 0.5 }),
        None,
        "Fit centers the square source in the non-square Layer"
    );
    edit(
        &mut engine,
        MediaEdit::ConfigureMediaResolution {
            media: matrix.media,
            size: SizePolicy::Fixed {
                extent: Extent2D::new(16, 8).unwrap(),
            },
        },
    );
    let scaled = prepare(&engine, &[matrix, layer]);
    assert_eq!(
        scaled
            .channels
            .iter()
            .find(|channel| channel.reference == layer)
            .unwrap()
            .resolution
            .extent,
        Some(Extent2D::new(16, 8).unwrap())
    );
    let pass = scaled
        .submission
        .plan
        .passes
        .iter()
        .find(|pass| pass.output == scaled.entries[&matrix].target)
        .unwrap();
    let RenderOperation::Composite { layers } = &pass.operation else {
        panic!()
    };
    let mapping = layers[0].mapping.as_ref().unwrap();
    assert_eq!(
        mapping.source_coordinate(golden_video::plan::Point { x: 0.375, y: 0.375 }),
        Some([0.5, 0.5])
    );
    assert_eq!(
        mapping.source_coordinate(golden_video::plan::Point { x: 0.0, y: 0.0 }),
        None
    );
    matrix_edit(
        &mut engine,
        matrix.media,
        MatrixEdit::ConfigureCell {
            layer: row,
            column: columns[0],
            settings: CellSettings {
                position: [1.0, 1.0],
                opacity: 0.5,
                ..Default::default()
            },
        },
    );
    matrix_edit(
        &mut engine,
        matrix.media,
        MatrixEdit::ConfigureItem {
            item: MatrixItemId::Layer { id: row },
            settings: CompositeSettings {
                opacity: 0.5,
                expose_channel: true,
                ..Default::default()
            },
        },
    );
    let placed = prepare(&engine, &[layer]);
    let pass = placed
        .submission
        .plan
        .passes
        .iter()
        .find(|pass| pass.output == placed.entries[&layer].target)
        .unwrap();
    let RenderOperation::Composite { layers } = &pass.operation else {
        panic!()
    };
    assert_eq!(
        layers[0].opacity.get(),
        0.25,
        "Cell and Layer opacity multiply for a single input"
    );
    assert_eq!(
        layers[0]
            .mapping
            .as_ref()
            .unwrap()
            .source_coordinate(golden_video::plan::Point { x: 0.625, y: 0.75 }),
        Some([0.5, 0.5])
    );
}

pub(super) fn matrix_edit(engine: &mut AppEngine, media: MediaId, operation: MatrixEdit) -> MediaEditResult {
    edit(engine, MediaEdit::Matrix { media, edit: operation })
}

#[test]
fn hidden_layer_is_internal_to_final_and_cannot_leak_through_a_concurrent_public_route() {
    let mut engine = engine();
    let source = create(&mut engine, MediaKind::SolidColor);
    let matrix = create(&mut engine, MediaKind::Matrix);
    let MediaEditResult::MatrixCreated { items, .. } = matrix_edit(
        &mut engine,
        matrix.media,
        MatrixEdit::AddLayers { parent: None, count: 1 },
    ) else {
        panic!()
    };
    let MatrixItemId::Layer { id: layer } = items[0] else {
        panic!()
    };
    let MediaEditResult::MatrixCreated { columns, .. } = matrix_edit(
        &mut engine,
        matrix.media,
        MatrixEdit::AddColumns { parent: None, count: 1 },
    ) else {
        panic!()
    };
    matrix_edit(
        &mut engine,
        matrix.media,
        MatrixEdit::SetCells {
            assignments: vec![CellAssignment {
                layer,
                column: columns[0],
                source: Some(source),
            }],
        },
    );
    matrix_edit(
        &mut engine,
        matrix.media,
        MatrixEdit::LaunchColumn {
            column: columns[0],
            mode: LaunchMode::Cut,
        },
    );
    let output = inspect(&mut engine, matrix.media).items[0].channel;
    let prepared = prepare(&engine, &[matrix, output]);
    let hidden = prepared
        .channels
        .iter()
        .find(|channel| channel.reference == output)
        .unwrap();
    assert_eq!(
        hidden.resolution.availability,
        crate::media::resolution::ChannelAvailability::Missing
    );
    assert_ne!(
        prepared.submission.plan.outputs[1].source,
        prepared.entries[&output].target
    );
    assert!(
        prepared
            .submission
            .plan
            .passes
            .iter()
            .any(|pass| pass.output == prepared.entries[&matrix].target
                && matches!(&pass.operation, RenderOperation::Composite { layers } if !layers.is_empty()))
    );
    let alone = crate::media::capture_channels(&engine, &[output], 16).unwrap();
    assert!(!alone.channels.iter().any(|channel| channel.reference == source));
}
pub(super) fn inspect(engine: &mut AppEngine, media: MediaId) -> MatrixSnapshot {
    let MediaEditResult::Matrix { snapshot } = matrix_edit(engine, media, MatrixEdit::Inspect) else {
        panic!()
    };
    snapshot
}
pub(super) fn prepare(engine: &AppEngine, roots: &[ChannelReference]) -> super::super::plan::Prepared {
    let owner = renderer();
    let routes = roots
        .iter()
        .enumerate()
        .map(|(i, channel)| ChannelRoute {
            output: OutputId::new(i as u64 + 1).unwrap(),
            channel: *channel,
        })
        .collect::<Vec<_>>();
    let result = super::super::plan::build(
        &capture_channels(engine, roots, 16).unwrap(),
        super::super::plan::Targets {
            routes: &routes,
            preview: None,
            screens: &[],
        },
        super::super::plan::Previous {
            channels: &Default::default(),
            screens: &Default::default(),
            preview_images: &Default::default(),
        },
        &mut 3,
        config().plan_limits,
        super::super::plan::Sources {
            observations: &owner.source_observations(),
            colors: &Default::default(),
            pictures: None,
            #[cfg(particle_gpu)]
            particles: None,
            #[cfg(all(windows, feature = "native-video"))]
            shaders: None,
            #[cfg(feature = "video-files")]
            videos: None,
            calibration: &mut Default::default(),
        },
    )
    .unwrap();
    close(owner);
    result
}

#[test]
fn selected_column_shares_layer_group_final_passes_and_group_opacity_is_post_composite() {
    let mut engine = engine();
    let source = create(&mut engine, MediaKind::SolidColor);
    resize(&mut engine, source, 4);
    let matrix = create(&mut engine, MediaKind::Matrix);
    edit(
        &mut engine,
        MediaEdit::ConfigureMediaResolution {
            media: matrix.media,
            size: SizePolicy::Fixed {
                extent: Extent2D::new(4, 2).unwrap(),
            },
        },
    );
    matrix_edit(
        &mut engine,
        matrix.media,
        MatrixEdit::Configure {
            settings: MatrixSettings { ..Default::default() },
        },
    );
    let MediaEditResult::MatrixCreated { items, .. } = matrix_edit(
        &mut engine,
        matrix.media,
        MatrixEdit::AddGroup {
            parent: None,
            label: None,
        },
    ) else {
        panic!()
    };
    let group = items[0];
    let MatrixItemId::Group { id: group_id } = group else {
        panic!()
    };
    matrix_edit(
        &mut engine,
        matrix.media,
        MatrixEdit::AddLayers {
            parent: Some(group_id),
            count: 2,
        },
    );
    matrix_edit(
        &mut engine,
        matrix.media,
        MatrixEdit::AddColumns { parent: None, count: 2 },
    );
    let authored = inspect(&mut engine, matrix.media);
    let layers = authored
        .items
        .iter()
        .filter_map(|item| {
            if let MatrixItemId::Layer { id } = item.id {
                Some((id, item.channel))
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    let group_channel = authored.items.iter().find(|item| item.id == group).unwrap().channel;
    matrix_edit(
        &mut engine,
        matrix.media,
        MatrixEdit::ConfigureItem {
            item: group,
            settings: CompositeSettings {
                opacity: 0.5,
                blend: BlendMode::Add,
                enabled: true,
                expose_channel: true,
            },
        },
    );
    matrix_edit(
        &mut engine,
        matrix.media,
        MatrixEdit::SetCells {
            assignments: layers
                .iter()
                .map(|(layer, _)| CellAssignment {
                    layer: *layer,
                    column: authored.columns[0].id,
                    source: Some(source),
                })
                .collect(),
        },
    );
    matrix_edit(
        &mut engine,
        matrix.media,
        MatrixEdit::LaunchColumn {
            column: authored.columns[0].id,
            mode: LaunchMode::Cut,
        },
    );
    let roots = [matrix, group_channel, layers[0].1];
    matrix_edit(
        &mut engine,
        matrix.media,
        MatrixEdit::ConfigureItem {
            item: MatrixItemId::Layer { id: layers[0].0 },
            settings: CompositeSettings {
                expose_channel: true,
                ..Default::default()
            },
        },
    );
    let capture = capture_channels(&engine, &roots, 16).unwrap();
    assert_eq!(capture.channels.len(), 7);
    let root_id = engine.node_id_by_uuid(matrix.channel.0).unwrap();
    let crate::app::AppNode::MediaChannel(root) = engine.nodes.get(root_id).unwrap() else {
        panic!()
    };
    let index = root.matrix_playback().unwrap().cached().unwrap();
    let prepared = prepare(&engine, &roots);
    assert_eq!(prepared.submission.plan.passes.len(), 6); // five shared channels + group scratch
    let owner = renderer();
    let mut limits = config().plan_limits;
    limits.max_passes = 5;
    let bounded = super::super::plan::build(
        &capture,
        super::super::plan::Targets {
            routes: &[
                ChannelRoute {
                    output: OutputId::new(1).unwrap(),
                    channel: matrix,
                },
                ChannelRoute {
                    output: OutputId::new(2).unwrap(),
                    channel: source,
                },
            ],
            preview: None,
            screens: &[],
        },
        super::super::plan::Previous {
            channels: &Default::default(),
            screens: &Default::default(),
            preview_images: &Default::default(),
        },
        &mut 3,
        limits,
        super::super::plan::Sources {
            observations: &owner.source_observations(),
            colors: &Default::default(),
            pictures: None,
            #[cfg(particle_gpu)]
            particles: None,
            #[cfg(all(windows, feature = "native-video"))]
            shaders: None,
            #[cfg(feature = "video-files")]
            videos: None,
            calibration: &mut Default::default(),
        },
    )
    .unwrap();
    assert!(bounded.submission.plan.passes.len() <= 5);
    assert_eq!(
        bounded
            .channels
            .iter()
            .find(|channel| channel.reference == group_channel)
            .unwrap()
            .resolution
            .availability,
        crate::media::resolution::ChannelAvailability::Unavailable
    );
    assert_eq!(
        bounded
            .channels
            .iter()
            .find(|channel| channel.reference == source)
            .unwrap()
            .resolution
            .availability,
        crate::media::resolution::ChannelAvailability::Ready
    );
    close(owner);
    let scratch = prepared.entries[&group_channel].scratch.unwrap();
    let group_pass = prepared
        .submission
        .plan
        .passes
        .iter()
        .find(|pass| pass.output == prepared.entries[&group_channel].target)
        .unwrap();
    let RenderOperation::Composite { layers: group_layers } = &group_pass.operation else {
        panic!()
    };
    assert_eq!(group_layers.len(), 1);
    assert_eq!(group_layers[0].source, LayerSource::Texture(scratch));
    assert_eq!(group_layers[0].opacity, golden_video::Opacity::new(0.5).unwrap());
    let scratch_pass = prepared
        .submission
        .plan
        .passes
        .iter()
        .find(|pass| pass.output == scratch)
        .unwrap();
    let RenderOperation::Composite { layers: scratch_layers } = &scratch_pass.operation else {
        panic!()
    };
    assert_eq!(scratch_layers.len(), 2);
    assert!(
        scratch_layers
            .iter()
            .all(|layer| layer.opacity == golden_video::Opacity::OPAQUE)
    );
    matrix_edit(
        &mut engine,
        matrix.media,
        MatrixEdit::LaunchColumn {
            column: authored.columns[1].id,
            mode: LaunchMode::Cut,
        },
    );
    assert!(!capture.is_current());
    assert_eq!(capture_channels(&engine, &[matrix], 16).unwrap().channels.len(), 1);
    let crate::app::AppNode::MediaChannel(root) = engine.nodes.get(root_id).unwrap() else {
        panic!()
    };
    assert!(std::sync::Arc::ptr_eq(
        &index,
        &root.matrix_playback().unwrap().cached().unwrap()
    ));
    let empty = prepare(&engine, &[matrix]);
    let RenderOperation::Composite { layers } = &empty.submission.plan.passes[0].operation else {
        panic!()
    };
    assert!(layers.is_empty());
    matrix_edit(
        &mut engine,
        matrix.media,
        MatrixEdit::LaunchColumn {
            column: authored.columns[0].id,
            mode: LaunchMode::Cut,
        },
    );
    let before = capture_channels(&engine, &[matrix], 16).unwrap();
    matrix_edit(
        &mut engine,
        matrix.media,
        MatrixEdit::ConfigureItem {
            item: group,
            settings: CompositeSettings {
                enabled: false,
                ..Default::default()
            },
        },
    );
    assert!(!before.is_current());
    assert_eq!(capture_channels(&engine, &[matrix], 16).unwrap().channels.len(), 1);
    assert!(engine.undo().unwrap());
    assert_eq!(capture_channels(&engine, &[matrix], 16).unwrap().channels.len(), 7);
    matrix_edit(
        &mut engine,
        matrix.media,
        MatrixEdit::RemoveColumn {
            column: authored.columns[0].id,
        },
    );
    // Authoring does not stop a committed clip; a new explicit launch changes playback.
    assert_eq!(capture_channels(&engine, &[matrix], 16).unwrap().channels.len(), 7);
    assert!(engine.undo().unwrap());
    assert_eq!(capture_channels(&engine, &[matrix], 16).unwrap().channels.len(), 7);
    matrix_edit(
        &mut engine,
        matrix.media,
        MatrixEdit::LaunchColumn {
            column: authored.columns[1].id,
            mode: LaunchMode::Cut,
        },
    );
    assert_eq!(capture_channels(&engine, &[matrix], 16).unwrap().channels.len(), 1);
}
