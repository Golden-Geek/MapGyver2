//! One relative pattern timeline per scene, sampled by the renderer and viewport.
use super::super::{FOLDER, camera, trajectory::Trajectory};
use crate::app::{AppEngine, AppNode};
use golden_core::{
    events::{EventFrame, EventKind},
    node::{NodeId, NodeUuid},
    parameter::ParamValue,
    process_ctx::ProcessTreeSnapshot,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use ts_rs::TS;

#[derive(Clone, Copy, Debug, Default)]
pub(in crate::media::particle) struct Clock {
    anchor: f64,
    elapsed: f64,
    paused: bool,
}

impl Clock {
    fn at(self, now: f64) -> f64 {
        self.elapsed + if self.paused { 0.0 } else { (now - self.anchor).max(0.0) }
    }

    fn configure(&mut self, now: f64, paused: bool, reset: bool) {
        self.elapsed = if reset { 0.0 } else { self.at(now) };
        self.anchor = now;
        self.paused = paused;
    }

    /// Translate a motion anchor to the renderer's show clock. When held, ship
    /// a constant phase so that presentation-only frames cannot move the pattern.
    #[cfg(particle_gpu)]
    pub(in crate::media::particle) fn raster(self, motion: Trajectory<1>, now: f64, show: f64) -> Trajectory<1> {
        let time = self.at(now);
        if self.paused {
            return Trajectory {
                phase: motion.phase_at(time),
                ..Default::default()
            };
        }
        let mut sample = motion.rebased(time);
        sample.anchor = show + (sample.anchor - time);
        sample
    }
}

#[derive(Debug, Default)]
pub(in crate::media::particle) struct Animation {
    #[cfg_attr(not(particle_gpu), allow(dead_code))]
    pub clock: Clock,
    patterns: HashMap<NodeUuid, (bool, Trajectory<1>)>,
    watched: HashSet<NodeId>,
    reset: [Option<NodeId>; 2],
}

impl Animation {
    pub(in crate::media::particle) fn changed(&self, frame: &EventFrame) -> bool {
        frame.iter().any(|event| match event.kind {
            EventKind::ParamChanged { param, .. } => self.watched.contains(&param),
            EventKind::MetaChanged { ref patch, .. } => patch.enabled.is_some(),
            EventKind::ChildAdded { .. }
            | EventKind::ChildRemoved { .. }
            | EventKind::ChildMoved { .. }
            | EventKind::ChildReplaced { .. } => true,
            _ => false,
        })
    }

    pub(in crate::media::particle) fn sync(
        &mut self,
        tree: &ProcessTreeSnapshot,
        scene: NodeId,
        settings: NodeId,
        frame: Option<&EventFrame>,
        now: f64,
    ) {
        let read = |key| {
            tree.find_child_by_decl_id(settings, "simulation")
                .and_then(|folder| tree.find_child_by_decl_id(folder, key))
        };
        let paused = read("simulation/paused");
        self.reset = [read("simulation/reset"), read("simulation/capacity")];
        let restart = frame.is_some_and(|frame| {
            frame.iter().any(|event| {
            matches!(event.kind, EventKind::ParamChanged { param, .. } if self.reset.contains(&Some(param)))
        })
        });
        let paused_value = paused
            .and_then(|id| tree.node(id))
            .is_some_and(|node| node.param_value == Some(ParamValue::Bool(true)));
        self.clock.configure(now, paused_value, restart);
        let at = self.clock.at(now);
        self.watched.clear();
        self.watched.extend(self.reset.into_iter().flatten().chain(paused));
        let mut old = if restart {
            HashMap::new()
        } else {
            std::mem::take(&mut self.patterns)
        };
        self.patterns.clear();

        let mut folders = vec![scene];
        while let Some(folder) = folders.pop() {
            for group_id in tree.child_ids_slice(folder) {
                let Some(group) = tree.node(*group_id) else { continue };
                if group.node_type == FOLDER {
                    folders.push(*group_id);
                    continue;
                }
                if !super::is_group(&group.node_type) {
                    continue;
                }
                for pattern in tree
                    .child_ids_slice(*group_id)
                    .iter()
                    .filter_map(|&id| tree.node(id))
                    .filter(|node| matches!(node.node_type.as_str(), super::PATTERN | super::PATTERN_LAYER))
                {
                    let read = |key| tree.find_child_by_decl_id(pattern.id, key).and_then(|id| tree.node(id));
                    let Some(speed) = read("speed") else { continue };
                    let fade = read("animation_fade_time");
                    self.watched.insert(speed.id);
                    self.watched.extend(fade.map(|node| node.id));
                    let number = |value: &Option<ParamValue>| match value {
                        Some(ParamValue::Float(value)) => *value,
                        _ => 0.0,
                    };
                    let (was_enabled, motion) = old.remove(&pattern.uuid).unwrap_or_default();
                    let rate = [number(&speed.param_value).clamp(-1.0e6, 1.0e6)];
                    let fade = fade.map_or(0.0, |node| number(&node.param_value));
                    // Hiding a group stops its contribution to the scene. The
                    // speed toggle alone controls the authored motion phase.
                    let enabled = speed.locally_enabled;
                    self.patterns.insert(
                        pattern.uuid,
                        (enabled, motion.retarget(at, was_enabled, enabled, rate, fade)),
                    );
                }
            }
        }
    }

    #[cfg(particle_gpu)]
    pub(in crate::media::particle) fn motion(&self, pattern: NodeUuid) -> Trajectory<1> {
        self.patterns
            .get(&pattern)
            .map(|(_, motion)| *motion)
            .unwrap_or_default()
    }

    fn sample(&self, now: f64) -> ParticlePatternPreview {
        let at = self.clock.at(now);
        let mut moving = false;
        let mut phases = Vec::with_capacity(self.patterns.len());
        for (&pattern, &(_, motion)) in &self.patterns {
            moving |= !self.clock.paused
                && (motion.speed[0] != 0.0
                    || (motion.fade < 0.0 || motion.initial_speed[0] != 0.0) && at - motion.anchor < motion.fade.abs());
            phases.push(ParticlePatternPhase {
                pattern,
                offset: motion.phase_at(at)[0],
            });
        }
        phases.sort_unstable_by_key(|sample| sample.pattern.0.as_u128());
        ParticlePatternPreview { moving, phases }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct ParticlePatternPhase {
    #[ts(type = "string")]
    pub pattern: NodeUuid,
    pub offset: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct ParticlePatternPreview {
    pub moving: bool,
    pub phases: Vec<ParticlePatternPhase>,
}

pub(in crate::media) fn inspect(engine: &AppEngine, scene: NodeUuid) -> Option<ParticlePatternPreview> {
    let AppNode::ParticleScene(scene) = engine.nodes.get(engine.node_id_by_uuid(scene)?)? else {
        return None;
    };
    Some(scene.pattern_animation.sample(camera::now()))
}
