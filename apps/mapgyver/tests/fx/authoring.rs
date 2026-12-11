use super::*;
use crate::media::tests::{create, fixture};
use golden_core::{
    app::{ProjectLifecycle, from_sparse_project_json, to_sparse_project_json_pretty},
    application::apply_project_intent,
    parameter::{ParamValue, ParameterEventBehaviour},
    ui_sync::{NodeMetaPatch, UiAck, UiEditIntent},
};
const BUILTIN_COUNT: usize = 25;

fn intent(engine: &mut AppEngine, edit: UiEditIntent) -> UiAck {
    let ack = apply_project_intent(engine, edit);
    assert!(ack.success, "{ack:?}");
    ack
}

fn add(engine: &mut AppEngine, parent: NodeId, key: &str) -> NodeId {
    intent(
        engine,
        UiEditIntent::CreateUserItem {
            parent,
            node_type: key.into(),
            label: None,
            initial_params: Vec::new(),
        },
    )
    .created_node
    .unwrap()
    .node_id
}

#[test]
fn color_key_edits_flat_swatches_and_migrates_wrapped_swatches() {
    use golden_core::engine::{ProjectNodeMeta, ProjectNodeRecord};
    use golden_core::node::{DeclId, NodeUuid, UserNodeRole};

    let mut engine = fixture();
    let media = create(&mut engine, MediaKind::SolidColor);
    let owner = engine.node_id_by_uuid(media.media.0).unwrap();
    let parent = manager_id(engine.nodes.get(owner).unwrap()).unwrap();
    let key = add(&mut engine, parent, "mapgyver.media.fx.color_key");
    let key_uuid = engine.nodes.get(key).unwrap().node_data().meta.uuid;
    let colors = engine.process_tree_snapshot().find_child(key, "colors").unwrap();
    assert!(engine.catalog_creatable_items(key).is_empty());
    let folder = engine.nodes.get(colors).unwrap();
    assert_eq!(folder.get_type(), "folder");
    assert_eq!(folder.node_data().meta.label, "Colors");
    assert!(!folder.node_data().meta.can_be_disabled);
    let defaults = crate::parameters::domain_children(&engine, colors).unwrap();
    assert_eq!(defaults.len(), 1);
    assert_eq!(engine.nodes.get(defaults[0]).unwrap().get_type(), "color");

    intent(
        &mut engine,
        UiEditIntent::InvokeAppOperation {
            namespace: "mapgyver.media".into(),
            operation: "addKeyColor".into(),
            payload: serde_json::json!(key_uuid),
        },
    );
    let rows = crate::parameters::domain_children(&engine, colors).unwrap();
    assert_eq!(rows.len(), 2);
    let swatch = *rows.iter().find(|id| **id != defaults[0]).unwrap();
    let added = engine.nodes.get(swatch).unwrap();
    assert_eq!(added.get_type(), "color");
    let swatch_uuid = added.node_data().meta.uuid;
    let blue = ParamValue::Color(0.0, 0.0, 1.0, 1.0);
    intent(
        &mut engine,
        UiEditIntent::SetParam {
            node: swatch,
            value: blue.clone(),
            behaviour: ParameterEventBehaviour::Append,
        },
    );
    intent(
        &mut engine,
        UiEditIntent::PatchMeta {
            node: swatch,
            patch: NodeMetaPatch {
                enabled: Some(false),
                ..Default::default()
            },
        },
    );
    assert!(engine.undo().unwrap());
    assert!(engine.nodes.get(swatch).unwrap().node_data().meta.enabled);
    assert!(engine.redo().unwrap());
    let saved = to_sparse_project_json_pretty(&engine).unwrap();
    let loaded = from_sparse_project_json::<AppNode>(&saved).unwrap();
    let swatch = loaded.node_id_by_uuid(swatch_uuid).unwrap();
    let node = loaded.nodes.get(swatch).unwrap();
    assert!(node.node_data().meta.can_be_disabled);
    assert!(!node.node_data().meta.enabled);
    assert_eq!(
        loaded.process_tree_snapshot().node(swatch).unwrap().param_value,
        Some(blue.clone())
    );

    let legacy = ProjectNodeRecord {
        uuid: NodeUuid(uuid::Uuid::new_v4()),
        node_type: "mapgyver.media.fx.key_color".into(),
        user_role: UserNodeRole::ItemRoot,
        meta: ProjectNodeMeta {
            label: Some("Background".into()),
            enabled: Some(false),
            ..Default::default()
        },
        data: None,
        children: vec![ProjectNodeRecord {
            uuid: swatch_uuid,
            node_type: "color".into(),
            user_role: Default::default(),
            meta: ProjectNodeMeta {
                decl_id: Some(DeclId("color".into())),
                ..Default::default()
            },
            data: Some(serde_json::json!({"value": blue})),
            children: Vec::new(),
        }],
    };
    let mut json = serde_json::from_str(&saved).unwrap();
    find_effect(&mut json, "mapgyver.media.fx.color_key").unwrap()["children"] =
        serde_json::to_value([legacy]).unwrap();
    let loaded = from_sparse_project_json::<AppNode>(&json.to_string()).unwrap();
    let key = loaded.node_id_by_uuid(key_uuid).unwrap();
    let colors = loaded.process_tree_snapshot().find_child(key, "colors").unwrap();
    let swatch = loaded.node_id_by_uuid(swatch_uuid).unwrap();
    assert_eq!(crate::parameters::domain_children(&loaded, colors).unwrap(), [swatch]);
    let node = loaded.nodes.get(swatch).unwrap();
    assert_eq!(node.node_data().meta.label, "Background");
    assert!(node.node_data().meta.can_be_disabled);
    assert!(!node.node_data().meta.enabled);
    assert_eq!(
        loaded.process_tree_snapshot().node(swatch).unwrap().param_value,
        Some(blue)
    );
}

fn find_effect<'a>(value: &'a mut serde_json::Value, node_type: &str) -> Option<&'a mut serde_json::Value> {
    use serde_json::Value;
    if value.get("type").and_then(Value::as_str) == Some(node_type) {
        return Some(value);
    }
    match value {
        Value::Object(object) => object.values_mut().find_map(|value| find_effect(value, node_type)),
        Value::Array(children) => children.iter_mut().find_map(|value| find_effect(value, node_type)),
        _ => None,
    }
}

#[test]
fn builtin_fx_catalog_is_sorted_and_round_trips_typed_nodes_with_custom_shaders() {
    let mut engine = fixture();
    let media = create(&mut engine, MediaKind::SolidColor);
    let owner = engine.node_id_by_uuid(media.media.0).unwrap();
    let parent = manager_id(engine.nodes.get(owner).unwrap()).unwrap();
    let items = engine.catalog_creatable_items(parent);
    assert_eq!(items.len(), BUILTIN_COUNT + 1);
    let last = items.last().unwrap();
    assert_eq!(last.node_type, "mapgyver.media.fx.shader");
    assert_eq!(last.label, "Custom Shader");
    assert!(last.menu_path.is_empty());
    assert!(items[..BUILTIN_COUNT].windows(2).all(|pair| {
        (&pair[0].menu_path, pair[0].label.to_ascii_lowercase())
            < (&pair[1].menu_path, pair[1].label.to_ascii_lowercase())
    }));

    let created: Vec<_> = items
        .iter()
        .map(|item| add(&mut engine, parent, &item.node_type))
        .collect();
    let tree = engine.process_tree_snapshot();
    for (id, item) in created.iter().zip(&items[..BUILTIN_COUNT]) {
        let zoom = match item.node_type.as_str() {
            "mapgyver.media.fx.delay" => Some("scale"),
            "mapgyver.media.fx.feedback_loop" => Some("zoom"),
            _ => None,
        };
        if let Some(zoom) = zoom {
            for (name, value) in [(zoom, 1.0), ("rotation", 0.0)] {
                let parameter = tree.find_child(*id, name).unwrap();
                assert_eq!(
                    tree.node(parameter).unwrap().param_value,
                    Some(ParamValue::Float(value))
                );
            }
        }
        for child in crate::parameters::domain_children(&engine, *id).unwrap() {
            if tree.node(child).unwrap().param_value.is_some() {
                let meta = &engine.nodes.get(child).unwrap().node_data().meta;
                assert!(
                    meta.description.as_deref().is_some_and(|desc| !desc.trim().is_empty()),
                    "{} / {} is missing a description",
                    item.label,
                    meta.label
                );
            }
        }
    }
    let curves = created[1];
    for (name, enabled) in [("master", true), ("red", false), ("green", false), ("blue", false)] {
        let id = tree.find_child(curves, name).unwrap();
        let meta = &engine.nodes.get(id).unwrap().node_data().meta;
        assert!(meta.can_be_disabled);
        assert_eq!(meta.enabled, enabled);
        assert_eq!(meta.presentation.collapsed, !enabled);
    }
    let brightness = created[0];
    let param = engine
        .process_tree_snapshot()
        .find_child(brightness, "brightness")
        .unwrap();
    let uuid = engine.nodes.get(param).unwrap().node_data().meta.uuid;
    intent(
        &mut engine,
        UiEditIntent::SetParam {
            node: param,
            value: ParamValue::Float(0.35),
            behaviour: ParameterEventBehaviour::Append,
        },
    );
    assert!(engine.undo().unwrap());
    assert_eq!(
        engine.process_tree_snapshot().node(param).unwrap().param_value,
        Some(ParamValue::Float(0.0))
    );
    assert!(engine.redo().unwrap());

    let saved = to_sparse_project_json_pretty(&engine).unwrap();
    let mut loaded = from_sparse_project_json::<AppNode>(&saved).unwrap();
    AppNode::prepare_project_candidate(&mut loaded).unwrap();
    let owner = loaded.node_id_by_uuid(media.media.0).unwrap();
    let parent = manager_id(loaded.nodes.get(owner).unwrap()).unwrap();
    let children = crate::parameters::domain_children(&loaded, parent).unwrap();
    assert_eq!(children.len(), BUILTIN_COUNT + 1);
    let loaded_tree = loaded.process_tree_snapshot();
    for (node, item) in children[..BUILTIN_COUNT].iter().zip(&items) {
        if item.node_type == "mapgyver.media.fx.chromatic" {
            let radial = loaded_tree.find_child(*node, "radial_intensity").unwrap();
            assert_eq!(
                loaded_tree.node(radial).unwrap().param_value,
                Some(ParamValue::Float(0.0))
            );
        }
        let node = loaded.nodes.get(*node).unwrap();
        assert_eq!(node.get_type(), item.node_type);
        assert!(node.node_data().meta.can_be_disabled);
    }
    let param = loaded.node_id_by_uuid(uuid).unwrap();
    assert_eq!(
        loaded.process_tree_snapshot().node(param).unwrap().param_value,
        Some(ParamValue::Float(0.35))
    );
    assert!(
        matches!(loaded.nodes.get(children[BUILTIN_COUNT]), Some(AppNode::Media(media)) if media.kind() == MediaKind::Shader)
    );
}

#[cfg(native_d3d11)]
#[test]
fn builtin_fx_compile_and_all_authored_values_bind_to_the_program() {
    use golden_video::{
        Extent2D,
        shader::{FragmentInput, UniformValue},
    };

    let mut engine = fixture();
    let media = create(&mut engine, MediaKind::SolidColor);
    let owner = engine.node_id_by_uuid(media.media.0).unwrap();
    let parent = manager_id(engine.nodes.get(owner).unwrap()).unwrap();
    let items = engine.catalog_creatable_items(parent);
    for item in &items[..BUILTIN_COUNT] {
        add(&mut engine, parent, &item.node_type);
    }
    let captured = capture(
        &engine,
        engine.nodes.get(owner).unwrap(),
        &Default::default(),
        &mut Vec::new(),
        &mut 32,
        &Default::default(),
    )
    .unwrap();
    assert_eq!(captured.len(), Kind::ALL.len());
    let descriptor = crate::app::render_quality::Precision::High.target(Extent2D::new(96, 64).unwrap());
    for (effect, &kind) in captured.iter().zip(Kind::ALL) {
        let EffectProgram::Builtin(settings) = &effect.program else {
            panic!("expected built-in")
        };
        assert_eq!(settings.kind, kind);
        let program = kind.program().unwrap();
        assert_eq!(program.uniform_layout().len(), settings.values.len(), "{kind:?}");
        let stages = program
            .stage_layout_with_uniforms(descriptor, |uniform| {
                let &(_, value) = settings.values.iter().find(|(name, _)| *name == uniform.name).unwrap();
                assert_eq!(std::mem::discriminant(&uniform.default), std::mem::discriminant(&value));
                Some(value)
            })
            .unwrap();
        assert_eq!(stages.last().unwrap().target, descriptor);
        if kind == Kind::Delay {
            assert!(stages[0].inputs.contains(&Some(FragmentInput::PreviousFrame(0))));
        }
        if kind == Kind::FeedbackLoop {
            assert_eq!(stages.len(), 1);
            assert!(stages[0].inputs.contains(&Some(FragmentInput::Media(0))));
            assert!(stages[0].inputs.contains(&Some(FragmentInput::PreviousFrame(0))));
            let economy = crate::app::render_quality::Precision::Economy.target(descriptor.extent);
            assert_eq!(program.stage_layout(economy).unwrap()[0].target, economy);
        }
        if kind == Kind::OpticalFlow {
            assert_eq!(stages.len(), 6);
            assert!(stages[1].inputs.contains(&Some(FragmentInput::PreviousFrame(1))));
            assert!(stages[2].inputs.contains(&Some(FragmentInput::PreviousFrame(2))));
            assert!(stages[2].inputs.contains(&Some(FragmentInput::PreviousFrame(3))));
            assert!(stages[5].inputs.contains(&Some(FragmentInput::EarlierPass(4))));
            assert_eq!(settings.values[1], ("threshold", UniformValue::Float(0.021)));
            assert_eq!(settings.values[2], ("blur", UniformValue::Float(1.25)));
            assert_eq!(settings.values[3], ("strength", UniformValue::Float(1.35)));
        }
        if kind == Kind::Bloom {
            assert!(settings.values.contains(&("downsample", UniformValue::Int(4))));
            for (divisor, width, height) in [(8, 12, 8), (4, 24, 16), (2, 48, 32)] {
                let tuned = program
                    .stage_layout_with_uniforms(descriptor, |uniform| {
                        (uniform.name == "downsample").then_some(UniformValue::Int(divisor))
                    })
                    .unwrap();
                let extent = Extent2D::new(width, height).unwrap();
                assert!(tuned[..3].iter().all(|pass| pass.target.extent == extent));
                assert_eq!(tuned[3].target, descriptor);
            }
        }
        if kind == Kind::Curves {
            assert_eq!(settings.values[0].1, UniformValue::Color([0.0; 4]));
            assert_eq!(settings.values[31].1, UniformValue::Color([1.0; 4]));
        }
    }
}

#[test]
fn builtin_fx_migrates_legacy_chroma_key_to_wrapped_hsv_bounds() {
    use golden_core::engine::{ProjectNodeMeta, ProjectNodeRecord};
    use golden_core::node::{DeclId, NodeUuid};

    let mut engine = fixture();
    let media = create(&mut engine, MediaKind::SolidColor);
    let owner = engine.node_id_by_uuid(media.media.0).unwrap();
    let parent = manager_id(engine.nodes.get(owner).unwrap()).unwrap();
    let key = add(&mut engine, parent, "mapgyver.media.fx.chroma_key");
    let uuid = engine.nodes.get(key).unwrap().node_data().meta.uuid;
    let mut json = serde_json::from_str(&to_sparse_project_json_pretty(&engine).unwrap()).unwrap();
    let legacy: Vec<_> = [("hue", 10.0), ("tolerance", 0.25), ("saturation", 0.5), ("value", 0.5)]
        .into_iter()
        .map(|(name, number)| ProjectNodeRecord {
            uuid: NodeUuid(uuid::Uuid::new_v4()),
            node_type: "float".into(),
            user_role: Default::default(),
            meta: ProjectNodeMeta {
                decl_id: Some(DeclId(name.into())),
                ..Default::default()
            },
            data: Some(serde_json::json!({"value": ParamValue::Float(number)})),
            children: Vec::new(),
        })
        .collect();
    find_effect(&mut json, "mapgyver.media.fx.chroma_key").unwrap()["children"] = serde_json::to_value(legacy).unwrap();
    let loaded = from_sparse_project_json::<AppNode>(&json.to_string()).unwrap();
    let tree = loaded.process_tree_snapshot();
    let key = loaded.node_id_by_uuid(uuid).unwrap();
    for (name, value) in [
        ("hue_low", 325.0),
        ("hue_high", 55.0),
        ("sat_low", 0.25),
        ("value_high", 0.75),
    ] {
        let param = tree.find_child(key, name).unwrap();
        assert_eq!(tree.node(param).unwrap().param_value, Some(ParamValue::Float(value)));
    }
    assert!(tree.find_child(key, "hue").is_none());
}

#[test]
fn builtin_optical_flow_migrates_saved_sensitivity_to_threshold() {
    use golden_core::engine::{ProjectNodeMeta, ProjectNodeRecord};
    use golden_core::node::{DeclId, NodeUuid};

    let mut engine = fixture();
    let media = create(&mut engine, MediaKind::SolidColor);
    let owner = engine.node_id_by_uuid(media.media.0).unwrap();
    let parent = manager_id(engine.nodes.get(owner).unwrap()).unwrap();
    let flow = add(&mut engine, parent, "mapgyver.media.fx.optical_flow");
    let flow_uuid = engine.nodes.get(flow).unwrap().node_data().meta.uuid;
    let sensitivity = NodeUuid(uuid::Uuid::new_v4());
    let mut json = serde_json::from_str(&to_sparse_project_json_pretty(&engine).unwrap()).unwrap();
    let old = ProjectNodeRecord {
        uuid: sensitivity,
        node_type: "float".into(),
        user_role: Default::default(),
        meta: ProjectNodeMeta {
            decl_id: Some(DeclId("sensitivity".into())),
            short_name: Some("sensitivity".into()),
            label: Some("Sensitivity".into()),
            ..Default::default()
        },
        data: Some(serde_json::json!({"value": ParamValue::Float(0.0)})),
        children: Vec::new(),
    };
    find_effect(&mut json, "mapgyver.media.fx.optical_flow").unwrap()["children"] =
        serde_json::to_value([old]).unwrap();
    let loaded = from_sparse_project_json::<AppNode>(&json.to_string()).unwrap();
    let tree = loaded.process_tree_snapshot();
    let flow = loaded.node_id_by_uuid(flow_uuid).unwrap();
    let threshold = tree.find_child(flow, "threshold").unwrap();
    assert_eq!(loaded.node_id_by_uuid(sensitivity), Some(threshold));
    assert_eq!(tree.node(threshold).unwrap().param_value, Some(ParamValue::Float(0.12)));
    assert!(tree.find_child(flow, "sensitivity").is_none());
}

#[cfg(native_d3d11)]
#[test]
fn builtin_fx_cube_layout_is_red_fastest_and_rejects_bad_tables() {
    let data = b"TITLE \"Test\"\r\nLUT_3D_SIZE 2\nDOMAIN_MIN -1 0 0\nDOMAIN_MAX 2 1 1\n\
                  0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n";
    let image = lut::decode(data.as_slice(), 65536).unwrap();
    assert_eq!(image.descriptor().extent, golden_video::Extent2D::new(4, 3).unwrap());
    assert_eq!(image.descriptor().alpha_mode, golden_video::AlphaMode::Premultiplied);
    let texel = |x: usize, y: usize| {
        let start = (y * 4 + x) * 16;
        std::array::from_fn::<_, 4, _>(|i| {
            let component = start + i * 4;
            f32::from_le_bytes(image.pixels()[component..component + 4].try_into().unwrap())
        })
    };
    assert_eq!(texel(0, 0), [2.0, 2.0, 0.0, 1.0]);
    assert_eq!(texel(1, 0), [-1.0, 0.0, 0.0, 1.0]);
    assert_eq!(texel(2, 0), [2.0, 1.0, 1.0, 1.0]);
    assert_eq!(texel(1, 1), [1.0, 0.0, 0.0, 1.0]);
    assert_eq!(texel(0, 2), [0.0, 1.0, 0.0, 1.0]);
    assert_eq!(texel(2, 1), [0.0, 0.0, 1.0, 1.0]);
    assert!(lut::decode(data.as_slice(), 32).is_err());
    assert!(lut::decode(&data[..data.len() - 3], 65536).is_err());
    assert!(lut::decode(b"LUT_1D_SIZE 2\n0 0 0\n1 1 1\n".as_slice(), 65536).is_err());
    assert!(lut::decode(b"LUT_3D_SIZE 9999\n".as_slice(), 65536).is_err());
}
