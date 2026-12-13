//! Compile only demanded program revisions, on one bounded worker per renderer.

use std::collections::{HashMap, HashSet, VecDeque};
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use golden_core::logger::{LogLevel, log_message};
use golden_io::{BoundedWorker, RetirementPool, WorkerLimits, WorkerNotifier};
use golden_video::shader::{CompileError, FragmentEffect, FragmentFormat};

use crate::media::capture::CapturedChannels;
use crate::media::fx::EffectProgram;
use crate::media::protocol::{ChannelReference, ChannelSource, ShaderInput};
use crate::media::resolution::ChannelAvailability;

use super::ShaderPending;

mod files;
pub(super) mod passes;
pub(in crate::media) use passes::standalone_plan;
#[cfg(test)]
#[path = "../../../tests/shaders/preparation.rs"]
mod tests;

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
    result: Option<(FragmentFormat, Compiled)>,
}

pub(super) enum Program<'a> {
    Idle,
    Pending(ShaderPending),
    Ready(&'a FragmentEffect),
}

// Only successful, device-independent programs are retained. Golden bounds the source,
// bytecode, and pass count of each effect. No file watches or frame state stay alive here.
const RECENT_PROGRAMS: usize = 8;

#[derive(Default)]
struct RecentPrograms(VecDeque<(ProgramSource, FragmentFormat, FragmentEffect)>);

impl RecentPrograms {
    fn take(&mut self, source: &ProgramSource) -> Option<(FragmentFormat, FragmentEffect)> {
        let index = self.0.iter().position(|(key, _, _)| key == source)?;
        self.0.remove(index).map(|(_, format, program)| (format, program))
    }

    fn store(&mut self, source: ProgramSource, format: FragmentFormat, program: FragmentEffect) {
        self.0.retain(|(key, _, _)| key != &source);
        if self.0.len() == RECENT_PROGRAMS {
            self.0.pop_front();
        }
        self.0.push_back((source, format, program));
    }
}

pub(in crate::media) struct Shaders {
    worker: BoundedWorker<ProgramSource, Outcome>,
    entries: HashMap<ProgramSource, ProgramEntry>,
    recent: RecentPrograms,
    running: bool,
    root: PathBuf,
    notify: WorkerNotifier,
    files: Option<files::Files>,
}

impl Shaders {
    pub(in crate::media) fn new(root: &Path, notify: WorkerNotifier) -> Result<Self, String> {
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
                    let format = source.compile_format();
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
            recent: RecentPrograms::default(),
            running: false,
            root: root.to_path_buf(),
            notify,
            files: None,
        })
    }

    pub(in crate::media) fn set_root(&mut self, root: &Path) -> Result<bool, String> {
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
                    .chain(channel.effects.iter().filter_map(|fx| match &fx.program {
                        EffectProgram::Custom { format, input, .. } => Some((*format, input)),
                        EffectProgram::Builtin(_) => None,
                    }))
            })
            .collect::<Vec<_>>();
        self.sync_inputs(capture.project, &inputs)
    }

    pub(in crate::media) fn sync_inputs(
        &mut self,
        project: uuid::Uuid,
        inputs: &[(FragmentFormat, &ShaderInput)],
    ) -> Result<(), String> {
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
            files.sync(project, external);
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
                            *input,
                        )
                    })
            })
            .collect::<HashMap<_, _>>();
        self.sync_programs(wanted);
        Ok(())
    }

    fn sync_programs(&mut self, wanted: HashMap<ProgramSource, &ShaderInput>) {
        for (source, input) in &wanted {
            if !self.entries.contains_key(source) {
                let location = match input {
                    ShaderInput::File { file: Some(file) } => file.resolve(&self.root).display().to_string(),
                    _ => "Embedded shader".into(),
                };
                let result = self.recent.take(source).map(|(format, program)| {
                    log_outcome(format, &location, None);
                    (format, Ok(program))
                });
                self.entries.insert(source.clone(), ProgramEntry { location, result });
            }
        }
        self.entries.retain(|source, entry| {
            if wanted.contains_key(source) {
                return true;
            }
            if let Some((format, Ok(program))) = entry.result.take() {
                self.recent.store(source.clone(), format, program);
            }
            false
        });
        self.service_programs();
    }

    pub(super) fn service(&mut self) -> Result<bool, String> {
        let files_changed = match &mut self.files {
            Some(files) => files.service()?,
            None => false,
        };
        Ok(self.service_programs() || files_changed)
    }

    fn service_programs(&mut self) -> bool {
        let mut outcomes = Vec::new();
        self.worker.drain_events(&mut outcomes, NonZeroUsize::MIN);
        let mut changed = false;
        for (source, format, outcome) in outcomes {
            self.running = false;
            if let Some(entry) = self.entries.get_mut(&source) {
                log_outcome(format, &entry.location, outcome.as_ref().err());
                entry.result = Some((format, outcome));
                changed = true;
            } else if let Ok(program) = outcome {
                // A selection may change while this revision is still compiling.
                self.recent.store(source, format, program);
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
            ShaderInput::File { file: None } => Err(ChannelAvailability::Unconfigured),
        }
    }

    pub(super) fn program(
        &self,
        format: FragmentFormat,
        input: &ShaderInput,
    ) -> Result<Program<'_>, ChannelAvailability> {
        let Some(code) = self.code(input)? else {
            return Ok(match input {
                ShaderInput::File { file: Some(file) }
                    if self.files.as_ref().is_some_and(|files| files.is_loading(file)) =>
                {
                    Program::Pending(ShaderPending::Reading)
                }
                _ => Program::Idle,
            });
        };
        if code.trim().is_empty() {
            return Err(ChannelAvailability::Unconfigured);
        }
        let source = ProgramSource {
            format,
            code: code.clone(),
            file: matches!(input, ShaderInput::File { .. }),
        };
        match self.entries.get(&source).map(|entry| entry.result.as_ref()) {
            Some(Some((_, Ok(program)))) => Ok(Program::Ready(program)),
            Some(Some((_, Err(_)))) => Err(ChannelAvailability::Incompatible),
            Some(None) => Ok(Program::Pending(ShaderPending::Compiling)),
            None => Ok(Program::Idle),
        }
    }

    pub(in crate::media) fn authoring_source<'a>(
        &'a self,
        format: FragmentFormat,
        input: &'a ShaderInput,
    ) -> Result<Option<(&'a Arc<str>, Option<&'a CompileError>)>, ChannelAvailability> {
        let Some(code) = self.code(input)? else { return Ok(None) };
        let source = ProgramSource {
            format,
            code: code.clone(),
            file: matches!(input, ShaderInput::File { .. }),
        };
        let error = self
            .entries
            .get(&source)
            .and_then(|entry| entry.result.as_ref())
            .and_then(|(_, result)| result.as_ref().err());
        Ok(Some((code, error)))
    }
}

impl ProgramSource {
    fn compile_format(&self) -> FragmentFormat {
        crate::media::shader::detect(&self.code, self.file.then_some(self.format), self.format)
    }
}

fn log_outcome(format: FragmentFormat, location: &str, error: Option<&CompileError>) {
    if let Some(error) = error {
        log_shader(LogLevel::Error, format!("{location} ({})\n{error}", format.name()));
    }
}

fn log_shader(level: LogLevel, message: String) {
    log_message(level, "mapgyver.shader".into(), None, message);
}
