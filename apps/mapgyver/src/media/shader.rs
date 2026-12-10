pub(crate) mod library;
#[cfg(all(windows, feature = "native-video"))]
pub(crate) mod service;
#[cfg(all(windows, feature = "native-video"))]
pub(super) mod source;
pub(super) mod uniforms;

use golden_video::shader::FragmentFormat;

pub(super) const FILE_FORMATS: &[(&str, FragmentFormat)] = &[
    (".glsl", FragmentFormat::Glsl),
    (".frag", FragmentFormat::Glsl),
    (".fs", FragmentFormat::Isf),
    (".isf", FragmentFormat::Isf),
    (".shadertoy.json", FragmentFormat::ShaderToy),
];

pub(super) fn file_format(name: &str) -> Option<(&str, FragmentFormat)> {
    let lower = name.to_ascii_lowercase();
    FILE_FORMATS.iter().find_map(|&(suffix, format)| {
        let stem = lower.strip_suffix(suffix)?;
        Some((&name[..stem.len()], format))
    })
}

/// Detect from source first; retain the FragCoord provider hint for otherwise
/// ambiguous GLSL from existing projects and library imports.
pub(super) fn detect(code: &str, file_hint: Option<FragmentFormat>, legacy: FragmentFormat) -> FragmentFormat {
    use serde_json::Value;

    let code = code.trim_start_matches('\u{feff}').trim_start();
    if code.starts_with(['{', '[']) {
        return FragmentFormat::ShaderToy;
    }
    if code
        .strip_prefix("/*")
        .and_then(|body| body.split_once("*/"))
        .and_then(|(header, _)| serde_json::from_str::<Value>(header).ok())
        .is_some_and(|metadata| {
            metadata.as_object().is_some_and(|object| {
                object.is_empty()
                    || [
                        "ISFVSN",
                        "INPUTS",
                        "PASSES",
                        "CATEGORIES",
                        "IMPORTED",
                        "DESCRIPTION",
                        "CREDIT",
                    ]
                    .iter()
                    .any(|key| object.contains_key(*key))
            })
        })
    {
        return FragmentFormat::Isf;
    }

    let mut source = String::with_capacity(code.len());
    let mut rest = code;
    while let Some(index) = rest.find('/') {
        source.push_str(&rest[..index]);
        rest = &rest[index..];
        if let Some(comment) = rest.strip_prefix("//") {
            rest = comment.split_once('\n').map_or("", |(_, tail)| tail);
        } else if let Some(comment) = rest.strip_prefix("/*") {
            rest = comment.split_once("*/").map_or("", |(_, tail)| tail);
        } else {
            source.push('/');
            rest = &rest[1..];
        }
        source.push(' ');
    }
    source.push_str(rest);
    let words = || source.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'));
    let fragcoord = words().any(|word| matches!(word, "u_refresh_rate" | "u_color_gamut"))
        || (words().any(|word| word == "u_resolution")
            && words().any(|word| matches!(word, "u_time" | "u_time_delta")));
    if fragcoord
        || legacy == FragmentFormat::FragCoord
        || code.lines().any(|line| line.trim() == "// @format FragCoord")
    {
        return FragmentFormat::FragCoord;
    }
    if words().any(|word| word == "mainImage") {
        return FragmentFormat::ShaderToy;
    }
    file_hint.unwrap_or(FragmentFormat::Glsl)
}

pub(super) fn file_hint(file: &golden_assets::AssetLocator) -> Option<FragmentFormat> {
    file_format(super::assets::locator_path(file)).map(|(_, format)| format)
}

pub(super) const DEFAULT_CODE: &str = "void main() {\n    vec2 uv = gl_FragCoord.xy / iResolution.xy;\n    fragColor = vec4(uv, 0.5 + 0.5 * sin(iTime), 1.0);\n}\n";

pub(super) fn validate_code(code: &str) -> Result<(), String> {
    if code.len() > golden_video::shader::MAX_SOURCE_BYTES || code.contains('\0') {
        return Err("Shader code must be at most 128 KiB of UTF-8 without NUL".into());
    }
    Ok(())
}

#[derive(Default)]
pub(super) struct SchemaState {
    pub source: Option<(FragmentFormat, super::protocol::ShaderInput, Option<uuid::Uuid>)>,
    pub declarations: Option<Result<std::sync::Arc<[golden_video::shader::FragmentUniform]>, String>>,
    pub error: Option<String>,
    pub pending: bool,
}
