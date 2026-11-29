use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

#[cfg(debug_assertions)]
use golden_video::web::PROTOCOL_VERSION;
use golden_video::web::install::{Package, Progress};
use reqwest::{Url, blocking, redirect};
use serde::Deserialize;

use crate::media::protocol::WebRuntimeStatus;

const TARGET: &str = env!("MAPGYVER_TARGET");
const PINS: &str = include_str!(concat!(env!("OUT_DIR"), "/web-runtime-pins.json"));
static STATUS: Mutex<WebRuntimeStatus> = Mutex::new(WebRuntimeStatus::Idle);

#[derive(Deserialize)]
struct Release {
    url: Url,
    package: Package,
}

pub(super) fn status() -> WebRuntimeStatus {
    STATUS.lock().unwrap().clone()
}

fn report(status: WebRuntimeStatus) {
    *STATUS.lock().unwrap() = status;
}

pub(super) fn executable(data: &Path, cancelled: impl Fn() -> bool) -> io::Result<PathBuf> {
    let result = resolve(data, &cancelled);
    if cancelled() {
        report(WebRuntimeStatus::Idle);
        return Err(io::Error::other("Web runtime request was cancelled"));
    }
    report(match &result {
        Ok(_) => WebRuntimeStatus::Idle,
        Err(error) => WebRuntimeStatus::Unavailable {
            message: error.to_string(),
        },
    });
    result
}

pub(super) fn launch_failed(error: &io::Error) {
    report(WebRuntimeStatus::Unavailable {
        message: format!("Web runtime could not start. {error}"),
    });
}

#[cfg(portable_web)]
pub(super) fn gpu_unavailable(message: &str) {
    report(WebRuntimeStatus::Unavailable {
        message: message.into(),
    });
}

fn resolve(data: &Path, cancelled: &impl Fn() -> bool) -> io::Result<PathBuf> {
    #[cfg(debug_assertions)]
    if let Some(executable) = std::env::var_os("MAPGYVER_WEB_RUNTIME_EXE") {
        return Ok(PathBuf::from(executable));
    }

    let mut pins: HashMap<String, Release> = serde_json::from_str(PINS).map_err(io::Error::other)?;
    let cache = data.join("runtime").join("packages");
    #[cfg(debug_assertions)]
    let (fixture, cache) = match std::env::var_os("MAPGYVER_WEB_RUNTIME_MANIFEST") {
        Some(path) => (
            Some(path),
            std::env::var_os("MAPGYVER_WEB_RUNTIME_CACHE").map_or(cache, PathBuf::from),
        ),
        None => (None, cache),
    };
    #[cfg(debug_assertions)]
    if let Some(path) = fixture {
        pins = serde_json::from_slice(&std::fs::read(path)?).map_err(io::Error::other)?;
    } else if !pins.contains_key(TARGET) {
        #[cfg(native_d3d11)]
        let executable = "golden_web_runtime.exe";
        #[cfg(linux_web)]
        let executable = "golden-web-helper";
        #[cfg(macos_web)]
        let executable = "Golden Web Runtime.app/Contents/MacOS/Golden Web Runtime";
        let staged = data
            .join("runtime")
            .join(format!("development-v{PROTOCOL_VERSION}"))
            .join(executable);
        if staged.is_file() {
            return Ok(staged);
        }
    }
    let release = pins
        .remove(TARGET)
        .ok_or_else(|| io::Error::other("This build has no Web runtime package"))?;
    if !allowed_url(&release.url) {
        return Err(io::Error::other(
            "The Web runtime package requires a trusted HTTPS address",
        ));
    }
    let total = release.package.bytes;
    let mut reported = None;
    release.package.ensure(
        &cache,
        || download(release.url, total),
        |progress| {
            if cancelled() {
                return Err(io::Error::other("Web runtime request was cancelled"));
            }
            match progress {
                Progress::Downloading(received) => {
                    let percent = received * 100 / total;
                    if reported != Some(percent) {
                        report(WebRuntimeStatus::Downloading { received, total });
                        reported = Some(percent);
                    }
                }
                Progress::Installing => report(WebRuntimeStatus::Installing),
            }
            Ok(())
        },
    )
}

fn allowed_url(url: &Url) -> bool {
    url.has_host()
        && url.username().is_empty()
        && url.password().is_none()
        && (url.scheme() == "https"
            || (cfg!(debug_assertions)
                && url.scheme() == "http"
                && matches!(url.host_str(), Some("127.0.0.1" | "[::1]"))))
}

fn download(url: Url, bytes: u64) -> io::Result<blocking::Response> {
    let redirect = redirect::Policy::custom(|attempt| {
        if attempt.previous().len() >= 5 || !allowed_url(attempt.url()) {
            attempt.error("Invalid Web runtime download redirect")
        } else {
            attempt.follow()
        }
    });
    let result = blocking::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(300))
        .no_gzip()
        .no_deflate()
        .no_brotli()
        .no_zstd()
        .redirect(redirect)
        .build()
        .and_then(|client| client.get(url).send())
        .and_then(blocking::Response::error_for_status)
        .map_err(|error| io::Error::other(error.without_url()))?;
    if !result.status().is_success() || result.content_length().is_some_and(|size| size != bytes) {
        return Err(io::Error::other(
            "Web runtime download did not match the pinned package",
        ));
    }
    Ok(result)
}
