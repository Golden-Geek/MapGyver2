//! Desktop Explorer previews are isolated from authored Media and its playback state.
#[cfg(any(feature = "video-files", native_d3d11))]
use std::path::{Path, PathBuf};
use tauri::{Runtime, ipc::Response, plugin::TauriPlugin};

#[cfg(native_d3d11)]
pub(super) mod shader;

pub(crate) fn plugin<R: Runtime>() -> TauriPlugin<R> {
    let plugin = tauri::plugin::Builder::new("mapgyver-file-preview");
    #[cfg(native_d3d11)]
    let plugin = plugin.setup(|app, _| {
        use tauri::Manager;
        app.manage(shader::State::default());
        Ok(())
    });
    plugin
        .invoke_handler(tauri::generate_handler![video_frame, shader_frame, stop_shader])
        .build()
}

#[cfg(any(feature = "video-files", native_d3d11))]
fn file(root: &str, path: &str) -> Result<PathBuf, String> {
    golden_core::host::resolve_explorer_file(Path::new(root), Path::new(path)).map_err(|error| error.to_string())
}

#[tauri::command(rename_all = "snake_case")]
async fn video_frame(root: String, path: String, fraction: f64) -> Result<Response, String> {
    #[cfg(feature = "video-files")]
    {
        static WORKER: std::sync::Mutex<()> = std::sync::Mutex::new(());
        tauri::async_runtime::spawn_blocking(move || {
            let _slot = WORKER.lock().map_err(|_| "Video preview worker failed")?;
            if !(0.0..=1.0).contains(&fraction) {
                return Err("Invalid video preview position".into());
            }
            let path = file(&root, &path)?;
            super::video::explorer::frame(&path, fraction).map(Response::new)
        })
        .await
        .map_err(|error| error.to_string())?
    }
    #[cfg(not(feature = "video-files"))]
    {
        let _ = (root, path, fraction);
        Err("Video file decoding is unavailable".into())
    }
}

#[cfg(native_d3d11)]
#[tauri::command(rename_all = "snake_case")]
async fn shader_frame(
    root: String,
    path: String,
    hover: uuid::Uuid,
    state: tauri::State<'_, shader::State>,
) -> Result<Response, String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || state.frame(&root, &path, hover).map(Response::new))
        .await
        .map_err(|error| error.to_string())?
}

#[cfg(not(native_d3d11))]
#[tauri::command(rename_all = "snake_case")]
async fn shader_frame(root: String, path: String, hover: uuid::Uuid) -> Result<Response, String> {
    let _ = (root, path, hover);
    Err("Shader file previews are unavailable on this renderer".into())
}

#[cfg(native_d3d11)]
#[tauri::command(rename_all = "snake_case")]
async fn stop_shader(hover: uuid::Uuid, state: tauri::State<'_, shader::State>) -> Result<(), String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || state.stop(hover))
        .await
        .map_err(|error| error.to_string())?
}

#[cfg(not(native_d3d11))]
#[tauri::command(rename_all = "snake_case")]
fn stop_shader(hover: uuid::Uuid) {
    let _ = hover;
}
