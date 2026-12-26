use crate::media::extensions::source_contract::{Animation, Role};
use golden_core::extensions::LocalId;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

mod metadata;
mod rank;
pub(super) use metadata::Metadata;
pub(super) use rank::Rank;

#[cfg(test)]
#[path = "tests/diff.rs"]
mod tests;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
struct Address {
    handle: LocalId,
    fields: Vec<LocalId>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Item {
    handle: LocalId,
    label: String,
    branch: String,
    root: Option<String>,
    parent: Option<Address>,
    owner_label: Option<String>,
    layer_label: Option<String>,
    enabled: bool,
    start_ns: Option<String>,
    length_ns: Option<String>,
}

#[derive(Deserialize)]
struct Field {
    at: Address,
    label: String,
    value: Value,
}

#[derive(Deserialize)]
struct Snapshot {
    items: Vec<Item>,
    fields: Vec<Field>,
    #[serde(default)]
    bindings: Vec<BindingAddressPair>,
}

#[derive(Deserialize)]
struct BindingAddressPair {
    anchor: Address,
    member: Address,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct TimeRange {
    pub(super) start_ns: String,
    pub(super) length_ns: String,
}

#[derive(Clone, Serialize)]
struct Track {
    #[serde(skip_serializing_if = "Option::is_none")]
    property: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    target: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    time: Option<TimeRange>,
    #[serde(skip_serializing_if = "Option::is_none")]
    endpoints: Option<[ReviewValue; 2]>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ReviewItem {
    label: String,
    path: Vec<String>,
    kind: &'static str,
    enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    position: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    time: Option<TimeRange>,
    #[serde(skip_serializing_if = "Option::is_none")]
    track: Option<Track>,
}

struct Entry {
    item: ReviewItem,
    root: LocalId,
    parent: Option<Address>,
    clip: Option<TimeRange>,
    track_folder: bool,
    clip_root: bool,
}

#[derive(Default, Serialize)]
struct Totals {
    items: usize,
    tracks: usize,
}

struct Indexed {
    items: BTreeMap<LocalId, Entry>,
    fields: BTreeMap<LocalId, BTreeMap<Vec<LocalId>, Field>>,
    bindings: Vec<BindingAddressPair>,
    siblings: BTreeMap<Address, Vec<LocalId>>,
    totals: Totals,
}

impl Indexed {
    fn new(
        snapshot: &Value,
        track_collection: Option<&LocalId>,
        animation: Option<&Animation>,
    ) -> Result<Self, String> {
        let Snapshot {
            items,
            fields,
            bindings,
        } = Snapshot::deserialize(snapshot).map_err(|error| error.to_string())?;
        let mut state = Self {
            items: BTreeMap::new(),
            fields: BTreeMap::new(),
            bindings,
            siblings: BTreeMap::new(),
            totals: Totals::default(),
        };
        for field in fields {
            state
                .fields
                .entry(field.at.handle.clone())
                .or_default()
                .insert(field.at.fields.clone(), field);
        }
        for item in items {
            let group = item.parent.as_ref().and_then(|at| state.items.get(&at.handle));
            let root = group
                .map(|parent| parent.root.clone())
                .unwrap_or_else(|| item.handle.clone());
            let in_tracks = group.is_some_and(|parent| {
                parent.track_folder
                    || (parent.clip_root
                        && track_collection.is_some_and(|id| {
                            item.parent
                                .as_ref()
                                .is_some_and(|at| at.fields == std::slice::from_ref(id))
                        }))
            });
            let clip_root = item.root.as_deref() == Some("clip");
            let clip = item
                .start_ns
                .zip(item.length_ns)
                .map(|(start_ns, length_ns)| TimeRange { start_ns, length_ns })
                .or_else(|| group.and_then(|parent| parent.clip.clone()));
            let label = item.owner_label.unwrap_or(item.label);
            let mut path = group.map(|parent| parent.item.path.clone()).unwrap_or_default();
            if let Some(layer) = item.layer_label {
                path.push(layer);
            }
            if let Some(at) = &item.parent {
                path.extend(at.fields.iter().map(ToString::to_string));
            }
            path.push(label.clone());
            let kind = match (item.branch.as_str(), in_tracks) {
                ("root", _) => item.root.as_deref().map_or("settings", |kind| match kind {
                    "clip" => "clip",
                    "layer" => "layer",
                    "cue" => "cue",
                    _ => "settings",
                }),
                ("folder", _) => "folder",
                ("row", true) => "track",
                _ => "row",
            };
            let position = item.parent.as_ref().map(|at| {
                let siblings = state.siblings.entry(at.clone()).or_default();
                siblings.push(item.handle.clone());
                siblings.len()
            });
            state.totals.items += 1;
            state.items.insert(
                item.handle,
                Entry {
                    root,
                    item: ReviewItem {
                        label,
                        path,
                        kind,
                        enabled: item.enabled,
                        position,
                        time: if clip_root { clip.clone() } else { None },
                        track: None,
                    },
                    track_folder: in_tracks && item.branch == "folder",
                    clip_root,
                    clip,
                    parent: item.parent,
                },
            );
        }
        let tracks: Vec<_> = state
            .items
            .iter()
            .filter(|(_, entry)| entry.item.kind == "track")
            .map(|(id, entry)| (id.clone(), entry.clip.clone()))
            .collect();
        state.totals.tracks = tracks.len();
        for (id, time) in tracks {
            let mut track = Track {
                time,
                property: None,
                target: None,
                endpoints: None,
            };
            if let Some(animation) = animation {
                let field = |path: &[LocalId]| state.fields.get(&id)?.get(path);
                track.property = field(&animation.property)
                    .and_then(|field| field.value["value"].as_str())
                    .map(str::to_owned);
                track.target = animation
                    .target
                    .as_deref()
                    .and_then(field)
                    .and_then(|field| state.presentation(&field.value).reference);
                let role = field(&animation.role).and_then(|field| match field.value["value"].as_str()? {
                    "row" => Some(Role::Row),
                    "camera" => Some(Role::Camera),
                    "global" => Some(Role::Global),
                    _ => None,
                });
                if let Some(output) = animation.outputs.iter().find(|output| {
                    Some(output.role) == role && track.property.as_deref() == Some(output.property.as_str())
                }) && let (Some(from), Some(to)) = (field(&output.from), field(&output.to))
                {
                    track.endpoints = Some([state.presentation(&from.value), state.presentation(&to.value)]);
                }
            }
            state.items.get_mut(&id).expect("indexed track").item.track = Some(track);
        }
        Ok(state)
    }

    fn presentation(&self, value: &Value) -> ReviewValue {
        let reference = if value["kind"] == "reference" {
            let address = Address::deserialize(&value["target"]).ok();
            if let Some(at) = address {
                let mut path = self
                    .items
                    .get(&at.handle)
                    .map(|entry| entry.item.path.clone())
                    .unwrap_or_default();
                path.extend(at.fields.iter().map(ToString::to_string));
                Some(path.join(" / "))
            } else if value["unavailable"] == true {
                Some("Outside review scope".to_owned())
            } else {
                Some("Unassigned".to_owned())
            }
        } else {
            None
        };
        ReviewValue {
            value: value.clone(),
            reference,
        }
    }

    fn binding_end(&self, at: &Address) -> Result<(Vec<String>, &Field), String> {
        let item = self.items.get(&at.handle).ok_or("Missing binding item in review")?;
        let field = self
            .fields
            .get(&at.handle)
            .and_then(|fields| fields.get(&at.fields))
            .ok_or("Missing binding field in review")?;
        let mut path = item.item.path.clone();
        path.extend(
            at.fields
                .iter()
                .take(at.fields.len().saturating_sub(1))
                .map(ToString::to_string),
        );
        path.push(field.label.clone());
        Ok((path, field))
    }

    fn shared_positions(&self, other: &Self) -> BTreeMap<LocalId, usize> {
        self.siblings
            .iter()
            .flat_map(|(parent, children)| {
                children
                    .iter()
                    .filter(|id| other.items.get(*id).and_then(|item| item.parent.as_ref()) == Some(parent))
                    .enumerate()
                    .map(|(position, id)| (id.clone(), position))
            })
            .collect()
    }
}

#[derive(Clone, Serialize)]
struct ReviewValue {
    value: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    reference: Option<String>,
}

#[derive(Serialize)]
struct FieldChange {
    path: Vec<LocalId>,
    label: String,
    before: ReviewValue,
    after: ReviewValue,
}

#[derive(Serialize)]
struct ItemChange {
    handle: LocalId,
    before: Option<ReviewItem>,
    after: Option<ReviewItem>,
    changes: Vec<&'static str>,
    fields: Vec<FieldChange>,
}

#[derive(Serialize)]
struct BindingChange {
    anchor: Vec<String>,
    member: Vec<String>,
    value: ReviewValue,
}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Severity {
    Info,
    Warning,
    Error,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Diagnostic {
    pub(super) code: String,
    pub(super) severity: Severity,
    pub(super) constraint: bool,
    pub(super) source: String,
    pub(super) subjects: Vec<LocalId>,
    pub(super) subject_paths: Vec<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) time: Option<TimeRange>,
    pub(super) expected: String,
    pub(super) actual: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) remedy: Option<String>,
}

#[derive(Serialize)]
pub(super) struct Diff {
    before: Totals,
    after: Totals,
    items: Vec<ItemChange>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    bindings: Vec<BindingChange>,
    diagnostics: Vec<Diagnostic>,
    replacements: Vec<metadata::Replacement>,
    overrides: Vec<metadata::Resolution>,
}

impl Diff {
    pub(super) fn rank(&self) -> Rank {
        Rank::from_diagnostics(&self.diagnostics)
    }

    pub(super) fn add_diagnostics(&mut self, diagnostics: impl IntoIterator<Item = Diagnostic>) {
        self.diagnostics.extend(diagnostics);
    }

    pub(super) fn can_apply(&self) -> bool {
        self.diagnostics
            .iter()
            .all(|issue| !matches!(issue.severity, Severity::Error))
    }

    pub(super) fn into_diagnostics(self) -> Vec<Diagnostic> {
        self.diagnostics
    }
}

pub(super) fn staged_diagnostics(
    before: &Value,
    after: &Value,
    result: &Value,
    package: &str,
) -> Result<Vec<Diagnostic>, String> {
    let duration_ns = before["timeline"]["durationNs"]
        .as_str()
        .and_then(|value| value.parse().ok());
    let before = Indexed::new(before, None, None)?;
    let after = Indexed::new(after, None, None)?;
    Metadata::read(result)?.diagnostics(&before, &after, duration_ns, package)
}

pub(super) fn compare(
    before: &Value,
    after: &Value,
    moved: &BTreeSet<&LocalId>,
    track_collection: Option<&LocalId>,
    animation: Option<&Animation>,
    metadata: &Metadata,
    package: &str,
) -> Result<Diff, String> {
    let duration_ns = before["timeline"]["durationNs"]
        .as_str()
        .and_then(|value| value.parse().ok());
    let before = Indexed::new(before, track_collection, animation)?;
    let after = Indexed::new(after, track_collection, animation)?;
    let pairs = after
        .bindings
        .iter()
        .map(|pair| {
            let (anchor, field) = after.binding_end(&pair.anchor)?;
            let (member, _) = after.binding_end(&pair.member)?;
            Ok(BindingChange {
                anchor,
                member,
                value: after.presentation(&field.value),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let bound: BTreeSet<_> = after
        .bindings
        .iter()
        .flat_map(|pair| [&pair.anchor.handle, &pair.member.handle])
        .collect();
    let old_positions = before.shared_positions(&after);
    let new_positions = after.shared_positions(&before);
    let handles: BTreeSet<_> = before.items.keys().chain(after.items.keys()).collect();
    let mut items = Vec::new();
    let mut diagnostics = Vec::new();
    for handle in handles {
        let original = before.items.get(handle);
        let staged = after.items.get(handle);
        let mut changes = Vec::new();
        let mut fields = Vec::new();
        match (original, staged) {
            (None, Some(_)) => changes.push("added"),
            (Some(original), None) => {
                changes.push("removed");
                if let Some(track) = &original.item.track {
                    diagnostics.push(Diagnostic {
                        code: "track_removed".into(),
                        severity: Severity::Warning,
                        constraint: false,
                        source: "mapgyver.timeline".into(),
                        subjects: vec![handle.clone()],
                        subject_paths: vec![original.item.path.clone()],
                        time: track.time.clone(),
                        expected: "Track retained".into(),
                        actual: "Track removed".into(),
                        remedy: Some("Discard this proposal to keep the track.".into()),
                    });
                }
            }
            (Some(original), Some(staged)) => {
                if original.item.label != staged.item.label {
                    changes.push("renamed");
                }
                if original.parent != staged.parent
                    || (moved.contains(handle) && old_positions.get(handle) != new_positions.get(handle))
                {
                    changes.push("moved");
                }
                if original.item.enabled != staged.item.enabled {
                    changes.push(if staged.item.enabled { "enabled" } else { "disabled" });
                }
                if let (Some(a), Some(b)) = (before.fields.get(handle), after.fields.get(handle)) {
                    for (path, previous) in a {
                        if let Some(next) = b.get(path).filter(|next| next.value != previous.value) {
                            fields.push(FieldChange {
                                path: path.clone(),
                                label: next.label.clone(),
                                before: before.presentation(&previous.value),
                                after: after.presentation(&next.value),
                            });
                        }
                    }
                    if !fields.is_empty() {
                        changes.push("edited");
                    }
                }
            }
            (None, None) => unreachable!("known handle"),
        }
        if bound.contains(handle) {
            changes.push("bound");
        }
        if !changes.is_empty() {
            items.push(ItemChange {
                handle: handle.clone(),
                before: original.map(|entry| entry.item.clone()),
                after: staged.map(|entry| entry.item.clone()),
                changes,
                fields,
            });
        }
    }
    let mut diff = Diff {
        before: Totals::default(),
        after: Totals::default(),
        items,
        bindings: pairs,
        diagnostics,
        replacements: Vec::new(),
        overrides: Vec::new(),
    };
    metadata.compare(&before, &after, duration_ns, package, &mut diff)?;
    diff.before = before.totals;
    diff.after = after.totals;
    Ok(diff)
}
