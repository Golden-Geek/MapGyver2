//! Public FragCoord gallery. Validate each candidate's source before presenting it.
use crate::media::protocol::{LibraryShader, ShaderLibraryEntry, ShaderLibraryPage};
use golden_video::shader::{FragmentFormat, inspect_texture_inputs, inspect_uniforms};
use serde::Deserialize;
use serde_json::json;
use std::{collections::VecDeque, fmt::Write as _, sync::Arc};
use tauri::{
    State,
    async_runtime::{Mutex, spawn, spawn_blocking},
};

mod transport;
const PAGE_SIZE: u32 = 25;
const MAX_OFFSET: u32 = 1000;
const CHECK_CONCURRENCY: usize = 6;

#[derive(Default)]
pub(super) struct Service {
    connection: Mutex<Option<transport::Client>>,
    browse: Mutex<()>,
    verified: Mutex<VecDeque<(String, LibraryShader)>>,
}

#[derive(Deserialize)]
struct SearchResult {
    total: u32,
    shaders: Vec<Summary>,
}

#[derive(Deserialize)]
struct Summary {
    slug: String,
    title: String,
}

#[derive(Deserialize)]
struct Shader {
    slug: String,
    title: String,
    author: String,
    source_available: bool,
    license: Option<License>,
    license_note: Option<String>,
    #[serde(default)]
    passes: Vec<Pass>,
}

#[derive(Deserialize)]
struct License {
    id: String,
    spdx: Option<String>,
    url: Option<String>,
}

#[derive(Deserialize)]
struct Pass {
    #[serde(rename = "type")]
    kind: String,
    language: String,
    code: String,
}

impl Service {
    async fn fetch(&self, id: &str) -> Result<Shader, String> {
        transport::call(
            &self.connection,
            "get_shader",
            json!({ "slug": id, "include_source": true }),
        )
        .await
    }

    async fn check(&self, row: Summary) -> Result<Option<ShaderLibraryEntry>, String> {
        let shader = self.fetch(&row.slug).await?;
        let id = row.slug;
        let checked = spawn_blocking({
            let id = id.clone();
            move || {
                let imported = shader.into_library_shader(&id).ok()?;
                let has_texture_input = inspect_texture_inputs(imported.format, &imported.code)
                    .ok()?
                    .iter()
                    .any(Option::is_some);
                Some((imported, has_texture_input))
            }
        })
        .await
        .map_err(|error| error.to_string())?;
        let Some((shader, has_texture_input)) = checked else {
            return Ok(None);
        };
        let label = shader.label.clone();
        let mut verified = self.verified.lock().await;
        verified.retain(|(cached, _)| cached != &id);
        if verified.len() >= 64 {
            verified.pop_front();
        }
        verified.push_back((id.clone(), shader));
        Ok(Some(ShaderLibraryEntry {
            id,
            label,
            has_texture_input,
            description: None,
            thumbnail: None,
        }))
    }
}

#[tauri::command]
pub(super) async fn browse_fragcoord(
    service: State<'_, Arc<Service>>,
    query: String,
    offset: u32,
) -> Result<ShaderLibraryPage, String> {
    let query = query.trim();
    if query.len() > 400 || offset > MAX_OFFSET {
        return Err("Invalid FragCoord search".into());
    }
    let _browse = service.browse.lock().await;
    let found: SearchResult = transport::call(
        &service.connection,
        "search_shaders",
        json!({ "query": query, "offset": offset, "limit": PAGE_SIZE }),
    )
    .await?;
    let next = offset + PAGE_SIZE;
    let has_next = !found.shaders.is_empty() && next < found.total && next <= MAX_OFFSET;
    let mut candidates = found
        .shaders
        .into_iter()
        .take(PAGE_SIZE as usize)
        .filter(|row| valid_slug(&row.slug) && valid_label(&row.title));
    let mut entries = Vec::new();
    let mut first_error = None;
    let mut received = false;
    loop {
        let batch = candidates
            .by_ref()
            .take(CHECK_CONCURRENCY)
            .map(|row| {
                let service = Arc::clone(&service);
                spawn(async move { service.check(row).await })
            })
            .collect::<Vec<_>>();
        if batch.is_empty() {
            break;
        }
        for check in batch {
            match check.await.map_err(|error| error.to_string()).and_then(|result| result) {
                Ok(entry) => {
                    received = true;
                    entries.extend(entry);
                }
                Err(error) => {
                    first_error.get_or_insert(error);
                }
            }
        }
    }
    if !received && let Some(error) = first_error {
        return Err(error);
    }
    Ok(ShaderLibraryPage {
        entries,
        next_offset: has_next.then_some(next),
    })
}

#[tauri::command]
pub(super) async fn load_fragcoord(service: State<'_, Arc<Service>>, id: String) -> Result<LibraryShader, String> {
    if !valid_slug(&id) {
        return Err("Invalid FragCoord shader".into());
    }
    if let Some((_, shader)) = service.verified.lock().await.iter().find(|(cached, _)| cached == &id) {
        return Ok(shader.clone());
    }
    let shader = service.fetch(&id).await?;
    spawn_blocking(move || shader.into_library_shader(&id))
        .await
        .map_err(|error| error.to_string())?
}

impl Shader {
    fn into_library_shader(self, requested: &str) -> Result<LibraryShader, String> {
        if self.slug != requested || !valid_label(&self.title) || !valid_label(&self.author) {
            return Err("Invalid shader metadata from FragCoord".into());
        }
        if !self.source_available {
            return Err("This FragCoord shader does not publish its source".into());
        }
        let license = self.license.filter(|license| license.id != "none");
        let (license_id, license_url) = license
            .as_ref()
            .and_then(|license| Some((license.spdx.as_deref()?, license.url.as_deref()?)))
            .filter(|(id, url)| valid_label(id) && valid_label(url) && url.starts_with("https://"))
            .ok_or("This FragCoord shader has no reuse license")?;

        let (mut common, mut main) = (None, None);
        for pass in self.passes {
            if pass.language != "glsl" {
                return Err("MapGyver can import GLSL sources from FragCoord".into());
            }
            let destination = match pass.kind.as_str() {
                "common" => &mut common,
                "main" => &mut main,
                _ => return Err("FragCoord auxiliary passes are not supported for import yet".into()),
            };
            if destination.replace(pass.code).is_some() {
                return Err("Unexpected duplicate FragCoord pass".into());
            }
        }
        let main = main
            .filter(|code| !code.trim().is_empty())
            .ok_or("The FragCoord shader has no main source")?;
        let common = common.unwrap_or_default();
        let mut code = format!("{common}\n{main}\n\n");
        writeln!(
            code,
            "// Source: https://fragcoord.xyz/s/{} by {}",
            self.slug, self.author
        )
        .unwrap();
        writeln!(code, "// License: {license_id} ({license_url})").unwrap();
        if let Some(note) = self.license_note {
            for line in note.lines() {
                writeln!(code, "// {line}").unwrap();
            }
        }
        super::super::validate_code(&code)?;
        inspect_uniforms(FragmentFormat::FragCoord, &code).map_err(|error| error.to_string())?;
        #[cfg(all(windows, feature = "native-video"))]
        golden_video::shader::FragmentEffect::compile(FragmentFormat::FragCoord, &code)
            .map_err(|error| format!("This FragCoord shader cannot compile: {error}"))?;
        Ok(LibraryShader {
            label: self.title,
            format: FragmentFormat::FragCoord,
            code: Arc::from(code),
        })
    }
}

fn valid_label(value: &str) -> bool {
    !value.trim().is_empty() && value.len() <= 240 && !value.chars().any(char::is_control)
}

fn valid_slug(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}
