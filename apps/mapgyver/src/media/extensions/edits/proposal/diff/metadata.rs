use super::*;

#[derive(Default, Deserialize)]
pub(in super::super) struct Metadata {
    #[serde(default)]
    replacements: Vec<Pair>,
    #[serde(default)]
    overrides: Vec<Override>,
    #[serde(default)]
    diagnostics: Vec<Report>,
}

#[derive(Deserialize)]
struct Pair {
    removed: LocalId,
    added: LocalId,
}

#[derive(Deserialize)]
struct Override {
    at: Address,
    decision: Decision,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
enum Decision {
    KeepLocal,
    AcceptGenerated,
    Detach,
}

#[derive(Deserialize)]
struct Report {
    code: LocalId,
    severity: Severity,
    #[serde(default)]
    constraint: bool,
    #[serde(default)]
    subjects: Vec<LocalId>,
    time: Option<TimeRange>,
    expected: String,
    actual: String,
    remedy: Option<String>,
}

#[derive(Serialize)]
pub(super) struct Replacement {
    before: ReviewItem,
    after: ReviewItem,
}

#[derive(Serialize)]
pub(super) struct Resolution {
    item: ReviewItem,
    decision: Decision,
    field: FieldChange,
}

impl Metadata {
    pub(in super::super) fn read(value: &Value) -> Result<Self, String> {
        if value.is_null() {
            return Ok(Self::default());
        }
        Self::deserialize(value).map_err(|error| error.to_string())
    }

    pub(super) fn compare(
        &self,
        before: &Indexed,
        after: &Indexed,
        duration_ns: Option<u64>,
        package: &str,
        diff: &mut Diff,
    ) -> Result<(), String> {
        let mut removed = BTreeSet::new();
        let mut added = BTreeSet::new();
        for pair in &self.replacements {
            let old = before
                .items
                .get(&pair.removed)
                .ok_or("Unknown removed item in replacement")?;
            let new = after
                .items
                .get(&pair.added)
                .ok_or("Unknown added item in replacement")?;
            if after.items.contains_key(&pair.removed)
                || before.items.contains_key(&pair.added)
                || !removed.insert(&pair.removed)
                || !added.insert(&pair.added)
                || old.root != new.root
                || old.item.kind != new.item.kind
            {
                return Err(
                    "Each replacement needs a distinct removed and added item of the same kind in one root".into(),
                );
            }
            diff.replacements.push(Replacement {
                before: old.item.clone(),
                after: new.item.clone(),
            });
        }

        let mut overrides = BTreeSet::new();
        for entry in &self.overrides {
            let at = &entry.at;
            let previous = before.fields.get(&at.handle).and_then(|fields| fields.get(&at.fields));
            let next = after.fields.get(&at.handle).and_then(|fields| fields.get(&at.fields));
            let (previous, next) = previous.zip(next).ok_or("Override must address a retained field")?;
            let matches_edit = match entry.decision {
                Decision::KeepLocal => previous.value == next.value,
                Decision::AcceptGenerated => previous.value != next.value,
                Decision::Detach => {
                    previous.value["kind"] == "reference"
                        && previous.value.get("target").is_some()
                        && next.value["kind"] == "reference"
                        && next.value.get("target").is_none()
                        && next.value["unavailable"] != true
                }
            };
            if !overrides.insert(at) || !matches_edit {
                return Err(format!(
                    "Override for {} must be unique and match the staged field value",
                    at.handle
                ));
            }
            diff.overrides.push(Resolution {
                item: after.items.get(&at.handle).ok_or("Unknown override item")?.item.clone(),
                decision: entry.decision,
                field: FieldChange {
                    path: at.fields.clone(),
                    label: next.label.clone(),
                    before: before.presentation(&previous.value),
                    after: after.presentation(&next.value),
                },
            });
        }

        diff.diagnostics
            .extend(self.diagnostics(before, after, duration_ns, package)?);
        Ok(())
    }

    pub(super) fn diagnostics(
        &self,
        before: &Indexed,
        after: &Indexed,
        duration_ns: Option<u64>,
        package: &str,
    ) -> Result<Vec<Diagnostic>, String> {
        let mut diagnostics = Vec::with_capacity(self.diagnostics.len());
        for report in &self.diagnostics {
            let mut subjects = BTreeSet::new();
            for id in &report.subjects {
                if !subjects.insert(id) || !(after.items.contains_key(id) || before.items.contains_key(id)) {
                    return Err("Diagnostic subjects must be distinct captured or staged items".into());
                }
            }
            if let Some(time) = &report.time {
                let end = time
                    .start_ns
                    .parse::<u64>()
                    .ok()
                    .zip(time.length_ns.parse::<u64>().ok().filter(|length| *length > 0))
                    .and_then(|(start, length)| start.checked_add(length));
                if !end.zip(duration_ns).is_some_and(|(end, duration)| end <= duration) {
                    return Err("Diagnostic time must be a positive interval within the captured timeline".into());
                }
            }
            diagnostics.push(Diagnostic {
                code: report.code.to_string(),
                severity: report.severity,
                constraint: report.constraint,
                source: format!("extension:{package}"),
                subjects: report.subjects.clone(),
                subject_paths: report
                    .subjects
                    .iter()
                    .filter_map(|id| after.items.get(id).or_else(|| before.items.get(id)))
                    .map(|entry| entry.item.path.clone())
                    .collect(),
                time: report.time.clone(),
                expected: report.expected.clone(),
                actual: report.actual.clone(),
                remedy: report.remedy.clone(),
            });
        }
        Ok(diagnostics)
    }
}
