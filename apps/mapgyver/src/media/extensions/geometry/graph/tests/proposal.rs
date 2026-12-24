use super::*;
use edits::proposal::Sessions;

fn ask(rig: &Rig, sessions: &Sessions, request: Value) -> Result<Value, String> {
    sessions.request(&rig.host, rig.color.media, request, vec![], None)
}

fn begin(rig: &Rig, sessions: &Sessions) -> Value {
    ask(rig, sessions, json!({"kind":"begin"})).unwrap()
}

fn preview(rig: &Rig, sessions: &Sessions, start: &Value, changes: Value) -> Result<Value, String> {
    ask(
        rig,
        sessions,
        json!({"kind":"preview","session":start["session"],"changes":changes}),
    )
    .map(|r| r["review"].clone())
}

fn key(capture: &Value, collection: &str, index: usize) -> Value {
    capture["snapshot"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["parent"]["fields"][0] == collection)
        .nth(index)
        .unwrap()["handle"]
        .clone()
}

fn proposal(start: &Value) -> Value {
    let pivot = key(start, "parts", 0);
    let panel = key(start, "parts", 1);
    let track = key(start, "tracks", 0);
    json!([
        {"kind":"create","handle":"sensor","branch":"row","parent":{"handle":"settings","fields":["parts"]},"label":"Sensor"},
        {"kind":"reference","at":{"handle":"sensor","fields":["parent"]},"target":{"handle":panel,"fields":[]}},
        {"kind":"set","at":{"handle":"sensor","fields":["position"]},"value":{"kind":"vec3","value":[1,0,0]}},
        {"kind":"set","at":{"handle":pivot,"fields":["position"]},"value":{"kind":"vec3","value":[3,0,0]}},
        {"kind":"set","at":{"handle":track,"fields":["end"]},"value":{"kind":"vec3","value":[0,90,0]}}
    ])
}

#[test]
fn scoped_capture_declares_the_review_view_and_clip_payload() {
    let rig = Rig::new();
    let sessions = Sessions::default();
    let start = begin(&rig, &sessions);
    let snapshot = &start["snapshot"];
    assert_eq!(snapshot["reviewView"], "color");
    assert!(snapshot["extent"]["width"].as_u64().unwrap() > 0);
    let items = snapshot["items"].as_array().unwrap();
    assert!(
        items
            .iter()
            .any(|i| i["root"] == "clip" && i["lengthNs"] == "1000000000")
    );
    assert!(!items.iter().any(|i| i["root"] == "layer"));
    let text = snapshot.to_string();
    for id in [rig.panel_id, rig.color.media.0, rig.camera.media.0] {
        assert!(!text.contains(&id.0.to_string()));
    }
    let track = key(&start, "tracks", 0);
    let target = snapshot["fields"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["at"]["handle"] == track && f["at"]["fields"][0] == "target")
        .unwrap();
    assert_eq!(target["value"]["target"]["handle"], key(&start, "parts", 1));
    assert!(
        sessions
            .request(&rig.host, rig.camera.media, json!({"kind":"begin"}), vec![], None)
            .is_err()
    );
    let patch = json!({"media":rig.color.media,"guard":rig.snapshot()["guard"],"settings":{}});
    assert!(
        rig.host
            .capture_app(move |e| edits::prepare(e, &patch).err())
            .unwrap()
            .unwrap()
            .contains("reviewed proposal")
    );
}

#[test]
fn review_uses_the_same_animated_pose_as_apply_and_consumes_one_history_step() {
    let rig = Rig::new();
    let sessions = Sessions::default();
    let media = rig.media;
    let position = rig
        .host
        .capture_app(move |e| {
            let timeline = sequence::sequence_node(e, media).unwrap();
            children(e, timeline.id())
                .find(|n| n.node_data().meta.decl_id.0 == "position_ms")
                .unwrap()
                .id()
        })
        .unwrap();
    rig.edit(UiEditIntent::SetParam {
        node: position,
        value: ParamValue::Float(500.),
        behaviour: ParameterEventBehaviour::Append,
    });
    let prior = rig.snapshot();
    let history = rig.host.history_state().unwrap();
    let start = begin(&rig, &sessions);
    let changes = proposal(&start);
    let review = preview(&rig, &sessions, &start, changes.clone()).unwrap();
    let inspect = json!({"kind":"inspect","review":review});
    let result = ask(&rig, &sessions, inspect.clone()).unwrap();
    assert_eq!(result, ask(&rig, &sessions, inspect.clone()).unwrap());
    assert_eq!(result["changes"], changes);
    assert_eq!(result["before"], start["snapshot"]);
    assert_eq!(result["pose"]["atNs"], "500000000");
    let objects = result["pose"]["objects"].as_array().unwrap();
    assert_eq!(objects.len(), 3);
    close(&objects[1]["pin"], [3., 0., 0.]);
    let offset = 2_f64.sqrt();
    close(&objects[2]["origin"], [3. + offset, 0., -offset]);
    assert_eq!(objects[2]["handle"], "sensor");
    assert_eq!(objects[2]["parent"], key(&start, "parts", 1));
    assert_eq!(prior, rig.snapshot());
    assert_eq!(history, rig.host.history_state().unwrap());
    let apply = json!({"kind":"apply","review":review});
    assert!(ask(&rig, &sessions, json!({"kind":"apply","review":review,"changes":[]})).is_err());
    assert!(
        sessions
            .request(&rig.host, rig.camera.media, apply.clone(), vec![], None)
            .is_err()
    );
    ask(&rig, &sessions, apply.clone()).unwrap();
    assert!(ask(&rig, &sessions, apply).is_err());
    assert!(ask(&rig, &sessions, inspect).is_err());
    assert_eq!(history.undo_len + 1, rig.host.history_state().unwrap().undo_len);
    let after = rig.snapshot();
    for i in 0..3 {
        for field in ["pin", "origin", "rotation", "scale", "active", "drawable", "bounds"] {
            assert_eq!(after["graph"][i][field], objects[i][field], "{field}");
        }
    }
    for i in 0..2 {
        assert_eq!(after["graph"][i]["id"], prior["graph"][i]["id"]);
    }
    assert_eq!(after["graph"][2]["parent"], prior["graph"][1]["id"]);
    assert_eq!(after["motion"]["links"], prior["motion"]["links"]);
    assert!(
        rig.host
            .read_model()
            .current_snapshot()
            .nodes
            .iter()
            .any(|n| n.uuid == rig.camera.media.0)
    );
    rig.edit(UiEditIntent::Undo);
    let undone = rig.snapshot();
    assert_eq!(undone["graph"], prior["graph"]);
    rig.edit(UiEditIntent::Redo);
    let redone = rig.snapshot();
    assert_eq!(redone["graph"][2]["id"], after["graph"][2]["id"]);
    assert_eq!(redone["graph"][2]["origin"], after["graph"][2]["origin"]);
}

#[test]
fn invalid_topology_discard_replacement_and_stale_reviews_cannot_apply() {
    let rig = Rig::new();
    let sessions = Sessions::default();
    let prior = rig.snapshot();
    let start = begin(&rig, &sessions);
    let preview_changes = |changes| preview(&rig, &sessions, &start, changes);
    let commit = |review| ask(&rig, &sessions, json!({"kind":"apply","review":review}));
    let valid = proposal(&start);
    let first = preview_changes(valid.clone()).unwrap();
    let second = preview_changes(valid.clone()).unwrap();
    assert_ne!(first, second);
    assert!(commit(first).is_err());
    let cycle = json!([{"kind":"reference","at":{"handle":key(&start,"parts",0),"fields":["parent"]},"target":{"handle":key(&start,"parts",1),"fields":[]}}]);
    let err = preview_changes(cycle).unwrap_err();
    assert!(err.contains("Cycle"), "{err}");
    assert!(commit(second).is_err());
    let mut invalid = valid.clone();
    invalid[1]["target"]["handle"] = json!("outside");
    assert!(preview_changes(invalid).is_err());
    let discarded = preview_changes(valid.clone()).unwrap();
    ask(&rig, &sessions, json!({"kind":"discard","session":start["session"]})).unwrap();
    assert!(commit(discarded).is_err());
    assert!(preview_changes(valid).is_err());
    assert_eq!(prior, rig.snapshot());
    let start = begin(&rig, &sessions);
    let stale = preview(&rig, &sessions, &start, proposal(&start)).unwrap();
    ask(&rig, &sessions, json!({"kind":"inspect","review":stale})).unwrap();
    rig.hide();
    rig.edit(UiEditIntent::Undo);
    let current = rig.snapshot();
    assert!(ask(&rig, &sessions, json!({"kind":"inspect","review":stale})).is_err());
    assert!(commit(stale).is_err());
    assert_eq!(current, rig.snapshot());
}

#[test]
fn an_inspected_error_review_cannot_mutate_the_project_or_history() {
    let rig = Rig::new();
    let sessions = Sessions::default();
    let prior = rig.snapshot();
    let history = rig.host.history_state().unwrap();
    let start = begin(&rig, &sessions);
    let panel = key(&start, "parts", 1);
    let review = ask(
        &rig,
        &sessions,
        json!({
            "kind":"preview", "session":start["session"],
            "changes":[{"kind":"rename","handle":panel,"label":"New panel"}],
            "review":{"diagnostics":[{"code":"clearance","severity":"error","subjects":[panel],
                "expected":"Clearance of 0.1 m","actual":"Clearance of 0.02 m"}]}
        }),
    )
    .unwrap()["review"]
        .clone();
    let inspect = json!({"kind":"inspect","review":review});
    let result = ask(&rig, &sessions, inspect.clone()).unwrap();
    assert_eq!(result["canApply"], false);
    assert_eq!(result["diff"]["diagnostics"][0]["subjects"][0], panel);
    let error = ask(&rig, &sessions, json!({"kind":"apply","review":review})).unwrap_err();
    assert!(error.contains("Resolve the proposal errors"), "{error}");
    assert_eq!(result, ask(&rig, &sessions, inspect).unwrap());
    assert_eq!(prior, rig.snapshot());
    assert_eq!(history, rig.host.history_state().unwrap());
}

#[test]
fn surviving_track_blocks_removal_until_its_reference_is_repaired() {
    let rig = Rig::new();
    let sessions = Sessions::default();
    let before = rig.snapshot();
    let history = rig.host.history_state().unwrap();
    let start = begin(&rig, &sessions);
    let panel = key(&start, "parts", 1);
    let track = key(&start, "tracks", 0);
    let delete = json!({"kind":"delete","handle":panel});
    let review = preview(&rig, &sessions, &start, json!([delete.clone()])).unwrap();
    let inspect = ask(&rig, &sessions, json!({"kind":"inspect","review":review})).unwrap();
    assert_eq!(inspect["canApply"], false);
    assert!(inspect.get("pose").is_none());
    assert_eq!(inspect["diff"]["items"].as_array().unwrap().len(), 1);
    let issues = inspect["diff"]["diagnostics"].as_array().unwrap();
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0]["code"], "track_target_removed");
    assert_eq!(issues[0]["subjects"], json!([track, panel]));
    assert_eq!(issues[0]["time"]["lengthNs"], "1000000000");
    assert!(ask(&rig, &sessions, json!({"kind":"apply","review":review})).is_err());
    assert_eq!(before, rig.snapshot());
    assert_eq!(history, rig.host.history_state().unwrap());

    let pivot = key(&start, "parts", 0);
    let repaired = preview(
        &rig,
        &sessions,
        &start,
        json!([delete,{
            "kind":"reference","at":{"handle":track,"fields":["target"]},
            "target":{"handle":pivot,"fields":[]}
        }]),
    )
    .unwrap();
    assert_ne!(review, repaired);
    let reviewed = ask(&rig, &sessions, json!({"kind":"inspect","review":repaired})).unwrap();
    assert_eq!(reviewed["canApply"], true);
    assert!(reviewed.get("pose").is_some());
    assert_eq!(reviewed["diff"]["diagnostics"], json!([]));
    ask(&rig, &sessions, json!({"kind":"apply","review":repaired})).unwrap();
    assert_eq!(history.undo_len + 1, rig.host.history_state().unwrap().undo_len);
    rig.edit(UiEditIntent::Undo);
    assert_eq!(before["graph"], rig.snapshot()["graph"]);
}
