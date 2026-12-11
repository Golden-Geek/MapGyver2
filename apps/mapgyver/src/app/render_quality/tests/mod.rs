use super::*;
use golden_core::app::{
    ProjectLifecycle, configure_loaded_engine, create_new_project_engine, from_sparse_project_json,
    to_sparse_project_json_pretty,
};
use golden_core::{edit::Edit, parameter::ParameterEventBehaviour};
use serde_json::{Value, json};

#[test]
fn older_project_with_standard_settings_inherits_high_precision() {
    let mut legacy = golden_core::app::create_engine::<AppNode>().unwrap();
    AppNode::initialize_new_project(&mut legacy).unwrap();
    let root = legacy.root;
    legacy.edits.push(golden_core::edit::Edit::AddNodeTree {
        tree: golden_core::app::default_project_settings_tree(),
        parent: root,
        prev_sibling: None,
    });
    legacy.apply_edits().unwrap();
    let prior = to_sparse_project_json_pretty(&legacy).unwrap();
    assert!(!prior.contains(DECL));
    let mut restored = from_sparse_project_json::<AppNode>(&prior).unwrap();
    configure_loaded_engine(&mut restored).unwrap();
    restored.apply_edits().unwrap();
    let (quality, guard) = capture(&restored);
    assert!(guard.unwrap().is_current());
    let extent = Extent2D::new(1, 1).unwrap();
    assert_eq!(quality.target(extent).format, PixelFormat::Rgba16Float);
}

fn child<'a>(parent: &'a mut Value, declaration: &str) -> &'a mut Value {
    parent["children"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|record| record["meta"]["decl_id"].as_str() == Some(declaration))
        .unwrap()
}

#[test]
fn earlier_split_choices_keep_economy_only_when_both_agree_and_group_is_always_on() {
    let mut engine = create_new_project_engine::<AppNode>().unwrap();
    engine.apply_edits().unwrap();
    let parameter = settings(&engine).unwrap().color_precision.id();
    engine.edits.push(Edit::SetParam {
        node: parameter,
        value: ParamValue::Enum(ECONOMY.into()),
        behaviour: ParameterEventBehaviour::Append,
    });
    engine.apply_edits().unwrap();
    let authored = to_sparse_project_json_pretty(&engine).unwrap();
    for (both_economy, format) in [(true, PixelFormat::Rgba8Unorm), (false, PixelFormat::Rgba16Float)] {
        let mut earlier: Value = serde_json::from_str(&authored).unwrap();
        let group = child(child(&mut earlier["root"], PROJECT_SETTINGS_DECL_ID), DECL);
        group["meta"]["can_be_disabled"] = json!(true);
        group["meta"]["enabled"] = json!(false);
        let media = child(group, COLOR_PRECISION);
        media["meta"]["decl_id"] = json!("media_precision");
        if both_economy {
            let mut screen = media.clone();
            screen["uuid"] = json!(uuid::Uuid::new_v4());
            screen["meta"]["decl_id"] = json!("screen_precision");
            group["children"].as_array_mut().unwrap().push(screen);
        }

        let mut restored = from_sparse_project_json::<AppNode>(&earlier.to_string()).unwrap();
        configure_loaded_engine(&mut restored).unwrap();
        restored.apply_edits().unwrap();
        let node = settings(&restored).unwrap();
        assert!(node.node_data().meta.enabled);
        assert!(!node.node_data().meta.can_be_disabled);
        let extent = Extent2D::new(1, 1).unwrap();
        assert_eq!(capture(&restored).0.target(extent).format, format);
        let updated = to_sparse_project_json_pretty(&restored).unwrap();
        assert!(!updated.contains("media_precision"));
        assert!(!updated.contains("screen_precision"));
    }
}
