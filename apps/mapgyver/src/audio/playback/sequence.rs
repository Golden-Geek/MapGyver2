//! Mix independently timed timeline blocks on the existing PCM producer.
use super::{BlockTime, source::Head};
use crate::media::sequence::audio::{Capture, File, Plan};
use golden_audio::{AudioChannelId, GainSmoother};
use golden_io::{RevisionGuard, WorkerCancellation};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::Instant,
};
use uuid::Uuid;

#[derive(Default)]
pub(super) struct Mix {
    plans: Vec<Playing>,
    readers: HashMap<Vec<Uuid>, Reader>,
    root: PathBuf,
    stamp: u64,
}

struct Playing {
    plan: Plan,
    previous_mix: Option<Plan>,
}

struct Reader {
    generation: Uuid,
    track: Option<usize>,
    contents: RevisionGuard,
    path: PathBuf,
    head: Head,
    gain_correction: GainSmoother,
    stamp: u64,
}

impl Mix {
    // Only transport discontinuities need to discard queued PCM. Authored content
    // takes effect at the next unwritten block so a drag cannot insert silence.
    pub(super) fn install(&mut self, capture: Capture, root: &Path) -> bool {
        let now = Instant::now();
        let root_changed = self.root != root;
        let mut previous = self
            .plans
            .drain(..)
            .map(|playing| (playing.plan.owner, playing))
            .collect::<HashMap<_, _>>();
        let mut discontinuous = root_changed && (!previous.is_empty() || !capture.plans.is_empty());
        for plan in capture.plans {
            let previous_mix = if let Some(Playing {
                plan: before,
                previous_mix,
            }) = previous.remove(&plan.owner)
            {
                let mut a = before.cursor.clone();
                let mut b = plan.cursor.clone();
                discontinuous |= a.sample_at(now) != b.sample_at(now) || a.is_playing() != b.is_playing();
                previous_mix.or_else(|| (!before.same_material(&plan)).then_some(before))
            } else {
                discontinuous = true;
                None
            };
            self.plans.push(Playing { plan, previous_mix });
        }
        if !root_changed {
            for owner in capture.pending_score {
                if let Some(playing) = previous.remove(&owner) {
                    self.plans.push(playing);
                }
            }
        }
        discontinuous |= !previous.is_empty();
        self.plans.sort_unstable_by_key(|playing| playing.plan.owner.0.0);
        if root_changed || self.plans.is_empty() {
            self.readers.clear();
        }
        self.root = root.into();
        if discontinuous {
            for playing in &mut self.plans {
                playing.previous_mix = None;
            }
            for reader in self.readers.values_mut() {
                reader.gain_correction = GainSmoother::settled(0.0);
            }
        }
        discontinuous
    }

    pub fn active(&self) -> bool {
        !self.plans.is_empty()
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn render(
        &mut self,
        output: &mut [f32],
        present: BlockTime,
        frames: usize,
        rate: u32,
        outputs: &HashMap<AudioChannelId, usize>,
        capacity: usize,
        guard: &RevisionGuard,
        cancel: &WorkerCancellation,
    ) {
        if capacity == 0 || outputs.is_empty() {
            self.readers.clear();
            for playing in &mut self.plans {
                playing.previous_mix = None;
            }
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
        let mut clocks = self
            .plans
            .iter()
            .map(|playing| playing.plan.cursor.clone())
            .collect::<Vec<_>>();
        for frame in 0..frames {
            if !guard.is_current() || cancel.is_cancelled() {
                break;
            }
            self.stamp += 1;
            let instant = present.at(frame);
            for (playing, clock) in self.plans.iter_mut().zip(&mut clocks) {
                let Ok(position) = clock.sample_at(instant) else {
                    continue;
                };
                if !clock.is_playing() {
                    continue;
                }
                let mut previous = if frame == 0 { playing.previous_mix.take() } else { None };
                let previous_gains = if let Some(previous) = &mut previous {
                    // Evaluate both gain graphs at the same sample. Ramp only the edit's
                    // difference, preserving the authored fades and evolving envelope.
                    let mut gains = HashMap::new();
                    previous.visit(position, |file, local, weight| {
                        if let Some(position) = file.position(local).filter(|_| file.contents.is_current()) {
                            gains.insert(file.path.as_slice(), (file, position, weight));
                        }
                    });
                    Some(gains)
                } else {
                    None
                };
                playing.plan.visit(position, |file, local, weight| {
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
                    let target = file.routing.gain.to_linear() * weight;
                    if let Some(&(old, old_position, old_weight)) = previous_gains
                        .as_ref()
                        .and_then(|gains| gains.get(file.path.as_slice()))
                        && old_position == position
                        && old.same_reader(file)
                        && old.routing.destinations == file.routing.destinations
                    {
                        let difference = old.routing.gain.to_linear() * old_weight - target;
                        if difference != 0.0 {
                            reader.gain_correction =
                                GainSmoother::settled(reader.gain_correction.current() + difference);
                            reader.gain_correction.set_target(0.0, (rate / 100).max(1));
                        }
                    }
                    let gain = (target + reader.gain_correction.next_gain()).max(0.0);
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
                gain_correction: GainSmoother::settled(0.0),
                stamp,
            },
        );
    }
    let reader = readers.get_mut(path)?;
    reader.stamp = stamp;
    Some(reader)
}
