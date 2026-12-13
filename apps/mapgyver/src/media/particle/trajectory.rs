//! Cyclic animation in turns for Output Camera pan, tilt and roll and group pattern phase.

fn wrap(angle: f64) -> f64 {
    angle - angle.round()
}

fn ramp_weights(elapsed: f64, duration: f64) -> (f64, f64) {
    if duration == 0.0 {
        return (elapsed, 0.0);
    }
    let t = elapsed.min(duration);
    let u = t / duration;
    let ramp = t * u * u * (1.0 - 0.5 * u);
    (ramp + (elapsed - t), t - ramp)
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Trajectory<const N: usize> {
    pub(super) anchor: f64,
    pub(super) phase: [f64; N],
    pub(super) speed: [f64; N],
    pub(super) initial_speed: [f64; N],
    /// Positive blends into cruise speed. Negative eases to the authored pose.
    pub(super) fade: f64,
}

impl<const N: usize> Default for Trajectory<N> {
    fn default() -> Self {
        Self {
            anchor: 0.0,
            phase: [0.0; N],
            speed: [0.0; N],
            initial_speed: [0.0; N],
            fade: 0.0,
        }
    }
}

impl<const N: usize> Trajectory<N> {
    /// Keep the nearest equivalent home angle, but limit how far high outgoing
    /// speed can carry the camera away before it turns back.
    fn momentum_duration(self) -> f64 {
        let duration = -self.fade;
        let fastest = self.initial_speed.iter().map(|speed| speed.abs()).fold(0.0, f64::max);
        duration.min(0.25 / fastest)
    }

    pub(super) fn phase_at(self, now: f64) -> [f64; N] {
        let elapsed = (now - self.anchor).max(0.0);
        if self.fade < 0.0 {
            let u = (elapsed / -self.fade).min(1.0);
            let duration = self.momentum_duration();
            let t = elapsed.min(duration);
            let v = t / duration;
            let home = (1.0 - u).powi(2) * (1.0 + 2.0 * u);
            let drift = t * (1.0 - v).powi(2);
            return std::array::from_fn(|i| wrap(self.phase[i] * home + self.initial_speed[i] * drift));
        }
        let (time, drift) = ramp_weights(elapsed, self.fade);
        std::array::from_fn(|i| wrap(self.phase[i] + wrap(self.speed[i] * time) + wrap(self.initial_speed[i] * drift)))
    }

    pub(super) fn velocity_at(self, now: f64) -> [f64; N] {
        let elapsed = (now - self.anchor).max(0.0);
        if self.fade == 0.0 {
            return self.speed;
        }
        let u = (elapsed / self.fade.abs()).min(1.0);
        if self.fade < 0.0 {
            let v = (elapsed / self.momentum_duration()).min(1.0);
            let home = -6.0 * u * (1.0 - u) / -self.fade;
            let drift = (1.0 - v) * (1.0 - 3.0 * v);
            return std::array::from_fn(|i| self.phase[i] * home + self.initial_speed[i] * drift);
        }
        let blend = u * u * (3.0 - 2.0 * u);
        std::array::from_fn(|i| self.initial_speed[i] * (1.0 - blend) + self.speed[i] * blend)
    }

    pub(super) fn rebased(self, now: f64) -> Self {
        if now - self.anchor < self.fade.abs() {
            self
        } else {
            Self {
                anchor: now,
                phase: self.phase_at(now),
                speed: self.speed,
                ..Self::default()
            }
        }
    }

    pub(super) fn retarget(self, now: f64, was_enabled: bool, enabled: bool, speed: [f64; N], fade: f64) -> Self {
        if was_enabled == enabled && (!enabled || self.speed == speed) {
            return self;
        }
        if was_enabled == enabled {
            let mut motion = self.rebased(now);
            let (time, _) = ramp_weights((now - motion.anchor).max(0.0), motion.fade);
            motion.phase = std::array::from_fn(|i| wrap(motion.phase[i] + wrap((motion.speed[i] - speed[i]) * time)));
            motion.speed = speed;
            return motion;
        }
        let phase = self.phase_at(now);
        let fade = if fade == 0.0 {
            0.0
        } else {
            fade.clamp(f64::from(f32::MIN_POSITIVE), f64::from(f32::MAX))
        };
        let initial_speed = self.velocity_at(now);
        if enabled {
            Self {
                anchor: now,
                phase,
                speed,
                initial_speed: if fade > 0.0 { initial_speed } else { [0.0; N] },
                fade,
            }
        } else if fade > 0.0 && (phase != [0.0; N] || initial_speed != [0.0; N]) {
            Self {
                anchor: now,
                // At the half-turn tie, choose the home phase in the direction of motion.
                phase: std::array::from_fn(|i| {
                    if phase[i].abs() == 0.5 && initial_speed[i] != 0.0 {
                        -0.5_f64.copysign(initial_speed[i])
                    } else {
                        phase[i]
                    }
                }),
                initial_speed,
                fade: -fade,
                ..Self::default()
            }
        } else {
            Self::default()
        }
    }
}

#[cfg(test)]
#[path = "tests/trajectory.rs"]
mod tests;
