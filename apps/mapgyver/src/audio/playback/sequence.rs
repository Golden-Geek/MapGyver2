//! Mix independently timed timeline blocks on the existing PCM producer.
use super::{frame_nanos, source::Head};
use crate::{
    app::AppNode,
    media::{
        sequence::audio::{self, File, Plan},
        video::registry,
    },
};
use golden_audio::{AudioChannelId, GainDb, GainSmoother};
use golden_core::application::ProductionRuntime;
use golden_io::{RevisionGuard, WorkerCancellation};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use uuid::Uuid;

#[derive(Default)]
pub(super) struct Mix {
    plans: Vec<Plan>,
    readers: HashMap<Vec<Uuid>, Reader>,
    root: PathBuf,
    stamp: u64,
    last_error: Option<String>,
}

struct Reader {
    generation: Uuid,
    track: Option<usize>,
    contents: RevisionGuard,
    path: PathBuf,
    head: Head,
    gain: GainSmoother,
    target_gain: GainDb,
    stamp: u64,
}

impl Mix {
    pub fn refresh(&mut self, runtime: &ProductionRuntime<AppNode>, project: &registry::Source, root: &Path) -> bool {
        let owners = project.registry.sequences();
        let plans = if owners.is_empty() {
            Ok(Vec::new())
        } else {
            runtime
                .capture_app(move |engine| audio::capture(engine, &owners))
                .map_err(|error| error.to_string())
                .and_then(|plans| plans)
        };
        match plans {
            Ok(plans) => {
                self.last_error = None;
                self.install(plans, root)
            }
            Err(error) => {
                if self.last_error.as_ref() != Some(&error) {
                    eprintln!("[mapgyver-audio] Sequence capture: {error}");
                    self.last_error = Some(error);
                }
                self.install(Vec::new(), root)
            }
        }
    }

    pub(super) fn install(&mut self, plans: Vec<Plan>, root: &Path) -> bool {
        let now = Instant::now();
        let changed = self.root != root
            || self.plans.len() != plans.len()
            || self.plans.iter().zip(&plans).any(|(before, after)| {
                let mut a = before.cursor.clone();
                let mut b = after.cursor.clone();
                !before.same_material(after) || a.sample_at(now) != b.sample_at(now) || a.is_playing() != b.is_playing()
            });
        if self.root != root || plans.is_empty() {
            self.readers.clear();
        }
        self.root = root.into();
        self.plans = plans;
        changed
    }

    pub fn active(&self) -> bool {
        !self.plans.is_empty()
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn render(
        &mut self,
        output: &mut [f32],
        present: Instant,
        frames: usize,
        rate: u32,
        outputs: &HashMap<AudioChannelId, usize>,
        capacity: usize,
        guard: &RevisionGuard,
        cancel: &WorkerCancellation,
    ) {
        if capacity == 0 || outputs.is_empty() {
            self.readers.clear();
            return;
        }
        if self.readers.len() > capacity {
            let mut active = self
                .readers
                .iter()
                .map(|(key, r)| (r.stamp, key.clone()))
                .collect::<Vec<_>>();
            active.sort_unstable();
            for (_, key) in active.into_iter().take(self.readers.len() - capacity) {
                self.readers.remove(&key);
            }
        }
        // Keep only decoder heads used by this buffer. A clip starting at a boundary
        // can immediately take the slot of one that ended on the preceding sample.
        let first = self.stamp + 1;
        let mut clocks = self.plans.iter().map(|plan| plan.cursor.clone()).collect::<Vec<_>>();
        for frame in 0..frames {
            if !guard.is_current() || cancel.is_cancelled() {
                break;
            }
            self.stamp += 1;
            let instant = present + Duration::from_nanos(frame_nanos(frame as u64, rate));
            for (plan, clock) in self.plans.iter_mut().zip(&mut clocks) {
                let Ok(position) = clock.sample_at(instant) else {
                    continue;
                };
                if !clock.is_playing() {
                    continue;
                }
                plan.visit(position, |file, local, weight| {
                    let Some(position) = file.position(local).filter(|_| file.contents.is_current()) else {
                        return;
                    };
                    let lanes = file
                        .routing
                        .destinations
                        .map(|id| id.and_then(|id| outputs.get(&id).copied()));
                    if lanes == [None, None] {
                        return;
                    }
                    let Some(reader) = reader(&mut self.readers, file, &self.root, self.stamp, capacity) else {
                        return;
                    };
                    if reader.target_gain != file.routing.gain {
                        reader.target_gain = file.routing.gain;
                        reader
                            .gain
                            .set_target(reader.target_gain.to_linear(), (rate / 100).max(1));
                    }
                    let gain = reader.gain.next_gain() * weight;
                    let pcm = reader.head.sample(&reader.path, reader.track, position, rate, || {
                        let cancel = cancel.clone();
                        let source = file.contents.clone();
                        let project = guard.clone();
                        move || cancel.is_cancelled() || !source.is_current() || !project.is_current()
                    });
                    if let Ok(Some((left, right))) = pcm {
                        for (lane, sample) in lanes.into_iter().zip([left, right]) {
                            if let Some(lane) = lane {
                                output[lane * frames + frame] += sample * gain;
                            }
                        }
                    }
                });
            }
        }
        self.readers.retain(|_, r| r.stamp >= first);
    }
}

fn reader<'a>(
    readers: &'a mut HashMap<Vec<Uuid>, Reader>,
    file: &File,
    root: &Path,
    stamp: u64,
    capacity: usize,
) -> Option<&'a mut Reader> {
    let path = file.path.as_slice();
    if !readers
        .get(path)
        .is_some_and(|r| r.generation == file.generation && r.track == file.track && r.contents.is_current())
    {
        readers.remove(path);
        if readers.len() >= capacity {
            let oldest = readers
                .iter()
                .filter(|(_, r)| r.stamp < stamp)
                .min_by_key(|(_, r)| r.stamp)?
                .0
                .clone();
            readers.remove(&oldest);
        }
        readers.insert(
            path.to_vec(),
            Reader {
                generation: file.generation,
                track: file.track,
                contents: file.contents.clone(),
                path: file.locator.resolve(root),
                head: Head::default(),
                gain: GainSmoother::settled(file.routing.gain.to_linear()),
                target_gain: file.routing.gain,
                stamp,
            },
        );
    }
    let reader = readers.get_mut(path)?;
    reader.stamp = stamp;
    Some(reader)
}
