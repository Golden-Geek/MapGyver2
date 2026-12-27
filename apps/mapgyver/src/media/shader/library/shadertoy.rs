//! Searchable metadata from a pinned, public ShaderToy archive. Source is fetched on import.
use crate::media::protocol::{LibraryShader, ShaderLibraryEntry, ShaderLibraryPage, ShaderLibraryThumbnail};
use golden_video::shader::{FragmentFormat, MAX_SOURCE_BYTES, inspect_uniforms, shader_toy_glsl};
use reqwest::Client;
use serde::Deserialize;
use serde_json::Value;
use std::sync::Arc;
use tauri::{State, async_runtime::Mutex};

const REPOSITORY: &str = "https://github.com/GabeRundlett/shadertoy-api-shaders";
const RAW: &str = "https://raw.githubusercontent.com/GabeRundlett/shadertoy-api-shaders";
const INDEX: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../catalog/shadertoy-index.tsv"
));
const PAGE_SIZE: usize = 32;

pub(super) struct Service {
    client: Result<Client, String>,
    index: Mutex<Option<Arc<Index>>>,
    #[cfg(debug_assertions)]
    fixture: Option<u16>,
}

struct Index {
    revision: String,
    entries: Vec<Entry>,
}

struct Entry {
    listing: ShaderLibraryEntry,
    search: String,
}

#[derive(Deserialize)]
struct ArchiveFile {
    #[serde(rename = "Shader")]
    shader: Value,
}

#[derive(Deserialize)]
struct ShaderInfo {
    id: String,
    name: String,
    username: String,
}

impl Service {
    pub(super) fn new() -> Self {
        #[cfg(debug_assertions)]
        let fixture = std::env::args_os()
            .any(|arg| arg == "--automation-webview-debug-port")
            .then(|| {
                std::env::var("MAPGYVER_AUTOMATION_SHADERTOY_PORT")
                    .ok()?
                    .parse::<u16>()
                    .ok()
            })
            .flatten()
            .filter(|port| *port != 0);
        #[cfg(debug_assertions)]
        let client = if fixture.is_some() {
            super::http_client_builder()
                .no_proxy()
                .build()
                .map_err(|error| error.to_string())
        } else {
            super::http_client()
        };
        #[cfg(not(debug_assertions))]
        let client = super::http_client();
        Self {
            client,
            index: Mutex::new(None),
            #[cfg(debug_assertions)]
            fixture,
        }
    }

    fn client(&self) -> Result<&Client, String> {
        self.client.as_ref().map_err(Clone::clone)
    }

    async fn index(&self) -> Result<Arc<Index>, String> {
        let mut index = self.index.lock().await;
        if let Some(index) = &*index {
            return Ok(index.clone());
        }
        #[cfg(debug_assertions)]
        if let Some(port) = self.fixture {
            let response = self
                .client()?
                .get(format!("http://127.0.0.1:{port}/index.tsv"))
                .send()
                .await
                .and_then(reqwest::Response::error_for_status)
                .map_err(|error| error.without_url().to_string())?;
            let bytes = super::bounded_body(response, 1024 * 1024).await?;
            let fixture = std::str::from_utf8(&bytes).map_err(|_| "Invalid fixture index")?;
            return Ok(index.insert(Arc::new(Index::parse(fixture)?)).clone());
        }
        Ok(index.insert(Arc::new(Index::parse(INDEX)?)).clone())
    }

    fn source_url(&self, revision: &str, id: &str) -> String {
        #[cfg(debug_assertions)]
        if let Some(port) = self.fixture {
            return format!("http://127.0.0.1:{port}/shaders/{id}.json");
        }
        format!("{RAW}/{revision}/shaders/{id}.json")
    }

    fn thumbnail_url(&self, id: &str) -> String {
        #[cfg(debug_assertions)]
        if let Some(port) = self.fixture {
            return format!("http://127.0.0.1:{port}/media/shaders/{id}.jpg");
        }
        format!("https://www.shadertoy.com/media/shaders/{id}.jpg")
    }
}

impl Index {
    fn parse(data: &str) -> Result<Self, String> {
        let mut lines = data.lines();
        let revision = lines
            .next()
            .and_then(|line| line.strip_prefix("# "))
            .filter(|revision| revision.len() == 40 && revision.bytes().all(|byte| byte.is_ascii_hexdigit()))
            .ok_or("Invalid ShaderToy archive revision")?;
        let entries = lines
            .map(|line| {
                let mut fields = line.splitn(3, '\t');
                let id = fields
                    .next()
                    .filter(|id| valid_id(id))
                    .ok_or("Invalid ShaderToy archive ID")?;
                let has_texture_input = match fields.next() {
                    Some("0") => false,
                    Some("1") => true,
                    _ => return Err("Invalid ShaderToy archive input metadata"),
                };
                let label = fields
                    .next()
                    .filter(|label| valid_label(label))
                    .ok_or("Invalid ShaderToy archive label")?;
                Ok(Entry {
                    listing: ShaderLibraryEntry {
                        id: id.into(),
                        label: label.into(),
                        has_texture_input,
                        description: None,
                        thumbnail: Some(id.into()),
                    },
                    search: format!("{label} {id}").to_lowercase(),
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self {
            revision: revision.into(),
            entries,
        })
    }

    fn page(&self, query: &str, offset: usize) -> ShaderLibraryPage {
        let mut matches = self
            .entries
            .iter()
            .filter(|entry| entry.search.contains(query))
            .skip(offset);
        let entries = matches
            .by_ref()
            .take(PAGE_SIZE)
            .map(|entry| entry.listing.clone())
            .collect();
        ShaderLibraryPage {
            entries,
            next_offset: matches.next().map(|_| (offset + PAGE_SIZE) as u32),
        }
    }
}

#[tauri::command]
pub(super) async fn browse_shadertoy(
    service: State<'_, Service>,
    query: String,
    offset: u32,
) -> Result<ShaderLibraryPage, String> {
    if query.len() > 400 {
        return Err("Invalid ShaderToy search".into());
    }
    Ok(service
        .index()
        .await?
        .page(&query.trim().to_lowercase(), offset as usize))
}

#[tauri::command]
pub(super) async fn load_shadertoy(service: State<'_, Service>, id: String) -> Result<LibraryShader, String> {
    if !valid_id(&id) {
        return Err("Invalid ShaderToy shader ID".into());
    }
    let index = service.index().await?;
    let revision = &index.revision;
    let response = service
        .client()?
        .get(service.source_url(revision, &id))
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|error| format!("Could not load the ShaderToy archive source: {}", error.without_url()))?;
    let body = super::bounded_body(response, MAX_SOURCE_BYTES).await?;
    let ArchiveFile { shader } = serde_json::from_slice(&body).map_err(|_| "Invalid ShaderToy archive source")?;
    let info = ShaderInfo::deserialize(&shader["info"]).map_err(|_| "ShaderToy returned invalid metadata")?;
    let label = info.name.split_whitespace().collect::<Vec<_>>().join(" ");
    if info.id != id || !valid_label(&label) || !valid_label(&info.username) {
        return Err("ShaderToy returned invalid metadata".into());
    }
    let source = std::str::from_utf8(&body).map_err(|_| "Invalid ShaderToy archive source")?;
    let mut code = shader_toy_glsl(source).map_err(|error| error.to_string())?;
    use std::fmt::Write as _;
    writeln!(
        code,
        "\n// Source: https://www.shadertoy.com/view/{id} by {}\n\
         // Archive: {REPOSITORY}/blob/{revision}/shaders/{id}.json\n\
         // Terms: https://www.shadertoy.com/terms",
        info.username,
    )
    .unwrap();
    super::super::validate_code(&code)?;
    inspect_uniforms(FragmentFormat::ShaderToy, &code)
        .map_err(|error| format!("ShaderToy source cannot be imported: {error}"))?;
    Ok(LibraryShader {
        label,
        format: FragmentFormat::ShaderToy,
        code: Arc::from(code),
    })
}

#[tauri::command]
pub(super) async fn load_shadertoy_thumbnail(
    service: State<'_, Service>,
    id: String,
) -> Result<ShaderLibraryThumbnail, String> {
    if !valid_id(&id) {
        return Err("Invalid ShaderToy shader ID".into());
    }
    super::published_jpeg(service.client()?, service.thumbnail_url(&id)).await
}

fn valid_id(id: &str) -> bool {
    id.len() == 6 && id.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

fn valid_label(label: &str) -> bool {
    !label.trim().is_empty() && label.len() <= 240 && !label.chars().any(char::is_control)
}
