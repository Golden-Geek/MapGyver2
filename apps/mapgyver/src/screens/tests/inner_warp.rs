use super::*;
use crate::screens::inner_warp::InnerWarpHandle;
use golden_core::app::{from_sparse_project_json, to_sparse_project_json_pretty};
use golden_core::{
    engine::{ProjectFile, ProjectNodeMeta, ProjectNodeRecord},
    node::{DeclId, Node, NodeUuid},
    parameter::{ParamValue, Parameter, ParameterChangeCheck},
};
use golden_video::Extent2D;

fn inspect(engine: &mut AppEngine, reference: SurfaceReference) -> SurfaceSnapshot {
    let ScreenEditResult::Surface { snapshot } = apply(engine, ScreenEdit::InspectSurface { reference }) else {
        panic!("expected Surface snapshot");
    };
    snapshot
}

fn edit(engine: &mut AppEngine, reference: SurfaceReference, edit: InnerWarpEdit) -> SurfaceSnapshot {
    let ScreenEditResult::SurfaceChanged { snapshot } = apply(engine, ScreenEdit::EditInnerWarp { reference, edit })
    else {
        panic!("expected changed Surface");
    };
    snapshot
}

fn drag(engine: &mut AppEngine, reference: SurfaceReference, handle: InnerWarpHandle, x: f32, y: f32) {
    apply(
        engine,
        ScreenEdit::EditSurfaceGeometry {
            reference,
            edit: SurfaceGeometryEdit::InnerWarpHandle {
                handle,
                point: Point { x, y },
            },
        },
    );
}

fn near(point: Point, expected: Point) {
    assert!(
        (point.x - expected.x).abs() < 1e-5 && (point.y - expected.y).abs() < 1e-5,
        "{point:?} != {expected:?}"
    );
}

#[test]
fn grid_edges_are_curved_and_resize_preserves_shape_and_history() {
    let mut engine = fixture();
    let (_, reference) = create(&mut engine);
    let initial = inspect(&mut engine, reference);
    assert_eq!(initial.inner_warp.mode, InnerWarpMode::Off);
    let mut definition = initial.definition;
    definition.quad.corners = [
        Point { x: 0.1, y: 0.2 },
        Point { x: 0.9, y: 0.1 },
        Point { x: 0.8, y: 0.9 },
        Point { x: 0.2, y: 0.8 },
    ];
    apply(
        &mut engine,
        ScreenEdit::ConfigureSurface {
            reference,
            definition: definition.clone(),
        },
    );
    let grid = edit(
        &mut engine,
        reference,
        InnerWarpEdit::SetMode {
            mode: InnerWarpMode::Grid,
        },
    );
    assert_eq!(grid.warp_guides.handles.len(), 9);
    let top = InnerWarpHandle::Grid {
        x: 2,
        y: 2,
        column: 1,
        row: 0,
    };
    let original_depth = engine.undo_len();
    super::gestures::session(&mut engine, true);
    drag(&mut engine, reference, top, 0.45, 0.13);
    drag(&mut engine, reference, top, 0.45, 0.08);
    super::gestures::session(&mut engine, false);
    assert_eq!(engine.undo_len(), original_depth + 1);
    let warped = inspect(&mut engine, reference);
    assert!(warped.mapping_valid);
    near(warped.warp_guides.outline[16], Point { x: 0.45, y: 0.08 });
    for (index, corner) in definition.quad.corners.iter().enumerate() {
        near(warped.warp_guides.outline[index * 32], *corner);
    }
    let mapping = warped
        .inner_warp
        .mapping(&definition, Extent2D::new(1920, 1080).unwrap())
        .unwrap();
    let uv = mapping.source_coordinate(Point { x: 0.45, y: 0.08 }).unwrap();
    near(Point { x: uv[0], y: uv[1] }, Point { x: 0.5, y: 0.0 });
    assert_eq!(warped.warp_guides.lines[0].len(), 33);
    let resized = edit(&mut engine, reference, InnerWarpEdit::ResizeGrid { x: 4, y: 2 });
    near(resized.warp_guides.outline[16], warped.warp_guides.outline[16]);
    assert_eq!(resized.warp_guides.handles.len(), 15);
    let stale = invoke(
        &mut engine,
        ScreenEdit::EditSurfaceGeometry {
            reference,
            edit: SurfaceGeometryEdit::InnerWarpHandle {
                handle: top,
                point: Point { x: 0.5, y: 0.12 },
            },
        },
    );
    assert!(!stale.success);
    assert!(engine.undo().unwrap());
    assert_eq!(inspect(&mut engine, reference).inner_warp, warped.inner_warp);
    assert!(engine.undo().unwrap());
    assert_eq!(inspect(&mut engine, reference).inner_warp, grid.inner_warp);
}

#[test]
fn grid_corners_deform_the_mesh_and_resize_independently_of_perspective_corners() {
    let mut engine = fixture();
    let (_, reference) = create(&mut engine);
    let mut definition = definition(&engine, reference);
    definition.quad.corners = [
        Point { x: 0.1, y: 0.1 },
        Point { x: 0.9, y: 0.15 },
        Point { x: 0.8, y: 0.9 },
        Point { x: 0.15, y: 0.8 },
    ];
    apply(
        &mut engine,
        ScreenEdit::ConfigureSurface {
            reference,
            definition: definition.clone(),
        },
    );
    edit(
        &mut engine,
        reference,
        InnerWarpEdit::SetMode {
            mode: InnerWarpMode::Grid,
        },
    );
    let corner = InnerWarpHandle::Grid {
        x: 2,
        y: 2,
        column: 2,
        row: 2,
    };
    let target = Point { x: 0.72, y: 0.82 };
    drag(&mut engine, reference, corner, target.x, target.y);
    let warped = inspect(&mut engine, reference);
    assert_eq!(warped.definition.quad, definition.quad);
    assert!(warped.mapping_valid);
    near(warped.warp_guides.outline[64], target);
    let mapping = warped
        .inner_warp
        .mapping(&definition, Extent2D::new(1920, 1080).unwrap())
        .unwrap();
    assert!(mapping.source_coordinate(Point { x: 0.78, y: 0.87 }).is_none());
    let reset = edit(&mut engine, reference, InnerWarpEdit::ResetHandle { handle: corner });
    assert_eq!(reset.inner_warp.grid.offsets[8], Point { x: 0.0, y: 0.0 });
    assert_eq!(reset.definition.quad, definition.quad);
    assert!(engine.undo().unwrap());
    let resized = edit(&mut engine, reference, InnerWarpEdit::ResizeGrid { x: 4, y: 3 });
    near(resized.warp_guides.outline[64], target);
    assert!(engine.undo().unwrap());
    assert_eq!(inspect(&mut engine, reference).inner_warp, warped.inner_warp);
    assert!(engine.undo().unwrap());
    let undone = inspect(&mut engine, reference);
    assert_eq!(undone.definition.quad, definition.quad);
    assert_eq!(undone.inner_warp.grid.offsets[8], Point { x: 0.0, y: 0.0 });
}

#[test]
fn custom_anchors_stay_crop_relative_and_saved_modes_survive_reload() {
    let mut engine = fixture();
    let (_, reference) = create(&mut engine);
    edit(
        &mut engine,
        reference,
        InnerWarpEdit::SetMode {
            mode: InnerWarpMode::Grid,
        },
    );
    drag(
        &mut engine,
        reference,
        InnerWarpHandle::Grid {
            x: 2,
            y: 2,
            column: 1,
            row: 1,
        },
        0.56,
        0.5,
    );
    let grid = inspect(&mut engine, reference).inner_warp.grid;
    edit(
        &mut engine,
        reference,
        InnerWarpEdit::SetMode {
            mode: InnerWarpMode::CustomPoints,
        },
    );
    let source = Point { x: 0.4, y: 0.6 };
    let first = edit(&mut engine, reference, InnerWarpEdit::AddPoint { source })
        .inner_warp
        .custom_points[0];
    assert_eq!(first.source, first.destination);
    drag(
        &mut engine,
        reference,
        InnerWarpHandle::CustomPoint { id: first.id },
        0.48,
        0.65,
    );
    let current = inspect(&mut engine, reference);
    let anchor = current.inner_warp.custom_points[0];
    let spline = current.inner_warp.spline().unwrap().unwrap();
    let next = Point { x: 0.7, y: 0.25 };
    let [x, y] = spline.map(f64::from(next.x), f64::from(next.y));
    let with_second = edit(&mut engine, reference, InnerWarpEdit::AddPoint { source: next });
    near(
        with_second.inner_warp.custom_points[1].destination,
        Point {
            x: x as f32,
            y: y as f32,
        },
    );
    near(anchor.destination, Point { x: 0.48, y: 0.65 });
    let mut definition = current.definition;
    definition.crop = UnitRect {
        x: 0.15,
        y: 0.05,
        width: 0.65,
        height: 0.75,
    };
    apply(
        &mut engine,
        ScreenEdit::ConfigureSurface {
            reference,
            definition: definition.clone(),
        },
    );
    let off = edit(
        &mut engine,
        reference,
        InnerWarpEdit::SetMode {
            mode: InnerWarpMode::Off,
        },
    );
    assert!(off.warp_guides.handles.is_empty());
    assert_eq!(off.inner_warp.grid, grid);
    let saved = to_sparse_project_json_pretty(&engine).unwrap();
    let mut loaded = from_sparse_project_json::<crate::app::AppNode>(&saved).unwrap();
    assert_eq!(inspect(&mut loaded, reference).inner_warp, off.inner_warp);
    let active = edit(
        &mut loaded,
        reference,
        InnerWarpEdit::SetMode {
            mode: InnerWarpMode::CustomPoints,
        },
    );
    assert_eq!(active.inner_warp.custom_points[0], anchor);
    assert_eq!(active.definition.crop, definition.crop);
    edit(&mut loaded, reference, InnerWarpEdit::RemovePoint { id: anchor.id });
    assert_eq!(inspect(&mut loaded, reference).inner_warp.custom_points.len(), 1);
    assert_eq!(
        edit(
            &mut loaded,
            reference,
            InnerWarpEdit::SetMode {
                mode: InnerWarpMode::Grid
            }
        )
        .inner_warp
        .grid,
        grid
    );
}

#[test]
fn moving_a_source_anchor_edits_its_golden_parameter_and_groups_history() {
    let mut engine = fixture();
    let (screen, reference) = create(&mut engine);
    edit(
        &mut engine,
        reference,
        InnerWarpEdit::SetMode {
            mode: InnerWarpMode::CustomPoints,
        },
    );
    let first = edit(
        &mut engine,
        reference,
        InnerWarpEdit::AddPoint {
            source: Point { x: 0.3, y: 0.4 },
        },
    )
    .inner_warp
    .custom_points[0];
    let second = edit(
        &mut engine,
        reference,
        InnerWarpEdit::AddPoint {
            source: Point { x: 0.8, y: 0.7 },
        },
    )
    .inner_warp
    .custom_points[1];
    let point_node = engine.node_id_by_uuid(NodeUuid(first.id)).unwrap();
    let folder = engine.nodes.get(point_node).unwrap().node_data().parent.unwrap();
    assert_eq!(engine.nodes.get(folder).unwrap().node_data().meta.label, "Warp Points");
    engine.settle_edit_notifications(16).unwrap();
    let capture = crate::screens::rendering::capture_screen(&engine, screen, 4).unwrap();
    let geometry = |point| ScreenEdit::EditSurfaceGeometry {
        reference,
        edit: SurfaceGeometryEdit::InnerWarpAnchor { id: first.id, point },
    };
    let depth = engine.undo_len();
    super::gestures::session(&mut engine, true);
    apply(&mut engine, geometry(Point { x: 0.31, y: 0.41 }));
    let target = Point { x: 0.35, y: 0.45 };
    apply(&mut engine, geometry(target));
    super::gestures::session(&mut engine, false);
    assert_eq!(engine.undo_len(), depth + 1);
    assert!(!invoke(&mut engine, geometry(second.source)).success);
    assert!(!invoke(&mut engine, geometry(Point { x: 0.0, y: 0.5 })).success);
    let moved = inspect(&mut engine, reference).inner_warp.custom_points[0];
    assert_eq!(moved.source, target);
    assert_eq!(moved.destination, first.destination);
    engine.settle_edit_notifications(16).unwrap();
    assert!(!capture.is_current());
    assert!(engine.undo().unwrap());
    assert_eq!(
        inspect(&mut engine, reference).inner_warp.custom_points,
        [first, second]
    );
    assert!(engine.redo().unwrap());
    assert_eq!(
        inspect(&mut engine, reference).inner_warp.custom_points,
        [moved, second]
    );
    let reset = edit(
        &mut engine,
        reference,
        InnerWarpEdit::ResetHandle {
            handle: InnerWarpHandle::CustomPoint { id: moved.id },
        },
    );
    assert_eq!(reset.inner_warp.custom_points[0].destination, moved.source);
    assert_eq!(reset.inner_warp.custom_points[1], second);
    assert!(engine.undo().unwrap());
    assert_eq!(
        inspect(&mut engine, reference).inner_warp.custom_points,
        [moved, second]
    );
}

#[test]
fn an_inner_fold_is_authored_and_can_be_repaired() {
    let mut engine = fixture();
    let (_, reference) = create(&mut engine);
    edit(
        &mut engine,
        reference,
        InnerWarpEdit::SetMode {
            mode: InnerWarpMode::Grid,
        },
    );
    let center = InnerWarpHandle::Grid {
        x: 2,
        y: 2,
        column: 1,
        row: 1,
    };
    drag(&mut engine, reference, center, 1.1, 0.5);
    let folded = inspect(&mut engine, reference);
    assert!(!folded.mapping_valid);
    assert!(folded.warp_guides.corners_valid);
    assert!(
        folded
            .inner_warp
            .mapping(&folded.definition, Extent2D::new(1920, 1080).unwrap())
            .is_err()
    );
    drag(&mut engine, reference, center, 0.56, 0.5);
    assert!(inspect(&mut engine, reference).mapping_valid);
}

#[test]
fn golden_parameter_edits_drive_the_same_warp_and_invalidate_render_captures() {
    let mut engine = fixture();
    let (screen, reference) = create(&mut engine);
    let surface = engine.node_id_by_uuid(reference.surface.0).unwrap();
    let fields = super::parameters::parameters(&engine, surface);
    let set = super::parameters::set;
    assert!(
        set(
            &mut engine,
            fields["parameters/warp/warp_mode"],
            ParamValue::Enum("Grid".into())
        )
        .success
    );
    drag(
        &mut engine,
        reference,
        InnerWarpHandle::Grid {
            x: 2,
            y: 2,
            column: 1,
            row: 0,
        },
        0.5,
        0.12,
    );
    engine.settle_edit_notifications(16).unwrap();
    let capture = crate::screens::rendering::capture_screen(&engine, screen, 4).unwrap();
    let offset = engine
        .nodes
        .iter()
        .find(|(_, node)| node.node_data().meta.decl_id.0 == "offset_1")
        .unwrap()
        .0;
    assert!(set(&mut engine, offset, ParamValue::Vec2(0.0, 0.15)).success);
    engine.settle_edit_notifications(16).unwrap();
    assert!(
        !capture.is_current(),
        "a typed handle write must retire the old render capture"
    );
    let before = inspect(&mut engine, reference);
    near(before.inner_warp.grid.offsets[1], Point { x: 0.0, y: 0.15 });
    assert!(set(&mut engine, fields["parameters/warp/warp_columns"], ParamValue::Int(4)).success);
    let after = inspect(&mut engine, reference);
    near(after.inner_warp.grid.offsets[2], before.inner_warp.grid.offsets[1]);
    assert!(engine.undo().unwrap());
    assert_eq!(inspect(&mut engine, reference).inner_warp.grid, before.inner_warp.grid);
}

#[test]
fn legacy_warp_strings_load_as_typed_settings_and_child_nodes() {
    fn find(record: &mut ProjectNodeRecord, uuid: NodeUuid) -> Option<&mut ProjectNodeRecord> {
        if record.uuid == uuid {
            return Some(record);
        }
        record.children.iter_mut().find_map(|child| find(child, uuid))
    }

    let mut engine = fixture();
    let (_, reference) = create(&mut engine);
    let mut definition = definition(&engine, reference);
    definition.opacity = 0.8;
    apply(&mut engine, ScreenEdit::ConfigureSurface { reference, definition });
    let saved = to_sparse_project_json_pretty(&engine).unwrap();
    let mut envelope: serde_json::Value = serde_json::from_str(&saved).unwrap();
    let mut project: ProjectFile = serde_json::from_str(&saved).unwrap();
    let surface = find(&mut project.root, reference.surface.0).unwrap();
    let parameters = surface
        .children
        .iter_mut()
        .find(|record| record.meta.decl_id.as_ref().is_some_and(|id| id.0 == "parameters"))
        .unwrap();
    let mut warp = InnerWarp {
        mode: InnerWarpMode::Grid,
        ..InnerWarp::default()
    };
    warp.grid.offsets[1] = Point { x: 0.03, y: 0.12 };
    warp.custom_points.push(CustomWarpPoint {
        id: uuid::Uuid::new_v4(),
        source: Point { x: 0.4, y: 0.6 },
        destination: Point { x: 0.5, y: 0.6 },
    });
    let legacy = Parameter::new(
        "Inner warp data",
        ParamValue::Str(String::new()),
        ParameterChangeCheck::ValueChange,
    );
    parameters.children.push(ProjectNodeRecord {
        uuid: legacy.node_data().meta.uuid,
        node_type: legacy.get_type().into(),
        user_role: Default::default(),
        meta: ProjectNodeMeta {
            decl_id: Some(DeclId("parameters/inner_warp".into())),
            ..Default::default()
        },
        data: Some(serde_json::json!({ "value": ParamValue::Str(serde_json::to_string(&warp).unwrap()) })),
        children: Vec::new(),
    });
    envelope["root"] = serde_json::to_value(project.root).unwrap();
    let mut loaded = from_sparse_project_json::<crate::app::AppNode>(&envelope.to_string()).unwrap();
    assert_eq!(inspect(&mut loaded, reference).inner_warp, warp);
    assert!(matches!(
        loaded
            .nodes
            .get(loaded.node_id_by_uuid(NodeUuid(warp.custom_points[0].id)).unwrap()),
        Some(crate::app::AppNode::WarpPoint(_))
    ));
    let migrated = to_sparse_project_json_pretty(&loaded).unwrap();
    assert!(!migrated.contains("parameters/inner_warp"));
    let mut reloaded = from_sparse_project_json::<crate::app::AppNode>(&migrated).unwrap();
    assert_eq!(inspect(&mut reloaded, reference).inner_warp, warp);
}
