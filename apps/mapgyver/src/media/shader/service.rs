//! Device-independent authoring diagnostics and file schemas, even for shaders
//! which are not currently rendered or selected in an editor.

use std::{
    num::NonZeroUsize,
    path::PathBuf,
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};

use golden_core::{application::ProductionRuntime, engine::NodeWaker, node::Node};
use golden_io::{BoundedWorker, RetirementPool, WorkerLimits};
use golden_video::shader::{FragmentFormat, FragmentUniform};
use uuid::Uuid;

use crate::{
    app::AppNode,
    media::{protocol::ShaderInput, rendering::shaders::Shaders, resolution::ChannelAvailability},
};

#[derive(Default)]
pub(in crate::media) struct Inbox(Mutex<(Option<NodeWaker>, Option<Arc<Status>>)>);

pub(in crate::media) struct Status {
    pub input: ShaderInput,
    pub hint: FragmentFormat,
    pub code: Option<Arc<str>>,
    pub format: FragmentFormat,
    pub file_revision: Option<Uuid>,
    pub declarations: Option<Result<Arc<[FragmentUniform]>, String>>,
    pub error: Option<String>,
}

impl Inbox {
    pub fn bind(&self, waker: NodeWaker) {
        self.0.lock().unwrap().0 = Some(waker);
    }

    pub fn get(&self) -> Option<Arc<Status>> {
        self.0.lock().unwrap().1.clone()
    }

    fn set(&self, status: Status) {
        let mut state = self.0.lock().unwrap();
        if state.0.as_ref().is_some_and(|waker| !waker.is_closed()) {
            state.1 = Some(Arc::new(status));
            if let Some(waker) = &state.0 {
                let _ = waker.wake();
            }
        }
    }
}

pub(crate) fn start(runtime: ProductionRuntime<AppNode>) -> std::io::Result<BoundedWorker<(), ()>> {
    static POOL: OnceLock<RetirementPool> = OnceLock::new();
    let pool = POOL.get_or_init(|| RetirementPool::new(NonZeroUsize::new(2).unwrap()));
    BoundedWorker::spawn(
        "mapgyver-shader-authoring",
        pool,
        WorkerLimits {
            command_items: 1,
            command_weight: 1,
            event_items: 1,
            event_weight: 1,
        },
        move |worker| {
            let Ok(fallback) = std::env::current_dir() else { return };
            let notifier = worker.wake_notifier();
            let Ok(mut shaders) = Shaders::new(&fallback, notifier) else {
                return;
            };
            let mut last_capture = Instant::now();
            let mut projection = None;
            while !worker.cancellation().is_cancelled() {
                let checkpoint = worker.wake_checkpoint();
                if projection.is_none() || last_capture.elapsed() >= Duration::from_millis(300) {
                    let fallback = fallback.clone();
                    projection = runtime
                        .capture_app(move |engine| {
                            let project = engine.nodes.get(engine.root)?.node_data().meta.uuid.0;
                            let root: PathBuf = engine.project_directory().unwrap_or(&fallback).into();
                            let channels = engine
                                .nodes
                                .iter()
                                .filter_map(|(_, node)| {
                                    let AppNode::MediaChannel(channel) = node else {
                                        return None;
                                    };
                                    if channel.kind() != crate::media::protocol::MediaKind::Shader {
                                        return None;
                                    }
                                    let (format, input) = channel.shader_source();
                                    Some((format, input, channel.shader_status()))
                                })
                                .collect::<Vec<_>>();
                            Some((project, root, channels))
                        })
                        .ok()
                        .flatten();
                    last_capture = Instant::now();
                }
                if let Some((project, root, channels)) = &projection {
                    let inputs = channels
                        .iter()
                        .map(|(format, input, _)| (*format, input))
                        .collect::<Vec<_>>();
                    if shaders
                        .set_root(root)
                        .and_then(|_| shaders.sync_inputs(*project, &inputs))
                        .is_ok()
                    {
                        for (hint, input, inbox) in channels {
                            publish(&shaders, *hint, input, inbox);
                        }
                    }
                }
                worker.wait_until(checkpoint, last_capture + Duration::from_millis(300));
            }
        },
    )
    .map_err(std::io::Error::other)
}

fn publish(shaders: &Shaders, hint: FragmentFormat, input: &ShaderInput, inbox: &Inbox) {
    let (code, error) = match shaders.authoring_source(hint, input) {
        Ok(Some((code, error))) => (Some(code.clone()), error.map(ToString::to_string)),
        Ok(None) | Err(ChannelAvailability::Unconfigured) => (None, None),
        Err(ChannelAvailability::Missing) => (None, Some("Shader file is missing".into())),
        Err(_) => (None, Some("Could not read the shader file".into())),
    };
    let previous = inbox.get();
    let same_source = previous
        .as_ref()
        .filter(|previous| previous.hint == hint && previous.input == *input && previous.code == code);
    if same_source.is_some_and(|previous| previous.error == error) {
        return;
    }
    let file = matches!(input, ShaderInput::File { .. });
    let format = code
        .as_ref()
        .map_or(hint, |code| super::detect(code, file.then_some(hint), hint));
    let file_revision = if file && code.is_some() {
        Some(
            same_source
                .and_then(|previous| previous.file_revision)
                .unwrap_or_else(Uuid::new_v4),
        )
    } else {
        None
    };
    let declarations = if file {
        same_source
            .map(|status| status.declarations.clone())
            .unwrap_or_else(|| code.as_ref().map(|code| super::uniforms::declarations(format, code)))
    } else {
        None
    };
    inbox.set(Status {
        input: input.clone(),
        hint,
        code,
        format,
        file_revision,
        declarations,
        error,
    });
}
