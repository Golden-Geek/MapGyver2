//! Playhead-driven Golden preset values scoped to a Sequence's media instances.
use super::{animation::Samples, block_layers, editable};
use crate::app::{AppEngine, AppNode};
use golden_core::{
    engine::EngineTime,
    node,
    node::{Node, NodeId, NodeReference, NodeUuid, UserContainerRules, UserCreatableItem},
    parameter::{CssValue, ParamValue, ReferenceTargetKind},
    presets::{PRESET_TYPE, PresetRecallTiming, PresetValue},
    process_ctx::ProcessCtx,
};
use golden_timeline::{
    Block,
    nodes::{BlockNode, LAYER_KIND},
};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

pub(super) const LAYER: &str = "mapgyver.sequence.golden_preset_layer";
const BLOCK: &str = "mapgyver.sequence.golden_preset_block";

#[node("mapgyver.sequence.golden_preset_layer", label = "Preset Layer", user_permissions = editable(), can_be_disabled = true)]
#[children(
    base_preset: NodeReference = NodeReference::empty() (label = "Base Preset", reference_target_kind = ReferenceTargetKind::AnyNode, reference_allowed_node_types = vec![PRESET_TYPE.into()], description = "Supplies media parameter values between blocks and underneath fades.");
)]
pub struct PresetLayerNode {}

#[node("mapgyver.sequence.golden_preset_layer", from_struct)]
impl Node for PresetLayerNode {
    fn on_node_ready(&mut self, ctx: &mut ProcessCtx, _: golden_core::node::NodeCreationContext) {
        let layer = self.id();
        ctx.register_ancestor_runtime(layer, move |node| {
            let Some(manager) = node.as_any().downcast_ref::<super::super::nodes::MediaManagerNode>() else {
                return Ok(false);
            };
            manager.sequence_presets.lock().unwrap().layers.insert(layer);
            Ok(true)
        });
    }

    fn user_item_kind(&self) -> &str {
        LAYER_KIND
    }

    fn user_container_rules(&self) -> Option<UserContainerRules> {
        Some(UserContainerRules::new(&[BLOCK]))
    }

    fn user_creatable_items(&self) -> Vec<UserCreatableItem> {
        vec![UserCreatableItem::new(BLOCK, BLOCK, "Preset Block")]
    }

    fn create_user_item(&self, kind: &str) -> Option<Box<dyn Node>> {
        (kind == BLOCK).then(|| Box::new(PresetBlockNode::new()) as Box<dyn Node>)
    }
}

type LiveSample = (NodeId, EngineTime, u64, (uuid::Uuid, u64));

#[derive(Default)]
pub(in crate::media) struct Runtime {
    layers: HashSet<NodeId>,
    last: Option<LiveSample>,
}

/// Project targets belong to the last directly operated Sequence. Rendering a
/// nested Sequence or exporting a frame keeps using its independent render sample.
pub(crate) fn update_project(engine: &mut AppEngine) {
    let Ok(manager) = super::super::authoring::manager(engine) else {
        return;
    };
    let Some(AppNode::MediaManager(manager)) = engine.nodes.get(manager) else {
        return;
    };
    let runtime = Arc::clone(&manager.sequence_presets);
    let (layers, last) = {
        let mut runtime = runtime.lock().unwrap();
        runtime.layers.retain(|id| engine.nodes.contains(*id));
        (runtime.layers.iter().copied().collect::<Vec<_>>(), runtime.last)
    };
    let request = layers
        .into_iter()
        .filter_map(|id| block_layers::sequence(id, |id| engine.nodes.get(id).map(|node| node as &dyn Node)))
        .filter(|timeline| timeline.node_data().effective_enabled)
        .filter_map(|timeline| Some((timeline.last_transport_input()?, timeline)))
        .max_by_key(|(input, _)| *input)
        .map(|(input, timeline)| (timeline.id(), input, timeline.position_ns(), engine.authored_revision()));
    if request == last {
        return;
    }
    let mut settings = SampledSettings::default();
    let source = request.map(|(timeline, ..)| timeline);
    let result = (|| {
        if let Some((timeline, _, position, _)) = request {
            if !sample(engine, timeline, position, &mut 4096, &mut settings)? {
                return Err("Preset Layer sample exceeds the playback budget".into());
            }
            settings.values.retain(|&id, _| is_project_target(engine, id));
            let mut owners = HashSet::new();
            let mut current = Some(timeline);
            while let Some(id) = current {
                owners.insert(id);
                current = engine.nodes.get(id).and_then(|node| node.node_data().parent);
            }
            settings
                .enabled
                .retain(|&id, _| !owners.contains(&id) && is_project_target(engine, id));
        }
        engine
            .apply_preset_sample(source, settings.values, settings.enabled)
            .map_err(|error| error.to_string())
    })();
    match result {
        Ok(true) => {
            runtime.lock().unwrap().last = request;
            if let Some(timeline) = source {
                engine.clear_node_warning(timeline, Some("preset-sample"));
            }
        }
        Ok(false) => {}
        Err(error) => {
            if let Some(timeline) = source {
                engine.set_node_warning_with(timeline, Some("preset-sample"), &error, None);
            }
        }
    }
}

fn is_project_target(engine: &AppEngine, id: NodeId) -> bool {
    let mut current = Some(id);
    while let Some(id) = current {
        let Some(node) = engine.nodes.get(id) else { return false };
        // A stored Timeline or Preset Manager section must not change its own score.
        if matches!(node, AppNode::Sequence(_)) || node.get_type() == golden_core::presets::PRESET_MANAGER_TYPE {
            return false;
        }
        current = node.node_data().parent;
    }
    true
}

#[node("mapgyver.sequence.golden_preset_block", label = "Preset Block", user_permissions = editable(), can_be_disabled = true)]
#[children(
    preset: NodeReference = NodeReference::empty() (label = "Preset", reference_target_kind = ReferenceTargetKind::AnyNode, reference_allowed_node_types = vec![PRESET_TYPE.into()], description = "Supplies media parameter values while this block is active.");
    node timing: BlockNode = (block_layers::create_timing()) (label = "Block Timing", can_be_disabled = false);
)]
pub struct PresetBlockNode {}

#[node("mapgyver.sequence.golden_preset_block", from_struct)]
impl Node for PresetBlockNode {}

impl PresetBlockNode {
    pub(in crate::media) fn timing_id(&self) -> Option<NodeId> {
        self.timing.current_id()
    }
}

pub(in crate::media) fn validate_project_node(engine: &AppEngine, node: &AppNode) -> Result<(), String> {
    let parent = node.node_data().parent.and_then(|id| engine.nodes.get(id));
    match (node, parent) {
        (AppNode::SequenceGoldenPresetLayer(_), Some(AppNode::Sequence(_) | AppNode::SequenceGroup(_))) => Ok(()),
        (AppNode::SequenceGoldenPresetBlock(block), Some(AppNode::SequenceGoldenPresetLayer(_)))
            if block.timing_id().is_some() =>
        {
            Ok(())
        }
        _ => Err("Preset Blocks require Block Timing and belong to Preset Layers".into()),
    }
}

#[derive(Clone, Default)]
pub(in crate::media) struct SampledSettings {
    pub values: Samples,
    pub enabled: HashMap<NodeId, bool>,
}

impl SampledSettings {
    pub fn is_empty(&self) -> bool {
        self.values.is_empty() && self.enabled.is_empty()
    }

    pub fn node_enabled(&self, engine: &AppEngine, node: &dyn Node) -> bool {
        self.enabled
            .get(&node.id())
            .copied()
            .unwrap_or_else(|| engine.node_enabled(node))
    }

    pub fn effective_enabled(&self, engine: &AppEngine, node: &dyn Node) -> bool {
        if self.enabled.is_empty() {
            return node.node_data().effective_enabled;
        }
        let mut current = Some(node);
        while let Some(node) = current {
            if !self.node_enabled(engine, node) {
                return false;
            }
            current = node
                .node_data()
                .parent
                .and_then(|id| engine.nodes.get(id).map(|node| node as &dyn Node));
        }
        true
    }
}

#[derive(Default)]
struct ResolvedSettings {
    values: HashMap<NodeId, (ParamValue, PresetRecallTiming)>,
    enabled: HashMap<NodeId, (bool, PresetRecallTiming)>,
}

fn member_timing(engine: &AppEngine, member: NodeUuid, preset: NodeId) -> Option<PresetRecallTiming> {
    let options = engine
        .preset_member_options(engine.node_id_by_uuid(member)?, Some(preset))
        .ok()?;
    let ParamValue::Enum(mode) = options.recall_mode.value else {
        return None;
    };
    Some(match mode.as_str() {
        "interpolate" | "automatic" => PresetRecallTiming::Interpolate,
        "start" => PresetRecallTiming::Start,
        "end" => PresetRecallTiming::End,
        "percentage" => {
            let ParamValue::Float(percentage) = options.recall_percentage.value else {
                return None;
            };
            PresetRecallTiming::At(percentage / 100.0)
        }
        _ => return None,
    })
}

// The cache is shared across layers for this capture and follows Golden's resolved winners.
fn resolve(
    engine: &AppEngine,
    uuid: NodeUuid,
    cache: &mut HashMap<NodeUuid, ResolvedSettings>,
    budget: &mut usize,
) -> Option<()> {
    use std::collections::hash_map::Entry;
    match cache.entry(uuid) {
        Entry::Occupied(_) => Some(()),
        Entry::Vacant(entry) => {
            let mut settings = ResolvedSettings::default();
            if let Some((id, resolution)) = engine
                .node_id_by_uuid(uuid)
                .and_then(|id| engine.resolve_preset(id).ok().map(|resolution| (id, resolution)))
            {
                let mut modes = HashMap::new();
                for row in resolution.page(None, usize::MAX) {
                    *budget = budget.checked_sub(1)?;
                    if row.missing_target {
                        continue;
                    }
                    let Some(value) = row.entry.value() else {
                        continue;
                    };
                    let Some(target) = engine
                        .node_id_by_uuid(row.target.node)
                        .and_then(|id| engine.nodes.get(id))
                    else {
                        continue;
                    };
                    let Some(timing) = *modes
                        .entry(row.origin.member)
                        .or_insert_with(|| member_timing(engine, row.origin.member, id))
                    else {
                        continue;
                    };
                    if row.target.is_node_enablement() {
                        if let ParamValue::Bool(on) = value.value() {
                            settings.enabled.insert(target.id(), (*on, timing));
                        }
                    } else if row.target.aspect.is_none()
                        && let AppNode::Parameter(parameter) = target
                        && let Ok(normalized) = parameter.engine_prepare_param_value(value.value().clone())
                        && !matches!(normalized, ParamValue::Trigger())
                    {
                        settings.values.insert(target.id(), (normalized, timing));
                        if let PresetValue::Parameter(state) = value
                            && let Some(enabled) = state.enabled
                        {
                            settings.enabled.entry(target.id()).or_insert((enabled, timing));
                        }
                    }
                }
            }
            entry.insert(settings);
            Some(())
        }
    }
}

#[derive(Clone, Copy)]
struct Transition {
    attack: f64,
    release: Option<f64>,
}

impl Transition {
    fn weight(self, timing: PresetRecallTiming, interpolatable: bool) -> f64 {
        let threshold = match timing {
            PresetRecallTiming::Interpolate if interpolatable => {
                return self.attack.min(1.0 - self.release.unwrap_or(0.0));
            }
            PresetRecallTiming::Interpolate => 0.5,
            PresetRecallTiming::Start => 0.0,
            PresetRecallTiming::End => 1.0,
            PresetRecallTiming::At(fraction) => fraction,
        };
        let active = self.attack >= threshold && self.release.is_none_or(|progress| progress < threshold);
        f64::from(active)
    }
}

/// Preset switches need the elapsed fraction in each direction, including the first
/// instant of a fade. Keep both windows so a release and an attack can share a weight
/// while still having different timing for Set at Start, Set at End and Set at %.
fn transitions(mut blocks: Vec<(Block, NodeUuid)>, position: u64) -> Vec<(NodeUuid, Transition)> {
    blocks.sort_by_key(|(block, _)| block.start);
    let ends: Vec<_> = blocks
        .iter()
        .map(|(block, _)| block.start.saturating_add(block.length))
        .collect();
    let mut successors = Vec::<usize>::new();
    let mut covered = vec![false; blocks.len()];
    for (index, end) in ends.iter().copied().enumerate().rev() {
        while successors.last().is_some_and(|&other| ends[other] < end) {
            successors.pop();
        }
        covered[index] = successors.last().is_some_and(|&other| blocks[other].0.start < end);
        successors.push(index);
    }

    let mut previous_end = 0u64;
    let mut active = Vec::new();
    for (index, (block, preset)) in blocks.into_iter().enumerate() {
        if block.start > position {
            break;
        }
        let end = ends[index];
        let overlap = previous_end.saturating_sub(block.start);
        let contained = previous_end > end;
        previous_end = previous_end.max(end);
        if position >= end {
            continue;
        }
        let attack = if contained {
            block.length.div_ceil(2)
        } else if overlap > 0 {
            overlap
        } else {
            block.fade_in.min(block.length)
        };
        let release = if covered[index] {
            0
        } else if contained {
            block.length / 2
        } else {
            block.fade_out.min(block.length)
        };
        let release_start = end - release;
        active.push((
            preset,
            Transition {
                attack: progress(position - block.start, attack),
                release: position
                    .checked_sub(release_start)
                    .map(|elapsed| progress(elapsed, release)),
            },
        ));
    }
    active
}

fn progress(elapsed: u64, duration: u64) -> f64 {
    if elapsed >= duration {
        1.0
    } else {
        elapsed as f64 / duration as f64
    }
}

pub(super) fn sample(
    engine: &AppEngine,
    timeline: NodeId,
    position: u64,
    budget: &mut usize,
    out: &mut SampledSettings,
) -> Result<bool, String> {
    let mut resolved = HashMap::new();
    let mut pending = Vec::from_iter(engine.nodes.get(timeline).and_then(|node| node.node_data().first_child));
    while let Some(id) = pending.pop() {
        let node = engine.nodes.get(id).ok_or("missing timeline child")?;
        pending.extend(node.node_data().next_sibling);
        if !node.node_data().effective_enabled {
            continue;
        }
        if matches!(node, AppNode::SequenceGroup(_)) {
            pending.extend(node.node_data().first_child);
        }
        let AppNode::SequenceGoldenPresetLayer(layer) = node else {
            continue;
        };
        let Some(remaining) = budget.checked_sub(1) else {
            return Ok(false);
        };
        *budget = remaining;
        let mut blocks = Vec::new();
        let mut child = layer.node_data().first_child;
        while let Some(id) = child {
            let node = engine.nodes.get(id).ok_or("missing Preset Layer child")?;
            child = node.node_data().next_sibling;
            let AppNode::SequenceGoldenPresetBlock(block) = node else {
                continue;
            };
            if !block.node_data().effective_enabled || block.preset.get_ref().is_empty() {
                continue;
            }
            let Some(remaining) = budget.checked_sub(1) else {
                return Ok(false);
            };
            *budget = remaining;
            let uuid = block.preset.get_ref().uuid;
            if !engine
                .node_id_by_uuid(uuid)
                .and_then(|id| engine.nodes.get(id))
                .is_some_and(|preset| preset.get_type() == PRESET_TYPE)
            {
                continue;
            }
            if let Some(AppNode::SequenceBlock(timing)) = block.timing_id().and_then(|id| engine.nodes.get(id)) {
                blocks.push((timing.block(), uuid));
            }
        }

        let active = transitions(blocks, position);
        let base = layer.base_preset.get_ref().uuid;
        if resolve(engine, base, &mut resolved, budget).is_none() {
            return Ok(false);
        }
        for &(preset, _) in &active {
            if resolve(engine, preset, &mut resolved, budget).is_none() {
                return Ok(false);
            }
        }
        let base = &resolved[&base];
        let active = active
            .iter()
            .map(|(preset, weight)| (&resolved[preset], *weight))
            .collect::<Vec<_>>();
        let targets = base
            .values
            .keys()
            .chain(active.iter().flat_map(|(preset, _)| preset.values.keys()))
            .copied()
            .collect::<HashSet<_>>();
        let enablement = base
            .enabled
            .keys()
            .chain(active.iter().flat_map(|(preset, _)| preset.enabled.keys()))
            .copied()
            .collect::<HashSet<_>>();
        let count = targets.len().saturating_add(enablement.len());
        let Some(remaining) = budget.checked_sub(count.saturating_mul(active.len().max(1))) else {
            return Ok(false);
        };
        *budget = remaining;
        for id in targets {
            let Some(AppNode::Parameter(parameter)) = engine.nodes.get(id) else {
                continue;
            };
            let base = base
                .values
                .get(&id)
                .map(|(value, _)| value)
                .or_else(|| out.values.get(&id))
                .unwrap_or_else(|| engine.preset_sample_baseline(parameter));
            // Sparse blocks inherit the layer's base value, including during overlaps.
            let value = active.iter().fold(base.clone(), |value, (preset, transition)| {
                let (target, timing) = preset
                    .values
                    .get(&id)
                    .map_or((base, PresetRecallTiming::Interpolate), |(target, timing)| {
                        (target, *timing)
                    });
                let weight = transition.weight(timing, true);
                blend(&value, target, weight)
            });
            if let Ok(value) = parameter.engine_prepare_param_value(value) {
                out.values.insert(id, value);
            }
        }
        for id in enablement {
            let Some(node) = engine.nodes.get(id) else { continue };
            let default = base
                .enabled
                .get(&id)
                .map(|&(value, _)| value)
                .or_else(|| out.enabled.get(&id).copied())
                .unwrap_or(node.node_data().meta.enabled);
            let enabled = active
                .iter()
                .rev()
                .find_map(|(preset, transition)| {
                    let (value, timing) = preset
                        .enabled
                        .get(&id)
                        .copied()
                        .unwrap_or((default, PresetRecallTiming::Interpolate));
                    (transition.weight(timing, false) > 0.0).then_some(value)
                })
                .unwrap_or(default);
            out.enabled.insert(id, enabled);
        }
    }
    Ok(true)
}

fn blend(from: &ParamValue, to: &ParamValue, weight: f64) -> ParamValue {
    let lerp = |a: f64, b: f64| a * (1.0 - weight) + b * weight;
    match (from, to) {
        (ParamValue::Int(a), ParamValue::Int(b)) => ParamValue::Int(lerp(f64::from(*a), f64::from(*b)).round() as i32),
        (ParamValue::Float(a), ParamValue::Float(b)) => ParamValue::Float(lerp(*a, *b)),
        (ParamValue::Vec2(ax, ay), ParamValue::Vec2(bx, by)) => ParamValue::Vec2(lerp(*ax, *bx), lerp(*ay, *by)),
        (ParamValue::Vec3(ax, ay, az), ParamValue::Vec3(bx, by, bz)) => {
            ParamValue::Vec3(lerp(*ax, *bx), lerp(*ay, *by), lerp(*az, *bz))
        }
        (ParamValue::Color(ar, ag, ab, aa), ParamValue::Color(br, bg, bb, ba)) => {
            ParamValue::Color(lerp(*ar, *br), lerp(*ag, *bg), lerp(*ab, *bb), lerp(*aa, *ba))
        }
        (ParamValue::CssValue(a), ParamValue::CssValue(b)) if a.unit == b.unit => {
            ParamValue::CssValue(CssValue::new(lerp(a.value, b.value), a.unit))
        }
        _ if weight >= 0.5 => to.clone(),
        _ => from.clone(),
    }
}
