//! The desktop owns all approved bindings and the exact single-use Golden edit.
//! No request can nominate a project root, inject a UUID or replace edits at Apply.
use super::{
    AppEngine, AppNode, LocalId, MediaId, Node, NodeId, ParamValue, Value, authoring, children, frame_size, json,
    target,
};
use crate::media::{
    extensions::{
        active_source,
        source_contract::{Geometry, Policy, PoseSampling, ReviewedToolService, schema},
    },
    sequence,
};
use golden_core::{
    application::ProductionRuntime,
    extensions::{
        ActiveExtension, AiGenerationRequest, AiUsage, ContractKey, ExtensionViewRequest, PackageVersion, QualifiedId,
        ReviewedServiceSession, WireCounter,
        structural::{AuthoredEditReview, RemovalConflict, ReviewContext, Summary},
    },
    node::NodeUuid,
};
use golden_video::Extent2D;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use uuid::Uuid;

mod conflicts;
mod diff;
mod generation;
mod service;
mod snapshot;
mod timeline;
pub(super) use generation::{GenerationBegin, GenerationReview, GenerationRun};
pub(super) use service::{ReviewedToolMenu, ReviewedToolPreview};
use snapshot::Bindings;

type Host = ProductionRuntime<AppNode>;
const LIFETIME: Duration = Duration::from_secs(15 * 60);

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::media::extensions) struct ViewTool {
    view: ExtensionViewRequest,
    id: LocalId,
}

fn tool_source(engine: &AppEngine, settings: NodeId) -> Option<(MediaId, Policy)> {
    let parameters = engine.nodes.get(engine.nodes.get(settings)?.node_data().parent?)?;
    let Some(AppNode::Media(media)) = engine.nodes.get(parameters.node_data().parent?) else {
        return None;
    };
    let (active, source, _) = active_source(engine, media).ok()?;
    (active == settings).then_some((MediaId(media.node_data().meta.uuid), source.proposals?))
}

pub(in crate::media::extensions) fn tools(host: &Host, view: ExtensionViewRequest) -> Result<Value, String> {
    let id = view.id.clone();
    host.capture_extension_view_command(view, move |engine, settings| {
        let Some((media, policy)) = tool_source(engine, settings) else {
            return Value::Null;
        };
        let tools: Vec<_> = policy.tools.iter().filter(|tool| &tool.view == id.local()).collect();
        if tools.is_empty() {
            return Value::Null;
        }
        json!({"media": media, "tools": tools})
    })
    .map_err(|error| error.to_string())
}

struct Capture {
    session: Uuid,
    expires: Instant,
    media: MediaId,
    settings: NodeUuid,
    guard: Value,
    context: ReviewContext,
    policy: Policy,
    bindings: Bindings,
    graph: Option<Geometry>,
    renderer: QualifiedId,
    extent: Extent2D,
    at: u64,
    timing: Option<(u32, u64)>,
    before: Value,
    before_addresses: BTreeMap<NodeUuid, Value>,
    view: Option<ExtensionViewRequest>,
    generation: Option<generation::Input>,
    reviewed_service: Option<ReviewedToolService>,
    publisher: ActiveExtension,
    version: PackageVersion,
    source: QualifiedId,
    tool: Option<LocalId>,
    track_collection: Option<LocalId>,
}

impl Capture {
    fn begin(
        engine: &AppEngine,
        media: MediaId,
        selected: Vec<NodeUuid>,
        pose_sampling: Option<PoseSampling>,
    ) -> Result<Self, String> {
        if engine.has_active_edit_session() {
            return Err("Finish the current edit before starting a proposal".into());
        }
        let (id, _) = authoring::media(engine, media)?;
        let Some(AppNode::Media(node)) = engine.nodes.get(id) else {
            return Err("Expected extension media".into());
        };
        let t = target(engine, media)?;
        let policy = t.proposals.ok_or("The source does not declare reviewed proposals")?;
        let publisher = engine
            .authored_extension_lease(t.root)
            .map_err(|error| error.to_string())?
            .identity()
            .clone();
        let version = engine
            .extension_registry()
            .and_then(|registry| registry.plan())
            .and_then(|plan| plan.active.get(&publisher.selection.package))
            .ok_or("Missing source package")?
            .version
            .clone();
        let source = node.extension_source().ok_or("Missing source identity")?;
        let track_collection = t
            .sequence
            .and_then(|seq| seq.timeline_binding())
            .map(|binding| binding.track_collection().clone());
        let (_, _, renderer) = active_source(engine, node)?;
        let context = engine.authored_review_context(id)?;
        let extent = frame_size(engine, media, t.graph.as_ref().map(|g| &g.review_view))?;
        let bindings = Bindings::capture(engine, &policy, t.root, t.sequence)?;
        let snapshot = bindings.describe(engine, &BTreeMap::new(), None, pose_sampling.is_some())?;
        let mut before = snapshot.data();
        before["selected"] = json!(
            selected
                .iter()
                .filter_map(|u| snapshot.handles.get(u))
                .collect::<Vec<_>>()
        );
        let mut at = 0;
        let timing = if let Some(seq) = t.sequence {
            if seq.playback_cursor().is_some_and(|cursor| cursor.is_playing()) {
                return Err("Pause playback to review a proposal".into());
            }
            at = sequence::sample_position(seq, None, Instant::now())?;
            let timing = (seq.fps(), seq.compile(Vec::new())?.duration());
            before["timeline"] = json!({"fps":timing.0,"durationNs":timing.1.to_string(),"atNs":at.to_string()});
            Some(timing)
        } else {
            None
        };
        if let Some(sampling) = pose_sampling {
            let geometry = t.graph.as_ref().ok_or("Missing spatial geometry for tool samples")?;
            let selection = snapshot.pose_selection(&selected);
            before["poseSamples"] =
                geometry.sample_selection(engine, id, &selection, &snapshot::sample_frames(sampling, at, timing))?;
        }
        before["extent"] = json!(extent);
        before["reviewView"] = json!(t.graph.as_ref().map(|g| &g.review_view));
        before["operations"] = json!(policy.operations);
        Ok(Self {
            session: Uuid::new_v4(),
            expires: Instant::now() + LIFETIME,
            media,
            settings: engine
                .nodes
                .get(t.root)
                .ok_or("Missing settings")?
                .node_data()
                .meta
                .uuid,
            guard: t.guard,
            context,
            policy,
            bindings,
            graph: t.graph,
            renderer,
            extent,
            at,
            timing,
            before,
            before_addresses: snapshot.addresses,
            view: None,
            generation: None,
            reviewed_service: None,
            publisher,
            version,
            source,
            tool: None,
            track_collection,
        })
    }

    fn current(self: &Arc<Self>, host: &Host) -> Result<(), String> {
        let capture = self.clone();
        let check = move |e: &AppEngine| {
            e.check_authored_review_context(&capture.context)?;
            let t = target(e, capture.media)?;
            if e.has_active_edit_session() || t.guard != capture.guard {
                return Err("The captured project changed".into());
            }
            capture.check_preview(e)
        };
        if let Some(view) = self.view.clone() {
            host.capture_extension_view_command(view, move |e, _| check(e))
        } else {
            host.capture_app(check)
        }
        .map_err(|e| e.to_string())?
    }

    fn check_extent(&self, engine: &AppEngine) -> Result<(), String> {
        if Instant::now() >= self.expires {
            return Err("The proposal expired".into());
        }
        if frame_size(engine, self.media, self.graph.as_ref().map(|g| &g.review_view))? != self.extent {
            return Err("The review resolution changed".into());
        }
        Ok(())
    }

    fn check_preview(&self, engine: &AppEngine) -> Result<(), String> {
        self.check_extent(engine)?;
        if let Some(config) = &self.generation
            && crate::media::extensions::generation::destination(engine)? != config.expected
        {
            return Err("The AI destination changed. Start generation again.".into());
        }
        Ok(())
    }

    fn stage(self: &Arc<Self>, host: &Host, mut result: Value) -> Result<AuthoredEditReview<Evaluation>, String> {
        self.current(host)?;
        let inspection = result.as_object_mut().and_then(|fields| fields.remove("inspection"));
        let inspect = self.generation.as_ref().is_some_and(|input| input.inspection);
        if inspection.is_some() && !inspect {
            return Err("The generation source did not declare staged inspection".into());
        }
        self.policy.check_result(&result)?;
        let metadata = diff::Metadata::read(&result["review"])?;
        if result["changes"].as_array().is_some_and(Vec::is_empty) && result.get("timelineAppend").is_none() {
            let diff = self.unchanged_diff(&metadata)?;
            if diff.can_apply() {
                return Err("A proposal without changes requires a blocking diagnostic".into());
            }
            return Ok(self.blocked_review(result["changes"].take(), diff));
        }
        let inspection = if inspect {
            Some(
                serde_json::from_value(inspection.ok_or("Missing staged inspection request")?)
                    .map_err(|error| error.to_string())?,
            )
        } else {
            None
        };
        let (bindings, insertions) = if let Some(append) = result.get("timelineAppend") {
            let layers = serde_json::from_value(append.clone()).map_err(|error| error.to_string())?;
            let capture = self.clone();
            let (bindings, insertions) = host
                .capture_app(move |engine| timeline::prepare(engine, &capture, layers))
                .map_err(|error| error.to_string())??;
            (Some(bindings), insertions)
        } else {
            (None, Vec::new())
        };
        let (scope, edits) = bindings
            .as_ref()
            .unwrap_or(&self.bindings)
            .decode(&self.policy, &result)?;
        let capture = self.clone();
        let changes = result["changes"].take();
        let review = move |view: &AppEngine, summary: &Summary, removals: &BTreeSet<RemovalConflict>| {
            let after = bindings.as_ref().unwrap_or(&capture.bindings).describe(
                view,
                &summary.created,
                Some(&capture.before_addresses),
                inspect,
            )?;
            capture.evaluate(view, summary, after, changes, &metadata, removals, inspection.as_ref())
        };
        let prepared = if insertions.is_empty() {
            host.review_authored_edits(Some(self.context.clone()), scope, edits, review)
        } else {
            host.review_authored_edits_with_insertions(self.context.clone(), insertions, scope, edits, review)
        }
        .map_err(|e| e.to_string())?;
        self.current(host)?;
        Ok(prepared)
    }

    fn evaluate(
        &self,
        view: &AppEngine,
        summary: &Summary,
        after: snapshot::Snapshot,
        changes: Value,
        metadata: &diff::Metadata,
        removals: &BTreeSet<RemovalConflict>,
        generation_inspection: Option<&generation::Inspection>,
    ) -> Result<Evaluation, String> {
        let mut data = after.data();
        let inspection = if let Some(inspection) = self
            .reviewed_service
            .as_ref()
            .and_then(|service| service.inspection.as_ref())
            && removals.is_empty()
        {
            let mut observed = json!({"snapshot":data,"extent":self.extent});
            if self.timing.is_some() {
                observed["timeline"] = self.before["timeline"].clone();
            }
            if let Some(sampling) = inspection.pose_samples {
                let graph = self.graph.as_ref().ok_or("Missing staged geometry for inspection")?;
                let media = view.node_id_by_uuid(self.media.0).ok_or("Missing staged media")?;
                let selected: BTreeSet<_> = self.before["selected"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .collect();
                let created: BTreeSet<_> = summary.created.values().collect();
                let selection = after
                    .handles
                    .iter()
                    .filter(|(id, handle)| created.contains(id) || selected.contains(handle.as_str()))
                    .map(|(id, handle)| (*id, handle))
                    .collect::<Vec<_>>();
                let mut samples = graph.sample_selection(
                    view,
                    media,
                    &selection,
                    &snapshot::sample_frames(sampling, self.at, self.timing),
                )?;
                snapshot::omit_empty_pose_fields(&mut samples);
                observed["poseSamples"] = samples;
            }
            Some(StagedInspection::Tool(observed))
        } else if let Some(inspection) = generation_inspection
            && removals.is_empty()
        {
            Some(StagedInspection::Generation(
                inspection.observe(self, view, &after, &data)?,
            ))
        } else {
            None
        };
        if !summary.bindings.is_empty() {
            let bindings = summary
                .bindings
                .iter()
                .map(|pair| {
                    let anchor = after
                        .addresses
                        .get(&pair.anchor)
                        .ok_or("Missing staged binding anchor")?;
                    let member = after
                        .addresses
                        .get(&pair.member)
                        .ok_or("Missing staged binding member")?;
                    Ok(json!({"anchor":anchor,"member":member}))
                })
                .collect::<Result<Vec<_>, String>>()?;
            data["bindings"] = json!(bindings);
        }
        let moved = summary
            .moved
            .iter()
            .filter_map(|(id, _, _)| after.handles.get(id))
            .collect();
        let mut diff = diff::compare(
            &self.before,
            &data,
            &moved,
            self.track_collection.as_ref(),
            self.graph.as_ref().and_then(|g| g.animation.as_ref()),
            metadata,
            &self.publisher.selection.package.to_string(),
        )?;
        diff.add_diagnostics(
            removals
                .iter()
                .map(|link| conflicts::diagnostic(view, self, &after, link)),
        );
        let mut review = json!({"changes":changes,"after":data,
            "diff":diff,"canApply":diff.can_apply(),
            "resources":{"outputPixels": u64::from(self.extent.width()) * u64::from(self.extent.height())} });
        if removals.is_empty()
            && let Some(graph) = &self.graph
        {
            let media = view.node_id_by_uuid(self.media.0).ok_or("Missing staged media")?;
            let settings = view.node_id_by_uuid(self.settings).ok_or("Missing staged settings")?;
            // This uses the editor's pose, numeric draw layout, animation curves
            // and selected review output on the private application subtree.
            let (source, _, sample) = graph.freeze(view, media, settings, self.renderer.clone(), Some(self.at))?;
            let (instances, row_texture_bytes) = source.review_resources();
            review["resources"]["instances"] = json!(instances);
            review["resources"]["rowTextureBytes"] = json!(row_texture_bytes);
            let mut objects = Vec::new();
            let handle = |v: &Value| {
                serde_json::from_value::<NodeUuid>(v.clone())
                    .ok()
                    .and_then(|u| after.handles.get(&u))
            };
            for row in sample["graph"].as_array().ok_or("Missing staged graph")? {
                if let Some(key) = handle(&row["id"]) {
                    let mut item = json!({"handle":key,"parent":handle(&row["parent"])});
                    for field in ["origin", "pin", "rotation", "scale", "active", "drawable", "bounds"] {
                        item[field] = row[field].clone();
                    }
                    objects.push(item);
                }
            }
            review["pose"] =
                json!({"atNs":sample["at"],"reviewView":graph.review_view,"extent":self.extent,"objects":objects});
        }
        Ok(Evaluation::new(review, diff, inspection))
    }

    fn unchanged_diff(&self, metadata: &diff::Metadata) -> Result<diff::Diff, String> {
        diff::compare(
            &self.before,
            &self.before,
            &BTreeSet::new(),
            self.track_collection.as_ref(),
            self.graph.as_ref().and_then(|g| g.animation.as_ref()),
            metadata,
            &self.publisher.selection.package.to_string(),
        )
    }

    fn blocked_review(&self, changes: Value, diff: diff::Diff) -> AuthoredEditReview<Evaluation> {
        let data = json!({
            "changes":changes,
            "after":self.before,
            "diff":diff,
            "canApply":false,
            "resources":{"outputPixels": u64::from(self.extent.width()) * u64::from(self.extent.height())}
        });
        AuthoredEditReview::Blocked(Evaluation::new(data, diff, None))
    }

    fn rejected_generation(&self, changes: Value, error: String) -> Result<AuthoredEditReview<Evaluation>, String> {
        let mut diff = self.unchanged_diff(&diff::Metadata::default())?;
        diff.add_diagnostics([diff::Diagnostic {
            code: "stage_rejected".into(),
            severity: diff::Severity::Error,
            constraint: false,
            source: "mapgyver.proposal".into(),
            subjects: Vec::new(),
            subject_paths: Vec::new(),
            time: None,
            expected: "A valid scoped edit".into(),
            actual: error,
            remedy: None,
        }]);
        Ok(self.blocked_review(changes, diff))
    }
}

struct Pending {
    capture: Arc<Capture>,
    revision: Uuid,
    edit: Option<Review>,
    outline: Option<generation::OutlineReview>,
    approved_outline: Option<generation::Outline>,
    inspected: bool,
    generating: Option<tauri::async_runtime::Sender<()>>,
    repairs: u8,
    repair_stopped: bool,
}

struct Evaluation {
    data: Value,
    rank: diff::Rank,
    diagnostics: Vec<diff::Diagnostic>,
    inspection: Option<StagedInspection>,
    repair_context: Option<Value>,
}

enum StagedInspection {
    Tool(Value),
    Generation(generation::Observation),
}

impl Evaluation {
    fn new(data: Value, diff: diff::Diff, inspection: Option<StagedInspection>) -> Self {
        Self {
            data,
            rank: diff.rank(),
            diagnostics: diff.into_diagnostics(),
            inspection,
            repair_context: None,
        }
    }

    fn add_inspection_diagnostics(&mut self, reports: Vec<diff::Diagnostic>) {
        self.diagnostics.extend(reports);
        self.rank = diff::Rank::from_diagnostics(&self.diagnostics);
        self.data["diff"]["diagnostics"] = json!(self.diagnostics);
        self.data["canApply"] = json!(
            self.data["canApply"] == true
                && self
                    .diagnostics
                    .iter()
                    .all(|issue| issue.severity != diff::Severity::Error)
        );
    }
}

struct Review {
    edit: AuthoredEditReview<Evaluation>,
    route_session: Option<ReviewedServiceSession>,
    advisories: Vec<diff::Diagnostic>,
}

impl Review {
    fn evaluation(&self) -> &Evaluation {
        match &self.edit {
            AuthoredEditReview::Prepared(edit) => edit.review(),
            AuthoredEditReview::Blocked(review) => review,
        }
    }

    fn data(&self) -> &Value {
        &self.evaluation().data
    }
}

#[derive(Default)]
pub(in crate::media::extensions) struct Sessions(Mutex<Option<Pending>>);

impl Sessions {
    // At most one immutable review is retained per workbench. Keep the lock
    // out of actor calls so discard can supersede an in-flight preflight.
    fn access<R>(
        &self,
        media: MediaId,
        token: &Value,
        review: bool,
        f: impl FnOnce(&mut Pending) -> R,
    ) -> Result<R, String> {
        let mut slot = self.0.lock().map_err(|_| "Proposal session unavailable")?;
        if slot.as_ref().is_some_and(|p| Instant::now() >= p.capture.expires) {
            *slot = None;
        }
        let current = slot.as_mut().ok_or("No active proposal")?;
        let id = if review {
            current.revision
        } else {
            current.capture.session
        };
        if current.capture.media != media || token != &json!(id) {
            return Err("Unknown or stale proposal handle".into());
        }
        Ok(f(current))
    }

    pub(in crate::media::extensions) fn request(
        &self,
        host: &Host,
        media: MediaId,
        mut request: Value,
        selected: Vec<NodeUuid>,
        tool: Option<ViewTool>,
    ) -> Result<Value, String> {
        schema::request()
            .compile()
            .and_then(|s| s.validate(&request))
            .map_err(|e| e.to_string())?;
        if selected.len() > 4096 || ((!selected.is_empty() || tool.is_some()) && request["kind"] != "begin") {
            return Err("Selection is only available when starting a proposal".into());
        }
        match request["kind"].as_str() {
            Some("begin") => {
                let (capture, input) = if let Some(tool) = tool {
                    let view = tool.view.clone();
                    host.capture_extension_view_command(tool.view, move |engine, settings| {
                        let (bound, policy) = tool_source(engine, settings).ok_or("Missing source for the view")?;
                        if bound != media {
                            return Err("The tool is not declared for this media and view".into());
                        }
                        let declaration = policy
                            .tools
                            .iter()
                            .find(|entry| &entry.view == view.id.local() && entry.id == tool.id)
                            .ok_or("The tool is not declared for this media and view")?;
                        let mut capture = Capture::begin(engine, bound, selected, declaration.pose_samples)?;
                        let input = snapshot::tool_input(
                            &capture.before,
                            capture
                                .track_collection
                                .as_ref()
                                .zip(declaration.track_inputs.as_deref()),
                        );
                        capture.view = Some(view);
                        capture.tool = Some(tool.id);
                        capture.reviewed_service = declaration.reviewed_service.clone();
                        Ok::<_, String>((capture, input))
                    })
                } else {
                    host.capture_app(move |e| {
                        let capture = Capture::begin(e, media, selected, None)?;
                        let input = capture.before.clone();
                        Ok((capture, input))
                    })
                }
                .map_err(|e| e.to_string())??;
                let result = json!({"session":capture.session,"snapshot":input});
                let capture = Arc::new(capture);
                self.replace(capture)?;
                Ok(result)
            }
            Some("preview") => {
                let revision = Uuid::new_v4();
                let capture = self.access(media, &request["session"], false, |p| {
                    if p.capture.generation.is_some() || p.capture.reviewed_service.is_some() {
                        return Err("Changes must come from the approved service");
                    }
                    p.revision = revision;
                    p.edit = None;
                    p.inspected = false;
                    Ok(p.capture.clone())
                })??;
                let mut result = json!({"changes": request["changes"].take()});
                for name in ["review", "timelineAppend"] {
                    if let Some(field) = request.as_object_mut().and_then(|fields| fields.remove(name)) {
                        result[name] = field;
                    }
                }
                let prepared = capture.stage(host, result)?;
                self.access(media, &json!(revision), true, |p| {
                    p.edit = Some(Review {
                        edit: prepared,
                        route_session: None,
                        advisories: Vec::new(),
                    });
                    json!({"review":revision})
                })
            }
            Some("inspect") => {
                let capture = self.access(media, &request["review"], true, |p| p.capture.clone())?;
                capture.current(host)?;
                self.access(media, &request["review"], true, |p| {
                    let edit = p.edit.as_ref().ok_or("Proposal already consumed")?;
                    let mut data = edit.data().clone();
                    data["before"] = capture.before.clone();
                    data["provenance"] = capture.provenance(edit.route_session.as_ref());
                    if let Some(diagnostics) = data["diff"]["diagnostics"].as_array_mut() {
                        diagnostics.extend(edit.advisories.iter().map(|report| json!(report)));
                    }
                    p.inspected = true;
                    Ok(data)
                })?
            }
            Some("apply") => {
                let (capture, edit) = self.take(media, &request["review"], true)?;
                let prepared = edit.ok_or("Proposal already consumed")?;
                capture.current(host)?;
                let AuthoredEditReview::Prepared(edit) = prepared.edit else {
                    return Err("Resolve the proposal errors before applying changes".into());
                };
                host.apply_authored_edits(edit, prepared.route_session, move |engine, _, _| {
                    capture.check_preview(engine)?;
                    Ok(vec![])
                })
                .map_err(|e| e.to_string())?;
                Ok(json!({"applied":true}))
            }
            Some("discard") => {
                self.take(media, &request["session"], false)?;
                Ok(Value::Null)
            }
            Some("cancel-repair") => self.access(media, &request["session"], false, |p| {
                if p.edit.is_some()
                    && let Some(stop) = &p.generating
                {
                    p.repair_stopped = true;
                    let _ = stop.try_send(());
                }
                Ok(Value::Null)
            })?,
            _ => Err("Unknown proposal request".into()),
        }
    }

    fn replace(&self, capture: Arc<Capture>) -> Result<(), String> {
        *self.0.lock().map_err(|_| "Proposal session unavailable")? = Some(Pending {
            capture,
            revision: Uuid::new_v4(),
            edit: None,
            outline: None,
            approved_outline: None,
            inspected: false,
            generating: None,
            repairs: 0,
            repair_stopped: false,
        });
        Ok(())
    }

    fn take(&self, media: MediaId, token: &Value, review: bool) -> Result<(Arc<Capture>, Option<Review>), String> {
        let mut slot = self.0.lock().map_err(|_| "Proposal session unavailable")?;
        let p = slot.as_ref().ok_or("No active proposal")?;
        let id = if review { p.revision } else { p.capture.session };
        if p.capture.media != media || token != &json!(id) {
            return Err("Unknown or stale proposal handle".into());
        }
        if review && !p.inspected {
            return Err("Inspect the reviewed changes before applying them".into());
        }
        if review && p.generating.is_some() {
            return Err("Finish the repair before applying changes".into());
        }
        if review && p.edit.as_ref().is_some_and(|entry| entry.data()["canApply"] != true) {
            return Err("Resolve the proposal errors before applying changes".into());
        }
        let p = slot.take().unwrap();
        Ok((p.capture, p.edit))
    }
}
