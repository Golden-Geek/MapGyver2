use super::*;
use golden_core::extensions::ai::ApprovedRoute;
use serde::{Deserialize, Serialize};
use tauri::{Runtime, WebviewWindow, async_runtime};

const MAX_REPAIRS: u8 = 2;

pub(super) struct Input {
    service: ContractKey,
    project: WireCounter,
    history: u64,
    pub(super) expected: [String; 2],
    request: Value,
    reference_images: bool,
    repairs: bool,
    outlines: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::media::extensions) struct GenerationBegin {
    media: MediaId,
    guard: Value,
    expected: [String; 2],
    selected: Vec<NodeUuid>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::media::extensions) struct GenerationRun {
    media: MediaId,
    session: Uuid,
    #[serde(default)]
    references: Vec<Reference>,
    #[serde(default)]
    images: Vec<String>,
    repair: Option<Uuid>,
    expand: Option<Uuid>,
    #[serde(default)]
    share_images: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Reference {
    caption: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    at: Option<f64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::media::extensions) struct GenerationReview {
    review: Uuid,
    usage: AiUsage,
    can_repair: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    outline: Option<Outline>,
    #[serde(skip_serializing_if = "Option::is_none")]
    notice: Option<String>,
}

struct Repair {
    routes: Vec<ApprovedRoute>,
    context: Value,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Outline {
    summary: String,
    items: Vec<OutlineItem>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct OutlineItem {
    key: LocalId,
    kind: LocalId,
    label: String,
    description: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    option: Option<LocalId>,
}

pub(super) struct OutlineReview {
    outline: Outline,
    session: Arc<ReviewedServiceSession>,
}

enum Generated {
    Outline(OutlineReview),
    Proposal(Review),
}

impl Pending {
    fn can_repair(&self) -> bool {
        !self.repair_stopped
            && self.repairs < MAX_REPAIRS
            && self.capture.generation.as_ref().is_some_and(|input| input.repairs)
            && self
                .edit
                .as_ref()
                .is_some_and(|review| review.evaluation().rank.needs_repair())
    }

    fn begin_repair(&mut self, revision: Uuid) -> Result<Repair, String> {
        if revision != self.revision || !self.inspected || !self.can_repair() {
            return Err("This review is unavailable for repair".into());
        }
        let review = self.edit.as_ref().ok_or("Missing proposal to repair")?;
        let session = review.route_session.as_ref().ok_or("Missing generation to repair")?;
        let repair = Repair {
            routes: session.routes().cloned().collect(),
            context: repair_context(review.data()),
        };
        self.repairs += 1;
        Ok(repair)
    }

    fn finish_generation(
        &mut self,
        output: Result<(Result<Generated, String>, AiUsage), String>,
        repairing: bool,
    ) -> Result<GenerationReview, String> {
        self.generating = None;
        let (generated, usage) = output.unwrap_or_else(|error| (Err(error), AiUsage::default()));
        let candidate = match generated {
            Ok(Generated::Outline(review)) => {
                self.revision = Uuid::new_v4();
                let outline = review.outline.clone();
                self.outline = Some(review);
                return Ok(GenerationReview {
                    review: self.revision,
                    usage,
                    can_repair: false,
                    outline: Some(outline),
                    notice: None,
                });
            }
            Ok(Generated::Proposal(review)) => Ok(review),
            Err(error) => Err(error),
        };
        let mut notice = None;
        match (candidate, &self.edit) {
            (Ok(_), Some(_)) if self.repair_stopped => {
                notice = Some("Repair cancelled. Kept the previous draft.".into());
            }
            (Ok(candidate), Some(current))
                if candidate.data()["changes"] == current.data()["changes"]
                    || candidate.evaluation().rank >= current.evaluation().rank =>
            {
                self.repair_stopped = true;
                notice = Some("The repair did not improve the proposal. Kept the previous draft.".into());
            }
            (Ok(candidate), _) => {
                self.outline = None;
                self.edit = Some(candidate);
                self.revision = Uuid::new_v4();
                self.inspected = false;
                if repairing {
                    notice = Some("The repair improved the proposal.".into());
                }
            }
            (Err(error), Some(_)) => {
                notice = Some(if self.repair_stopped {
                    "Repair cancelled. Kept the previous draft.".into()
                } else {
                    format!("Kept the previous draft. {error}")
                });
                self.repair_stopped = true;
            }
            (Err(error), None) if self.outline.is_some() => {
                notice = Some(format!("Kept the approved outline. {error}"));
            }
            (Err(error), None) => return Err(error),
        }
        Ok(GenerationReview {
            review: self.revision,
            usage,
            can_repair: self.can_repair(),
            outline: self.outline.as_ref().map(|review| review.outline.clone()),
            notice,
        })
    }
}

fn repair_context(review: &Value) -> Value {
    let limit = schema::MAX_REPAIR_DIAGNOSTICS as usize;
    let mut diagnostics: Vec<_> = review["diff"]["diagnostics"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|issue| issue["severity"] != "info" || issue["constraint"] == true)
        .collect();
    diagnostics.sort_by_key(|issue| {
        (
            issue["severity"] != "error",
            issue["constraint"] != true,
            issue["severity"] != "warning",
        )
    });
    let omitted = diagnostics.len().saturating_sub(limit);
    let diagnostics: Vec<_> = diagnostics
        .into_iter()
        .take(limit)
        .map(|issue| {
            let mut issue = issue.clone();
            if let Some(fields) = issue.as_object_mut() {
                fields.remove("subjectPaths");
            }
            issue
        })
        .collect();
    json!({"changes":review["changes"], "diagnostics":diagnostics, "omittedDiagnostics":omitted})
}

impl Sessions {
    pub(in crate::media::extensions) fn begin_generation(
        &self,
        host: &Host,
        request: GenerationBegin,
    ) -> Result<Value, String> {
        if request.selected.len() > 4096 {
            return Err("Too many selected items".into());
        }
        let project = WireCounter::new(host.current_project_generation().get());
        let capture = host
            .capture_app(move |engine| {
                let t = target(engine, request.media)?;
                if request.guard != t.guard {
                    return Err("The captured project changed. Start generation again.".into());
                }
                let generation = t
                    .reviewed_generation
                    .as_ref()
                    .ok_or("The source has no reviewed generation action")?;
                let [provider, model] = crate::media::extensions::generation::destination(engine)?;
                if request.expected != [provider, model] {
                    return Err("The AI destination changed. Review it before generating.".into());
                }
                let input = super::super::reviewed_inputs::describe(engine, request.media, &t)?;
                let mut capture = Capture::begin(engine, request.media, request.selected, None)?;
                let mut input = input["input"].clone();
                let mut snapshot = capture.before.clone();
                if snapshot["reviewView"].is_null() {
                    snapshot
                        .as_object_mut()
                        .expect("proposal snapshot")
                        .remove("reviewView");
                }
                input["snapshot"] = snapshot;
                capture.generation = Some(Input {
                    project,
                    service: generation.service.clone(),
                    history: engine.current_history_state_id(),
                    expected: request.expected,
                    request: input,
                    reference_images: generation.reference_images,
                    repairs: generation.repairs,
                    outlines: generation.outlines,
                });
                Ok::<_, String>(capture)
            })
            .map_err(|error| error.to_string())??;
        let result = json!({"session": capture.session});
        self.replace(Arc::new(capture))?;
        Ok(result)
    }

    pub(in crate::media::extensions) async fn generate<R: Runtime>(
        &self,
        host: &Host,
        window: &WebviewWindow<R>,
        request: GenerationRun,
    ) -> Result<GenerationReview, String> {
        let token = json!(request.session);
        let (cancel, mut cancelled) = async_runtime::channel(1);
        let (capture, repair, outline) = self.access(request.media, &token, false, |p| {
            if p.capture.generation.is_none()
                || p.generating.is_some()
                || request.repair.is_some() != p.edit.is_some()
                || request.expand.is_some() != p.outline.is_some()
            {
                return Err("This generation request is unavailable".to_string());
            }
            let outline = if let Some(revision) = request.expand {
                if revision != p.revision || !request.images.is_empty() || !request.references.is_empty() {
                    return Err("This outline cannot be expanded. Review the current outline again.".into());
                }
                let previous = p.outline.as_ref().ok_or("Missing outline")?;
                Some((previous.outline.clone(), Arc::clone(&previous.session)))
            } else {
                None
            };
            let repair = request.repair.map(|revision| p.begin_repair(revision)).transpose()?;
            p.generating = Some(cancel);
            Ok((p.capture.clone(), repair, outline))
        })??;
        let dispatch = async {
            capture.current(host)?;
            let config = capture.generation.as_ref().expect("checked capture");
            let mut input = config.request.clone();
            if !request.images.is_empty() || !request.references.is_empty() {
                let duration = input["duration"].as_f64().unwrap_or(0.0);
                if !request.share_images
                    || !config.reference_images
                    || request.images.len() > 8
                    || request.images.len() != request.references.len()
                    || request.references.iter().any(|reference| {
                        reference.caption.len() > 8192 || reference.at.is_some_and(|at| !(0.0..=duration).contains(&at))
                    })
                {
                    return Err("Invalid reference images for this generation".into());
                }
                input["references"] = json!(request.references);
            }
            let first = repair.is_none() && outline.is_none();
            let routes = if let Some((outline, session)) = outline {
                host.check_generation(&session).map_err(|error| error.message)?;
                input["outline"] = json!(outline);
                Some(session.routes().cloned().collect())
            } else {
                repair.map(|repair| {
                    input["repair"] = repair.context;
                    repair.routes
                })
            };
            let action = AiGenerationRequest {
                id: Uuid::new_v4().to_string(),
                selection: capture.publisher.selection.clone(),
                generation: capture.publisher.generation,
                project: config.project,
                service: config.service.clone(),
                input,
                images: request.images,
            };
            let cancel = async move {
                cancelled.recv().await;
            };
            let (output, session) = if let Some(routes) = routes {
                golden_core::host::retry_reviewed_generation(
                    window,
                    action,
                    config.expected.clone(),
                    config.history,
                    routes,
                    cancel,
                )
                .await?
            } else {
                golden_core::host::generate_reviewed(window, action, config.expected.clone(), config.history, cancel)
                    .await?
            };
            let host = host.clone();
            let usage = output.usage;
            let outlines = first && config.outlines;
            let prepared = async_runtime::spawn_blocking(move || {
                host.check_generation(&session).map_err(|error| error.message)?;
                if let Some(outline) = output.output.get("outline") {
                    if !outlines
                        || output.output["changes"]
                            .as_array()
                            .is_none_or(|changes| !changes.is_empty())
                        || output.output.get("timelineAppend").is_some()
                    {
                        return Err("An outline cannot contain edits or replace a reviewed draft.".into());
                    }
                    let outline: Outline =
                        serde_json::from_value(outline.clone()).map_err(|error| error.to_string())?;
                    let keys: std::collections::BTreeSet<_> = outline.items.iter().map(|item| &item.key).collect();
                    if outline.summary.trim().is_empty()
                        || keys.len() != outline.items.len()
                        || outline.items.iter().any(|item| item.label.trim().is_empty())
                    {
                        return Err("Outline items need distinct keys and readable labels.".into());
                    }
                    return Ok(Generated::Outline(OutlineReview {
                        outline,
                        session: Arc::new(session),
                    }));
                }
                let changes = output.output["changes"].clone();
                let edit = match capture.stage(&host, output.output) {
                    Ok(edit) => edit,
                    Err(error) => {
                        capture.current(&host)?;
                        capture.rejected_generation(changes, error)?
                    }
                };
                host.check_generation(&session).map_err(|error| error.message)?;
                Ok::<_, String>(Generated::Proposal(Review {
                    edit,
                    route_session: Some(session),
                    advisories: Vec::new(),
                }))
            })
            .await
            .map_err(|error| error.to_string())?;
            Ok::<_, String>((prepared, usage))
        }
        .await;

        self.access(request.media, &token, false, |p| {
            p.finish_generation(dispatch, request.repair.is_some())
        })?
    }
}

impl Capture {
    pub(super) fn provenance(&self, session: Option<&ReviewedServiceSession>) -> Value {
        let mut result = json!({
            "package":self.publisher.selection.package, "digest":self.publisher.selection.digest,
            "version":self.version, "source":self.source, "kind":"manual"
        });
        if let Some(view) = &self.view {
            result["kind"] = json!("tool");
            result["view"] = json!(view.id);
            result["tool"] = json!(self.tool);
        }
        if let Some(input) = &self.generation {
            result["kind"] = json!("generation");
            result["service"] = json!(input.service);
            result["provider"] = json!(input.expected[0]);
            result["model"] = json!(input.expected[1]);
        }
        if let Some(binding) = &self.reviewed_service {
            result["service"] = json!(binding.key);
        }
        if let Some(session) = session {
            let trace = session.decision_trace();
            result["decisions"] = json!(
                trace
                    .into_iter()
                    .map(|record| { json!({"key":record.key,"revision":record.revision,"path":record.path}) })
                    .collect::<Vec<_>>()
            );
        }
        result
    }
}
