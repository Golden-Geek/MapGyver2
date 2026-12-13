//! Installed media can contribute timed overrides for their own typed parameters.
use super::{animation::Samples, block_layers, editable};
use crate::{
    app::{AppEngine, AppNode},
    media::{MediaNode, creation, extensions, protocol::SequencePresetLayerChoice},
};
use golden_core::{
    edit::{Edit, NodeTree},
    extensions::{
        ExtensionDiscovery, ExtensionNode, ExtensionNodeAvailability, ExtensionPackage, NodeField, qualified_id,
        split_qualified_id,
    },
    node,
    node::{
        DeclId, Node, NodeId, NodeReference, NodeUserPermissions, NodeUuid, ParameterHandle, UserContainerRules,
        UserCreatableItem, UserItemCreationContext,
    },
    parameter::{ParamValue, Parameter, ReferenceTargetKind},
};
use golden_timeline::{
    BlockLayer,
    nodes::{BlockNode, LAYER_KIND},
};
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap};

pub(in crate::media) const POINT: &str = "mapgyver.sequence.parameter-presets";
const BLOCK: &str = "mapgyver.sequence.preset_block";
const SETTINGS: &str = "preset_settings";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Definition {
    label: String,
    media: String,
    preset_node: String,
    bindings: Vec<Binding>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Binding {
    preset: String,
    target: String,
}

struct Registration {
    label: String,
    media: String,
    node_type: String,
    bindings: Vec<Binding>,
}

#[derive(Default)]
pub(in crate::media) struct Catalog(BTreeMap<String, Registration>);

impl Catalog {
    pub(in crate::media) fn new<'a>(
        discovery: Option<&ExtensionDiscovery>,
        media_node_type: impl Fn(&str) -> Option<&'a str>,
    ) -> Self {
        let mut catalog = BTreeMap::new();
        for package in discovery.into_iter().flat_map(ExtensionDiscovery::packages) {
            let manifest = package.manifest();
            for contribution in manifest.contributions.iter().filter(|item| item.point == POINT) {
                let id = qualified_id(&manifest.id, &contribution.id);
                match Registration::new(package, &contribution.definition, &media_node_type) {
                    Ok(registration) => {
                        catalog.insert(id, registration);
                    }
                    Err(error) => eprintln!("[mapgyver-preset-layer] {id}: {error}"),
                }
            }
        }
        Self(catalog)
    }
}

impl Registration {
    fn new<'a>(
        package: &ExtensionPackage,
        definition: &serde_json::Value,
        media_node_type: impl Fn(&str) -> Option<&'a str>,
    ) -> Result<Self, String> {
        let definition: Definition = serde_json::from_value(definition.clone()).map_err(|error| error.to_string())?;
        let manifest = package.manifest();
        let media = qualified_id(&manifest.id, &definition.media);
        let media_node = media_node_type(&media).ok_or("target media contribution is unavailable")?;
        let (_, media_node) = split_qualified_id(media_node).ok_or("invalid target media node")?;
        let fields = |id: &str| {
            manifest
                .nodes
                .iter()
                .find(|node| node.id == id)
                .map(|node| node.fields.as_slice())
        };
        let media_fields = fields(media_node).ok_or("target media node is missing")?;
        let preset_fields = fields(&definition.preset_node).ok_or("preset node is missing")?;
        if definition.label.trim().is_empty() || !(1..=32).contains(&definition.bindings.len()) {
            return Err("a layer needs a label and 1 to 32 bindings".into());
        }
        let mut targets = std::collections::BTreeSet::new();
        for binding in &definition.bindings {
            let is_float = |fields, path| {
                matches!(
                    extensions::field(fields, path),
                    Some(NodeField::Parameter {
                        default: ParamValue::Float(_),
                        ..
                    })
                )
            };
            if !targets.insert(binding.target.as_str())
                || !is_float(preset_fields, &binding.preset)
                || !is_float(media_fields, &binding.target)
            {
                return Err(format!(
                    "{} → {} must map numeric fields to a unique destination",
                    binding.preset, binding.target
                ));
            }
        }
        Ok(Self {
            label: definition.label,
            media,
            node_type: qualified_id(&manifest.id, &definition.preset_node),
            bindings: definition.bindings,
        })
    }
}

pub(in crate::media) fn choices(engine: &AppEngine) -> Vec<SequencePresetLayerChoice> {
    creation::registry(engine).map_or_else(Vec::new, |registry| {
        registry
            .preset_layers
            .0
            .iter()
            .map(|(id, item)| SequencePresetLayerChoice {
                id: id.clone(),
                label: item.label.clone(),
            })
            .collect()
    })
}

pub(in crate::media) fn create(engine: &mut AppEngine, parent: NodeUuid, contribution: &str) -> Result<(), String> {
    let parent = engine
        .node_id_by_uuid(parent)
        .ok_or("timeline layer parent is missing")?;
    let parent_node = engine.nodes.get(parent).ok_or("timeline layer parent is missing")?;
    if !matches!(parent_node, AppNode::Sequence(_) | AppNode::SequenceGroup(_)) {
        return Err("Preset layers belong to a Sequence or layer group".into());
    }
    let registration = creation::registry(engine)
        .and_then(|registry| registry.preset_layers.0.get(contribution))
        .ok_or("This extension's preset layer type is unavailable")?;
    let mut node = LayerNode::new();
    node.node_data_mut().meta.label = registration.label.clone();
    node.contribution = ParameterHandle::new(contribution.to_owned());
    engine.edits.push(Edit::AddUserItemTree {
        tree: NodeTree::new(node),
        parent,
        prev_sibling: parent_node.node_data().last_child,
    });
    Ok(())
}

#[node("mapgyver.sequence.preset_layer", label = "Parameter Presets", user_permissions = editable(), can_be_disabled = true)]
#[children(
    contribution: String = "" (label = "Layer Type", read_only = true, show_in_nested_inspector = false, show_in_inspector_content = false);
    target: NodeReference = NodeReference::empty() (label = "Target Media", description = "Leave empty to apply to every matching media clip in this sequence.", reference_target_kind = ReferenceTargetKind::AnyNode, reference_allowed_node_types = vec!["mapgyver.media".into()]);
)]
pub struct LayerNode {}

#[node("mapgyver.sequence.preset_layer", from_struct)]
impl Node for LayerNode {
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

    fn create_user_item_tree_with_context(
        &self,
        kind: &str,
        context: &UserItemCreationContext<'_>,
    ) -> Option<NodeTree> {
        let block = self.create_user_item(kind)?;
        let mut child = context.node(context.root())?.node_data().first_child;
        let registry = loop {
            let node = context.node(child?)?;
            if let Some(manager) = node.as_any().downcast_ref::<crate::media::MediaManagerNode>() {
                break &manager.extensions;
            }
            child = node.node_data().next_sibling;
        };
        let registration = registry.preset_layers.0.get(self.contribution.get_ref())?;
        let mut settings = ExtensionNode::create_catalog_item(
            registry.discovery()?,
            &format!("extension:{}", registration.node_type),
        )?;
        let meta = &mut settings.node.node_data_mut().meta;
        meta.decl_id = DeclId(SETTINGS.into());
        meta.user_permissions = NodeUserPermissions::none();
        Some(NodeTree::boxed(block).with_child(settings))
    }
}

#[node("mapgyver.sequence.preset_block", label = "Preset Block", user_permissions = editable(), can_be_disabled = true)]
#[children(
    node timing: BlockNode = (block_layers::create_timing()) (label = "Block Timing", can_be_disabled = false);
)]
pub struct PresetBlockNode {}

#[node("mapgyver.sequence.preset_block", from_struct)]
impl Node for PresetBlockNode {}

impl PresetBlockNode {
    pub(super) fn timing_id(&self) -> Option<NodeId> {
        self.timing.current_id()
    }
}

pub(in crate::media) fn validate_block_destination(
    engine: &AppEngine,
    id: NodeId,
    parent: NodeId,
) -> Result<(), String> {
    let Some(AppNode::SequencePresetBlock(block)) = engine.nodes.get(id) else {
        return Ok(());
    };
    let old_parent = block.node_data().parent.and_then(|id| engine.nodes.get(id));
    if matches!((old_parent, engine.nodes.get(parent)),
        (Some(AppNode::SequencePresetLayer(old)), Some(AppNode::SequencePresetLayer(new)))
            if old.contribution.get_ref() == new.contribution.get_ref())
    {
        return Ok(());
    }
    Err("Preset blocks belong to layers of the same type".into())
}

pub(in crate::media) fn validate_project_node(engine: &AppEngine, node: &AppNode) -> Result<(), String> {
    let parent = node.node_data().parent.and_then(|id| engine.nodes.get(id));
    match (node, parent) {
        (AppNode::SequencePresetLayer(layer), Some(AppNode::Sequence(_) | AppNode::SequenceGroup(_)))
            if split_qualified_id(layer.contribution.get_ref()).is_some() =>
        {
            Ok(())
        }
        (AppNode::SequencePresetBlock(block), Some(AppNode::SequencePresetLayer(layer)))
            if block.timing_id().is_some()
                && preset_settings(engine, block.id()).is_some_and(|(_, settings)| {
                    settings
                        .identity()
                        .and_then(|identity| split_qualified_id(&identity.id))
                        .zip(split_qualified_id(layer.contribution.get_ref()))
                        .is_some_and(|((preset_package, _), (layer_package, _))| preset_package == layer_package)
                }) =>
        {
            Ok(())
        }
        _ => Err("invalid extension preset layer or block".into()),
    }
}

fn preset_settings(engine: &AppEngine, block: NodeId) -> Option<(NodeId, &ExtensionNode)> {
    let settings = block_layers::field(block, SETTINGS, |id| engine.nodes.get(id).map(|node| node as &dyn Node))?;
    let AppNode::ExtensionNode(node) = engine.nodes.get(settings)? else {
        return None;
    };
    Some((settings, node))
}

pub(super) struct SampledLayer<'a> {
    registration: &'a Registration,
    target: Option<NodeUuid>,
    values: Vec<(f64, f64)>,
}

pub(super) fn sample<'a>(
    engine: &'a AppEngine,
    timeline: NodeId,
    position: u64,
    budget: &mut usize,
) -> Result<Option<Vec<SampledLayer<'a>>>, String> {
    let Some(registry) = creation::registry(engine) else {
        return Ok(Some(Vec::new()));
    };
    let Some(discovery) = registry.discovery() else {
        return Ok(Some(Vec::new()));
    };
    if registry.preset_layers.0.is_empty() {
        return Ok(Some(Vec::new()));
    }
    let mut output = Vec::new();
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
        let AppNode::SequencePresetLayer(layer) = node else {
            continue;
        };
        let Some(registration) = registry.preset_layers.0.get(layer.contribution.get_ref()) else {
            continue;
        };
        if *budget == 0 {
            return Ok(None);
        }
        *budget -= 1;

        let mut timing = Vec::new();
        let mut settings_by_timing = HashMap::new();
        let mut child = layer.node_data().first_child;
        while let Some(id) = child {
            let node = engine.nodes.get(id).ok_or("missing preset layer child")?;
            child = node.node_data().next_sibling;
            let AppNode::SequencePresetBlock(block) = node else {
                continue;
            };
            if !block.node_data().effective_enabled {
                continue;
            }
            if *budget == 0 {
                return Ok(None);
            }
            *budget -= 1;
            let Some(AppNode::SequenceBlock(block_timing)) = block.timing_id().and_then(|id| engine.nodes.get(id))
            else {
                continue;
            };
            let Some((settings, node)) = preset_settings(engine, id) else {
                continue;
            };
            if !node.identity().is_some_and(|identity| {
                identity.id == registration.node_type
                    && identity.availability(discovery) == ExtensionNodeAvailability::Available
            }) {
                continue;
            }
            let block = block_timing.block();
            settings_by_timing.insert(block.id, settings);
            timing.push(block);
        }
        BlockLayer::new(timing)?.sample(position, &mut samples);
        if samples.is_empty() {
            continue;
        }
        let mut values = vec![(0.0, 0.0); registration.bindings.len()];
        for sample in samples.iter().filter(|sample| sample.weight > 0.0) {
            for (binding, (sum, weight)) in registration.bindings.iter().zip(&mut values) {
                let Some(parameter) = parameter(engine, settings_by_timing[&sample.id], &binding.preset) else {
                    continue;
                };
                if let ParamValue::Float(value) = parameter.value {
                    *sum += value * sample.weight;
                    *weight += sample.weight;
                }
            }
        }
        let target = layer.target.get_ref();
        output.push(SampledLayer {
            registration,
            target: (!target.is_empty()).then_some(target.uuid),
            values,
        });
    }
    Ok(Some(output))
}

fn parameter<'a>(engine: &'a AppEngine, node: NodeId, path: &str) -> Option<&'a Parameter> {
    engine
        .nodes
        .get(extensions::child_path(engine, node, path)?)?
        .as_any()
        .downcast_ref::<Parameter>()
}

pub(super) fn apply(engine: &AppEngine, layers: &[SampledLayer<'_>], media: &MediaNode, out: &mut Samples) {
    let uuid = media.node_data().meta.uuid;
    let layers = layers.iter().filter(|layer| {
        layer.registration.media == media.extension_type() && layer.target.is_none_or(|target| target == uuid)
    });
    let Some(settings) = extensions::active_settings(engine, media) else {
        return;
    };
    for layer in layers {
        for (binding, &(sum, weight)) in layer.registration.bindings.iter().zip(&layer.values) {
            if weight <= 0.0 {
                continue;
            }
            let Some(parameter) = parameter(engine, settings, &binding.target) else {
                continue;
            };
            let id = parameter.id();
            let ParamValue::Float(base) = out.get(&id).unwrap_or(&parameter.value) else {
                continue;
            };
            let amount = weight.min(1.0);
            let value = ParamValue::Float((sum / weight) * amount + base * (1.0 - amount));
            if let Ok(value) = parameter.engine_prepare_param_value(value) {
                out.insert(id, value);
            }
        }
    }
}
