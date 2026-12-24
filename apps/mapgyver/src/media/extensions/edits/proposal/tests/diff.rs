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
    let diff = compare(&before, &after, &BTreeSet::new(), Some(&tracks), None).unwrap();
    assert_eq!(diff.before.tracks, 3);
    assert_eq!(diff.after.tracks, 1);
    assert_eq!(
        diff.diagnostics.iter().map(|d| d.subject.as_str()).collect::<Vec<_>>(),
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
    let diff = compare(&before, &after, &BTreeSet::from([&explicitly_moved]), None, None).unwrap();
    assert_eq!(
        diff.items
            .iter()
            .map(|change| (change.handle.as_str(), change.changes[0]))
            .collect::<Vec<_>>(),
        [("a", "removed"), ("b", "renamed"), ("c", "added")]
    );
    assert_eq!(diff.items[1].changes, ["renamed"]);
}
