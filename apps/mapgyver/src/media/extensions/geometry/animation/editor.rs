//! Viewport motion edits operate on the same bound tracks as output rendering.
//! Resolve all addresses and validate the entire gesture sample before enqueueing.
use super::{
    AppEngine, Layout, Mode, Node, NodeId, NodeUuid, ParamValue, Playback, Samples, Track, adjustments, angles,
    children, convert, quat, read, sequence,
};
use crate::{app::AppNode, media::extensions::active_source};
use golden_core::{edit::Edit, parameter::ParameterEventBehaviour};
use golden_timeline::{BlockLayer, extensions::prepare_block_fade, nodes::SequenceNode};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{cell::OnceCell, collections::HashSet, time::Instant};

pub(in crate::media::extensions::geometry) fn playing(engine: &AppEngine, timeline: &SequenceNode) -> bool {
    children(engine, timeline.id())
        .find(|n| n.node_data().meta.decl_id.0.as_str() == "playing")
        .is_some_and(|n| matches!(read(engine, n.id()), Some(ParamValue::Bool(true))))
}

pub(in crate::media::extensions) fn describe(
    engine: &AppEngine,
    owner: NodeId,
    root: NodeId,
    layout: &Layout,
    live: Option<&Value>,
) -> Result<Value, String> {
    let mut result = layout.describe();
    let (Some(animation), Some(_)) = (&layout.animation, &layout.spatial) else {
        return Ok(result);
    };
    let timeline = sequence::sequence_node(engine, owner)?;
    let now = Instant::now();
    let tracks = animation.tracks(engine, layout, root, timeline, false)?;
    let mut links: Vec<_> = tracks
        .iter()
        .flat_map(|(id, tracks)| tracks.iter().map(move |track| [track.clip, track.row, *id]))
        .collect();
    links.sort_unstable_by_key(|[clip, row, field]| (clip.0, row.0, field.0));
    let active = timeline.node_data().effective_enabled;
    let playing = active && playing(engine, timeline);
    let playback = Playback {
        graphs: &Default::default(),
        clock: None,
        owner,
        parent: None,
        live_block: None,
        export: false,
        observed: now,
        curves: &OnceCell::new(),
    };
    let (at, pose) = if let Some(fields) = live.filter(|_| playing) {
        let fields = fields
            .as_array()
            .filter(|fields| fields.len() <= 512)
            .ok_or("Too many live gizmo fields")?;
        let requested = fields
            .iter()
            .cloned()
            .map(serde_json::from_value)
            .collect::<Result<HashSet<NodeId>, _>>()
            .map_err(|error| error.to_string())?;
        let (at, pose, window) = animation.preview_window(engine, timeline, tracks, &requested, &playback)?;
        result["motionWindow"] = window;
        (at, pose)
    } else {
        let at = sequence::sample_position(timeline, None, now)?;
        let mut pose = Samples::new();
        if active {
            animation.sample_tracks(engine, tracks, playback, &mut pose)?;
        }
        (at, pose)
    };
    result["motion"] = json!({"sequence":timeline.node_data().meta.uuid,"at":at.to_string(),"fps":timeline.fps(),
        "playing":playing,"links":links,"pose":pose});
    Ok(result)
}

/// Sample independently of the transport, using its current frame by default.
/// Keep the requested source time as well as the frame-aligned result so that
/// a subsequent key uses exactly the same sampling path.
pub(in crate::media::extensions) fn frame_pose(
    engine: &AppEngine,
    owner: NodeId,
    root: NodeId,
    layout: &Layout,
    requested: Option<u64>,
) -> Result<(Samples, u64, u64), String> {
    let timeline = sequence::sequence_node(engine, owner)?;
    let now = Instant::now();
    let source = match requested {
        Some(ns) => ns,
        None => sequence::sample_position(timeline, None, now)?,
    };
    if source > timeline.compile(Vec::new())?.duration() {
        return Err("Choose a frame within the timeline".into());
    }
    let at = sequence::sample_position(timeline, Some(source), now)?;
    let mut samples = Samples::new();
    if let Some(animation) = &layout.animation {
        animation.sample(
            engine,
            layout,
            root,
            Playback {
                graphs: &Default::default(),
                clock: None,
                owner,
                parent: Some(source),
                live_block: None,
                export: false,
                observed: now,
                curves: &OnceCell::new(),
            },
            &mut samples,
        )?;
    }
    Ok((samples, source, at))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Frozen {
    guard: Value,
    source: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    frozen: Option<Frozen>,
    media: NodeUuid,
    sequence: NodeUuid,
    at: String,
    key: bool,
    values: Vec<Change>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    parameter: NodeUuid,
    value: [f64; 3],
}

fn vector(value: &ParamValue) -> Result<[f64; 4], String> {
    match *value {
        ParamValue::Vec3(x, y, z) => Ok([x, y, z, 0.]),
        _ => Err("A spatial motion edit needs vector endpoints".into()),
    }
}
fn checked(engine: &AppEngine, id: NodeId, next: [f64; 4]) -> Result<(NodeId, ParamValue), String> {
    let value = convert(&ParamValue::Vec3(0., 0., 0.), next)?;
    let prepared = engine
        .nodes
        .get(id)
        .ok_or("Missing motion input")?
        .engine_prepare_param_value(value.clone())?;
    if prepared != value {
        return Err("Motion would exceed a parameter limit".into());
    }
    Ok((id, value))
}

pub(in crate::media) fn prepare(engine: &AppEngine, payload: Value) -> Result<Vec<Edit>, String> {
    let request = Request::deserialize(&payload).map_err(|e| e.to_string())?;
    if !(1..=2).contains(&request.values.len()) {
        return Err("Expected one handle or a linked pair".into());
    }
    let owner = engine.node_id_by_uuid(request.media).ok_or("Missing media")?;
    let Some(AppNode::Media(media)) = engine.nodes.get(owner) else {
        return Err("Expected media".into());
    };
    let (root, source, _) = active_source(engine, media)?;
    let layout = source.geometry.ok_or("Missing geometry bindings")?;
    let spatial = layout.spatial.as_ref().ok_or("Missing spatial roles")?;
    let animation = layout.animation.as_ref().ok_or("Missing motion binding")?;
    let timeline = sequence::sequence_node(engine, owner)?;
    if timeline.node_data().meta.uuid != request.sequence || !timeline.node_data().effective_enabled {
        return Err("The timeline is disabled or has changed".into());
    }
    if playing(engine, timeline) {
        return Err("Pause playback to edit motion".into());
    }
    let now = Instant::now();
    let parent = if let Some(frozen) = request.frozen {
        crate::media::extensions::edits::check_frame(
            engine,
            crate::media::protocol::MediaId(request.media),
            &frozen.guard,
        )?;
        if frozen.source > timeline.compile(Vec::new())?.duration() {
            return Err("Frame outside timeline".into());
        }
        Some(frozen.source)
    } else {
        None
    };
    let at = sequence::sample_position(timeline, parent, now)?;
    if request.at != at.to_string() {
        return Err("The playhead moved. Start the edit again.".into());
    }
    let cache = OnceCell::new();
    let mut pose = Samples::new();
    let active = animation.tracks(engine, &layout, root, timeline, false)?;
    animation.sample_tracks(
        engine,
        active.clone(),
        Playback {
            graphs: &Default::default(),
            clock: None,
            owner,
            parent,
            live_block: None,
            export: false,
            observed: now,
            curves: &cache,
        },
        &mut pose,
    )?;
    let tracks = if request.key {
        active
    } else {
        animation.tracks(engine, &layout, root, timeline, true)?
    };
    let mut allowed = spatial.handles(engine, root, &layout);
    let mut edits = Vec::new();
    let mut updates = Vec::new();
    for change in request.values {
        let id = engine
            .node_id_by_uuid(change.parameter)
            .filter(|id| allowed.remove(id))
            .ok_or("Invalid spatial handle")?;
        let node = engine.nodes.get(id).ok_or("Missing spatial parameter")?;
        let base = read(engine, id).ok_or("Missing base pose")?;
        let current = vector(pose.get(&id).unwrap_or(&base))?;
        let [x, y, z] = change.value;
        let desired = [x, y, z, 0.];
        checked(engine, id, desired)?;
        let entries = tracks.get(&id).map(Vec::as_slice).unwrap_or_default();
        let rotation = entries.first().is_some_and(|t| t.mode == Mode::Rotation);
        let delta: [f64; 4] = std::array::from_fn(|i| desired[i] - current[i]);
        if request.key {
            let targets = key_targets(engine, entries, at)?;
            let strength = targets.iter().map(|(_, _, weight)| *weight).sum::<f64>();
            if strength < 1e-6 || rotation && strength < 1. - 1e-6 {
                return Err("Key this motion outside the fade".into());
            }
            for (track, position, _) in targets {
                let [a, b, c] =
                    adjustments::sample(engine, track.clip, track.source, position, &cache).unwrap_or_default();
                let mut value = [a, b, c, 0.];
                if rotation {
                    value = angles(quat(value) * quat(current).inverse() * quat(desired));
                } else {
                    for i in 0..3 {
                        value[i] += delta[i] / strength;
                    }
                }
                adjustments::prepare(
                    engine,
                    track.clip,
                    track.source,
                    &node.node_data().meta.label,
                    position,
                    [value[0], value[1], value[2]],
                    &mut edits,
                    &mut updates,
                )?;
            }
        } else {
            // The same world transform applied to every endpoint commutes
            // with interpolation. Local correction curves remain unchanged.
            let mut ids = HashSet::from([id]);
            for track in entries.iter().filter(|track| !track.additive) {
                ids.extend(track.endpoints);
            }
            for field in ids {
                let old = vector(&read(engine, field).ok_or("Invalid motion endpoint")?)?;
                let value = if rotation {
                    angles(quat(desired) * quat(current).inverse() * quat(old))
                } else {
                    std::array::from_fn(|i| old[i] + delta[i])
                };
                updates.push(checked(engine, field, value)?);
            }
        }
    }
    if !updates.is_empty() {
        edits.push(Edit::SetParamsAtomic {
            values: updates,
            behaviour: ParameterEventBehaviour::Append,
        });
    }
    Ok(edits)
}

fn key_targets(engine: &AppEngine, entries: &[Track], at: u64) -> Result<Vec<(Track, f64, f64)>, String> {
    let mut sorted = entries.to_vec();
    sorted.sort_by_key(|t| t.block.start);
    let layer = BlockLayer::new(sorted.iter().map(|t| t.block).collect())?;
    let mut active = Vec::new();
    if let Ok(fade) = prepare_block_fade(engine) {
        layer.sample_with_fade(at, &mut active, &fade);
    } else {
        layer.sample(at, &mut active);
    }
    if active.is_empty() {
        if let Some(track) = sorted
            .iter()
            .rev()
            .find(|t| t.block.start + t.block.length == at && t.block.fade_out == 0)
        {
            return Ok(vec![(*track, 1., 1.)]);
        }
        return Err("Move the playhead onto an enabled block for this property to set a key.".into());
    }
    let mut targets = Vec::new();
    for sample in active.into_iter().filter(|s| s.weight > 0.) {
        let t = sorted
            .iter()
            .find(|t| t.block.id == sample.id)
            .ok_or("Unknown animation block")?;
        targets.push((
            *t,
            (sample.source_time as f64 / t.block.length as f64).min(1.),
            sample.weight,
        ));
    }
    Ok(targets)
}
