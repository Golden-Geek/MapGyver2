//! Desktop-only staging for read-only package samplers. A command has one
//! target, one reviewed snapshot and a bounded set of frame numbers.
use super::{AppEngine, AppNode, Fields, MediaId, Node, Value, authoring, children, generation, json, target, values};
use crate::{
    media::{
        extensions::{Output, active_source},
        protocol::{ChannelId, ChannelReference},
        rendering, resolution,
    },
    preview::browser::drafts,
};
use golden_core::application::ProductionRuntime;
use golden_video::Extent2D;
use serde::Deserialize;
use std::sync::{
    Arc, Mutex, OnceLock,
    atomic::{AtomicBool, Ordering},
};
use tauri::{Manager, Runtime, plugin::TauriPlugin};
use uuid::Uuid;

type Host = ProductionRuntime<AppNode>;
struct Stage {
    runtime: Arc<OnceLock<Host>>,
    job: Mutex<Option<(Uuid, Arc<AtomicBool>)>>,
}
pub(crate) fn plugin<R: Runtime>(runtime: Arc<OnceLock<Host>>) -> TauriPlugin<R> {
    tauri::plugin::Builder::new("mapgyver-media-preview")
        .setup(move |app, _| {
            app.manage(Arc::new(Stage {
                runtime,
                job: Mutex::new(None),
            }));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![stage_frames, cancel_stage])
        .build()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    id: Uuid,
    media: MediaId,
    guard: Value,
    proposal: Value,
    frames: Vec<u64>,
}

#[tauri::command]
fn cancel_stage(state: tauri::State<'_, Arc<Stage>>, id: Uuid) {
    if let Some((current, cancel)) = state.job.lock().unwrap().as_ref()
        && *current == id
    {
        cancel.store(true, Ordering::Release);
    }
}

#[tauri::command]
async fn stage_frames(state: tauri::State<'_, Arc<Stage>>, request: Request) -> Result<Vec<String>, String> {
    let state = state.inner().clone();
    let runtime = state.runtime.get().ok_or("Preview runtime unavailable")?.clone();
    let cancelled = Arc::new(AtomicBool::new(false));
    {
        let mut job = state.job.lock().unwrap();
        if job.is_some() {
            return Err("Another preview is rendering".into());
        }
        *job = Some((request.id, cancelled.clone()));
    }
    let reply = tauri::async_runtime::spawn_blocking(move || stage(&runtime, request, &cancelled)).await;
    *state.job.lock().unwrap() = None;
    reply.map_err(|e| e.to_string())?
}

fn guard(engine: &AppEngine, media: MediaId, expected: &Value) -> Result<(), String> {
    if engine.has_active_edit_session() || target(engine, media)?.guard != *expected {
        return Err("The media changed during preview. Open generation again.".into());
    }
    Ok(())
}

fn stage(runtime: &Host, request: Request, cancelled: &AtomicBool) -> Result<Vec<String>, String> {
    let Request {
        media,
        guard: expected,
        proposal,
        frames,
        ..
    } = request;
    if !(1..=drafts::MAX_FRAMES).contains(&frames.len()) || frames.windows(2).any(|p| p[0] >= p[1]) {
        return Err("Expected one to eight distinct frames in order".into());
    }
    let original = expected.clone();
    let (lease, key, input, extent) = runtime
        .capture_app(move |engine| -> Result<_, String> {
            guard(engine, media, &original)?;
            let t = target(engine, media)?;
            let binding = t.generation.ok_or("Missing generation binding")?;
            let lease = engine.authored_extension_lease(t.root).map_err(|e| e.to_string())?;
            let snapshot = generation(engine, &json!({"media":media}), false)?;
            let (id, _) = authoring::media(engine, media)?;
            let Some(AppNode::Media(node)) = engine.nodes.get(id) else {
                return Err("Expected media".into());
            };
            let (_, source, _) = active_source(engine, node).ok_or("Missing package source")?;
            if !matches!(source.output, Output::Triangles) {
                return Err("This source has no geometric preview".into());
            }
            let channel = children(engine, node.channels_node().ok_or("Missing channels")?)
                .next()
                .ok_or("Missing output")?;
            let reference = ChannelReference {
                media,
                channel: ChannelId(channel.node_data().meta.uuid),
            };
            let size = resolution::channel_extent(engine, reference)?;
            let scale = (512.0 / f64::from(size.width().max(size.height()))).min(1.0);
            let edge = |n: u32| (f64::from(n) * scale).round().max(1.0) as u32;
            let extent = Extent2D::new(edge(size.width()), edge(size.height())).map_err(|e| e.to_string())?;
            Ok((lease, binding.service, snapshot["input"].clone(), extent))
        })
        .map_err(|e| e.to_string())??;
    let check = || {
        if cancelled.load(Ordering::Acquire) {
            return Err("Preview cancelled".into());
        }
        lease.check().map_err(|e| e.to_string())
    };
    let method = runtime
        .resolve_published_service_method(&lease, &key, &"sample-generation".parse().unwrap())
        .map_err(|e| e.to_string())?
        .ok_or("Missing sample-generation method")?;
    let mut prepared = Vec::with_capacity(frames.len());
    for frame in frames {
        check()?;
        let payload = serde_json::to_vec(&json!({"request":input,"proposal":proposal,"frame":frame}))
            .map_err(|e| e.to_string())?;
        let reply = runtime
            .invoke_published_service_method(&method, &payload)
            .map_err(|e| e.to_string())?;
        let fields = Fields::deserialize(&reply["settings"]).map_err(|e| e.to_string())?;
        let expected = expected.clone();
        let source = runtime
            .capture_app(move |engine| -> Result<_, String> {
                guard(engine, media, &expected)?;
                let (id, _) = authoring::media(engine, media)?;
                let Some(AppNode::Media(node)) = engine.nodes.get(id) else {
                    return Err("Expected media".into());
                };
                let (root, source, renderer) = active_source(engine, node).ok_or("Missing package source")?;
                let edits = engine.prepare_authored_patch(root, values(fields))?;
                source
                    .geometry
                    .ok_or("Missing geometry")?
                    .stage(engine, root, renderer, &edits)
            })
            .map_err(|e| e.to_string())??;
        prepared.push(source.prepare(runtime)?);
    }
    let images = drafts::render(
        runtime,
        |limits| rendering::stage_plan(media, &prepared, extent, limits),
        extent,
        check,
    )?;
    check()?;
    runtime
        .capture_app(move |engine| guard(engine, media, &expected))
        .map_err(|e| e.to_string())??;
    Ok(images)
}
