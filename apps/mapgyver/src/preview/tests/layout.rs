use crate::media::protocol::{ChannelId, ChannelReference, MediaId};
use crate::preview::{layout::PreviewLayout, protocol::PreviewSource};
use crate::screens::protocol::ScreenId;
use golden_core::model::NodeUuid;
use golden_io::RevisionSource;
use golden_video::plan::{
    OverlayPrimitive, OverlayShape, PlanLimits, RenderOperation, RenderPass, RenderPlan, UnitRect,
};
use golden_video::preview::{PreviewSnapshot, ResolvedView};
use golden_video::runtime::PlanSubmission;
use golden_video::{
    AlphaMode, ColorEncoding, Extent2D, LinearColor, OutputId, PassId, PixelFormat, TextureDescriptor, TextureId,
};
use std::collections::HashMap;

#[test]
fn native_active_areas_are_black_even_without_sources_while_the_workbench_keeps_its_theme() {
    let screens = [
        ScreenId(NodeUuid(uuid::Uuid::new_v4())),
        ScreenId(NodeUuid(uuid::Uuid::new_v4())),
    ];
    let destinations = [
        UnitRect {
            x: 0.,
            y: 0.25,
            width: 0.4,
            height: 0.5,
        },
        UnitRect {
            x: 0.6,
            y: 0.25,
            width: 0.4,
            height: 0.5,
        },
    ];
    let revision = RevisionSource::default();
    let reader = revision.reader();
    let descriptor = TextureDescriptor {
        extent: Extent2D::new(128, 64).unwrap(),
        format: PixelFormat::Rgba16Float,
        color_encoding: ColorEncoding::Linear,
        alpha_mode: AlphaMode::Premultiplied,
    };
    let preview = PreviewLayout {
        particle_editor_rate: None,
        output: OutputId::new(1).unwrap(),
        descriptor,
        layout: PreviewSnapshot::new(
            reader.current(),
            screens
                .into_iter()
                .zip(destinations)
                .map(|(screen, destination)| ResolvedView {
                    id: uuid::Uuid::new_v4(),
                    source: serde_json::to_string(&PreviewSource::Screen { screen }).unwrap(),
                    destination,
                    backdrop: UnitRect::FULL,
                    overlays: std::sync::Arc::from([OverlayPrimitive {
                        hit: None,
                        shape: OverlayShape::Quad {
                            corners: [[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
                        },
                        fill: [120. / 255., 170. / 255., 250. / 255., 24. / 255.],
                        stroke: [0., 0., 0., 0.],
                        width: 1.,
                        dash: None,
                    }]),
                    overlay_scale: 1.0,
                    overlay_capacity: 1,
                    raster_parameters: Default::default(),
                    tile_groups: None,
                    source_rect: UnitRect::FULL,
                })
                .collect(),
            reader.guard_at(reader.current()),
            golden_video::LinearColor::from_srgba8([21, 21, 21, 255]),
        ),
    };
    let source = TextureId::new(PreviewLayout::RESERVED_TEXTURES + 1).unwrap();
    let mut submission = PlanSubmission::new(RenderPlan::default());
    submission.plan.passes.push(RenderPass {
        id: PassId::new(source.get()).unwrap(),
        output: source,
        descriptor,
        operation: RenderOperation::Clear(LinearColor::from_straight(1., 0., 0., 0.5).unwrap()),
    });
    // The second screen has no available texture. It still owns an active black rectangle.
    preview
        .append(
            &mut submission,
            &HashMap::new(),
            &HashMap::from([(screens[0], source)]),
            &HashMap::new(),
            &mut Default::default(),
            None,
        )
        .unwrap();
    let pass = |id| {
        submission
            .plan
            .passes
            .iter()
            .find(|pass| pass.output == TextureId::new(id).unwrap())
            .unwrap()
    };
    let RenderOperation::Clear(theme) = pass(2).operation else {
        panic!("theme base missing")
    };
    assert_eq!(theme, golden_video::LinearColor::from_srgba8([21, 21, 21, 255]));
    let RenderOperation::Clear(black) = pass(4).operation else {
        panic!("black fill missing")
    };
    assert_eq!(black.components(), [0., 0., 0., 1.]);
    let RenderOperation::Regions {
        regions: black_regions,
        visibility,
    } = &pass(5).operation
    else {
        panic!("active regions missing")
    };
    assert!(visibility.is_none());
    assert_eq!(black_regions.len(), destinations.len());
    assert_eq!(
        black_regions
            .iter()
            .map(|region| region.destination)
            .collect::<Vec<_>>(),
        destinations
    );
    assert!(
        black_regions
            .iter()
            .all(|region| region.source == TextureId::new(4).unwrap())
    );
    let RenderOperation::Regions { regions: content, .. } = &pass(1).operation else {
        panic!("source regions missing")
    };
    assert_eq!(content.len(), 1);
    assert_eq!(content[0].source, source);
    assert!(black_regions.iter().all(|region| {
        region
            .placement
            .as_ref()
            .is_none_or(|placement| placement.overlay_capacity() == 0)
    }));
    assert_eq!(content[0].placement.as_ref().unwrap().overlay_capacity(), 1);
    let RenderOperation::Composite { layers } = &pass(3).operation else {
        panic!("compositor missing")
    };
    assert_eq!(
        layers
            .iter()
            .map(|layer| layer.source.texture().unwrap().get())
            .collect::<Vec<_>>(),
        [2, 5, 1]
    );
    assert_eq!(submission.plan.passes.len(), PreviewLayout::PASS_COUNT + 1);
    submission
        .plan
        .compile(&PlanLimits {
            max_passes: 16,
            max_external_textures: 16,
            max_outputs: 1,
            max_dependencies: 64,
            max_texture_dimension: 1024,
            max_texture_bytes: 16 * 1024 * 1024,
        })
        .unwrap();
}

#[test]
fn checkerboard_changes_only_the_opted_in_native_aperture() {
    let reference = ChannelReference {
        media: MediaId(NodeUuid(uuid::Uuid::new_v4())),
        channel: ChannelId(NodeUuid(uuid::Uuid::new_v4())),
    };
    let descriptor = TextureDescriptor {
        extent: Extent2D::new(1920, 1080).unwrap(),
        format: PixelFormat::Rgba16Float,
        color_encoding: ColorEncoding::Linear,
        alpha_mode: AlphaMode::Premultiplied,
    };
    let revision = RevisionSource::default();
    let reader = revision.reader();
    let sources = [
        PreviewSource::Channel { reference },
        PreviewSource::ChannelTransparency { reference },
    ];
    let layout = PreviewLayout {
        particle_editor_rate: None,
        output: OutputId::new(1).unwrap(),
        descriptor,
        layout: PreviewSnapshot::new(
            reader.current(),
            sources
                .into_iter()
                .enumerate()
                .map(|(slot, source)| ResolvedView {
                    id: uuid::Uuid::new_v4(),
                    source: serde_json::to_string(&source).unwrap(),
                    destination: UnitRect {
                        x: slot as f32 * 0.5,
                        width: 0.5,
                        height: 0.5,
                        ..UnitRect::FULL
                    },
                    source_rect: UnitRect::FULL,
                    backdrop: UnitRect::FULL,
                    overlays: Default::default(),
                    overlay_scale: 1.0,
                    overlay_capacity: 0,
                    raster_parameters: Default::default(),
                    tile_groups: None,
                })
                .collect(),
            reader.guard_at(reader.current()),
            LinearColor::TRANSPARENT,
        ),
    };
    let channel = TextureId::new(PreviewLayout::RESERVED_TEXTURES + 1).unwrap();
    let media_op = RenderOperation::Clear(LinearColor::from_straight(0., 0., 1., 0.5).unwrap());
    let saved_output = golden_video::plan::PlanOutput {
        id: OutputId::new(2).unwrap(),
        source: channel,
    };
    let mut submission = PlanSubmission::new(RenderPlan {
        passes: vec![RenderPass {
            id: PassId::new(channel.get()).unwrap(),
            output: channel,
            descriptor,
            operation: media_op,
        }],
        outputs: vec![saved_output],
        ..Default::default()
    });
    layout
        .append(
            &mut submission,
            &HashMap::from([(reference, channel)]),
            &HashMap::new(),
            &HashMap::new(),
            &mut Default::default(),
            None,
        )
        .unwrap();
    let passes = &submission.plan.passes;
    let regions = |id| {
        let pass = passes.iter().find(|pass| pass.output.get() == id).unwrap();
        let RenderOperation::Regions { regions, .. } = &pass.operation else {
            panic!("expected preview regions")
        };
        regions
    };
    assert_eq!(submission.plan.outputs[0].source, channel);
    assert_eq!(
        regions(1).iter().map(|view| view.source).collect::<Vec<_>>(),
        [channel; 2]
    );
    let backdrops = regions(5);
    assert_eq!(backdrops[0].source.get(), 4);
    let checker = passes.iter().find(|pass| pass.output == backdrops[1].source).unwrap();
    assert_eq!(checker.descriptor.extent, Extent2D::new(192, 108).unwrap());
    let RenderOperation::Composite { layers } = &checker.operation else {
        panic!("expected procedural backing")
    };
    assert!(matches!(
        &layers[0].source,
        golden_video::plan::LayerSource::Pattern(golden_video::plan::Pattern::Canvas(canvas))
            if canvas.primitives()[0].shape() == golden_video::plan::CanvasShape::Checkerboard
    ));
    assert_eq!(passes.len(), 1 + layout.pass_count().unwrap());
    let limits = crate::preview::config::configuration(128 * 1024 * 1024, None)
        .video
        .plan_limits;
    submission.plan.compile(&limits).unwrap();
}
