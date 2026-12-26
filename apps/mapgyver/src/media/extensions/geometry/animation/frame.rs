//! Compile typed track bindings once. Frame sampling only reads immutable values,
//! and uses the same contribution rules as paused, nested and exported samples.
use super::super::{Data, VIEW_SLOTS, vector};
use super::*;
use golden_core::parameter::{ParameterConstraints, prepare_param_value_for_target_owned};
use golden_time::TimeSnapshot;
use golden_timeline::{extensions::PreparedBlockFade, nodes::PlaybackCursor};
use golden_video::{
    TextureDescriptor,
    image::{FrameImageSource, ImageData},
    procedure::ProcedureFrameParameters,
};
use std::{num::NonZeroU64, sync::Arc, time::Duration};

struct Lane {
    slots: Vec<usize>,
    base: ParamValue,
    constraints: ParameterConstraints,
    motion: TimedValues,
}

pub(super) struct TimedValues {
    pub(super) layer: Contributions,
    pub(super) segments: HashMap<NodeId, Segment>,
}
impl TimedValues {
    pub(super) fn retained_bytes(&self) -> usize {
        let mut bytes = size_of::<Self>();
        for segment in self.segments.values() {
            let keys = segment
                .progress
                .iter()
                .chain(segment.adjustments.iter().flatten().flatten())
                .map(|curve| curve.key_count())
                .sum::<usize>();
            bytes = bytes.saturating_add(2 * size_of::<Segment>() + size_of::<Track>() * 4 + keys * 512);
        }

        bytes
    }

    pub(super) fn compile(
        engine: &AppEngine,
        entries: Vec<Track>,
        base: &ParamValue,
        progress: Option<&Path>,
        fixed: bool,
        curves: &OnceCell<Arc<ProcessTreeSnapshot>>,
    ) -> Result<Self, String> {
        let lanes = Lanes::from_value(base).ok_or("Invalid animation base")?;
        let layer = Contributions::new(entries)?;
        let segments = layer
            .entries
            .iter()
            .map(|track| {
                compile_segment(engine, track, curves, &lanes, progress, fixed).map(|segment| (track.row, segment))
            })
            .collect::<Result<_, _>>()?;
        Ok(Self { layer, segments })
    }
    pub(super) fn sample(
        &self,
        at: u64,
        base: &ParamValue,
        fade: Option<&PreparedBlockFade>,
        active: &mut Vec<golden_timeline::BlockSample>,
    ) -> Result<Option<ParamValue>, String> {
        contribute(at, base, &self.layer, fade, active, |track, t| {
            Ok(self.segments[&track.row].sample(t))
        })
    }
}

impl Lane {
    fn value(
        &self,
        at: u64,
        fade: Option<&PreparedBlockFade>,
        active: &mut Vec<golden_timeline::BlockSample>,
    ) -> Option<ParamValue> {
        let value = self.motion.sample(at, &self.base, fade, active).ok()??;
        prepare_param_value_for_target_owned(value, &self.base, &self.constraints).ok()
    }
}

enum Timing {
    Live(PlaybackCursor),
    Nested(sequence::instances::LiveSequence),
    #[cfg(browser_preview)]
    Recording {
        duration: u64,
        looping: bool,
    },
}

pub(in crate::media::extensions::geometry) struct Motion {
    owner: NodeId,
    clock: Arc<FrameClock>,
    timing: Timing,
    fps: u32,
    fade: Option<PreparedBlockFade>,
    uniforms: Vec<Lane>,
    rows: Vec<Lane>,
    retained: usize,
    graph: Option<GraphFrames>,
}

impl PartialEq for Motion {
    fn eq(&self, other: &Self) -> bool {
        self.owner == other.owner
            && Arc::ptr_eq(&self.clock, &other.clock)
            && match (&self.timing, &other.timing) {
                (Timing::Nested(a), Timing::Nested(b)) => a.shares_path(b),
                (Timing::Nested(_), _) | (_, Timing::Nested(_)) => false,
                _ => true,
            }
            && match (&self.graph, &other.graph) {
                (Some(a), Some(b)) => Arc::ptr_eq(&a.compiled, &b.compiled) && a.inputs == b.inputs,
                (None, None) => true,
                _ => false,
            }
    }
}
impl std::fmt::Debug for Motion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Motion")
            .field("owner", &self.owner)
            .finish_non_exhaustive()
    }
}

impl Binding {
    pub(in crate::media::extensions::geometry) fn compile_motion(
        &self,
        engine: &AppEngine,
        layout: &Layout,
        root: NodeId,
        playback: &Playback<'_>,
        samples: &Samples,
    ) -> Result<Option<Arc<Motion>>, String> {
        let Some(mut motion) = Motion::start(engine, playback, None)? else {
            return Ok(None);
        };
        let timeline = sequence::sequence_node(engine, playback.owner)?;
        let tracks = self.tracks(engine, layout, root, timeline, false)?;
        let mut slots: HashMap<NodeId, (bool, Vec<usize>)> = HashMap::new();
        let mut record = |scope, path: &Path, uniform, index| {
            if let Some(id) = live_field(engine, scope, path)
                && tracks.contains_key(&id)
            {
                slots.entry(id).or_insert_with(|| (uniform, Vec::new())).1.push(index);
            }
        };
        for (i, path) in layout.uniforms.iter().enumerate() {
            record(root, path, true, i + VIEW_SLOTS);
        }
        if let Some(collection) = layout
            .collection
            .as_ref()
            .and_then(|path| live_field(engine, root, path))
        {
            for (row, item) in engine
                .authored_collection_rows(collection)
                .filter(|n| n.node_data().effective_enabled)
                .enumerate()
            {
                for (i, path) in layout.fields.iter().enumerate() {
                    record(item.id(), path, false, row * layout.fields.len() + i);
                }
            }
        }
        for (id, entries) in tracks {
            let Some((uniform, slots)) = slots.remove(&id) else {
                continue;
            };
            let lane = self.compile_lane(engine, id, slots, entries, playback, samples.get(&id).cloned())?;
            motion.retained += lane.motion.retained_bytes();
            motion.retained += 2 * size_of::<Lane>() + lane.slots.capacity() * size_of::<usize>();
            if uniform {
                motion.uniforms.push(lane);
            } else {
                motion.rows.push(lane);
            }
        }
        motion.mark_transport(engine)?;
        Ok(Some(Arc::new(motion)))
    }

    fn compile_lane(
        &self,
        engine: &AppEngine,
        id: NodeId,
        slots: Vec<usize>,
        entries: Vec<Track>,
        playback: &Playback<'_>,
        base: Option<ParamValue>,
    ) -> Result<Lane, String> {
        let field = engine
            .nodes
            .get(id)
            .and_then(Node::engine_process_tree_parameter_state)
            .ok_or("Missing animation field")?;
        let base = base.unwrap_or(field.value);
        let motion = TimedValues::compile(
            engine,
            entries,
            &base,
            self.progress.as_ref(),
            self.blend.is_some(),
            playback.curves,
        )?;
        Ok(Lane {
            slots,
            base,
            constraints: field.constraints,
            motion,
        })
    }

    /// Sample a short window on the current transport clock. Reuse the compiled
    /// curves across the window, and send only transforms the editor can display.
    pub(super) fn preview_window(
        &self,
        engine: &AppEngine,
        timeline: &golden_timeline::nodes::SequenceNode,
        mut tracks: HashMap<NodeId, Vec<Track>>,
        requested: &HashSet<NodeId>,
        playback: &Playback<'_>,
    ) -> Result<(u64, Samples, serde_json::Value), String> {
        const SAMPLES: usize = 31;
        const RATE: u32 = 30;
        let lanes = requested
            .iter()
            .filter_map(|id| tracks.remove(id).map(|entries| (*id, entries)))
            .map(|(id, entries)| {
                self.compile_lane(engine, id, Vec::new(), entries, playback, None)
                    .map(|lane| (id, lane))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let fade = prepare_block_fade(engine).ok();
        let mut active = Vec::new();
        let now = Instant::now();
        let at = sequence::sample_position(timeline, None, now)?;
        let frames = (0..SAMPLES)
            .map(|index| {
                let time = now + Duration::from_secs_f64(index as f64 / f64::from(RATE));
                let position = sequence::sample_position(timeline, None, time)?;
                Ok(lanes
                    .iter()
                    .filter_map(|(id, lane)| {
                        lane.value(position, fade.as_ref(), &mut active)
                            .map(|value| (*id, value))
                    })
                    .collect::<Samples>())
            })
            .collect::<Result<Vec<_>, String>>()?;
        let sent = Instant::now();
        let window = serde_json::json!({
            "rate": RATE,
            "frames": frames,
            "ageMs": sent.duration_since(now).as_secs_f64()*1000.,
            "processingMs": sent.duration_since(playback.observed).as_secs_f64()*1000.,
        });
        Ok((at, frames.into_iter().next().unwrap_or_default(), window))
    }
}

struct GraphFrames {
    compiled: Arc<pose::Compiled>,
    inputs: Samples,
    last: std::sync::Mutex<Option<(u64, Arc<pose::Draw>)>>,
}

impl GraphFrames {
    fn sample(&self, at_ns: u64, timing: &Timing) -> Option<Arc<pose::Draw>> {
        let mut last = self.last.lock().ok()?;
        if let Some((at, frame)) = last.as_ref()
            && *at == at_ns
        {
            return Some(frame.clone());
        }
        let clock = match timing {
            Timing::Live(_) => pose::Clock::Playback,
            Timing::Nested(_) => pose::Clock::Nested,
            #[cfg(browser_preview)]
            Timing::Recording { .. } => pose::Clock::Recording,
        };
        let draw = Arc::new(
            self.compiled
                .draw(
                    pose::Sample {
                        at_ns,
                        clock,
                        view: None,
                    },
                    &self.inputs,
                    &Samples::new(),
                )
                .ok()?,
        );
        *last = Some((at_ns, draw.clone()));
        Some(draw)
    }
}

impl Motion {
    fn start(
        engine: &AppEngine,
        playback: &Playback<'_>,
        live_block: Option<Arc<sequence::instances::LiveBlock>>,
    ) -> Result<Option<Self>, String> {
        let Some(clock) = &playback.clock else { return Ok(None) };
        if playback.export || (playback.parent.is_some() && live_block.is_none()) {
            return Ok(None);
        }
        let timeline = sequence::sequence_node(engine, playback.owner)?;
        if !timeline.node_data().effective_enabled {
            return Ok(None);
        }
        let timing = match (clock.as_ref(), live_block) {
            (FrameClock::Live(_), Some(parent)) => {
                Timing::Nested(sequence::instances::LiveSequence::nested(timeline, parent)?)
            }
            (FrameClock::Live(_), None) => {
                let Some(cursor) = timeline.playback_cursor().filter(PlaybackCursor::is_playing) else {
                    return Ok(None);
                };
                Timing::Live(cursor)
            }
            #[cfg(browser_preview)]
            (FrameClock::Recording, _) => {
                let score = timeline.compile(Vec::new())?;
                Timing::Recording {
                    duration: score.duration(),
                    looping: score.looping,
                }
            }
        };
        let retained = size_of::<Motion>()
            + match &timing {
                Timing::Nested(clock) => clock.retained_bytes(),
                _ => 0,
            };
        Ok(Some(Motion {
            graph: None,
            owner: playback.owner,
            clock: clock.clone(),
            timing,
            fps: timeline.fps(),
            fade: prepare_block_fade(engine).ok(),
            uniforms: Vec::new(),
            rows: Vec::new(),
            retained,
        }))
    }

    fn mark_transport(&self, engine: &AppEngine) -> Result<(), String> {
        let timeline = sequence::sequence_node(engine, self.owner)?;
        if matches!(self.timing, Timing::Live(_))
            && let Some(crate::app::AppNode::Media(media)) = engine.nodes.get(self.owner)
            && let Some(param) =
                children(engine, timeline.id()).find(|n| n.node_data().meta.decl_id.0.as_str() == "position_ms")
        {
            let _ = media.sampled_transport.set((timeline.id(), param.id()));
        }

        Ok(())
    }

    pub(in crate::media::extensions::geometry) fn graph(
        engine: &AppEngine,
        playback: &Playback<'_>,
        compiled: Arc<pose::Compiled>,
        inputs: &Samples,
    ) -> Result<Option<Arc<Self>>, String> {
        let Some(mut motion) = Self::start(engine, playback, playback.live_block.clone())? else {
            return Ok(None);
        };
        motion.retained += compiled.retained_bytes() + 2 * inputs.capacity() * size_of::<(NodeId, ParamValue)>();
        motion.graph = Some(GraphFrames {
            compiled,
            inputs: inputs.clone(),
            last: Default::default(),
        });
        motion.mark_transport(engine)?;
        Ok(Some(Arc::new(motion)))
    }

    fn position(&self, time: TimeSnapshot) -> Option<(u64, u64)> {
        let fps = u128::from(self.fps);
        let at = match &self.timing {
            Timing::Live(cursor) => cursor.clone().sample_at(self.live_instant(time, self.fps)?).ok()?,
            Timing::Nested(sequence) => sequence.sample_at(self.live_instant(time, sequence.root_fps())?)?,
            #[cfg(browser_preview)]
            Timing::Recording { duration, looping } => {
                // A manual frame-perfect take starts at zero. Read the actual
                // recorder timestamp, even if the timeline uses a different rate.
                let elapsed = u64::try_from(time.show_position().as_nanos()).ok()?;
                let at = if *looping {
                    elapsed % duration
                } else {
                    elapsed.min(*duration)
                };
                // Preserve subframe samples, just as a single-channel export does.
                // Two recorder ticks can land inside one timeline frame.
                return Some((at, at));
            }
        };
        let frame = (u128::from(at) * fps + fps / 2) / 1_000_000_000;
        Some((frame as u64, ((frame * 1_000_000_000 + fps / 2) / fps) as u64))
    }

    fn live_instant(&self, time: TimeSnapshot, fps: u32) -> Option<Instant> {
        // All views in the capture share one anchor. Use the root cadence
        // before following cues, nested clips and per-Sequence frame rates.
        let FrameClock::Live(origin) = self.clock.as_ref() else {
            return None;
        };
        let fps = u128::from(fps);
        let now = time.monotonic().as_nanos();
        let &(anchor, start) = origin.get_or_init(|| (Instant::now(), now));
        let elapsed = (u128::from(now.saturating_sub(start)) * fps + 500_000_000) / 1_000_000_000;
        let ns = u64::try_from((elapsed * 1_000_000_000 + fps / 2) / fps).ok()?;
        anchor.checked_add(Duration::from_nanos(ns))
    }

    fn write(&self, at: u64, lanes: &[Lane], out: &mut [[f32; 4]]) {
        let mut active = Vec::new();
        for lane in lanes {
            if let Some(value) = lane
                .value(at, self.fade.as_ref(), &mut active)
                .as_ref()
                .and_then(vector)
            {
                for &slot in &lane.slots {
                    out[slot] = value;
                }
            }
        }
    }
}

impl ProcedureFrameParameters for Motion {
    fn apply(&self, time: TimeSnapshot, parameters: &mut [[f32; 4]]) {
        if let Some((_, at)) = self.position(time) {
            if let Some(graph) = &self.graph {
                // Preserve the per-view selector and projection prefix.
                parameters[VIEW_SLOTS - 1][1] = 0.;
                if let Some(draw) = graph.sample(at, &self.timing) {
                    parameters[VIEW_SLOTS - 1][1] = draw.ids.len() as f32;
                    parameters[VIEW_SLOTS..].copy_from_slice(&draw.uniforms);
                }
            } else {
                self.write(at, &self.uniforms, parameters);
            }
        }
    }
    fn retained_bytes(&self) -> usize {
        self.retained
    }
}

pub(in crate::media::extensions::geometry) struct Rows {
    pub(in crate::media::extensions::geometry) motion: Arc<Motion>,
    pub(in crate::media::extensions::geometry) data: Arc<Data>,
    pub(in crate::media::extensions::geometry) descriptor: TextureDescriptor,
}
impl FrameImageSource for Rows {
    fn sample(&self, time: TimeSnapshot) -> Option<(NonZeroU64, Arc<ImageData>)> {
        let (key, at) = self.motion.position(time)?;
        let mut bytes: Vec<u8> = if let Some(graph) = &self.motion.graph {
            let frame = graph.sample(at, &self.motion.timing)?;
            frame.rows.iter().flatten().flat_map(|x| x.to_le_bytes()).collect()
        } else {
            let mut rows = self.data.values.clone();
            self.motion.write(at, &self.motion.rows, &mut rows);
            rows.iter().flatten().flat_map(|x| x.to_le_bytes()).collect()
        };
        if bytes.len() > self.data.values.len() * 16 {
            return None;
        }
        bytes.resize(self.data.values.len() * 16, 0);
        let image = ImageData::new(self.descriptor, bytes).ok()?;
        Some((NonZeroU64::new(key.checked_add(1)?)?, Arc::new(image)))
    }
    fn retained_bytes(&self) -> usize {
        size_of::<Self>() + self.motion.retained + self.data.values.capacity() * 16 + self.data.parameters.len() * 16
    }
}
