use golden_core::{
    application::apply_project_intent,
    node::{Node, NodeId, NodeUuid},
    parameter::{ParamValue, ParameterEventBehaviour},
    ui_sync::UiEditIntent,
};
use mapgyver::{
    app::{AppEngine, AppNode},
    screens::{
        protocol::{MaskPathEdit, MaskShape, SCREEN_NAMESPACE, SCREEN_OPERATION, ScreenEdit, ScreenEditResult},
        rendering::capture_screen,
    },
};

#[cfg(all(windows, feature = "native-video"))]
#[path = "screen_masks/native.rs"]
mod native;

fn children(engine: &AppEngine, root: NodeId) -> impl Iterator<Item = (NodeId, &AppNode)> {
    let node = engine.nodes.get(root).unwrap();
    std::iter::successors(node.node_data().first_child, |id| {
        engine.nodes.get(*id).unwrap().node_data().next_sibling
    })
    .map(|id| (id, engine.nodes.get(id).unwrap()))
}

fn parameter(engine: &AppEngine, owner: NodeUuid, field: &str) -> NodeId {
    let owner = engine.node_id_by_uuid(owner).unwrap();
    let (folder, _) = children(engine, owner)
        .find(|(_, child)| child.node_data().meta.decl_id.0 == "parameters")
        .unwrap();
    children(engine, folder)
        .find(|(_, child)| child.node_data().meta.decl_id.0 == format!("parameters/{field}"))
        .unwrap()
        .0
}

fn layers(engine: &AppEngine, screen: NodeId) -> Vec<NodeUuid> {
    children(engine, screen)
        .filter(|(_, node)| matches!(node, AppNode::Mask(_) | AppNode::Surface(_)))
        .map(|(_, node)| node.node_data().meta.uuid)
        .collect()
}

fn value(engine: &AppEngine, mask: NodeUuid, field: &str) -> ParamValue {
    engine
        .nodes
        .get(parameter(engine, mask, field))
        .unwrap()
        .as_any()
        .downcast_ref::<golden_core::parameter::Parameter>()
        .unwrap()
        .value
        .clone()
}

fn set(engine: &mut AppEngine, mask: NodeUuid, field: &str, value: ParamValue) {
    let node = parameter(engine, mask, field);
    let ack = apply_project_intent(
        engine,
        UiEditIntent::SetParam {
            node,
            value,
            behaviour: ParameterEventBehaviour::Append,
        },
    );
    assert!(ack.success, "{ack:?}");
    engine.settle_edit_notifications(16).unwrap();
}

fn edit(engine: &mut AppEngine, edit: ScreenEdit) -> ScreenEditResult {
    let ack = apply_project_intent(
        engine,
        UiEditIntent::InvokeAppOperation {
            namespace: SCREEN_NAMESPACE.into(),
            operation: SCREEN_OPERATION.into(),
            payload: serde_json::to_value(edit).unwrap(),
        },
    );
    assert!(ack.success, "{ack:?}");
    serde_json::from_value(ack.result.unwrap().value).unwrap()
}

#[test]
fn mask_and_anchors_use_golden_parameters_history_and_project_persistence() {
    let mut engine = golden_core::app::create_new_project_engine::<AppNode>().unwrap();
    engine.apply_edits().unwrap();
    let ScreenEditResult::Manager { snapshot } = edit(&mut engine, ScreenEdit::InspectManager) else {
        panic!("Screens catalog is unavailable")
    };
    let screen = snapshot.screens[0].id;
    let ScreenEditResult::MaskCreated { mask } = edit(
        &mut engine,
        ScreenEdit::AddMask {
            screen,
            shape: MaskShape::Bezier,
        },
    ) else {
        panic!("Mask creation returned no identity")
    };
    let screen_id = engine.node_id_by_uuid(screen.0).unwrap();
    let items = layers(&engine, screen_id);
    assert_eq!(items, [mask, snapshot.screens[0].surfaces[0].reference.surface.0]);
    assert!(engine.undo().unwrap());
    assert!(engine.node_id_by_uuid(mask).is_none());
    assert!(engine.redo().unwrap());
    assert_eq!(layers(&engine, screen_id), items);

    let mask_id = engine.node_id_by_uuid(mask).unwrap();
    let points = children(&engine, mask_id)
        .filter(|(_, node)| matches!(node, AppNode::MaskPoint(_)))
        .map(|(_, node)| node.node_data().meta.uuid)
        .collect::<Vec<_>>();
    assert_eq!(points.len(), 4);
    let capture = capture_screen(&engine, screen, 16).unwrap();
    let anchor = parameter(&engine, points[0], "anchor");
    let changed = ParamValue::Vec2(0.13, 0.39);
    let ack = apply_project_intent(
        &mut engine,
        UiEditIntent::SetParam {
            node: anchor,
            value: changed.clone(),
            behaviour: ParameterEventBehaviour::Append,
        },
    );
    assert!(ack.success, "{ack:?}");
    engine.settle_edit_notifications(16).unwrap();
    assert!(!capture.is_current(), "a Bézier anchor changes the Screen capture");
    assert!(engine.undo().unwrap());
    assert!(engine.redo().unwrap());

    let document = golden_core::app::to_sparse_project_json_pretty(&engine).unwrap();
    let mut reopened = golden_core::app::from_sparse_project_json::<AppNode>(&document).unwrap();
    reopened.apply_edits().unwrap();
    mapgyver::screens::validate_project(&reopened).unwrap();
    let anchor = parameter(&reopened, points[0], "anchor");
    let parameter = reopened.nodes.get(anchor).unwrap();
    assert_eq!(
        parameter
            .as_any()
            .downcast_ref::<golden_core::parameter::Parameter>()
            .unwrap()
            .value,
        changed
    );
    assert!(capture_screen(&reopened, screen, 16).unwrap().is_current());

    let screen_id = reopened.node_id_by_uuid(screen.0).unwrap();
    assert_eq!(layers(&reopened, screen_id), items);
    let ack = apply_project_intent(
        &mut reopened,
        UiEditIntent::CreateUserItem {
            parent: screen_id,
            node_type: "mapgyver.surface".into(),
            label: Some("Foreground Surface".into()),
            initial_params: Vec::new(),
        },
    );
    assert!(ack.success, "{ack:?}");
    reopened.settle_edit_notifications(16).unwrap();
    let foreground = children(&reopened, screen_id).next().unwrap().1;
    assert!(matches!(foreground, AppNode::Surface(_)));
    assert_eq!(foreground.node_data().meta.label, "Foreground Surface");
    let foreground = foreground.node_data().meta.uuid;
    assert!(reopened.undo().unwrap());
    assert!(reopened.node_id_by_uuid(foreground).is_none());
    assert_eq!(layers(&reopened, screen_id), items);
}

#[test]
fn ellipse_scale_and_rotation_preserve_saved_circle_defaults_and_automation() {
    let mut engine = golden_core::app::create_new_project_engine::<AppNode>().unwrap();
    engine.apply_edits().unwrap();
    let ScreenEditResult::Manager { snapshot } = edit(&mut engine, ScreenEdit::InspectManager) else {
        panic!()
    };
    let screen = snapshot.screens[0].id;
    let ScreenEditResult::MaskCreated { mask } = edit(
        &mut engine,
        ScreenEdit::AddMask {
            screen,
            shape: MaskShape::Circle,
        },
    ) else {
        panic!()
    };
    set(&mut engine, mask, "radius", ParamValue::Float(0.33));
    let saved = golden_core::app::to_sparse_project_json_pretty(&engine).unwrap();
    let mut engine = golden_core::app::from_sparse_project_json::<AppNode>(&saved).unwrap();
    engine.apply_edits().unwrap();
    assert_eq!(value(&engine, mask, "radius"), ParamValue::Float(0.33));
    assert_eq!(value(&engine, mask, "ellipse_scale"), ParamValue::Vec2(1.0, 1.0));
    assert_eq!(value(&engine, mask, "rotation"), ParamValue::Float(0.0));
    assert_eq!(value(&engine, mask, "feather"), ParamValue::Float(0.0));

    let capture = capture_screen(&engine, screen, 16).unwrap();
    set(&mut engine, mask, "ellipse_scale", ParamValue::Vec2(2.0, 0.5));
    set(&mut engine, mask, "rotation", ParamValue::Float(42.0));
    assert!(!capture.is_current());
    assert!(engine.undo().unwrap());
    assert_eq!(value(&engine, mask, "rotation"), ParamValue::Float(0.0));
    assert!(engine.redo().unwrap());

    let saved = golden_core::app::to_sparse_project_json_pretty(&engine).unwrap();
    let mut reopened = golden_core::app::from_sparse_project_json::<AppNode>(&saved).unwrap();
    reopened.apply_edits().unwrap();
    assert_eq!(value(&reopened, mask, "ellipse_scale"), ParamValue::Vec2(2.0, 0.5));
    assert_eq!(value(&reopened, mask, "rotation"), ParamValue::Float(42.0));
}

#[test]
fn surface_masks_are_owned_by_the_surface_and_feather_uses_history() {
    let mut engine = golden_core::app::create_new_project_engine::<AppNode>().unwrap();
    engine.apply_edits().unwrap();
    let ScreenEditResult::Manager { snapshot } = edit(&mut engine, ScreenEdit::InspectManager) else {
        panic!()
    };
    let screen = &snapshot.screens[0];
    let reference = screen.surfaces[0].reference;
    let screen_node = engine.node_id_by_uuid(screen.id.0).unwrap();
    let surface_node = engine.node_id_by_uuid(reference.surface.0).unwrap();
    let before = capture_screen(&engine, screen.id, 16).unwrap();
    let ScreenEditResult::MaskCreated { mask } = edit(
        &mut engine,
        ScreenEdit::AddSurfaceMask {
            reference,
            shape: MaskShape::Circle,
        },
    ) else {
        panic!()
    };
    assert!(!before.is_current());
    assert_eq!(layers(&engine, screen_node), [reference.surface.0]);
    assert_eq!(layers(&engine, surface_node), [mask]);

    let before = capture_screen(&engine, screen.id, 16).unwrap();
    set(&mut engine, mask, "feather", ParamValue::Float(18.5));
    assert!(!before.is_current());
    assert!(engine.undo().unwrap());
    assert_eq!(value(&engine, mask, "feather"), ParamValue::Float(0.0));
    assert!(engine.redo().unwrap());
    let saved = golden_core::app::to_sparse_project_json_pretty(&engine).unwrap();
    let mut reopened = golden_core::app::from_sparse_project_json::<AppNode>(&saved).unwrap();
    golden_core::app::prepare_engine_for_runtime(&mut reopened).unwrap();
    mapgyver::screens::validate_project(&reopened).unwrap();
    let surface_node = reopened.node_id_by_uuid(reference.surface.0).unwrap();
    assert_eq!(layers(&reopened, surface_node), [mask]);
    assert_eq!(value(&reopened, mask, "feather"), ParamValue::Float(18.5));
}

#[test]
fn splitting_the_closing_cubic_preserves_its_curve_and_is_one_undo_step() {
    let mut engine = golden_core::app::create_new_project_engine::<AppNode>().unwrap();
    engine.apply_edits().unwrap();
    let ScreenEditResult::Manager { snapshot } = edit(&mut engine, ScreenEdit::InspectManager) else {
        panic!()
    };
    let ScreenEditResult::MaskCreated { mask } = edit(
        &mut engine,
        ScreenEdit::AddMask {
            screen: snapshot.screens[0].id,
            shape: MaskShape::Bezier,
        },
    ) else {
        panic!()
    };
    let point_ids = |engine: &AppEngine| {
        children(engine, engine.node_id_by_uuid(mask).unwrap())
            .filter(|(_, node)| matches!(node, AppNode::MaskPoint(_)))
            .map(|(_, node)| node.node_data().meta.uuid)
            .collect::<Vec<_>>()
    };
    let coordinates = |engine: &AppEngine, id| {
        ["anchor", "incoming", "outgoing"].map(|field| match value(engine, id, field) {
            ParamValue::Vec2(x, y) => [x, y],
            other => panic!("Expected a Vec2, found {other:?}"),
        })
    };
    let curve = |a: [[f64; 2]; 3], b: [[f64; 2]; 3], t: f64| {
        let s = 1.0 - t;
        std::array::from_fn::<_, 2, _>(|axis| {
            s.powi(3) * a[0][axis]
                + 3.0 * s * s * t * (a[0][axis] + a[2][axis])
                + 3.0 * s * t * t * (b[0][axis] + b[1][axis])
                + t.powi(3) * b[0][axis]
        })
    };
    let points = point_ids(&engine);
    let after = points[3];
    let before = points[0];
    let a = coordinates(&engine, after);
    let b = coordinates(&engine, before);
    let undo = engine.undo_len();
    let split = 0.37;
    let ScreenEditResult::MaskPointCreated { point } = edit(
        &mut engine,
        ScreenEdit::EditMaskPath {
            mask,
            edit: MaskPathEdit::Insert {
                after,
                before,
                t: split,
            },
        },
    ) else {
        panic!()
    };
    let left = coordinates(&engine, after);
    let new = coordinates(&engine, point);
    let right = coordinates(&engine, before);
    assert_eq!(point_ids(&engine), [points.as_slice(), &[point]].concat());
    for step in 0..=100 {
        let t = step as f64 / 100.0;
        let expected = curve(a, b, t);
        let actual = if t < split {
            curve(left, new, t / split)
        } else {
            curve(new, right, (t - split) / (1.0 - split))
        };
        assert!(
            actual
                .into_iter()
                .zip(expected)
                .all(|(actual, expected)| (actual - expected).abs() < 1e-12)
        );
    }
    assert_eq!(engine.undo_len(), undo + 1);
    assert!(engine.undo().unwrap());
    assert_eq!(point_ids(&engine), points);
    assert_eq!(coordinates(&engine, after), a);
    assert_eq!(coordinates(&engine, before), b);
    assert!(engine.redo().unwrap());
    set(&mut engine, point, "outgoing", ParamValue::Vec2(0.1, 0.0));
    let [_, [ix, iy], _] = coordinates(&engine, point);
    assert!(ix < 0.0 && iy == 0.0);
    assert!((ix.abs() - new[1][0].hypot(new[1][1])).abs() < 1e-12);

    // Simulate older sparse files with custom offsets and no tangent-link override.
    edit(
        &mut engine,
        ScreenEdit::EditMaskPath {
            mask,
            edit: MaskPathEdit::SetTangents {
                point,
                incoming: [0.0, -0.1],
                outgoing: [0.2, 0.0],
                linked: true,
            },
        },
    );
    let coordinates_before_load = coordinates(&engine, point);
    let document = golden_core::app::to_sparse_project_json_pretty(&engine).unwrap();
    let mut reopened = golden_core::app::from_sparse_project_json::<AppNode>(&document).unwrap();
    golden_core::app::prepare_engine_for_runtime(&mut reopened).unwrap();
    assert_eq!(coordinates(&reopened, point), coordinates_before_load);
    assert_eq!(value(&reopened, point, "linked"), ParamValue::Bool(false));
}
