//! Public ISF.video definitions and their published Cloudinary previews.
use crate::media::protocol::{LibraryShader, ShaderLibraryEntry, ShaderLibraryPage, ShaderLibraryThumbnail};
use golden_video::shader::{FragmentFormat, embed_isf_vertex, inspect_uniforms};
use reqwest::{Client, Url};
use serde::Deserialize;
use std::{
    fmt::Write as _,
    sync::{Arc, OnceLock},
};

const API: &str = "https://editor.isf.video/api/";
const THUMBNAILS: &str = "https://res.cloudinary.com/hrlz5rsqo/image/upload/c_fill,h_180,w_320/";
const PAGE_SIZE: u32 = 18;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SearchResult {
    shaders: Vec<Shader>,
    number_of_results: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Shader {
    #[serde(rename = "_id")]
    mongo_id: Option<String>,
    id: Option<String>,
    title: String,
    username: Option<String>,
    description: Option<String>,
    thumbnail_cloudinary_id: Option<String>,
    raw_fragment_source: Option<String>,
    raw_vertex_source: Option<String>,
    #[serde(default)]
    private: bool,
}

impl Shader {
    fn id(&self) -> Option<&str> {
        self.mongo_id
            .as_deref()
            .or(self.id.as_deref())
            .filter(|id| valid_id(id))
    }

    fn listing(self) -> Option<ShaderLibraryEntry> {
        let id = self.id()?.to_owned();
        if self.private || !valid_title(&self.title) {
            return None;
        }
        Some(ShaderLibraryEntry {
            id,
            label: self.title,
            description: self
                .description
                .filter(|text| !text.trim().is_empty() && text.len() <= 360),
            thumbnail: self.thumbnail_cloudinary_id.filter(|key| valid_thumbnail(key)),
            has_texture_input: self
                .raw_fragment_source
                .as_deref()
                .map(shader_text)
                .is_some_and(super::super::textures::has_isf_image_input),
        })
    }
}

#[tauri::command]
pub(super) async fn browse_isf_video(query: String, offset: u32) -> Result<ShaderLibraryPage, String> {
    if query.len() > 400 || offset > 50_000 {
        return Err("Invalid ISF.video search".into());
    }
    let mut url = Url::parse(&format!("{API}search")).expect("fixed ISF.video endpoint");
    url.query_pairs_mut()
        .append_pair("sort", "Popularity ↓")
        .append_pair("from", &offset.to_string());
    let query = query.trim();
    if !query.is_empty() {
        url.query_pairs_mut().append_pair("q", query);
    }
    let page: SearchResult = fetch(url, 4 * 1024 * 1024).await?;
    let next = offset + page.shaders.len().min(PAGE_SIZE as usize) as u32;
    Ok(ShaderLibraryPage {
        entries: page
            .shaders
            .into_iter()
            .take(PAGE_SIZE as usize)
            .filter_map(Shader::listing)
            .collect(),
        next_offset: (next > offset && next < page.number_of_results).then_some(next),
    })
}

#[tauri::command]
pub(super) async fn load_isf_video(id: String) -> Result<LibraryShader, String> {
    if !valid_id(&id) {
        return Err("Invalid ISF.video shader ID".into());
    }
    let url = Url::parse(&format!("{API}shaders/{id}")).expect("validated ISF.video ID");
    let shader: Shader = fetch(url, 512 * 1024).await?;
    if shader.id() != Some(id.as_str()) || shader.private || !valid_title(&shader.title) {
        return Err("Invalid public ISF.video shader".into());
    }
    let fragment = shader
        .raw_fragment_source
        .as_deref()
        .ok_or("ISF.video did not publish fragment source")?;
    let mut code = shader_text(fragment).to_owned();
    inspect_uniforms(FragmentFormat::Isf, &code).map_err(|error| error.to_string())?;
    writeln!(code, "\n\n// Source: https://editor.isf.video/shaders/{id}").unwrap();
    if let Some(author) = shader.username.filter(|author| valid_title(author)) {
        writeln!(code, "// Author: {author}").unwrap();
    }
    if let Some(vertex) = shader.raw_vertex_source.as_deref() {
        code = embed_isf_vertex(&code, shader_text(vertex)).map_err(|error| error.to_string())?;
    }
    super::super::validate_code(&code)?;
    Ok(LibraryShader {
        label: shader.title,
        format: FragmentFormat::Isf,
        code: Arc::from(code),
    })
}

fn shader_text(source: &str) -> &str {
    let trimmed = source.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    if let Some((opening, body)) = trimmed.split_once('\n')
        && matches!(opening.trim_end(), "```" | "```glsl" | "```isf")
    {
        return body.trim_end().strip_suffix("\n```").unwrap_or(body);
    }
    source
}

#[tauri::command]
pub(super) async fn load_isf_video_thumbnail(thumbnail: String) -> Result<ShaderLibraryThumbnail, String> {
    if !valid_thumbnail(&thumbnail) {
        return Err("Invalid ISF.video thumbnail ID".into());
    }
    super::published_jpeg(client()?, format!("{THUMBNAILS}{thumbnail}.jpg")).await
}

fn client() -> Result<&'static Client, String> {
    static CLIENT: OnceLock<Result<Client, String>> = OnceLock::new();
    CLIENT.get_or_init(super::http_client).as_ref().map_err(Clone::clone)
}

async fn fetch<T: serde::de::DeserializeOwned>(url: Url, limit: usize) -> Result<T, String> {
    let response = client()?
        .get(url)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|error| format!("Could not load ISF.video: {}", error.without_url()))?;
    let body = super::bounded_body(response, limit).await?;
    serde_json::from_slice(&body).map_err(|_| "Invalid ISF.video response".into())
}

fn valid_id(id: &str) -> bool {
    id.len() == 24 && id.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn valid_title(title: &str) -> bool {
    !title.trim().is_empty() && title.len() <= 240 && !title.chars().any(char::is_control)
}

fn valid_thumbnail(key: &str) -> bool {
    key.len() <= 160
        && key.split('/').all(|segment| {
            !segment.is_empty()
                && segment
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        })
}
