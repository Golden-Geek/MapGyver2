//! Compile only demanded program revisions, on one bounded worker per renderer.

use std::collections::{HashMap, HashSet};
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use golden_core::logger::{LogLevel, log_message};
use golden_io::{BoundedWorker, RetirementPool, WorkerLimits, WorkerNotifier};
use golden_video::shader::{CompileError, FragmentEffect, FragmentFormat};

use crate::media::capture::CapturedChannels;
use crate::media::particle::behavior::compiler::{Linked, Programs};
use crate::media::protocol::{ChannelReference, ChannelSource, ShaderInput};
use crate::media::resolution::ChannelAvailability;

mod files;
pub(super) mod passes;

type Compiled = Result<FragmentEffect, CompileError>;
type Outcome = (ProgramSource, FragmentFormat, Compiled);

#[derive(Clone, PartialEq, Eq, Hash)]
struct ProgramSource {
    format: FragmentFormat,
    code: Arc<str>,
    file: bool,
}

struct ProgramEntry {
    location: String,
    result: Option<Compiled>,
}

pub(super) struct Shaders {
    worker: BoundedWorker<ProgramSource, Outcome>,
    entries: HashMap<ProgramSource, ProgramEntry>,
    running: bool,
    root: PathBuf,
    notify: WorkerNotifier,
    files: Option<files::Files>,
    particles: Option<Programs>,
}

impl Shaders {
    pub(super) fn new(root: &Path, notify: WorkerNotifier) -> Result<Self, String> {
        static WORKERS: OnceLock<RetirementPool> = OnceLock::new();
        let pool = WORKERS.get_or_init(|| RetirementPool::new(NonZeroUsize::new(16).unwrap()));
        let worker = BoundedWorker::<ProgramSource, Outcome>::spawn_notified(
            "mapgyver-shader-compile",
            pool,
            WorkerLimits {
                command_items: 1,
                command_weight: 1,
                event_items: 1,
                event_weight: 1,
            },
            notify.clone(),
            |worker| {
                while let Some(source) = worker.receive() {
                    let format = if source.file {
                        crate::media::shader::declared_file_format(source.format, &source.code)
                    } else {
                        source.format
                    };
                    let program = FragmentEffect::compile(format, &source.code);
                    if worker.publish_weighted((source, format, program), 1).is_err() {
                        break;
                    }
                }
            },
        )
        .map_err(|error| error.to_string())?;
        Ok(Self {
            worker,
            entries: HashMap::new(),
            running: false,
            root: root.to_path_buf(),
            notify,
            files: None,
            particles: None,
        })
    }

    pub(super) fn set_root(&mut self, root: &Path) -> Result<bool, String> {
        if self.root == root {
            return Ok(false);
        }
        if let Some(files) = &mut self.files {
            files.set_root(root)?;
        }
        self.root = root.to_path_buf();
        Ok(true)
    }

    pub(super) fn sync(
        &mut self,
        capture: &CapturedChannels,
        references: &[ChannelReference],
        inspected: &[ChannelReference],
    ) -> Result<(), String> {
        let references = references.iter().copied().collect::<HashSet<_>>();
        let inspected = inspected.iter().copied().collect::<HashSet<_>>();
        let particle_scenes = || {
            capture
                .channels
                .iter()
                .filter(|channel| channel.enabled && references.contains(&channel.reference))
                .filter_map(|channel| Some((channel.reference, &channel.particle.as_ref()?.behaviors)))
        };
        if self.particles.is_none() && particle_scenes().any(|(_, scene)| scene.has_definitions()) {
            self.particles = Some(Programs::new(self.notify.clone())?);
        }
        if let Some(particles) = &mut self.particles {
            particles.sync(capture.project, particle_scenes());
        }
        let inputs = capture
            .channels
            .iter()
            .filter(|channel| {
                (channel.enabled && references.contains(&channel.reference)) || inspected.contains(&channel.reference)
            })
            .flat_map(|channel| {
                let source = channel
                    .definition
                    .as_ref()
                    .and_then(|definition| match &definition.source {
                        ChannelSource::Shader { format, input, .. } => Some((*format, input)),
                        _ => None,
                    });
                source
                    .into_iter()
                    .chain(channel.effects.iter().map(|fx| (fx.format, &fx.input)))
            })
            .collect::<Vec<_>>();
        let external = inputs
            .iter()
            .filter_map(|(_, input)| match input {
                ShaderInput::File { file: Some(file) } => Some(file.clone()),
                _ => None,
            })
            .collect::<HashSet<_>>();
        if self.files.is_none() && !external.is_empty() {
            self.files = Some(files::Files::new(&self.root, self.notify.clone())?);
        }
        if let Some(files) = &mut self.files {
            files.sync(capture.project, external);
            files.service()?;
        }
        let wanted = inputs
            .iter()
            .filter_map(|(format, input)| {
                self.code(input)
                    .ok()
                    .flatten()
                    .cloned()
                    .filter(|code| !code.trim().is_empty())
                    .map(|code| {
                        (
                            ProgramSource {
                                format: *format,
                                code,
                                file: matches!(input, ShaderInput::File { .. }),
                            },
                            input,
                        )
                    })
            })
            .collect::<HashMap<_, _>>();
        self.entries.retain(|source, _| wanted.contains_key(source));
        for (source, input) in wanted {
            self.entries.entry(source).or_insert_with(|| ProgramEntry {
                result: None,
                location: match input {
                    ShaderInput::File { file: Some(file) } => file.resolve(&self.root).display().to_string(),
                    _ => "Embedded shader".into(),
                },
            });
        }
        self.service_programs();
        Ok(())
    }

    pub(super) fn service(&mut self) -> Result<bool, String> {
        let files_changed = match &mut self.files {
            Some(files) => files.service()?,
            None => false,
        };
        let particle_changed = self.particles.as_mut().is_some_and(Programs::service);
        Ok(self.service_programs() || files_changed || particle_changed)
    }

    pub(super) fn particle_program(&self, reference: ChannelReference) -> Option<&Linked> {
        self.particles.as_ref()?.active(reference)
    }

    pub(super) fn particle_status(&self, reference: ChannelReference) -> Option<String> {
        self.particles.as_ref()?.status(reference)
    }

    fn service_programs(&mut self) -> bool {
        let mut outcomes = Vec::new();
        self.worker.drain_events(&mut outcomes, NonZeroUsize::MIN);
        let mut changed = false;
        for (source, format, outcome) in outcomes {
            self.running = false;
            if let Some(entry) = self.entries.get_mut(&source) {
                if format != source.format {
                    log_shader(
                        LogLevel::Warning,
                        format!(
                            "{} declares {}. Set Format to {} to match the file.",
                            entry.location,
                            format.name(),
                            format.name()
                        ),
                    );
                }
                if let Err(error) = &outcome {
                    log_shader(
                        LogLevel::Error,
                        format!("{} ({})\n{error}", entry.location, format.name()),
                    );
                }
                entry.result = Some(outcome);
                changed = true;
            }
        }
        if !self.running
            && let Some((source, _)) = self.entries.iter().find(|(_, entry)| entry.result.is_none())
        {
            self.running = self.worker.send_weighted(source.clone(), 1).is_ok();
        }
        changed
    }

    fn code<'a>(&'a self, input: &'a ShaderInput) -> Result<Option<&'a Arc<str>>, ChannelAvailability> {
        match input {
            ShaderInput::Embedded { code } => Ok(Some(code)),
            ShaderInput::File { file: Some(file) } => match self.files.as_ref().and_then(|files| files.get(file)) {
                Some(Ok(code)) => Ok(Some(code)),
                Some(Err(golden_assets::PreparationFailure::Missing)) => Err(ChannelAvailability::Missing),
                Some(Err(_)) => Err(ChannelAvailability::Incompatible),
                None => Ok(None),
            },
            ShaderInput::File { file: None } => Ok(None),
        }
    }

    pub(super) fn program(
        &self,
        format: FragmentFormat,
        input: &ShaderInput,
    ) -> Result<Option<&FragmentEffect>, ChannelAvailability> {
        let Some(code) = self.code(input)? else { return Ok(None) };
        if code.trim().is_empty() {
            return Err(ChannelAvailability::Unconfigured);
        }
        let source = ProgramSource {
            format,
            code: code.clone(),
            file: matches!(input, ShaderInput::File { .. }),
        };
        match self.entries.get(&source).and_then(|entry| entry.result.as_ref()) {
            Some(Ok(program)) => Ok(Some(program)),
            Some(Err(_)) => Err(ChannelAvailability::Incompatible),
            None => Ok(None),
        }
    }
}

fn log_shader(level: LogLevel, message: String) {
    log_message(level, "mapgyver.shader".into(), None, message);
}
