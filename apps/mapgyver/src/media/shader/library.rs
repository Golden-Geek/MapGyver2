//! Desktop catalog hosts resolve selections to self-contained source for the Media edit.
use base64::{Engine as _, engine::general_purpose::STANDARD};
use reqwest::{Client, Response};
use std::{sync::Arc, time::Duration};
use tauri::{Manager, Runtime, async_runtime::Mutex, plugin::TauriPlugin};

mod fragcoord;
mod isf;
mod isf_video;
mod mapgyver;
mod shadertoy;

pub(crate) fn plugin<R: Runtime>() -> TauriPlugin<R> {
    tauri::plugin::Builder::new("mapgyver-shader-library")
        .setup(|app, _| {
            app.manage(Mutex::new(None::<mapgyver::Catalog>));
            app.manage(Mutex::new(None::<isf::Catalog>));
            app.manage(Arc::new(fragcoord::Service::default()));
            app.manage(shadertoy::Service::new());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            mapgyver::browse_mapgyver,
            mapgyver::load_mapgyver,
            mapgyver::load_mapgyver_thumbnail,
            isf::browse_isf,
            isf::load_isf,
            isf::load_isf_thumbnail,
            isf_video::browse_isf_video,
            isf_video::load_isf_video,
            isf_video::load_isf_video_thumbnail,
            fragcoord::browse_fragcoord,
            fragcoord::load_fragcoord,
            shadertoy::browse_shadertoy,
            shadertoy::load_shadertoy,
            shadertoy::load_shadertoy_thumbnail
        ])
        .build()
}

fn thumbnail_data(format: &str, bytes: &[u8]) -> String {
    format!("data:image/{format};base64,{}", STANDARD.encode(bytes))
}

async fn published_jpeg(
    client: &Client,
    url: String,
) -> Result<crate::media::protocol::ShaderLibraryThumbnail, String> {
    let response = client
        .get(url)
        .send()
        .await
        .map_err(|error| format!("Could not load the shader thumbnail: {}", error.without_url()))?;
    if !response.status().is_success() {
        return Ok(Default::default());
    }
    let bytes = bounded_body(response, 512 * 1024).await?;
    Ok(crate::media::protocol::ShaderLibraryThumbnail {
        image: bytes
            .starts_with(&[0xff, 0xd8, 0xff])
            .then(|| thumbnail_data("jpeg", &bytes)),
        ..Default::default()
    })
}

fn http_client() -> Result<Client, String> {
    http_client_builder()
        .https_only(true)
        .build()
        .map_err(|error| format!("Could not initialize the Shader Library: {error}"))
}

fn http_client_builder() -> reqwest::ClientBuilder {
    Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("MapGyver Shader Library")
        .timeout(Duration::from_secs(12))
}

async fn bounded_body(mut response: Response, maximum: usize) -> Result<Vec<u8>, String> {
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| format!("Could not read the library: {}", error.without_url()))?
    {
        if chunk.len() > maximum - body.len() {
            return Err("The library response is too large".into());
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}
