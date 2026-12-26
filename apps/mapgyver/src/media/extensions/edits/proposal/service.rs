use super::*;
use golden_core::extensions::ExtensionLease;
use serde::Deserialize;
use std::{future::poll_fn, pin::pin, task::Poll};
use tauri::async_runtime;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::media::extensions) struct ReviewedToolPreview {
    media: MediaId,
    session: Uuid,
    input: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::media::extensions) struct ReviewedToolMenu {
    media: MediaId,
    session: Uuid,
}

impl Sessions {
    pub(in crate::media::extensions) async fn reviewed_tool_menu(
        &self,
        host: &Host,
        request: ReviewedToolMenu,
    ) -> Result<Value, String> {
        let token = json!(request.session);
        let capture = self.access(request.media, &token, false, |pending| pending.capture.clone())?;
        capture.current(host)?;
        let binding = capture
            .reviewed_service
            .as_ref()
            .ok_or("Missing reviewed tool service")?;
        let menu = binding.menu.as_ref().ok_or("Missing reviewed tool menu")?;
        let lease = capture.service_lease(host)?;
        let method = host
            .resolve_published_service_method(&lease, &binding.key, menu)
            .map_err(|error| error.message)?
            .ok_or("The tool menu is unavailable")?;
        let input = serde_json::to_vec(&capture.service_snapshot()?).map_err(|error| error.to_string())?;
        let worker = host.clone();
        let output = async_runtime::spawn_blocking(move || worker.invoke_published_service_method(&method, &input))
            .await
            .map_err(|error| error.to_string())?
            .map_err(|error| error.message)?;
        capture.current(host)?;
        self.access(request.media, &token, false, |_| output)
    }

    pub(in crate::media::extensions) async fn preview_reviewed_tool(
        &self,
        host: &Host,
        request: ReviewedToolPreview,
    ) -> Result<Value, String> {
        let revision = Uuid::new_v4();
        let (cancel, mut cancelled) = async_runtime::channel(1);
        let capture = self.access(request.media, &json!(request.session), false, |pending| {
            if pending.capture.reviewed_service.is_none() || pending.generating.is_some() {
                return Err("The reviewed tool is unavailable");
            }
            pending.generating = Some(cancel);
            pending.revision = revision;
            pending.edit = None;
            pending.inspected = false;
            Ok(pending.capture.clone())
        })??;
        let mut dispatch = pin!(capture.review_service(host, request.input));
        let mut cancelled = pin!(cancelled.recv());
        let result = poll_fn(|cx| {
            if cancelled.as_mut().poll(cx).is_ready() {
                Poll::Ready(Err("The reviewed tool was cancelled".into()))
            } else {
                dispatch.as_mut().poll(cx)
            }
        })
        .await;
        self.access(request.media, &json!(revision), true, |pending| {
            pending.generating = None;
            pending.edit = Some(result?);
            Ok(json!({"review":revision}))
        })?
    }
}

impl Capture {
    fn service_lease(&self, host: &Host) -> Result<ExtensionLease, String> {
        host.extension_registry()
            .lease(&self.publisher.selection.package)
            .filter(|lease| lease.identity() == &self.publisher)
            .ok_or_else(|| "The tool package changed. Review it again.".into())
    }

    fn service_snapshot(&self) -> Result<Value, String> {
        let view = self.view.as_ref().ok_or("Missing tool view")?;
        let tool = self
            .policy
            .tools
            .iter()
            .find(|tool| &tool.view == view.id.local() && self.tool.as_ref() == Some(&tool.id))
            .ok_or("Missing reviewed tool")?;
        let mut snapshot = snapshot::tool_input(
            &self.before,
            self.track_collection.as_ref().zip(tool.track_inputs.as_deref()),
        );
        if snapshot["reviewView"].is_null() {
            snapshot.as_object_mut().expect("tool snapshot").remove("reviewView");
        }
        Ok(snapshot)
    }

    async fn review_service(self: &Arc<Self>, host: &Host, input: Value) -> Result<Review, String> {
        self.current(host)?;
        let binding = self.reviewed_service.as_ref().ok_or("Missing reviewed tool service")?;
        let lease = self.service_lease(host)?;
        let snapshot = self.service_snapshot()?;
        let input =
            serde_json::to_vec(&json!({"snapshot":snapshot,"input":input})).map_err(|error| error.to_string())?;
        let mut session = host
            .preflight_reviewed_service(&lease, &binding.key, binding.methods(), &input)
            .await
            .map_err(|error| error.message)?;
        self.current(host)?;
        let output = host
            .run_reviewed_service(&mut session)
            .await
            .map_err(|error| error.message)?;
        let capture = self.clone();
        let action_host = host.clone();
        let edit = async_runtime::spawn_blocking(move || capture.stage(&action_host, output))
            .await
            .map_err(|error| error.to_string())??;
        let mut advisories = Vec::new();
        let inspection_input = if let AuthoredEditReview::Prepared(prepared) = &edit
            && let Some(StagedInspection::Tool(observations)) = &prepared.review().inspection
        {
            let request: Value = serde_json::from_slice(session.request()).map_err(|error| error.to_string())?;
            Some(
                serde_json::to_vec(&json!({"request":request,"observations":observations}))
                    .map_err(|error| error.to_string())?,
            )
        } else {
            None
        };
        if let Some(input) = inspection_input {
            let output = host
                .inspect_reviewed_service(&mut session, &input)
                .await
                .map_err(|error| error.message)?;
            let AuthoredEditReview::Prepared(prepared) = &edit else {
                return Err("Missing prepared tool draft for inspection".into());
            };
            let meta = diff::Metadata::read(&output)?;
            advisories = diff::compare(
                &self.before,
                &prepared.review().data["after"],
                &BTreeSet::new(),
                self.track_collection.as_ref(),
                self.graph.as_ref().and_then(|graph| graph.animation.as_ref()),
                &meta,
                &self.publisher.selection.package.to_string(),
            )?
            .into_diagnostics();
        }
        host.check_reviewed_service(&session).map_err(|error| error.message)?;
        Ok(Review {
            edit,
            route_session: Some(session),
            advisories,
        })
    }
}
