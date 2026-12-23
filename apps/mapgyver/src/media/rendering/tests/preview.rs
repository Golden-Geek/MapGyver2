use super::*;
use golden_io::RevisionSource;
use golden_video::plan::{RenderOperation, UnitRect};
use golden_video::preview::{PreviewSnapshot, ResolvedView};
use golden_video::{AlphaMode, ColorEncoding, PixelFormat, TextureId};

#[test]
#[cfg(particle_gpu)]
fn particle_editor_alone_batches_five_simulation_pools_into_one_view() {
    check_particle_views(CameraCase::Sprites);
}

#[test]
#[cfg(particle_gpu)]
fn particle_editor_and_channel_share_one_shadow_atlas_and_five_pools() {
    check_particle_views(CameraCase::Solids);
}

#[test]
#[cfg(particle_gpu)]
fn particle_cube_uses_four_vertices_in_both_cameras_and_shadow_tiles() {
    check_particle_views(CameraCase::Cube);
    check_particle_views(CameraCase::FacetedCube);
}

#[test]
#[cfg(particle_gpu)]
fn particle_volume_uses_independent_camera_grids_and_one_shadow_atlas_without_resimulation() {
    check_particle_views(CameraCase::Haze);
}

#[test]
#[cfg(particle_gpu)]
fn particle_cloud_reads_all_pools_before_shading_both_views() {
    check_particle_views(CameraCase::Cloud);
}

#[test]
#[cfg(particle_gpu)]
fn particle_volume_only_skips_mesh_shadow_surface_and_transparency_draws() {
    check_particle_views(CameraCase::VolumeOnly);
}

#[cfg(particle_gpu)]
#[derive(Clone, Copy, PartialEq, Eq)]
enum CameraCase {
    Sprites,
    Solids,
    Cube,
    FacetedCube,
    Haze,
    Cloud,
    VolumeOnly,
}

#[cfg(particle_gpu)]
fn check_particle_views(case: CameraCase) {
    use crate::preview::{capture::capture_presentation, protocol::PreviewSource};
    use golden_core::parameter::{ParamValue, ParameterEventBehaviour};
    use golden_video::plan::ProcedureRasterMode;
    let shadows = case != CameraCase::Sprites;
    let cloud = matches!(case, CameraCase::Cloud | CameraCase::VolumeOnly);
    let volume = case == CameraCase::Haze || cloud;
    let mut engine = engine();
    let reference = create(&mut engine, MediaKind::ParticleSystem);
    let owner = engine.node_id_by_uuid(reference.media.0).unwrap();
    let tree = engine.process_tree_snapshot();
    let capacity = ["particle_scene", "particles", "simulation", "capacity"]
        .into_iter()
        .fold(owner, |parent, key| tree.find_child_by_decl_id(parent, key).unwrap());
    let edited = apply_project_intent(
        &mut engine,
        UiEditIntent::SetParam {
            node: capacity,
            value: ParamValue::Int(4_999_999),
            behaviour: ParameterEventBehaviour::Append,
        },
    );
    assert!(edited.success, "{edited:?}");
    let mut limits = config().plan_limits;
    let mut routes = Vec::new();
    if shadows {
        let scene = tree.find_child_by_decl_id(owner, "particle_scene").unwrap();
        let settings = tree.find_child_by_decl_id(scene, "particles").unwrap();
        let shape = match case {
            CameraCase::Cube => "Cube",
            CameraCase::FacetedCube => "Faceted Cube",
            _ => "Sphere",
        };
        for (folder, key, value) in [
            ("appearance", "render_mode", ParamValue::Enum("Solid Mesh".into())),
            ("solid_mesh", "mesh_shape", ParamValue::Enum(shape.into())),
            ("solid_mesh", "cast_shadows", ParamValue::Bool(true)),
        ] {
            let folder = tree.find_child_by_decl_id(settings, folder).unwrap();
            let node = tree.find_child_by_decl_id(folder, key).unwrap();
            let edit = apply_project_intent(
                &mut engine,
                UiEditIntent::SetParam {
                    node,
                    value,
                    behaviour: ParameterEventBehaviour::Append,
                },
            );
            assert!(edit.success, "{edit:?}");
        }
        for _ in 0..2 {
            let edit = apply_project_intent(
                &mut engine,
                UiEditIntent::CreateUserItem {
                    parent: scene,
                    node_type: "mapgyver.particle.light".into(),
                    label: None,
                    initial_params: vec![],
                },
            );
            assert!(edit.success, "{edit:?}");
        }
        routes.push(ChannelRoute {
            channel: reference,
            output: OutputId::new(2).unwrap(),
        });
        limits.max_texture_bytes = 256 * 1024 * 1024;
        if volume {
            let node = tree.find_child_by_decl_id(settings, "volumetric_light").unwrap();
            let edit = apply_project_intent(
                &mut engine,
                UiEditIntent::PatchMeta {
                    node,
                    patch: golden_core::node::NodeMetaPatch {
                        enabled: Some(true),
                        ..Default::default()
                    }
                    .into(),
                },
            );
            assert!(edit.success, "{edit:?}");
            if cloud {
                for (field, value) in [
                    ("particle_contribution", ParamValue::Float(5.0)),
                    ("volume_only", ParamValue::Bool(case == CameraCase::VolumeOnly)),
                ] {
                    let edit = apply_project_intent(
                        &mut engine,
                        UiEditIntent::SetParam {
                            node: tree.find_child_by_decl_id(node, field).unwrap(),
                            value,
                            behaviour: ParameterEventBehaviour::Append,
                        },
                    );
                    assert!(edit.success, "{edit:?}");
                }
            }
            // Both cameras submit a scatter and an integration pass in addition
            // to their surface draws. Exercise admission with the product limits.
            limits = crate::preview::config::configuration(512 * 1024 * 1024, None)
                .video
                .plan_limits;
        }
    }
    #[cfg(native_d3d11)]
    let source = PreviewSource::ParticleView { reference };
    #[cfg(portable_preview)]
    let source = PreviewSource::BrowserParticleView {
        reference,
        view: uuid::Uuid::new_v4(),
    };
    let capture = capture_presentation(&engine, &[source], 8, 8, &[]).unwrap();
    let particles = prepare_particles(&capture.channels, &[reference]);
    assert!(
        capture.outputs.is_empty(),
        "the editor must not need a configured Screen"
    );
    let output = OutputId::new(1).unwrap();
    let descriptor = golden_video::TextureDescriptor {
        extent: Extent2D::new(800, 450).unwrap(),
        format: PixelFormat::Rgba8Unorm,
        color_encoding: ColorEncoding::Linear,
        alpha_mode: AlphaMode::Premultiplied,
    };
    #[cfg(portable_preview)]
    let outputs = crate::preview::layout::PreviewOutputs::default().with_frames(
        vec![crate::preview::layout::PreviewFrameRoute {
            output,
            source,
            particle_camera: Some(golden_video::plan::RasterParameters::new(&[[0.0; 4]; 4]).unwrap()),
        }],
        descriptor,
    );
    #[cfg(native_d3d11)]
    let outputs = {
        let revision = RevisionSource::default();
        let reader = revision.reader();
        let rect = UnitRect::FULL;
        crate::preview::layout::PreviewOutputs::from(PreviewLayout {
            particle_editor_rate: (case == CameraCase::Cloud).then(|| golden_time::RationalRate::new(20, 1).unwrap()),
            output,
            descriptor,
            layout: PreviewSnapshot::new(
                reader.current(),
                vec![ResolvedView {
                    id: uuid::Uuid::new_v4(),
                    source: serde_json::to_string(&source).unwrap(),
                    destination: rect,
                    backdrop: rect,
                    source_rect: rect,
                    overlays: Default::default(),
                    overlay_scale: 1.0,
                    overlay_capacity: 0,
                    raster_parameters: [[0.0; 4]; 4].into(),
                    tile_groups: None,
                }],
                reader.guard_at(reader.current()),
                golden_video::LinearColor::TRANSPARENT,
            ),
        })
    };
    let renderer = renderer();
    let mut observations = renderer.source_observations();
    observations.gpu_procedures = true;
    let mut next = PreviewLayout::RESERVED_TEXTURES;
    let plan = super::super::plan::build(
        &capture.channels,
        super::super::plan::Targets {
            screens: &[],
            routes: &routes,
            preview: Some(&outputs),
        },
        super::super::plan::Previous {
            channels: &Default::default(),
            screens: &Default::default(),
            preview_images: &Default::default(),
        },
        &mut next,
        limits,
        super::super::plan::Sources {
            observations: &observations,
            paint: &Default::default(),
            pictures: None,
            #[cfg(particle_gpu)]
            particles: Some(&particles),
            #[cfg(native_d3d11)]
            shaders: None,
            #[cfg(feature = "video-files")]
            videos: None,
            calibration: &mut Default::default(),
        },
    )
    .unwrap()
    .submission
    .plan
    .compile(&limits)
    .unwrap();
    let particle_passes = plan
        .passes()
        .iter()
        .filter(|pass| matches!(pass.operation, RenderOperation::Procedure(_)))
        .collect::<Vec<_>>();
    assert_eq!(particle_passes.len(), 5);
    let owners = particle_passes
        .iter()
        .map(|pass| {
            assert_eq!(pass.descriptor.extent, Extent2D::new(1, 1).unwrap());
            pass.output
        })
        .collect::<Vec<_>>();
    let view_passes = plan
        .passes()
        .iter()
        .filter_map(|pass| match &pass.operation {
            RenderOperation::ProcedureRaster(draw) => Some(draw),
            _ => None,
        })
        .collect::<Vec<_>>();
    let editor_target = 1u64 << 62;
    let mut paced = 0;
    for pass in plan.passes() {
        if let RenderOperation::ProcedureRaster(draw) = &pass.operation {
            if pass.output.get() >= editor_target {
                paced += 1;
                let expected = if cfg!(native_d3d11) && case == CameraCase::Cloud {
                    20
                } else {
                    30
                };
                assert_eq!(
                    draw.update_rate(),
                    Some(golden_time::RationalRate::new(expected, 1).unwrap())
                );
                if pass.output.get() == editor_target {
                    assert_eq!(pass.descriptor.extent, Extent2D::new(1280, 720).unwrap());
                }
            } else {
                assert_eq!(
                    draw.update_rate(),
                    None,
                    "shared atlas and main camera stay unrestricted"
                );
            }
        }
    }
    assert_eq!(
        paced,
        if cloud {
            4
        } else if volume {
            3
        } else {
            1
        }
    );
    let density = ProcedureRasterMode::AdditiveStrip;
    let deposits = view_passes
        .iter()
        .filter(|pass| pass.mode() == density)
        .collect::<Vec<_>>();
    assert_eq!(deposits.len(), if cloud { 2 } else { 0 });
    for pass in deposits {
        assert_eq!(pass.sources(), owners);
        assert_eq!(pass.vertices(), 4);
        assert!(!pass.deferred_shading());
    }
    if case == CameraCase::VolumeOnly {
        assert_eq!(view_passes.len(), 8);
        assert!(
            view_passes
                .iter()
                .all(|draw| draw.is_fullscreen() || draw.mode() == density)
        );
        assert!(view_passes.iter().all(|draw| draw.textures()[0].is_none()));
        assert_eq!(
            view_passes.iter().filter(|draw| draw.textures()[4].is_some()).count(),
            2
        );
        close(renderer);
        return;
    }
    if shadows {
        assert_eq!(
            view_passes.len(),
            if cloud {
                9
            } else if volume {
                7
            } else {
                3
            }
        );
        assert_eq!(view_passes[0].tile_count(), 2);
        for draw in view_passes
            .iter()
            .filter(|draw| !draw.is_fullscreen() && draw.mode() != density)
        {
            if case == CameraCase::FacetedCube {
                assert_eq!(draw.vertices(), 36);
                assert!(matches!(
                    draw.mode(),
                    ProcedureRasterMode::DepthTriangles | ProcedureRasterMode::WeightedTriangles
                ));
            } else {
                assert_eq!(draw.vertices(), 4);
                assert!(matches!(
                    draw.mode(),
                    ProcedureRasterMode::DepthStrip | ProcedureRasterMode::WeightedStrip
                ));
            }
        }
        let atlas = plan
            .passes()
            .iter()
            .find(|pass| matches!(&pass.operation,RenderOperation::ProcedureRaster(draw) if draw.tile_count()==2))
            .unwrap();
        assert_eq!(atlas.descriptor.extent, Extent2D::new(2048, 1024).unwrap());
        assert_eq!(view_passes[0].sources(), owners);
        let mut grids = Vec::new();
        for &draw in view_passes[1..]
            .iter()
            .filter(|v| !v.is_fullscreen() && v.mode() != density)
        {
            assert_eq!(draw.sources(), owners);
            assert_eq!(draw.tile_count(), 1);
            assert!(draw.deferred_shading());
            assert_eq!(draw.textures()[0], Some(atlas.output));
            assert_eq!(draw.textures().iter().flatten().count(), if volume { 2 } else { 1 });
            if volume {
                let lookup = |target| plan.passes().iter().find(|pass| pass.output == target).unwrap();
                let integrated = lookup(draw.textures()[3].unwrap());
                let RenderOperation::ProcedureRaster(prefix) = &integrated.operation else {
                    panic!()
                };
                let raw = lookup(prefix.textures()[3].unwrap());
                let RenderOperation::ProcedureRaster(scatter) = &raw.operation else {
                    panic!()
                };
                assert_eq!(scatter.textures()[0], Some(atlas.output));
                assert_eq!(raw.descriptor, integrated.descriptor);
                assert_eq!(scatter.textures()[4].is_some(), cloud);
                if let Some(texture) = scatter.textures()[4] {
                    let pass = lookup(texture);
                    assert_eq!(pass.descriptor, raw.descriptor);
                    assert!(matches!(&pass.operation, RenderOperation::ProcedureRaster(v) if v.mode()==density));
                }
                for pass in [prefix, scatter] {
                    assert!(pass.is_fullscreen());
                    assert_eq!(pass.sources(), &owners[..1]);
                }
                grids.push(integrated.output);
            }
        }
        if volume {
            assert_eq!(grids.len(), 2);
            assert_ne!(grids[0], grids[1]);
        }
        close(renderer);
        return;
    }
    assert_eq!(view_passes.len(), 1);
    assert!(!view_passes[0].deferred_shading());
    assert_eq!(view_passes[0].sources(), owners);
    assert_eq!(
        view_passes[0].mode(),
        golden_video::plan::ProcedureRasterMode::BlendedStrip
    );
    assert_eq!(view_passes[0].vertices(), 4);
    close(renderer);
}

#[test]
fn channel_status_keeps_its_extent_alongside_3d_editor_status() {
    use crate::preview::{capture::capture_preview, protocol::PreviewSource};
    let mut engine = engine();
    let reference = create(&mut engine, MediaKind::SolidColor);
    let extent = Extent2D::new(1920, 720).unwrap();
    edit(
        &mut engine,
        MediaEdit::ConfigureMediaResolution {
            media: reference.media,
            size: SizePolicy::Fixed { extent },
        },
    );
    let channel = PreviewSource::Channel { reference };
    let capture = capture_preview(&engine, &[channel], 8, 8).unwrap();
    let mut renderer = renderer();
    let request = renderer.publish(capture.channels.clone(), routes(reference)).unwrap();
    installed(&renderer, request);
    let baseline = capture.statuses(renderer.channels());
    assert_eq!(baseline.len(), 1);
    assert_eq!(baseline[0].source, channel);
    assert_eq!(baseline[0].extent, Some(extent));

    for editor in [
        PreviewSource::ParticleView { reference },
        PreviewSource::BrowserParticleView {
            reference,
            view: uuid::Uuid::new_v4(),
        },
    ] {
        let capture = capture_preview(&engine, &[editor, channel], 8, 8).unwrap();
        let statuses = capture.statuses(renderer.channels());
        assert_eq!(statuses.len(), 2);
        assert!(statuses.contains(&baseline[0]));
        let editor_status = statuses.iter().find(|status| status.source == editor).unwrap();
        assert_eq!(editor_status.extent, Some(Extent2D::new(1280, 720).unwrap()));
        assert!(editor_status.error.is_none());
    }
    close(renderer);
}

#[test]
fn preview_reuses_channel_textures_and_withdraws_geometry_without_revoking_other_outputs() {
    let mut engine = engine();
    let reference = create(&mut engine, MediaKind::SolidColor);
    resize(&mut engine, reference, 2);
    let capture = capture_channels(&engine, &[reference], 8).unwrap();
    let revision = RevisionSource::default();
    let reader = revision.reader();
    let rect = UnitRect {
        x: 0.,
        y: 0.,
        width: 0.5,
        height: 1.,
    };
    let view = ResolvedView {
        id: uuid::Uuid::new_v4(),
        source: serde_json::to_string(&crate::preview::protocol::PreviewSource::Channel { reference }).unwrap(),
        destination: rect,
        backdrop: rect,
        overlays: std::sync::Arc::from([]),
        overlay_scale: 1.0,
        overlay_capacity: 0,
        raster_parameters: Default::default(),
        tile_groups: None,
        source_rect: UnitRect { width: 1., ..rect },
    };
    let preview = PreviewLayout {
        particle_editor_rate: None,
        output: OutputId::new(9).unwrap(),
        descriptor: golden_video::TextureDescriptor {
            extent: Extent2D::new(8, 8).unwrap(),
            format: PixelFormat::Rgba8Unorm,
            color_encoding: ColorEncoding::Linear,
            alpha_mode: AlphaMode::Premultiplied,
        },
        layout: PreviewSnapshot::new(
            reader.current(),
            vec![
                view.clone(),
                ResolvedView {
                    id: uuid::Uuid::new_v4(),
                    ..view
                },
            ],
            reader.guard_at(reader.current()),
            golden_video::LinearColor::from_srgba8([21, 21, 21, 255]),
        ),
    };
    let renderer = renderer();
    let mut next = PreviewLayout::RESERVED_TEXTURES;
    let prepared = super::super::plan::build(
        &capture,
        super::super::plan::Targets {
            screens: &[],
            routes: &routes(reference),
            preview: Some(&crate::preview::layout::PreviewOutputs::from(preview.clone())),
        },
        super::super::plan::Previous {
            channels: &HashMap::new(),
            screens: &HashMap::new(),
            preview_images: &Default::default(),
        },
        &mut next,
        config().plan_limits,
        super::super::plan::Sources {
            observations: &renderer.source_observations(),
            paint: &Default::default(),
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
    assert_eq!(prepared.channels.len(), 1);
    assert_eq!(prepared.submission.plan.passes.len(), 6);
    assert_eq!(prepared.submission.plan.outputs.len(), 3);
    let pass = prepared
        .submission
        .plan
        .passes
        .iter()
        .find(|pass| pass.output == TextureId::new(1).unwrap())
        .unwrap();
    let RenderOperation::Regions { regions, visibility } = &pass.operation else {
        panic!()
    };
    assert_eq!(regions.len(), 2);
    assert_eq!(regions[0].source, regions[1].source);
    assert!(visibility.is_none());
    assert!(
        regions
            .iter()
            .all(|region| region.visibility.as_ref().unwrap().is_current())
    );
    assert!(prepared.submission.guards.iter().all(|guard| guard.is_current()));
    revision.advance();
    assert!(
        regions
            .iter()
            .all(|region| !region.visibility.as_ref().unwrap().is_current())
    );
    assert!(prepared.submission.guards.iter().any(|guard| !guard.is_current()));
    assert!(capture.is_current());
    close(renderer);
}

#[test]
fn malformed_preview_reference_cannot_publish_a_plan() {
    let revision = RevisionSource::default();
    let reader = revision.reader();
    let preview = PreviewLayout {
        particle_editor_rate: None,
        output: OutputId::new(1).unwrap(),
        descriptor: golden_video::TextureDescriptor {
            extent: Extent2D::new(8, 8).unwrap(),
            format: PixelFormat::Rgba8Unorm,
            color_encoding: ColorEncoding::Linear,
            alpha_mode: AlphaMode::Premultiplied,
        },
        layout: PreviewSnapshot::new(
            reader.current(),
            vec![ResolvedView {
                id: uuid::Uuid::new_v4(),
                source: "not a channel reference".into(),
                backdrop: UnitRect::FULL,
                overlays: std::sync::Arc::from([]),
                overlay_scale: 1.0,
                overlay_capacity: 0,
                raster_parameters: Default::default(),
                tile_groups: None,
                destination: UnitRect {
                    x: 0.,
                    y: 0.,
                    width: 1.,
                    height: 1.,
                },
                source_rect: UnitRect {
                    x: 0.,
                    y: 0.,
                    width: 1.,
                    height: 1.,
                },
            }],
            reader.guard_at(reader.current()),
            golden_video::LinearColor::from_srgba8([21, 21, 21, 255]),
        ),
    };
    let engine = engine();
    let mut renderer = renderer();
    assert!(
        renderer
            .publish_targets(capture_channels(&engine, &[], 8).unwrap(), vec![], Some(preview))
            .is_err()
    );
    assert!(renderer.latest_request().is_none());
    close(renderer);
}

fn screen_edit(
    engine: &mut AppEngine,
    edit: crate::screens::protocol::ScreenEdit,
) -> crate::screens::protocol::ScreenEditResult {
    use crate::screens::protocol::*;
    let result = apply_project_intent(
        engine,
        UiEditIntent::InvokeAppOperation {
            namespace: SCREEN_NAMESPACE.into(),
            operation: SCREEN_OPERATION.into(),
            payload: serde_json::to_value(edit).unwrap(),
        },
    );
    assert!(result.success, "{result:?}");
    serde_json::from_value(result.result.unwrap().value).unwrap()
}

#[test]
fn mixed_screen_and_channel_views_share_sources_and_invalidate_on_surface_edits_and_delete_undo() {
    use crate::preview::{capture::capture_preview, protocol::PreviewSource};
    use crate::screens::protocol::*;
    let mut engine = engine();
    let reference = create(&mut engine, MediaKind::SolidColor);
    let ScreenEditResult::ScreenCreated { screen, surface } =
        screen_edit(&mut engine, ScreenEdit::CreateScreen { label: None })
    else {
        panic!()
    };
    screen_edit(
        &mut engine,
        ScreenEdit::ConfigureSurface {
            reference: surface,
            definition: SurfaceDefinition {
                source: Some(reference),
                ..Default::default()
            },
        },
    );
    let source = PreviewSource::Screen { screen };
    let sources = vec![PreviewSource::Channel { reference }, source, source];
    let capture = capture_preview(&engine, &sources, 8, 8).unwrap();
    assert_eq!(capture.screens.len(), 1);
    assert!(capture.screens[0].output.is_none());
    let revision = RevisionSource::default();
    let reader = revision.reader();
    let preview = PreviewLayout {
        particle_editor_rate: None,
        output: OutputId::new(1).unwrap(),
        descriptor: golden_video::TextureDescriptor {
            extent: Extent2D::new(8, 8).unwrap(),
            format: PixelFormat::Rgba8Unorm,
            color_encoding: ColorEncoding::Linear,
            alpha_mode: AlphaMode::Premultiplied,
        },
        layout: PreviewSnapshot::new(
            0,
            sources
                .iter()
                .enumerate()
                .map(|(index, source)| ResolvedView {
                    id: uuid::Uuid::new_v4(),
                    source: serde_json::to_string(source).unwrap(),
                    backdrop: UnitRect::FULL,
                    overlays: std::sync::Arc::from([]),
                    overlay_scale: 1.0,
                    overlay_capacity: 0,
                    raster_parameters: Default::default(),
                    tile_groups: None,
                    destination: UnitRect {
                        x: index as f32 * 0.25,
                        y: 0.0,
                        width: 0.25,
                        height: 1.0,
                    },
                    source_rect: UnitRect::FULL,
                })
                .collect(),
            reader.guard_at(0),
            golden_video::LinearColor::from_srgba8([21, 21, 21, 255]),
        ),
    };
    let mut renderer = renderer();
    let mut next = PreviewLayout::RESERVED_TEXTURES;
    let prepared = super::super::plan::build(
        &capture.channels,
        super::super::plan::Targets {
            routes: &[],
            screens: &capture.screens,
            preview: Some(&crate::preview::layout::PreviewOutputs::from(preview.clone())),
        },
        super::super::plan::Previous {
            channels: &HashMap::new(),
            screens: &HashMap::new(),
            preview_images: &Default::default(),
        },
        &mut next,
        config().plan_limits,
        super::super::plan::Sources {
            observations: &renderer.source_observations(),
            paint: &Default::default(),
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
    assert_eq!(prepared.channels.len(), 1);
    assert_eq!(prepared.screens.len(), 1);
    assert_eq!(prepared.submission.plan.passes.len(), 7);
    assert_eq!(prepared.submission.plan.outputs.len(), 1);
    let RenderOperation::Regions { regions, .. } = &prepared
        .submission
        .plan
        .passes
        .iter()
        .find(|pass| pass.output == TextureId::new(1).unwrap())
        .unwrap()
        .operation
    else {
        panic!()
    };
    assert_eq!(regions.len(), 3);
    assert_ne!(regions[0].source, regions[1].source);
    assert_eq!(regions[1].source, regions[2].source);
    let request = renderer
        .publish_screen_targets(
            capture.channels.clone(),
            Vec::new(),
            capture.screens.clone(),
            Some(preview),
        )
        .unwrap();
    installed(&renderer, request);
    assert_eq!(renderer.snapshot().resources.unwrap().active.unwrap().output_count, 1);
    screen_edit(
        &mut engine,
        ScreenEdit::ConfigureSurface {
            reference: surface,
            definition: SurfaceDefinition {
                source: Some(reference),
                opacity: 0.5,
                ..Default::default()
            },
        },
    );
    assert!(!capture.is_current());
    assert!(capture.channels.is_current());
    assert!(prepared.submission.guards.iter().any(|guard| !guard.is_current()));
    screen_edit(&mut engine, ScreenEdit::RemoveScreen { screen });
    let missing = capture_preview(&engine, &sources, 8, 8).unwrap();
    assert!(missing.screens.is_empty());
    assert!(
        missing
            .statuses(renderer.channels())
            .iter()
            .any(|status| status.source == source && status.error.is_some())
    );
    assert!(engine.undo().unwrap());
    assert!(!missing.is_current());
    assert_eq!(capture_preview(&engine, &sources, 8, 8).unwrap().screens.len(), 1);
    close(renderer);
}

#[test]
fn missing_screen_preview_is_isolated_and_recovers_after_undo() {
    use crate::preview::{capture::capture_preview, protocol::PreviewSource};
    use crate::screens::protocol::*;
    let mut engine = engine();
    let reference = create(&mut engine, MediaKind::SolidColor);
    let ScreenEditResult::ScreenCreated { screen, surface } =
        screen_edit(&mut engine, ScreenEdit::CreateScreen { label: None })
    else {
        panic!()
    };
    screen_edit(
        &mut engine,
        ScreenEdit::ConfigureSurface {
            reference: surface,
            definition: SurfaceDefinition {
                source: Some(reference),
                calibration: Calibration::Grid,
                ..Default::default()
            },
        },
    );
    screen_edit(&mut engine, ScreenEdit::RemoveScreen { screen });
    let sources = [PreviewSource::Channel { reference }, PreviewSource::Screen { screen }];
    let capture = capture_preview(&engine, &sources, 8, 8).unwrap();
    assert!(capture.screens.is_empty());
    let mut renderer = renderer();
    let request = renderer.publish(capture.channels.clone(), routes(reference)).unwrap();
    installed(&renderer, request);
    let statuses = capture.statuses(renderer.channels());
    assert!(
        statuses
            .iter()
            .any(|status| status.source == sources[0] && status.error.is_none() && status.message.is_none())
    );
    assert!(
        statuses
            .iter()
            .any(|status| status.source == sources[1] && status.error.is_some())
    );
    assert!(engine.undo().unwrap());
    assert!(!capture.is_current());
    let recovered = capture_preview(&engine, &sources, 8, 8).unwrap();
    assert_eq!(recovered.screens.len(), 1);
    assert!(
        recovered
            .statuses(renderer.channels())
            .iter()
            .all(|status| status.error.is_none())
    );
    assert!(capture_preview(&engine, &sources, 1, 8).is_err());
    let exceeded = capture_preview(&engine, &sources, 8, 0).unwrap();
    assert!(exceeded.screens.is_empty());
    assert!(
        exceeded
            .statuses(renderer.channels())
            .iter()
            .any(|status| status.source == sources[1] && status.error.is_some())
    );
    close(renderer);
}
