//! The official shader library is published as one self-contained Git snapshot.
use crate::media::protocol::{LibraryShader, ShaderLibraryEntry, ShaderLibraryThumbnail};
use golden_video::shader::{FragmentFormat, inspect_uniforms};
use reqwest::Client;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{collections::HashSet, fmt::Write, sync::Arc};
use tauri::{State, async_runtime::Mutex};

const REPOSITORY: &str = "https://github.com/Golden-Geek/MapGyver2-Shader-Library";
const CATALOG_URL: &str = "https://raw.githubusercontent.com/Golden-Geek/MapGyver2-Shader-Library/main/catalog.json";
const THUMBNAIL_ROOT: &str = "https://raw.githubusercontent.com/Golden-Geek/MapGyver2-Shader-Library/main/thumbnails/";
const MAX_CATALOG_BYTES: usize = 1024 * 1024;
const MAX_THUMBNAIL_BYTES: usize = 64 * 1024;
const MAX_ENTRIES: usize = 256;

pub(super) struct Catalog {
    client: Client,
    entries: Vec<(ShaderLibraryEntry, Arc<str>)>,
}

#[derive(Deserialize)]
struct Snapshot {
    version: u32,
    license: String,
    shaders: Vec<Shader>,
}

#[derive(Deserialize)]
struct Shader {
    id: String,
    label: String,
    description: String,
    code: String,
    thumbnail: Option<String>,
}

#[tauri::command]
pub(super) async fn browse_mapgyver(
    catalog: State<'_, Mutex<Option<Catalog>>>,
    refresh: bool,
) -> Result<Vec<ShaderLibraryEntry>, String> {
    let mut catalog = catalog.lock().await;
    if catalog.is_none() || refresh {
        let client = match catalog.as_ref() {
            Some(catalog) => catalog.client.clone(),
            None => super::http_client()?,
        };
        let response = client
            .get(CATALOG_URL)
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|error| format!("Could not load the MapGyver catalog: {}", error.without_url()))?;
        let body = super::bounded_body(response, MAX_CATALOG_BYTES).await?;
        *catalog = Some(Catalog::parse(client, &body)?);
    }
    Ok(catalog
        .iter()
        .flat_map(|catalog| &catalog.entries)
        .map(|(entry, _)| entry.clone())
        .collect())
}

#[tauri::command]
pub(super) async fn load_mapgyver(
    catalog: State<'_, Mutex<Option<Catalog>>>,
    id: String,
) -> Result<LibraryShader, String> {
    let catalog = catalog.lock().await;
    let (entry, code) = catalog
        .as_ref()
        .and_then(|catalog| catalog.entries.iter().find(|(entry, _)| entry.id == id))
        .ok_or("This shader is no longer in the MapGyver catalog")?;
    Ok(LibraryShader {
        label: entry.label.clone(),
        format: FragmentFormat::Isf,
        code: code.clone(),
    })
}

#[tauri::command]
pub(super) async fn load_mapgyver_thumbnail(
    catalog: State<'_, Mutex<Option<Catalog>>>,
    id: String,
) -> Result<ShaderLibraryThumbnail, String> {
    let (client, path, digest) = {
        let catalog = catalog.lock().await;
        let catalog = catalog.as_ref().ok_or("Open the MapGyver catalog first")?;
        let (entry, _) = catalog
            .entries
            .iter()
            .find(|(entry, _)| entry.id == id)
            .ok_or("This shader is no longer in the MapGyver catalog")?;
        let digest = entry
            .thumbnail
            .clone()
            .ok_or("This shader has no published thumbnail")?;
        let (path, _) = entry.id.split_once(':').ok_or("Invalid shader catalog entry")?;
        (catalog.client.clone(), path.to_owned(), digest)
    };
    let response = client
        .get(format!("{THUMBNAIL_ROOT}{path}.webp?v={digest}"))
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|error| format!("Could not load the shader thumbnail: {}", error.without_url()))?;
    let body = super::bounded_body(response, MAX_THUMBNAIL_BYTES).await?;
    if !body.starts_with(b"RIFF")
        || body.get(8..12) != Some(b"WEBP")
        || format!("{:x}", Sha256::digest(&body)) != digest
    {
        return Err("The thumbnail does not match the published catalog".into());
    }
    Ok(ShaderLibraryThumbnail {
        image: Some(super::thumbnail_data("webp", &body)),
        ..Default::default()
    })
}

impl Catalog {
    fn parse(client: Client, body: &[u8]) -> Result<Self, String> {
        let snapshot: Snapshot = serde_json::from_slice(body).map_err(|_| "Invalid MapGyver catalog response")?;
        if snapshot.version != 1
            || snapshot.shaders.is_empty()
            || snapshot.shaders.len() > MAX_ENTRIES
            || snapshot.license.trim().is_empty()
            || snapshot.license.len() > 8 * 1024
        {
            return Err("Invalid MapGyver catalog metadata".into());
        }

        let mut ids = HashSet::new();
        let mut entries = Vec::with_capacity(snapshot.shaders.len());
        for Shader {
            id,
            label,
            description,
            mut code,
            thumbnail,
        } in snapshot.shaders
        {
            if id.is_empty()
                || id.len() > 80
                || !id.bytes().all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'-'))
                || !ids.insert(id.clone())
                || !valid_text(&label, 120)
                || !valid_text(&description, 360)
            {
                return Err("Invalid MapGyver shader listing".into());
            }
            inspect_uniforms(FragmentFormat::Isf, &code)
                .map_err(|error| format!("Invalid MapGyver shader '{label}': {error}"))?;
            let has_texture_input = super::super::textures::has_isf_image_input(&code);

            let revision = Sha256::digest(code.as_bytes());
            writeln!(
                code,
                "\n\n// Source: {REPOSITORY}/blob/main/shaders/{id}.fs\n// Source SHA-256: {revision:x}"
            )
            .unwrap();
            for line in snapshot.license.lines() {
                writeln!(code, "// {line}").unwrap();
            }
            super::super::validate_code(&code)?;
            let entry = ShaderLibraryEntry {
                id: format!("{id}:{revision:x}"),
                label,
                has_texture_input,
                description: Some(description),
                thumbnail: thumbnail
                    .filter(|hash| hash.len() == 64 && hash.bytes().all(|byte| byte.is_ascii_hexdigit()))
                    .map(|hash| hash.to_ascii_lowercase()),
            };
            entries.push((entry, Arc::from(code)));
        }
        Ok(Self { client, entries })
    }
}

fn valid_text(value: &str, max_bytes: usize) -> bool {
    !value.trim().is_empty() && value.len() <= max_bytes && !value.chars().any(char::is_control)
}
