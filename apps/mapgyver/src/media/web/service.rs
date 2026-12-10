#[cfg(native_d3d11)]
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::sync::Arc;
#[cfg(native_d3d11)]
use std::sync::OnceLock;
#[cfg(native_d3d11)]
use std::time::{Duration, Instant};

use golden_core::application::ProductionRuntime;
use golden_core::node::Node;
#[cfg(native_d3d11)]
use golden_io::{BoundedWorker, RetirementPool, WorkerLimits};
use golden_io::{RevisionGuard, RevisionSubscription, WorkerNotifier};
use uuid::Uuid;

use super::runtime::{self, Adapter, Project, Request};
use crate::app::{AppEngine, AppNode};
use crate::media::protocol::{ChannelReference, MediaId, MediaKind};

struct Projection {
    project: Arc<Project>,
    document: Uuid,
    guards: Vec<RevisionGuard>,
    requests: Vec<Request>,
}

impl Projection {
    fn capture(engine: &AppEngine, fallback: &Path) -> Result<Self, String> {
        let Some(AppNode::MediaManager(manager)) = engine.nodes.get(crate::media::authoring::manager(engine)?) else {
            return Err("Medias is missing".into());
        };
        let project = manager.web.clone();
        let (channels, interaction) = project.interaction_roots();
        let mut guards = vec![manager.project_guard(), manager.membership_guard(), interaction];
        let document = engine
            .nodes
            .get(engine.root)
            .ok_or("Project root is missing")?
            .node_data()
            .meta
            .uuid
            .0;
        let references = channels
            .keys()
            .copied()
            .filter_map(|channel| {
                let node = engine.nodes.get(engine.node_id_by_uuid(channel.0)?)?;
                let AppNode::MediaChannel(node) = node else { return None };
                if node.kind() != MediaKind::Web {
                    return None;
                }
                guards.push(node.route_guard());
                let Some(AppNode::Media(media)) =
                    engine.nodes.get(crate::media::channels::owner(engine, node.as_ref())?)
                else {
                    return None;
                };
                Some(ChannelReference {
                    media: MediaId(media.node_data().meta.uuid),
                    channel,
                })
            })
            .collect::<Vec<_>>();
        if references.is_empty() {
            return Ok(Self {
                project,
                document,
                guards,
                requests: Vec::new(),
            });
        }
        let captured = crate::media::capture::capture_channels(engine, &references, runtime::MAX_PAGES)?;
        guards.push(engine.project_directory_guard());
        guards.extend(captured.guards.iter().cloned());
        let root = engine.project_directory().unwrap_or(fallback);
        let requests = runtime::requests(&captured, &references, root)
            .into_iter()
            .map(|mut request| {
                request.authoring_only = channels.get(&request.reference.channel).copied().unwrap_or(false);
                request
            })
            .collect();
        Ok(Self {
            project,
            document,
            guards,
            requests,
        })
    }
}

/// Projects first-use interaction demand through the same authored capture as visual consumers.
#[derive(Default)]
pub(crate) struct InputService {
    generation: Option<u64>,
    guards: Vec<RevisionGuard>,
    subscriptions: Vec<RevisionSubscription>,
    last_error: Option<String>,
    fallback: Option<PathBuf>,
    requested: bool,
    project: Option<Arc<Project>>,
}

impl InputService {
    pub fn service(
        &mut self,
        runtime: &ProductionRuntime<AppNode>,
        notifier: &WorkerNotifier,
        adapter: impl FnOnce() -> Result<Adapter, String>,
    ) -> bool {
        if let Some(project) = &self.project {
            project.expire_probes();
        }
        let generation = runtime.current_project_generation().get();
        if self.generation == Some(generation) && self.guards.iter().all(RevisionGuard::is_current) {
            return self.requested;
        }
        let result = (|| {
            if self.fallback.is_none() {
                self.fallback = Some(std::env::current_dir().map_err(|error| error.to_string())?);
            }
            let fallback = self.fallback.clone().unwrap();
            let projection = runtime
                .capture_app(move |engine| Projection::capture(engine, &fallback))
                .map_err(|error| error.to_string())??;
            // Watch even an empty root set. An interaction arriving during capture invalidates
            // the guard and will be collected on the next pass.
            projection.project.watch_interactions(notifier.clone());
            self.project = Some(projection.project.clone());
            if runtime.current_project_generation().get() != generation
                || !projection.guards.iter().all(RevisionGuard::is_current)
            {
                return Ok(());
            }
            let requested = !projection.requests.is_empty();
            projection
                .project
                .sync_interactions(projection.document, projection.requests, adapter)?;
            self.requested = requested;
            self.generation = Some(generation);
            self.subscriptions = projection
                .guards
                .iter()
                .map(|guard| guard.subscribe(notifier.clone()))
                .collect();
            self.guards = projection.guards;
            Ok::<_, String>(())
        })();
        let error = result.err();
        if error != self.last_error
            && let Some(error) = &error
        {
            eprintln!("[mapgyver-web] {error}");
        }
        self.last_error = error;
        self.generation == Some(generation) && self.requested
    }
}

#[cfg(native_d3d11)]
pub(crate) fn start_headless(runtime: ProductionRuntime<AppNode>) -> std::io::Result<BoundedWorker<(), ()>> {
    static POOL: OnceLock<RetirementPool> = OnceLock::new();
    let pool = POOL.get_or_init(|| RetirementPool::new(NonZeroUsize::new(2).unwrap()));
    BoundedWorker::spawn(
        "mapgyver-web-inputs",
        pool,
        WorkerLimits {
            command_items: 1,
            command_weight: 1,
            event_items: 1,
            event_weight: 1,
        },
        move |context| {
            let mut service = InputService::default();
            let mut preference = None;
            let notifier = context.wake_notifier();
            while !context.cancellation().is_cancelled() {
                let checkpoint = context.wake_checkpoint();
                if preference.is_none() {
                    preference = runtime
                        .capture_app(crate::preferences::Source::capture)
                        .ok()
                        .and_then(Result::ok)
                        .map(|source| source.value);
                }
                service.service(&runtime, &notifier, || {
                    let value = preference.as_deref().ok_or("GPU Preferences not ready")?;
                    Ok(crate::preferences::native::select(value)?.id)
                });
                context.wait_until(checkpoint, Instant::now() + Duration::from_millis(100));
            }
        },
    )
    .map_err(std::io::Error::other)
}
