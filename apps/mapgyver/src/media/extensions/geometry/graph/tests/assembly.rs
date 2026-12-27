use super::*;
use golden_core::extensions::LocalId;
use golden_core::extensions::structural::{Branch, Change, Path as Address, Root, Scope};

fn id(name: &str) -> LocalId {
    name.parse().unwrap()
}

fn add(name: &str, kind: Branch) -> Change {
    Change::Create {
        handle: id(name),
        kind,
        label: name.to_string(),
        parent: Address {
            handle: id("settings"),
            fields: vec![id("parts")],
        },
    }
}

impl Rig {
    fn stage_rows(&self, changes: Vec<Change>) {
        let media = self.media;
        let (uuid, identity) = self
            .host
            .capture_app(move |engine| {
                let settings = crate::media::extensions::settings_node(engine, media).unwrap();
                (
                    engine.nodes.get(settings).unwrap().node_data().meta.uuid,
                    engine.authored_extension_type(settings).unwrap().clone(),
                )
            })
            .unwrap();
        let scope = Scope {
            roots: vec![Root {
                uuid,
                identity,
                writable: true,
            }],
            handles: [(id("settings"), uuid), (id("panel"), self.panel_id)].into(),
        };
        let staged = self.host.prepare_authored_edits(scope, changes, |_, _| Ok(())).unwrap();
        self.host
            .apply_authored_edits(staged, None, |_, _, _| Ok(vec![]))
            .unwrap();
    }
    fn structure(&self, mode: &str, row: &Value) -> Value {
        let scene = self.snapshot();
        json!({"media":self.color.media,"guard":scene["guard"],"at":scene["at"],"row":row,"mode":mode})
    }
    fn operation(&self, operation: &str, payload: Value) -> Result<Value, String> {
        let ack = self
            .host
            .apply_ui_transaction(
                UiEditIntent::InvokeAppOperation {
                    namespace: MEDIA_NAMESPACE.into(),
                    operation: operation.into(),
                    payload,
                },
                None,
            )
            .unwrap()
            .acknowledgement;
        if !ack.success {
            return Err(ack.error_message.unwrap());
        }
        Ok(ack.result.unwrap().value)
    }
    fn reviewed(&self, mode: &str, row: &Value) -> Value {
        let mut payload = self.structure(mode, row);
        payload["review"] = self.operation("inspectSpatialRemoval", payload.clone()).unwrap();
        payload
    }
    fn setting(&self, owner: MediaId, field: &'static str, value: ParamValue) {
        let node = self
            .host
            .capture_app(move |engine| {
                let media = engine.node_id_by_uuid(owner.0).unwrap();
                let settings = crate::media::extensions::settings_node(engine, media).unwrap();
                children(engine, settings)
                    .find(|n| n.node_data().meta.decl_id.0 == field)
                    .unwrap()
                    .id()
            })
            .unwrap();
        self.edit(UiEditIntent::SetParam {
            node,
            value,
            behaviour: ParameterEventBehaviour::Append,
        });
    }
}
const APPLY: &str = "editSpatialStructure";

#[test]
fn nested_authored_rows_share_parentage_with_the_spatial_graph() {
    let rig = Rig::with_node_hierarchy(true);
    let initial = rig.snapshot();
    assert_eq!(initial["nodeHierarchy"], true);
    let root = &initial["graph"][0]["id"];
    let root_node: NodeId = serde_json::from_value(initial["graph"][0]["node"].clone()).unwrap();
    let actual_parent = |node| {
        rig.host
            .capture_app(move |engine| engine.nodes.get(node).unwrap().node_data().parent.unwrap())
            .unwrap()
    };
    let collection = actual_parent(root_node);
    assert_eq!(actual_parent(rig.panel), root_node);
    assert_eq!(&initial["graph"][1]["parent"], root);
    assert!(initial["graph"][1]["fields"]["parent"].is_null());

    rig.edit(UiEditIntent::MoveNode {
        node: rig.panel,
        new_parent: collection,
        new_prev_sibling: Some(root_node),
    });
    let detached = rig.snapshot();
    assert!(detached["graph"][1]["parent"].is_null());
    close(&detached["graph"][1]["pin"], [0., 0., 0.]);
    rig.edit(UiEditIntent::Undo);
    assert_eq!(rig.snapshot()["graph"], initial["graph"]);

    rig.apply(json!({
        "kind":"reparent","row":rig.panel_id,"parent":null,"mode":"world","confirmPathChange":true
    }));
    assert_eq!(actual_parent(rig.panel), collection);
    close(&rig.snapshot()["graph"][1]["pin"], [1., 0., 0.]);
    rig.edit(UiEditIntent::Undo);

    let copied = rig.operation(APPLY, rig.structure("duplicate", root)).unwrap();
    let duplicate = rig.snapshot();
    let rows = duplicate["graph"].as_array().unwrap();
    let copied_root = rows.iter().find(|row| row["id"] == copied["row"]).unwrap();
    let copied_child = rows.iter().find(|row| row["parent"] == copied["row"]).unwrap();
    let copied_node = serde_json::from_value(copied_child["node"].clone()).unwrap();
    assert_eq!(json!(actual_parent(copied_node)), copied_root["node"]);
    assert_eq!(rows.len(), 4);
    rig.edit(UiEditIntent::Undo);

    let retain = rig.reviewed("retain", root);
    assert_eq!(retain["review"]["links"][0]["action"], "reparent");
    rig.operation(APPLY, retain).unwrap();
    assert_eq!(actual_parent(rig.panel), collection);
    assert_eq!(rig.snapshot()["graph"].as_array().unwrap().len(), 1);
    close(&rig.snapshot()["graph"][0]["pin"], [1., 0., 0.]);
    rig.edit(UiEditIntent::Undo);
    assert_eq!(actual_parent(rig.panel), root_node);
    rig.operation(APPLY, rig.reviewed("subtree", root)).unwrap();
    assert_eq!(rig.snapshot()["graph"], json!([]));
}

#[test]
fn surviving_authored_link_is_reported_cleared_and_restored() {
    let rig = Rig::new();
    rig.setting(
        rig.color.media,
        "bookmark",
        ParamValue::Reference(NodeReference::new(rig.panel_id)),
    );
    let read = || {
        let media = rig.media;
        rig.host
            .capture_app(move |engine| {
                let settings = crate::media::extensions::settings_node(engine, media).unwrap();
                let node = children(engine, settings)
                    .find(|n| n.node_data().meta.decl_id.0 == "bookmark")
                    .unwrap();
                let ParamValue::Reference(r) = node.engine_param_snapshot().unwrap().value else {
                    panic!("missing bookmark")
                };
                r
            })
            .unwrap()
    };
    let payload = rig.reviewed("subtree", &json!(rig.panel_id));
    let review = &payload["review"];
    assert_eq!(review["tracks"][0]["target"]["id"], json!(rig.panel_id));
    assert_eq!(review["tracks"][0]["property"], "turn");
    assert_eq!(review["links"][0]["action"], "clear");
    assert_eq!(review["links"][0]["field"]["label"], "bookmark");
    rig.operation(APPLY, payload).unwrap();
    assert!(read().is_empty());
    rig.edit(UiEditIntent::Undo);
    assert_eq!(read().uuid(), rig.panel_id);
}

#[test]
fn crossing_folder_boundaries_preserves_attachments_and_disabled_tracks() {
    let rig = Rig::new();
    let initial = rig.snapshot();
    let root = &initial["graph"][0]["id"];
    let track = serde_json::from_value(initial["motion"]["links"][0][1].clone()).unwrap();
    rig.stage_rows(vec![
        add("panels", Branch::Folder),
        Change::Move {
            handle: id("panel"),
            parent: Address {
                handle: id("panels"),
                fields: vec![],
            },
            after: None,
        },
    ]);
    let folder = rig
        .host
        .capture_app({
            let panel = rig.panel;
            move |engine| engine.nodes.get(panel).unwrap().node_data().parent.unwrap()
        })
        .unwrap();
    assert_eq!(&rig.snapshot()["graph"][1]["parent"], root);
    let ack = rig
        .host
        .apply_ui_transaction(UiEditIntent::RemoveNode { node: folder }, None)
        .unwrap()
        .acknowledgement;
    assert!(!ack.success, "{ack:?}");
    rig.edit(UiEditIntent::PatchMeta {
        node: track,
        patch: golden_core::node::NodeMetaPatch {
            enabled: Some(false),
            ..Default::default()
        }
        .into(),
    });
    assert_eq!(rig.snapshot()["motion"]["links"], json!([]));
    let duplicate = rig.operation(APPLY, rig.structure("duplicate", root)).unwrap();
    let after = rig.snapshot();
    let copied = after["graph"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["parent"] == duplicate["row"])
        .unwrap();
    let panel = serde_json::from_value(copied["node"].clone()).unwrap();
    assert_eq!(
        rig.host
            .capture_app(move |engine| engine.nodes.get(panel).unwrap().node_data().parent)
            .unwrap(),
        Some(folder)
    );
    assert_eq!(after["motion"]["links"], json!([]));
    let remove = rig.reviewed("subtree", &duplicate["row"]);
    assert_eq!(remove["review"]["tracks"].as_array().unwrap().len(), 1);
    rig.operation(APPLY, remove).unwrap();
    assert_eq!(
        rig.reviewed("subtree", root)["review"]["tracks"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn a_limit_on_the_second_copy_rolls_back_the_first_row_and_history() {
    let rig = Rig::new();
    rig.stage_rows((0..61).map(|i| add(&format!("extra-{i}"), Branch::Row)).collect());
    let before = rig.snapshot();
    assert_eq!(before["graph"].as_array().unwrap().len(), 63);
    let request = rig.structure("duplicate", &before["graph"][0]["id"]);
    let error = rig.operation(APPLY, request).unwrap_err();
    assert!(error.contains("row limit"), "{error}");
    let after = rig.snapshot();
    assert_eq!(before["graph"], after["graph"]);
    assert_eq!(before["motion"], after["motion"]);
    assert_eq!(before["guard"]["history"], after["guard"]["history"]);
}

#[test]
fn duplicates_attached_rows_and_independent_motion_with_remapped_targets_in_one_undo() {
    let rig = Rig::new();
    let before = rig.snapshot();
    let root = &before["graph"][0]["id"];
    let result = rig.operation(APPLY, rig.structure("duplicate", root)).unwrap();
    let copied = &result["row"];
    assert_ne!(root, copied);
    let after = rig.snapshot();
    let rows = after["graph"].as_array().unwrap();
    assert_eq!(rows.len(), 4);
    let panel = rows.iter().find(|r| &r["parent"] == copied).unwrap();
    assert_ne!(panel["id"], json!(rig.panel_id));
    let links = after["motion"]["links"].as_array().unwrap();
    assert_eq!(links.len(), 2);
    assert!(links.iter().any(|link| link[2] == panel["fields"]["rotation"]));
    assert_ne!(links[0][1], links[1][1]);
    let data = rig.export(rig.color, 500_000_000);
    assert_eq!(data.data.values.len(), 8);
    assert_eq!(data.data.values[..4], data.data.values[4..]);
    rig.edit(UiEditIntent::Undo);
    assert_eq!(rig.snapshot()["graph"], before["graph"]);
    rig.edit(UiEditIntent::Redo);
    let restored = rig.snapshot();
    assert_eq!(restored["graph"].as_array().unwrap().len(), 4);
    rig.apply(json!({"kind":"transform","row":copied,"position":[3,0,0]}));
    let moved = rig.snapshot();
    let member = |uuid: &Value| {
        moved["graph"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| &r["id"] == uuid)
            .unwrap()
    };
    close(&member(&panel["id"])["pin"], [3., 0., 0.]);
    close(&member(&json!(rig.panel_id))["pin"], [1., 0., 0.]);
    rig.operation(APPLY, rig.reviewed("subtree", copied)).unwrap();
    assert_pin(&rig.export(rig.color, 500_000_000).data.values);
}

#[test]
fn deletion_reviews_tracks_and_camera_links_and_preserves_surviving_world_poses() {
    let rig = Rig::new();
    let root = rig.snapshot()["graph"][0]["id"].clone();
    let pivot = serde_json::from_value(root.clone()).unwrap();
    let link = |id| ParamValue::Reference(NodeReference::new(id));
    rig.apply(json!({"kind":"transform","row":root,"scale":2,"rotation":[0,0,90]}));
    rig.setting(rig.color.media, "eye-parent", link(rig.panel_id));
    rig.setting(rig.color.media, "target-parent", link(pivot));
    rig.setting(rig.color.media, "target-bounds", ParamValue::Bool(true));
    let before = rig.snapshot();
    let retain = rig.reviewed("retain", &root);
    let review = &retain["review"];
    assert_eq!(review["tracks"], json!([]));
    let links = review["links"].as_array().unwrap();
    assert_eq!(links.len(), 2);
    assert!(links.iter().any(|l| l["action"] == "detach"));
    assert!(links.iter().any(|l| l["action"] == "reparent"));
    let mut tampered = retain.clone();
    tampered["review"]["links"] = json!([]);
    assert!(rig.operation(APPLY, tampered).is_err());
    assert_eq!(rig.snapshot(), before);
    rig.operation(APPLY, retain).unwrap();
    let kept = rig.snapshot();
    assert_eq!(kept["graph"].as_array().unwrap().len(), 1);
    assert!(kept["graph"][0]["parent"].is_null());
    assert_eq!(kept["graph"][0]["id"], json!(rig.panel_id));
    for field in ["eye", "target"] {
        close(
            &kept["guides"][field],
            serde_json::from_value(before["guides"][field].clone()).unwrap(),
        );
    }
    assert_pin(&rig.export(rig.depth, 500_000_000).data.values);
    rig.edit(UiEditIntent::Undo);
    let restored = rig.snapshot();
    assert_eq!(restored["graph"][1]["parent"], root);
    let removal = rig.reviewed("subtree", &root);
    assert_eq!(removal["review"]["rows"].as_array().unwrap().len(), 2);
    assert_eq!(removal["review"]["tracks"].as_array().unwrap().len(), 1);
    assert_eq!(removal["review"]["links"].as_array().unwrap().len(), 2);
    rig.operation(APPLY, removal).unwrap();
    let empty = rig.snapshot();
    assert_eq!(empty["graph"], json!([]));
    assert_eq!(empty["motion"]["links"], json!([]));
    for field in ["eye", "target"] {
        close(
            &empty["guides"][field],
            serde_json::from_value(before["guides"][field].clone()).unwrap(),
        );
    }
    rig.edit(UiEditIntent::Undo);
    assert_pin(&rig.export(rig.color, 500_000_000).data.values);
    rig.edit(UiEditIntent::Redo);
    assert_eq!(rig.snapshot()["graph"], json!([]));
}

#[test]
fn raw_removal_stale_review_and_external_references_cannot_bypass_review() {
    let rig = Rig::new();
    let before = rig.snapshot();
    let root = &before["graph"][0]["id"];
    let node = serde_json::from_value(before["graph"][0]["node"].clone()).unwrap();
    let stale = rig.reviewed("subtree", root);
    for intent in [
        UiEditIntent::RemoveNode { node },
        UiEditIntent::RemoveNodes {
            nodes: vec![node, rig.panel],
        },
    ] {
        let ack = rig.host.apply_ui_transaction(intent, None).unwrap().acknowledgement;
        assert!(!ack.success, "{ack:?}");
    }
    assert_eq!(rig.snapshot(), before);
    rig.setting(
        rig.camera.media,
        "eye-parent",
        ParamValue::Reference(NodeReference::new(rig.panel_id)),
    );
    let blocked = rig.reviewed("subtree", root);
    assert_eq!(blocked["review"]["blocked"], true);
    assert_eq!(blocked["review"]["links"][0]["action"], "blocked");
    assert!(rig.operation(APPLY, stale).is_err());
    assert!(rig.operation(APPLY, blocked).is_err());
    assert_pin(&rig.export(rig.depth, 500_000_000).data.values);
}
