use golden_video::{
    Extent2D, OutputId,
    browser::encode_preview_jpeg,
    native::{D3d11Config, OutputBinding, preferred_adapters},
    readback::{ReadbackFrame, readback_channel},
    runtime::{LatePolicy, PlanActivation, VideoRuntime},
    shader::{FragmentEffect, FragmentFormat, MAX_SOURCE_BYTES},
};
use std::{
    fs::File,
    io::Read,
    path::Path,
    sync::{Arc, Mutex, OnceLock, mpsc::Receiver},
    time::Duration,
};
use uuid::Uuid;

#[derive(Clone, Default)]
pub(super) struct State(Arc<Mutex<Option<(Uuid, Preview)>>>);

impl State {
    pub(super) fn frame(&self, root: &str, path: &str, hover: Uuid) -> Result<Vec<u8>, String> {
        let mut active = self.0.lock().map_err(|_| "Shader preview worker failed")?;
        if active.as_ref().is_none_or(|(id, _)| *id != hover) {
            *active = None;
            let file = super::file(root, path)?;
            *active = Some((hover, Preview::open(&file)?));
        }
        active.as_ref().expect("active shader preview").1.frame()
    }

    pub(super) fn stop(&self, hover: Uuid) -> Result<(), String> {
        let mut active = self.0.lock().map_err(|_| "Shader preview worker failed")?;
        if active.as_ref().is_some_and(|(id, _)| *id == hover) {
            *active = None;
        }
        Ok(())
    }
}

struct Preview {
    _runtime: VideoRuntime,
    frames: Receiver<ReadbackFrame>,
    extent: Extent2D,
}

pub(in crate::media) fn isf_thumbnail(source: &str, has_texture_input: bool) -> Result<Vec<u8>, String> {
    static SAMPLE: OnceLock<Result<FragmentEffect, String>> = OnceLock::new();
    let sample = if has_texture_input {
        Some(
            SAMPLE
                .get_or_init(|| {
                    FragmentEffect::compile(
                        FragmentFormat::Glsl,
                        r#"
void main() {
    vec2 uv = gl_FragCoord.xy / iResolution.xy;
    vec2 p = (uv - vec2(0.5)) * vec2(iResolution.x / iResolution.y, 1.0);
    vec3 tiles = mix(vec3(0.025, 0.06, 0.14), vec3(0.12, 0.36, 0.52),
                     mod(floor(uv.x * 12.0) + floor(uv.y * 7.0), 2.0));
    float colorMix = clamp(0.5 + 2.0 * p.x, 0.0, 1.0);
    vec3 disc = mix(vec3(0.95, 0.44, 0.14), vec3(0.18, 0.89, 0.75), colorMix);
    float shape = 1.0 - smoothstep(0.30, 0.32, length(p));
    gl_FragColor = vec4(mix(tiles, disc, shape), 1.0);
}
"#,
                    )
                    .map_err(|error| error.to_string())
                })
                .as_ref()
                .map_err(Clone::clone)?,
        )
    } else {
        None
    };
    Preview::from_source(FragmentFormat::Isf, source, sample)?.frame()
}

impl Preview {
    fn open(path: &Path) -> Result<Self, String> {
        use crate::media::shader;
        let (_, format) = path
            .file_name()
            .and_then(|name| shader::file_format(name.to_str()?))
            .ok_or("Unsupported shader file")?;
        let mut source = String::new();
        File::open(path)
            .map_err(|error| error.to_string())?
            .take(MAX_SOURCE_BYTES as u64 + 1)
            .read_to_string(&mut source)
            .map_err(|error| error.to_string())?;
        Self::from_source(shader::detect(&source, Some(format), format), &source, None)
    }

    fn from_source(format: FragmentFormat, source: &str, sample: Option<&FragmentEffect>) -> Result<Self, String> {
        use crate::media::{rendering::shaders::standalone_plan, shader};
        shader::validate_code(source)?;
        let effect = FragmentEffect::compile(format, source).map_err(|error| error.to_string())?;
        let extent = Extent2D::new(320, 180).unwrap();
        let output = OutputId::new(1).unwrap();
        let plan = standalone_plan(&effect, extent, output, sample)?;
        let adapter = preferred_adapters()
            .map_err(|error| error.to_string())?
            .into_iter()
            .find(|adapter| !adapter.software)
            .ok_or("No hardware shader adapter is available")?
            .id;
        let (sender, frames) = readback_channel();
        let mut config = crate::preview::config::configuration(64 * 1024 * 1024, None).video;
        config.frame_rate = golden_time::RationalRate::new(15, 1).unwrap();
        let mut runtime = VideoRuntime::spawn_d3d11(
            config,
            D3d11Config {
                diagnostics: None,
                adapter,
                outputs: vec![OutputBinding::Readback {
                    id: output,
                    extent,
                    frames: sender,
                }],
                output_rates: Vec::new(),
                inputs: Default::default(),
            },
        )
        .map_err(|error| error.to_string())?;
        let time = runtime.read_time().map_err(|error| error.to_string())?;
        runtime
            .submit_plan(
                runtime.project_epoch(),
                plan,
                PlanActivation::NextFrame(time.epoch()),
                LatePolicy::Activate,
            )
            .map_err(|error| error.to_string())?;
        Ok(Self {
            _runtime: runtime,
            frames,
            extent,
        })
    }

    fn frame(&self) -> Result<Vec<u8>, String> {
        let mut frame = self
            .frames
            .recv_timeout(Duration::from_secs(2))
            .map_err(|error| error.to_string())?;
        while let Ok(next) = self.frames.try_recv() {
            frame = next;
        }
        encode_preview_jpeg(&frame.pixels, self.extent, self.extent, self.extent, 82).map_err(|error| error.to_string())
    }
}
