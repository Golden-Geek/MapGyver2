use golden_video::{
    Extent2D, OutputId,
    browser::encode_preview_jpeg,
    native::{D3d11Config, OutputBinding, preferred_adapters},
    readback::{ReadbackFrame, readback_channel},
    runtime::{LatePolicy, PlanActivation, VideoRuntime},
    shader::{FragmentEffect, MAX_SOURCE_BYTES},
};
use std::{
    fs::File,
    io::Read,
    path::Path,
    sync::{Arc, Mutex, mpsc::Receiver},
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

impl Preview {
    fn open(path: &Path) -> Result<Self, String> {
        use crate::media::{rendering::shaders::standalone_plan, shader};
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
        shader::validate_code(&source)?;
        let effect = FragmentEffect::compile(shader::detect(&source, Some(format), format), &source)
            .map_err(|error| error.to_string())?;
        let extent = Extent2D::new(320, 180).unwrap();
        let output = OutputId::new(1).unwrap();
        let plan = standalone_plan(&effect, extent, output)?;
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
