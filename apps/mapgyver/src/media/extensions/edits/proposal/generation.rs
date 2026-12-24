use super::*;
use serde::{Deserialize, Serialize};
use tauri::{Runtime, WebviewWindow, async_runtime};

pub(super) struct Input {
    service: ContractKey,
    project: WireCounter,
    history: u64,
    expected: [String; 2],
    request: Value,
    reference_images: bool,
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
#[serde(deny_unknown_fields)]
pub(in crate::media::extensions) struct GenerationRun {
    media: MediaId,
    session: Uuid,
    #[serde(default)]
    references: Vec<Reference>,
    #[serde(default)]
    images: Vec<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Reference {
    caption: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    at: Option<f64>,
}

#[derive(Serialize)]
pub(in crate::media::extensions) struct GenerationReview {
    review: Uuid,
    usage: AiUsage,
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
                let mut capture = Capture::begin(engine, request.media, request.selected)?;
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
        let capture = self.access(request.media, &token, false, |p| {
            if p.capture.generation.is_none() || p.generating.is_some() || p.edit.is_some() {
                return Err("This generation request is unavailable");
            }
            p.generating = Some(cancel);
            Ok(p.capture.clone())
        })??;
        let dispatch = async {
            capture.current(host)?;
            let config = capture.generation.as_ref().expect("checked capture");
            let mut input = config.request.clone();
            if !request.images.is_empty() || !request.references.is_empty() {
                let duration = input["duration"].as_f64().unwrap_or(0.0);
                if !config.reference_images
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
            let action = AiGenerationRequest {
                id: request.session.to_string(),
                selection: capture.publisher.selection.clone(),
                generation: capture.publisher.generation,
                project: config.project,
                service: config.service.clone(),
                input,
                images: request.images,
            };
            let (mut output, session) = golden_core::host::generate_reviewed(
                window,
                action,
                config.expected.clone(),
                config.history,
                async move {
                    cancelled.recv().await;
                },
            )
            .await?;
            let host = host.clone();
            let prepared = async_runtime::spawn_blocking(move || {
                host.check_generation(&session).map_err(|error| error.message)?;
                let edit = capture.stage(&host, output.output["changes"].take())?;
                host.check_generation(&session).map_err(|error| error.message)?;
                Ok::<_, String>((
                    Review {
                        edit,
                        generation: Some(session),
                    },
                    output.usage,
                ))
            })
            .await
            .map_err(|error| error.to_string())??;
            Ok::<_, String>(prepared)
        }
        .await;

        self.access(request.media, &token, false, |pending| {
            pending.generating = None;
            let (review, usage) = dispatch?;
            pending.revision = Uuid::new_v4();
            pending.edit = Some(review);
            Ok(GenerationReview {
                review: pending.revision,
                usage,
            })
        })?
    }
}

impl Capture {
    pub(super) fn provenance(&self, session: Option<&GenerationSession>) -> Value {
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
            let trace = session.map(GenerationSession::decision_trace).unwrap_or_default();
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
