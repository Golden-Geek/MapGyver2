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
    #[cfg(all(windows, feature = "native-video"))]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        compile_particle_shaders(&out_dir)?;
    }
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
        "browse_mapgyver",
        "load_mapgyver",
        "load_mapgyver_thumbnail",
        "browse_isf",
        "load_isf",
        "load_isf_thumbnail",
        "browse_isf_video",
        "load_isf_video",
        "load_isf_video_thumbnail",
        "browse_fragcoord",
        "load_fragcoord",
        "browse_shadertoy",
        "load_shadertoy",
        "load_shadertoy_thumbnail",
    ]);
    let recorder = tauri_build::InlinedPlugin::new().commands(&["open_recording"]);
    let file_preview = tauri_build::InlinedPlugin::new().commands(&["video_frame", "shader_frame", "stop_shader"]);
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .plugin("mapgyver-shader-library", shader_library)
            .plugin("mapgyver-recorder", recorder)
            .plugin(
                "mapgyver-media-preview",
                tauri_build::InlinedPlugin::new().commands(&[
                    "stage_frames",
                    "freeze_frame",
                    "cancel_stage",
                    "media_proposal",
                    "media_proposal_tools",
                    "reviewed_tool_menu",
                    "preview_reviewed_tool",
                    "capture_media_generation",
                    "generate_media_proposal",
                ]),
            )
            .plugin("mapgyver-file-preview", file_preview),
    )
    .map_err(std::io::Error::other)?;
    Ok(())
}

#[cfg(all(windows, feature = "native-video"))]
fn compile_particle_shaders(out_dir: &Path) -> std::io::Result<()> {
    use golden_codegen_support::d3d11::compile_shader;
    use std::{ffi::CStr, fs};

    const STAGES: [(&str, &CStr, &CStr); 11] = [
        ("advance", c"advance", c"cs_5_0"),
        ("vertex", c"vertex", c"vs_5_0"),
        ("pixel", c"pixel", c"ps_5_0"),
        ("setup", c"setup", c"cs_5_0"),
        ("sphere-vertex", c"sphereRaster", c"vs_5_0"),
        ("sphere-pixel", c"spherePixel", c"ps_5_0"),
        ("cube-vertex", c"cubeRaster", c"vs_5_0"),
        ("cube-pixel", c"cubePixel", c"ps_5_0"),
        ("population", c"countPopulation", c"cs_5_0"),
        ("sprite-vertex", c"spriteVertex", c"vs_5_0"),
        ("sprite-pixel", c"spritePixel", c"ps_5_0"),
    ];
    for (name, count, sources) in [
        (
            "particles",
            STAGES.len(),
            &[
                "src/media/particle/particles.hlsl",
                "src/media/particle/solid.hlsl",
                "src/media/particle/box.hlsl",
                "src/media/particle/sphere.hlsl",
                "src/media/particle/volume.hlsl",
                "src/media/particle/defocus.hlsl",
                "src/media/particle/population.hlsl",
            ][..],
        ),
        ("particle-optical", 3, &["src/media/particle/optical/analysis.hlsl"][..]),
    ] {
        let mut source = String::new();
        for path in sources {
            println!("cargo:rerun-if-changed={path}");
            source.push_str(&fs::read_to_string(path)?);
            source.push('\n');
        }
        let stamp = out_dir.join(format!("{name}-sm5-v1.hlsl"));
        let stages = &STAGES[..count];
        let binary = |stage| out_dir.join(format!("{name}-{stage}.dxbc"));
        if fs::read(&stamp).is_ok_and(|previous| previous == source.as_bytes())
            && stages.iter().all(|(stage, ..)| binary(stage).is_file())
        {
            continue;
        }
        for (stage, entry, profile) in stages {
            let code = compile_shader(&source, entry, profile)
                .map_err(|error| std::io::Error::other(format!("{name} {stage}: {error}")))?;
            fs::write(binary(stage), code)?;
        }
        fs::write(stamp, source)?;
    }
    Ok(())
}
