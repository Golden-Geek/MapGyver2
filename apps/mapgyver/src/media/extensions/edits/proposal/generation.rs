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
    pub(super) inspection: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Inspection {
    context: Value,
    sampling: Option<InspectionSampling>,
    #[serde(rename = "repairContext")]
    _repair_context: Option<Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct InspectionSampling {
    subjects: Vec<LocalId>,
    times_ns: Vec<String>,
}

pub(super) struct Observation {
    input: Value,
    sampler: Option<crate::media::extensions::geometry::PoseSampler>,
}

impl Observation {
    fn refine(&mut self, mut result: Value) -> Result<(), String> {
        let times: Vec<String> = serde_json::from_value(result["timesNs"].take()).map_err(|error| error.to_string())?;
        if times.is_empty() {
            return Ok(());
        }
        let sampler = self.sampler.as_ref().ok_or("Missing staged sampler for refinement")?;
        let samples = self.input["observations"]["poseSamples"]
            .as_array_mut()
            .ok_or("Missing initial observations for refinement")?;
        let count = samples.len() + times.len();
        if count > schema::MAX_GENERATION_SAMPLES as usize {
            return Err("The refinement exceeds the staged sample capacity".into());
        }
        sampler.check_sample_budget(count)?;
        let at_ns = |sample: &Value| {
            sample["atNs"]
                .as_str()
                .and_then(|value| value.parse::<u64>().ok())
                .ok_or("Invalid staged sample time")
        };
        let initial: BTreeSet<_> = samples.iter().map(at_ns).collect::<Result<_, _>>()?;
        let range = initial
            .first()
            .zip(initial.last())
            .ok_or("No initial sample interval")?;
        let mut previous = *range.0;
        let frames: Vec<_> = times
            .iter()
            .map(|value| {
                let time = value.parse::<u64>().map_err(|_| "Invalid refinement time")?;
                if time <= previous || time >= *range.1 || initial.contains(&time) {
                    return Err("Refinement must add distinct increasing times inside the sampled interval");
                }
                previous = time;
                Ok((None, time))
            })
            .collect::<Result<_, _>>()?;
        let mut refined = sampler.sample(&frames)?;
        snapshot::omit_empty_pose_fields(&mut refined);
        samples.append(refined.as_array_mut().ok_or("Missing refined samples")?);
        samples.sort_by_key(|sample| at_ns(sample).expect("sampled time"));
        Ok(())
    }

    fn encode(&self) -> Result<Vec<u8>, String> {
        serde_json::to_vec(&self.input).map_err(|error| error.to_string())
    }
}

impl Inspection {
    pub(super) fn observe(
        &self,
        capture: &Capture,
        view: &AppEngine,
        after: &snapshot::Snapshot,
        snapshot: &Value,
    ) -> Result<Observation, String> {
        let mut observed = json!({"snapshot":snapshot,"extent":capture.extent});
        if let Some(graph) = &capture.graph {
            observed["reviewView"] = json!(graph.review_view);
        }
        if capture.timing.is_some() {
            observed["timeline"] = capture.before["timeline"].clone();
        }
        let sampler = if let Some(sampling) = &self.sampling {
            let media = view.node_id_by_uuid(capture.media.0).ok_or("Missing staged media")?;
            let graph = capture.graph.as_ref().ok_or("The source has no staged geometry")?;
            let selection = sampling.selection(after)?;
            let frames = sampling.frames(capture.timing.map(|(_, duration)| duration).unwrap_or(capture.at))?;
            let sampler = graph.generation_sampler(view, media, &selection)?;
            let mut poses = sampler.sample(&frames)?;
            snapshot::omit_empty_pose_fields(&mut poses);
            observed["poseSamples"] = poses;
            Some(sampler)
        } else {
            None
        };
        Ok(Observation {
            input: json!({"context":self.context,"observations":observed}),
            sampler,
        })
    }
}

impl InspectionSampling {
    fn selection<'a>(&'a self, after: &snapshot::Snapshot) -> Result<Vec<(NodeUuid, &'a LocalId)>, String> {
        let handles: BTreeMap<_, _> = after.handles.iter().map(|(uuid, handle)| (handle, *uuid)).collect();
        let mut seen = BTreeSet::new();
        self.subjects
            .iter()
            .map(|handle| {
                if !seen.insert(handle) {
                    return Err("Sample subjects must be distinct".into());
                }
                let id = handles.get(handle).ok_or("Unknown staged sample subject")?;
                Ok((*id, handle))
            })
            .collect()
    }

    fn frames(&self, duration: u64) -> Result<Vec<(Option<u64>, u64)>, String> {
        let mut previous = None;
        self.times_ns
            .iter()
            .map(|value| {
                let time: u64 = value.parse().map_err(|_| "Invalid staged sample time")?;
                if time > duration || previous.is_some_and(|past| time <= past) {
                    return Err("Sample times must be increasing and within the timeline".into());
                }
                previous = Some(time);
                Ok((None, time))
            })
            .collect()
    }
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

impl GenerationRun {
    fn check_references(&self, config: &Input) -> Result<(), String> {
        if self.images.is_empty() && self.references.is_empty() {
            return Ok(());
        }
        let duration = config.request["duration"].as_f64().unwrap_or(0.0);
        if !self.share_images
            || !config.reference_images
            || self.images.len() > 8
            || self.images.len() != self.references.len()
            || self.references.iter().any(|reference| {
                reference.caption.len() > 8192 || reference.at.is_some_and(|at| !(0.0..=duration).contains(&at))
            })
        {
            return Err("Invalid reference images for this generation".into());
        }
        Ok(())
    }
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
    outline: Option<Outline>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Outline {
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
            context: repair_context(review.evaluation()),
            outline: self.approved_outline.clone(),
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
                if matches!(&candidate.edit, AuthoredEditReview::Blocked(_))
                    || (candidate.data()["changes"] == current.data()["changes"]
                        && candidate.data()["after"] == current.data()["after"])
                    || candidate.evaluation().rank >= current.evaluation().rank =>
            {
                self.repair_stopped = true;
                notice = Some("The repair did not improve the proposal. Kept the previous draft.".into());
            }
            (Ok(candidate), _) => {
                if let Some(approved) = self.outline.take() {
                    self.approved_outline = Some(approved.outline);
                }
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

fn repair_context(evaluation: &Evaluation) -> Value {
    let review = &evaluation.data;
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
    let mut input = json!({"changes":review["changes"], "diagnostics":diagnostics, "omittedDiagnostics":omitted});
    if let Some(context) = &evaluation.repair_context {
        input["inspectionContext"] = context.clone();
    }
    input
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
                    inspection: generation.inspection,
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
            let config = p
                .capture
                .generation
                .as_ref()
                .ok_or("This generation request is unavailable")?;
            if p.generating.is_some()
                || request.repair.is_some() != p.edit.is_some()
                || request.expand.is_some() != p.outline.is_some()
            {
                return Err("This generation request is unavailable".to_string());
            }
            // Validate disclosure before consuming a repair or marking the review busy.
            request.check_references(config)?;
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
            if !request.references.is_empty() {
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
                    if let Some(outline) = repair.outline {
                        input["outline"] = json!(outline);
                    }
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
            let (output, mut session) = if let Some(routes) = routes {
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
            let usage = output.usage;
            let outlines = first && config.outlines;
            host.check_generation(&session).map_err(|error| error.message)?;
            if let Some(outline) = output.output.get("outline") {
                if !outlines
                    || output.output["changes"]
                        .as_array()
                        .is_none_or(|changes| !changes.is_empty())
                    || output.output.get("timelineAppend").is_some()
                    || output.output.get("inspection").is_some()
                {
                    return Err("An outline cannot contain edits or replace a reviewed draft.".into());
                }
                let outline: Outline = serde_json::from_value(outline.clone()).map_err(|error| error.to_string())?;
                let keys: BTreeSet<_> = outline.items.iter().map(|item| &item.key).collect();
                if outline.summary.trim().is_empty()
                    || keys.len() != outline.items.len()
                    || outline.items.iter().any(|item| item.label.trim().is_empty())
                {
                    return Err("Outline items need distinct keys and readable labels.".into());
                }
                return Ok((
                    Ok(Generated::Outline(OutlineReview {
                        outline,
                        session: Arc::new(session),
                    })),
                    usage,
                ));
            }
            let stage_host = host.clone();
            let stage_capture = capture.clone();
            let prepared = async_runtime::spawn_blocking(move || {
                let changes = output.output["changes"].clone();
                let inspection = &output.output["inspection"];
                let context = inspection
                    .get("repairContext")
                    .or_else(|| inspection.get("context"))
                    .cloned();
                let mut edit = match stage_capture.stage(&stage_host, output.output) {
                    Ok(edit) => edit,
                    Err(error) => {
                        stage_capture.current(&stage_host)?;
                        stage_capture.rejected_generation(changes, error)?
                    }
                };
                edit.review_mut().repair_context = context;
                Ok::<_, String>(edit)
            })
            .await
            .map_err(|error| error.to_string())?;
            let reviewed = async {
                let mut edit = prepared?;
                let review = edit.review_mut();
                if let Some(StagedInspection::Generation(mut observation)) = review.inspection.take() {
                    if observation.sampler.is_some() && session.can_refine_generation() {
                        let requested = host
                            .refine_generation(&mut session, &observation.encode()?)
                            .await
                            .map_err(|error| error.message)?;
                        observation = async_runtime::spawn_blocking(move || {
                            observation.refine(requested)?;
                            Ok::<_, String>(observation)
                        })
                        .await
                        .map_err(|error| error.to_string())??;
                    }
                    let output = host
                        .inspect_generation(&mut session, &observation.encode()?)
                        .await
                        .map_err(|error| error.message)?;
                    review.add_inspection_diagnostics(diff::staged_diagnostics(
                        &capture.before,
                        &review.data["after"],
                        &output,
                        &capture.publisher.selection.package.to_string(),
                    )?);
                }
                capture.current(host)?;
                host.check_generation(&session).map_err(|error| error.message)?;
                Ok::<_, String>(Generated::Proposal(Review {
                    edit,
                    route_session: Some(session),
                    advisories: Vec::new(),
                }))
            }
            .await;
            Ok::<_, String>((reviewed, usage))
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
