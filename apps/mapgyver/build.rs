use std::path::{Path, PathBuf};

use golden_codegen_support::ui_bundle::{self, UiBundleConfig};

fn main() -> std::io::Result<()> {
    cfg_aliases::cfg_aliases! {
        native_d3d11: { all(windows, feature = "native-video") },
        portable_preview: { all(not(native_d3d11), any(target_os = "macos", target_os = "linux", feature = "wgpu-preview")) },
        browser_preview: { any(native_d3d11, portable_preview) },
        particle_gpu: { any(native_d3d11, portable_preview) },
        linux_web: { all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")) },
        macos_web: { target_os = "macos" },
        portable_web: { any(linux_web, macos_web) },
        webcam_runtime: { native_d3d11 },
        kinect_runtime: { all(native_d3d11, target_arch = "x86_64") },
        web_runtime: { any(native_d3d11, portable_web) },
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rustc-link-arg-bin=MapGyver=-Wl,-rpath,@executable_path/../Frameworks");
    }
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR is not set"));
    println!(
        "cargo:rustc-env=MAPGYVER_TARGET={}",
        std::env::var("TARGET").expect("TARGET is not set")
    );
    println!("cargo:rerun-if-env-changed=MAPGYVER_WEB_RUNTIME_MANIFEST");
    let web_manifest = std::env::var_os("MAPGYVER_WEB_RUNTIME_MANIFEST")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("../../tools/mapgyver/web-runtime/pins.json"));
    println!("cargo:rerun-if-changed={}", web_manifest.display());
    std::fs::copy(web_manifest, out_dir.join("web-runtime-pins.json"))?;
    let workspace_root = Path::new("../..");
    let golden_packages = workspace_root.join("golden/packages");
    let shared_input_roots = ["golden-ui", "golden-graph-ui", "golden-video-ui", "golden-timeline-ui"]
        .map(|package| golden_packages.join(package));
    ui_bundle::prepare(&UiBundleConfig {
        workspace_root,
        ui_root: Path::new("ui"),
        npm_workspace: "mapgyver-ui",
        out_dir: &out_dir,
        shared_input_roots: &shared_input_roots,
        dependency_cache_namespace: "mapgyver",
    })?;
    if std::env::var_os("CARGO_FEATURE_NATIVE_PREVIEW_SMOKE").is_some() {
        let preview_root = golden_packages.join("golden-video-ui");
        let preview_inputs = [
            preview_root.clone(),
            preview_root.join("tests/native"),
            golden_packages.join("golden-graph-ui"),
            golden_packages.join("golden-ui"),
        ];
        ui_bundle::prepare(&UiBundleConfig {
            workspace_root,
            ui_root: &preview_root,
            npm_workspace: "golden_video_ui",
            out_dir: &out_dir.join("native-preview"),
            shared_input_roots: &preview_inputs,
            dependency_cache_namespace: "mapgyver-native-preview",
        })?;
    }
    let shader_library = tauri_build::InlinedPlugin::new().commands(&[
        "browse_isf",
        "load_isf",
        "browse_fragcoord",
        "load_fragcoord",
        "shadertoy_key_configured",
        "set_shadertoy_key",
        "browse_shadertoy",
        "load_shadertoy",
    ]);
    let recorder = tauri_build::InlinedPlugin::new().commands(&["open_recording"]);
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .plugin("mapgyver-shader-library", shader_library)
            .plugin("mapgyver-recorder", recorder),
    )
    .map_err(std::io::Error::other)?;
    Ok(())
}
