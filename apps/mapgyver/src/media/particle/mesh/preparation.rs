use super::{Prepared, Request, prepare};
use golden_io::{BoundedWorker, RetirementPool, WorkerLimits, WorkerNotifier};
use std::collections::{HashMap, HashSet};
use std::num::NonZeroUsize;
use std::sync::{Arc, OnceLock};
use uuid::Uuid;

type Job = (Uuid, Arc<Request>);
type Outcome = Result<Prepared, String>;

pub(in crate::media) struct Meshes {
    worker: BoundedWorker<Job, (Job, Outcome)>,
    entries: HashMap<Arc<Request>, Option<Outcome>>,
    project: Option<Uuid>,
    busy: bool,
}

impl Meshes {
    pub fn new(notify: WorkerNotifier) -> Result<Self, String> {
        static WORKERS: OnceLock<RetirementPool> = OnceLock::new();
        let pool = WORKERS.get_or_init(|| RetirementPool::new(NonZeroUsize::new(16).unwrap()));
        let worker = BoundedWorker::<Job, (Job, Outcome)>::spawn_notified(
            "mapgyver-particle-mesh",
            pool,
            WorkerLimits {
                command_items: 1,
                command_weight: 1,
                event_items: 1,
                event_weight: 1,
            },
            notify,
            |worker| {
                while let Some(job) = worker.receive() {
                    let result = prepare(&job.1);
                    if worker.publish_weighted((job, result), 1).is_err() {
                        break;
                    }
                }
            },
        )
        .map_err(|error| error.to_string())?;
        Ok(Self {
            worker,
            entries: HashMap::new(),
            project: None,
            busy: false,
        })
    }

    pub fn sync(&mut self, project: Uuid, requests: impl Iterator<Item = Arc<Request>>) {
        if self.project != Some(project) {
            self.entries.clear();
            self.project = Some(project);
        }
        let wanted = requests.collect::<HashSet<_>>();
        self.entries.retain(|request, _| wanted.contains(request));
        for request in wanted {
            self.entries.entry(request).or_insert(None);
        }
        self.service();
    }

    pub fn service(&mut self) -> bool {
        let mut results = Vec::new();
        self.worker.drain_events(&mut results, NonZeroUsize::MIN);
        let mut changed = false;
        for ((project, request), result) in results {
            self.busy = false;
            if self.project == Some(project)
                && let Some(entry) = self.entries.get_mut(&request)
            {
                *entry = Some(result);
                changed = true;
            }
        }
        if !self.busy
            && let Some(project) = self.project
            && let Some((request, _)) = self.entries.iter().find(|(_, result)| result.is_none())
        {
            self.busy = self.worker.send_weighted((project, request.clone()), 1).is_ok();
        }
        changed
    }

    pub fn prepared(&self, request: &Request) -> Option<&Prepared> {
        self.entries.get(request)?.as_ref()?.as_ref().ok()
    }

    pub fn status(&self, request: &Request) -> Option<String> {
        match self.entries.get(request)? {
            None => Some("Preparing emitter mesh…".into()),
            Some(Ok(_)) => None,
            Some(Err(error)) => Some(format!("Emitter mesh: {error}")),
        }
    }
}
