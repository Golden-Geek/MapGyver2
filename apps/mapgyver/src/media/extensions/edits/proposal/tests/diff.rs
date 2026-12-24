use super::*;
use serde_json::json;

fn root() -> Value {
    json!({"handle":"clip","label":"Clip","branch":"root","root":"clip","ownerLabel":"Shot",
        "enabled":true,"startNs":"500000000","lengthNs":"1000000000"})
}

fn row(handle: &str, parent: &str, fields: &[&str], label: &str, branch: &str) -> Value {
    json!({"handle":handle,"label":label,"branch":branch,"enabled":false,
        "parent":{"handle":parent,"fields":fields}})
}

#[test]
fn removing_a_track_folder_reports_all_tracks_including_disabled_descendants() {
    let tracks = "motion".parse().unwrap();
    let folder = row("folder", "clip", &["motion"], "Motion", "folder");
    let nested = row("nested", "folder", &[], "Section", "folder");
    let track_a = row("track-a", "folder", &[], "Lift", "row");
    let track_b = row("track-b", "nested", &[], "Turn", "row");
    let keep = row("keep", "clip", &["motion"], "Keep", "row");
    let before = json!({"items":[root(),folder,track_a,nested,track_b,keep.clone()],"fields":[]});
    let after = json!({"items":[root(),keep],"fields":[]});
    let diff = compare(
        &before,
        &after,
        &BTreeSet::new(),
        Some(&tracks),
        None,
        &Metadata::default(),
        "lab.rig",
    )
    .unwrap();
    assert_eq!(diff.before.tracks, 3);
    assert_eq!(diff.after.tracks, 1);
    assert_eq!(
        diff.diagnostics
            .iter()
            .map(|d| d.subjects[0].as_str())
            .collect::<Vec<_>>(),
        ["track-a", "track-b"]
    );
    assert!(
        diff.diagnostics
            .iter()
            .all(|d| d.time.as_ref().unwrap().start_ns == "500000000")
    );
    assert!(diff.items.iter().all(|item| item.changes == ["removed"]));
}

#[test]
fn same_label_does_not_match_an_added_item_to_a_removed_identity() {
    let a = row("a", "clip", &["motion"], "Probe", "row");
    let b = row("b", "clip", &["motion"], "Panel", "row");
    let c = row("c", "clip", &["motion"], "Probe", "row");
    let renamed = row("b", "clip", &["motion"], "Sight panel", "row");
    let before = json!({"items":[root(),a,b],"fields":[]});
    let after = json!({"items":[root(),renamed,c],"fields":[]});
    let explicitly_moved = "b".parse().unwrap();
    let diff = compare(
        &before,
        &after,
        &BTreeSet::from([&explicitly_moved]),
        None,
        None,
        &Metadata::default(),
        "lab.rig",
    )
    .unwrap();
    assert_eq!(
        diff.items
            .iter()
            .map(|change| (change.handle.as_str(), change.changes[0]))
            .collect::<Vec<_>>(),
        [("a", "removed"), ("b", "renamed"), ("c", "added")]
    );
    assert_eq!(diff.items[1].changes, ["renamed"]);
    assert!(diff.replacements.is_empty());
}

#[test]
fn metadata_must_match_staged_identities_fields_and_scope() {
    let original = row("probe", "clip", &["parts"], "Probe", "row");
    let staged = row("refit", "clip", &["parts"], "Probe", "row");
    let panel = row("panel", "clip", &["parts"], "Sight panel", "row");
    let address = |field| json!({"handle":"panel","fields":[field]});
    let value = |field, value| json!({"at":address(field),"label":field,"value":value});
    let field = |field, number| value(field, json!({"kind":"float","value":number}));
    let before = json!({"items":[root(),original,panel.clone()], "fields":[field("span", 2),field("rise", 3),
        value("link", json!({"kind":"reference","target":{"handle":"probe","fields":[]}}))],
        "timeline":{"durationNs":"1500000000"}});
    let after = json!({"items":[root(),staged,panel], "fields":[field("span", 2),field("rise", 4),
        value("link", json!({"kind":"reference"}))]});
    let report = json!({
        "replacements":[{"removed":"probe","added":"refit"}],
        "overrides":[
            {"decision":"keep-local","at":address("span")},
            {"decision":"accept-generated","at":address("rise")},
            {"decision":"detach","at":address("link")}
        ],
        "diagnostics":[{"code":"clearance","severity":"error","subjects":["panel","probe"],
            "expected":"Clearance of 0.1 m","actual":"Clearance of 0.02 m",
            "time":{"startNs":"500000000","lengthNs":"1000000000"}}]
    });
    let evaluate = |report: &Value| {
        compare(
            &before,
            &after,
            &BTreeSet::new(),
            None,
            None,
            &Metadata::read(report)?,
            "lab.rig",
        )
    };
    let diff = evaluate(&report).unwrap();
    assert!(!diff.can_apply());
    let diff = serde_json::to_value(diff).unwrap();
    assert_eq!(diff["replacements"][0]["before"]["label"], "Probe");
    assert_eq!(diff["overrides"][2]["field"]["after"]["reference"], "Unassigned");
    assert_eq!(diff["diagnostics"][0]["source"], "extension:lab.rig");
    assert_eq!(
        diff["diagnostics"][0]["subjectPaths"][1],
        json!(["Shot", "parts", "Probe"])
    );
    for (path, value) in [
        ("/replacements/0/added", json!("panel")),
        ("/overrides/0/decision", json!("accept-generated")),
        ("/overrides/1/decision", json!("keep-local")),
        ("/overrides/2/at/fields/0", json!("rise")),
        ("/diagnostics/0/subjects/1", json!("outside")),
        ("/diagnostics/0/subjects/1", json!("panel")),
        ("/diagnostics/0/time/lengthNs", json!("1000000001")),
        ("/diagnostics/0/time/lengthNs", json!("0")),
    ] {
        let mut invalid = report.clone();
        *invalid.pointer_mut(path).unwrap() = value;
        assert!(evaluate(&invalid).is_err(), "{path}");
    }
}

#[test]
fn repair_rank_prioritizes_validity_and_constraints_then_warning_intervals() {
    let issue = |severity, constraint, time: Option<(u64, u64)>| Diagnostic {
        code: "test".into(),
        severity,
        constraint,
        source: "fixture".into(),
        subjects: Vec::new(),
        subject_paths: Vec::new(),
        time: time.map(|(start, length)| TimeRange {
            start_ns: start.to_string(),
            length_ns: length.to_string(),
        }),
        expected: "Clearance".into(),
        actual: "Overlap".into(),
        remedy: None,
    };
    let rank = |issues: &[Diagnostic]| Rank::from_diagnostics(issues);
    let hard = rank(&[issue(Severity::Error, false, None)]);
    let constraint = rank(&[issue(Severity::Warning, true, Some((1, 1)))]);
    let general = rank(&[
        issue(Severity::Warning, false, None),
        issue(Severity::Warning, false, None),
    ]);
    assert!(general < constraint && constraint < hard);
    let overlapping = rank(&[
        issue(Severity::Warning, false, Some((1, 5))),
        issue(Severity::Warning, false, Some((3, 5))),
    ]);
    let disjoint = rank(&[
        issue(Severity::Warning, false, Some((1, 5))),
        issue(Severity::Warning, false, Some((7, 5))),
    ]);
    assert!(overlapping < disjoint && disjoint < general);
    assert!(hard.needs_repair());
    assert!(!rank(&[issue(Severity::Info, false, None)]).needs_repair());
}
