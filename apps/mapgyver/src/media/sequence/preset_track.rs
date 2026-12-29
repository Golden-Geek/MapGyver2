//! Playhead-driven Golden preset values scoped to a Sequence's media instances.
use super::{animation::Samples, block_layers, editable};
use crate::app::{AppEngine, AppNode};
use golden_core::{
    node,
    node::{Node, NodeId, NodeReference, NodeUuid, UserContainerRules, UserCreatableItem},
    parameter::{CssValue, ParamValue, ReferenceTargetKind},
    presets::{PRESET_TYPE, PresetValue},
};
use golden_timeline::{
    BlockLayer,
    nodes::{BlockNode, LAYER_KIND},
};
use std::collections::{HashMap, HashSet};

pub(super) const LAYER: &str = "mapgyver.sequence.golden_preset_layer";
const BLOCK: &str = "mapgyver.sequence.golden_preset_block";

#[node("mapgyver.sequence.golden_preset_layer", label = "Preset Layer", user_permissions = editable(), can_be_disabled = true)]
#[children(
    base_preset: NodeReference = NodeReference::empty() (label = "Base Preset", reference_target_kind = ReferenceTargetKind::AnyNode, reference_allowed_node_types = vec![PRESET_TYPE.into()], description = "Supplies media parameter values between blocks and underneath fades.");
)]
pub struct PresetLayerNode {}

#[node("mapgyver.sequence.golden_preset_layer", from_struct)]
impl Node for PresetLayerNode {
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

    pub fn node_enabled(&self, node: &dyn Node) -> bool {
        self.enabled
            .get(&node.id())
            .copied()
            .unwrap_or(node.node_data().meta.enabled)
    }

    pub fn effective_enabled(&self, engine: &AppEngine, node: &dyn Node) -> bool {
        if self.enabled.is_empty() {
            return node.node_data().effective_enabled;
        }
        let mut current = Some(node);
        while let Some(node) = current {
            if !self.node_enabled(node) {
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

// The cache is shared across layers for this capture and follows Golden's resolved winners.
fn resolve(
    engine: &AppEngine,
    uuid: NodeUuid,
    cache: &mut HashMap<NodeUuid, SampledSettings>,
    budget: &mut usize,
) -> Option<()> {
    use std::collections::hash_map::Entry;
    match cache.entry(uuid) {
        Entry::Occupied(_) => Some(()),
        Entry::Vacant(entry) => {
            let mut settings = SampledSettings::default();
            if let Some((id, resolution)) = engine
                .node_id_by_uuid(uuid)
                .and_then(|id| engine.resolve_preset(id).ok().map(|resolution| (id, resolution)))
            {
                let mut enabled = HashMap::new();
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
                    if !*enabled.entry(row.origin.member).or_insert_with(|| {
                        engine
                            .node_id_by_uuid(row.origin.member)
                            .and_then(|member| engine.preset_member_options(member, Some(id)).ok())
                            .is_some_and(|options| {
                                !matches!(options.recall_mode.value, ParamValue::Enum(mode) if mode == "disabled")
                            })
                    }) {
                        continue;
                    }
                    if row.target.is_node_enablement() {
                        if let ParamValue::Bool(on) = value.value() {
                            settings.enabled.insert(target.id(), *on);
                        }
                    } else if row.target.aspect.is_none()
                        && let AppNode::Parameter(parameter) = target
                        && let Ok(normalized) = parameter.engine_prepare_param_value(value.value().clone())
                        && !matches!(normalized, ParamValue::Trigger())
                    {
                        settings.values.insert(target.id(), normalized);
                        if let PresetValue::Parameter(state) = value
                            && let Some(enabled) = state.enabled
                        {
                            settings.enabled.insert(target.id(), enabled);
                        }
                    }
                }
            }
            entry.insert(settings);
            Some(())
        }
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
    let mut samples = Vec::new();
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
        let mut presets = HashMap::new();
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
                let timing = timing.block();
                presets.insert(timing.id, uuid);
                blocks.push(timing);
            }
        }

        BlockLayer::new(blocks)?.sample(position, &mut samples);
        let base = layer.base_preset.get_ref().uuid;
        if resolve(engine, base, &mut resolved, budget).is_none() {
            return Ok(false);
        }
        let mut active = Vec::new();
        for sample in samples.iter().filter(|sample| sample.opacity > 0.0) {
            let preset = presets[&sample.id];
            if resolve(engine, preset, &mut resolved, budget).is_none() {
                return Ok(false);
            }
            active.push((preset, sample.opacity));
        }
        let base = &resolved[&base];
        let active = active
            .iter()
            .map(|(preset, weight)| (&resolved[preset], *weight))
            .collect::<Vec<_>>();
        let targets = base
            .values
            .keys()
            .chain(active.iter().flat_map(|(settings, _)| settings.values.keys()))
            .copied()
            .collect::<HashSet<_>>();
        let enablement = base
            .enabled
            .keys()
            .chain(active.iter().flat_map(|(settings, _)| settings.enabled.keys()))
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
                .or_else(|| out.values.get(&id))
                .unwrap_or_else(|| parameter.get());
            // Sparse blocks inherit the layer's base value, including during overlaps.
            let value = active.iter().fold(base.clone(), |value, (preset, weight)| {
                blend(&value, preset.values.get(&id).unwrap_or(base), *weight)
            });
            if let Ok(value) = parameter.engine_prepare_param_value(value) {
                out.values.insert(id, value);
            }
        }
        for id in enablement {
            let Some(node) = engine.nodes.get(id) else { continue };
            let default = base.enabled.get(&id).copied().unwrap_or_else(|| out.node_enabled(node));
            let enabled = active
                .iter()
                .rfind(|(_, weight)| *weight >= 0.5)
                .map_or(default, |(preset, _)| {
                    preset.enabled.get(&id).copied().unwrap_or(default)
                });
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
