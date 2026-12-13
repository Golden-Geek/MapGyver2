//! One continuous output-camera trajectory for the renderers and editor.
use super::{CameraNode, trajectory::Trajectory};
use crate::app::{AppEngine, AppNode};
use golden_core::node::NodeUuid;
use serde::{Deserialize, Serialize};
use std::{collections::VecDeque, sync::OnceLock, time::Instant};
use ts_rs::TS;

const HISTORY_SECONDS: u32 = 6;
pub(super) const HISTORY_HZ: u32 = 40;
// Allow timestamp jitter and samples from edits, but drop duplicate catch-up ticks.
const MIN_SAMPLE_INTERVAL: f64 = 0.5 / HISTORY_HZ as f64;
const MAX_SAMPLES: usize = (2 * HISTORY_SECONDS * HISTORY_HZ + 1) as usize;
type Point = [f64; 3];

pub(in crate::media) fn now() -> f64 {
    static ORIGIN: OnceLock<Instant> = OnceLock::new();
    ORIGIN.get_or_init(Instant::now).elapsed().as_secs_f64()
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Rig {
    eye: Point,
    target: Point,
    pan: f64,
    tilt: f64,
}

impl Rig {
    pub(super) fn read(camera: &CameraNode) -> Self {
        let eye = camera.position.get();
        let target = camera.target_position.get();
        Self {
            eye: [eye.x, eye.y, eye.z],
            target: [target.x, target.y, target.z],
            pan: camera.pan.get().rem_euclid(360.0),
            tilt: camera.tilt.get().rem_euclid(360.0),
        }
    }

    pub(super) fn pose(self, [pan, tilt]: [f64; 2]) -> (Point, [Point; 3], f64) {
        let [x, y, z] = std::array::from_fn(|i| self.target[i] - self.eye[i]);
        let horizontal = x.hypot(z);
        let distance = horizontal.hypot(y);
        // Keep a finite, deterministic forward axis if the target coincides with the eye.
        let yaw = if horizontal > 0.0 { x.atan2(z) } else { 0.0 };
        let pitch = if distance > 0.0 { y.atan2(horizontal) } else { 0.0 };
        let (sy, cy) = yaw.sin_cos();
        let (sp, cp) = pitch.sin_cos();
        let basis = [[cy, 0.0, -sy], [-sy * sp, cp, -cy * sp], [sy * cp, sp, cy * cp]];
        let (sp, cp) = (self.pan + pan * 360.0).to_radians().sin_cos();
        let (st, ct) = (self.tilt + tilt * 360.0).to_radians().sin_cos();
        let yaw = |[x, y, z]: Point| [cp * x + sp * z, y, cp * z - sp * x];
        let [right, up, forward] = basis.map(yaw);
        let next_forward = std::array::from_fn(|i| ct * forward[i] + st * up[i]);
        let next_up = std::array::from_fn(|i| ct * up[i] - st * forward[i]);
        let next_eye = std::array::from_fn(|i| self.target[i] - next_forward[i] * distance);
        (next_eye, [right, next_up, next_forward], distance)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct ParticleCameraHistoryPoint {
    pub position: Point,
    pub age: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct ParticleCameraPreview {
    pub active: bool,
    pub phase: [f64; 3],
    pub speed: [f64; 3],
    pub initial_speed: [f64; 3],
    pub fade: f64,
    pub elapsed: f64,
    pub history: Vec<ParticleCameraHistoryPoint>,
}

#[derive(Debug, Default)]
pub(super) struct Orbit {
    rig: Rig,
    enabled: bool,
    motion: Trajectory<3>,
    history: VecDeque<(f64, Point)>,
}

impl Orbit {
    pub(super) fn configure(&mut self, now: f64, rig: Rig, enabled: bool, degrees: [f64; 3], fade: f64) {
        let speed = degrees.map(|value| (value / 360.0).clamp(-1.0e6, 1.0e6));
        let changed = self.enabled != enabled || (enabled && self.motion.speed != speed);
        let was_moving = self.is_moving();
        if changed {
            self.motion = self.motion.retarget(now, self.enabled, enabled, speed, fade);
            self.enabled = enabled;
        }
        if changed || rig != self.rig {
            self.rig = rig;
            if self.enabled || was_moving || self.is_moving() {
                self.record(now);
            }
        }
    }

    pub(super) fn is_moving(&self) -> bool {
        self.motion.fade < 0.0 || self.motion.speed != [0.0; 3] || self.motion.initial_speed != [0.0; 3]
    }

    pub(super) fn record(&mut self, now: f64) {
        let was_returning = self.motion.fade < 0.0;
        if self.motion.fade != 0.0 && now - self.motion.anchor >= self.motion.fade.abs() {
            self.motion = self.motion.rebased(now);
        }
        if self
            .history
            .back()
            .is_some_and(|(previous, _)| now - previous < MIN_SAMPLE_INTERVAL)
            && !(was_returning && self.motion.fade == 0.0)
        {
            return;
        }
        while self
            .history
            .front()
            .is_some_and(|(time, _)| now - time > f64::from(HISTORY_SECONDS))
            || self.history.len() >= MAX_SAMPLES
        {
            self.history.pop_front();
        }
        let [pan, tilt, _] = self.motion.phase_at(now);
        let position = self.rig.pose([pan, tilt]).0;
        self.history.push_back((now, position));
    }

    #[cfg(particle_gpu)]
    pub(super) fn motion(&self) -> Trajectory<3> {
        self.motion
    }

    pub(super) fn preview(&self, now: f64) -> Option<ParticleCameraPreview> {
        let motion = self.motion.rebased(now);
        let active = self.enabled || motion.fade < 0.0;
        let history: Vec<_> = self
            .history
            .iter()
            .filter_map(|(time, position)| {
                let age = now - time;
                (age <= f64::from(HISTORY_SECONDS)).then_some(ParticleCameraHistoryPoint {
                    position: *position,
                    age,
                })
            })
            .collect();
        if !active && history.len() < 2 {
            return None;
        }
        Some(ParticleCameraPreview {
            active,
            phase: motion.phase,
            speed: motion.speed,
            initial_speed: motion.initial_speed,
            fade: motion.fade,
            elapsed: (now - motion.anchor).max(0.0),
            history,
        })
    }
}

pub(in crate::media) fn inspect(engine: &AppEngine, camera: NodeUuid) -> Option<ParticleCameraPreview> {
    let AppNode::ParticleCamera(camera) = engine.nodes.get(engine.node_id_by_uuid(camera)?)? else {
        return None;
    };
    camera.orbit.preview(now())
}

#[cfg(test)]
#[path = "tests/camera.rs"]
mod tests;
