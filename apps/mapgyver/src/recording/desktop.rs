use super::{LogLevel, NAMESPACE, log_message, selected};
use crate::app::AppNode;
use golden_core::{application::ProductionRuntime, node::NodeUuid};
use std::sync::{Arc, OnceLock};
use tauri::{Manager, Runtime, State, plugin::TauriPlugin};

type RecorderRuntime = Arc<OnceLock<ProductionRuntime<AppNode>>>;

pub(crate) fn plugin<R: Runtime>(runtime: RecorderRuntime) -> TauriPlugin<R> {
    tauri::plugin::Builder::new("mapgyver-recorder")
        .setup(move |app, _| {
            app.manage(runtime);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![open_recording])
        .build()
}

#[tauri::command]
async fn open_recording(runtime: State<'_, RecorderRuntime>, recorder: NodeUuid, reveal: bool) -> Result<(), String> {
    let runtime = runtime.get().ok_or("The Recorder is unavailable")?.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let result = open_last_video(&runtime, recorder, reveal);
        if let Err(message) = &result {
            log_message(LogLevel::Error, NAMESPACE.into(), None, message.clone());
        }
        result
    })
    .await
    .map_err(|error| error.to_string())?
}

fn open_last_video(runtime: &ProductionRuntime<AppNode>, recorder: NodeUuid, reveal: bool) -> Result<(), String> {
    let generation = runtime.current_project_generation();
    let video = runtime
        .capture_app(move |engine| {
            let node = selected(engine, recorder)?;
            let state = node.controller.0.lock().unwrap();
            state
                .last_video
                .clone()
                .ok_or_else(|| "No video has been saved in this project session".to_owned())
        })
        .map_err(|error| error.to_string())??;
    if runtime.current_project_generation() != generation {
        return Err("The project changed before the recording could be opened".into());
    }
    if !video.is_file() {
        return Err(format!(
            "The last recorded video could not be found at {}",
            video.display()
        ));
    }
    if reveal {
        tauri_plugin_opener::reveal_item_in_dir(&video)
            .map_err(|error| format!("Could not show {} in its folder: {error}", video.display()))
    } else {
        tauri_plugin_opener::open_path(&video, None::<&str>)
            .map_err(|error| format!("Could not open {}: {error}", video.display()))
    }
}
