//! App hierarchy policy shared by manager, generic Outliner, script and transport intents.
use crate::app::{AppEngine, AppNode};
use golden_core::{
    node::{Node, NodeId},
    ui_sync::UiEditIntent,
};
use std::collections::{HashMap, HashSet};

pub(crate) fn validate_ui_intent(engine: &AppEngine, intent: &UiEditIntent) -> Result<(), String> {
    match intent {
        UiEditIntent::InvokeAppOperation {
            namespace, operation, ..
        } if namespace == super::protocol::MEDIA_NAMESPACE
            && matches!(operation.as_str(), "applyExtensionPatch" | "editSpatialStructure")
            && engine.has_active_edit_session() =>
        {
            Err("Finish the current edit before replacing media content".into())
        }
        UiEditIntent::CreateUserItem { node_type, .. } if node_type == "golden.timeline.sequence" => {
            Err("Create Sequence from the Add Media menu".into())
        }
        UiEditIntent::CreateUserItem { node_type, parent, .. } if super::particle::is_object(node_type) => {
            particle_admission(engine, *parent, node_type)?.add(node_type)
        }
        UiEditIntent::MoveNode { node, new_parent, .. } => validate_move(engine, *node, *new_parent),
        UiEditIntent::RemoveNode { node } => validate_removals(engine, &[*node]),
        UiEditIntent::RemoveNodes { nodes } => validate_removals(engine, nodes),
        UiEditIntent::DuplicateNode { source, new_parent, .. } => validate_source_copy(engine, *source, *new_parent),
        UiEditIntent::DuplicateNodes {
            nodes,
            created_items,
            dependent_items,
        } => {
            let mut particle_counts = HashMap::new();
            for node in nodes {
                validate_source_copy(engine, node.source, node.new_parent)?;
                if let Some(source) = engine.nodes.get(node.source)
                    && super::particle::is_object(source.get_type())
                {
                    let counts = particle_batch(engine, &mut particle_counts, node.new_parent, source.get_type())?;
                    counts.add_node(source, |child| engine.nodes.get(child).map(|node| node as &dyn Node))?;
                }
            }
            for (parent, kind) in created_items
                .iter()
                .map(|item| (item.parent, item.node_type.as_str()))
                .chain(
                    dependent_items
                        .iter()
                        .map(|item| (item.parent, item.node_type.as_str())),
                )
            {
                if super::particle::is_object(kind) {
                    particle_batch(engine, &mut particle_counts, parent, kind)?.add(kind)?;
                }
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn particle_batch<'a>(
    engine: &AppEngine,
    counts: &'a mut HashMap<NodeId, super::particle::ObjectCounts>,
    parent: NodeId,
    kind: &str,
) -> Result<&'a mut super::particle::ObjectCounts, String> {
    let scene = particle_scene_for(engine, parent, kind)?;
    Ok(match counts.entry(scene) {
        std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
        std::collections::hash_map::Entry::Vacant(entry) => {
            entry.insert(super::particle::ObjectCounts::from_scene(engine, scene)?)
        }
    })
}

fn particle_admission(engine: &AppEngine, parent: NodeId, kind: &str) -> Result<super::particle::ObjectCounts, String> {
    super::particle::ObjectCounts::from_scene(engine, particle_scene_for(engine, parent, kind)?)
}

fn particle_scene_for(engine: &AppEngine, parent: NodeId, kind: &str) -> Result<NodeId, String> {
    super::particle::groups::scene_for_object_parent(engine, parent, kind)
        .ok_or_else(|| "Unsupported destination for this particle object".into())
}

pub(super) fn validate_timeline_item(engine: &AppEngine, item: NodeId, parent: NodeId) -> Result<(), String> {
    let Some(node) = engine.nodes.get(item) else {
        return Ok(());
    };
    let destination = engine.nodes.get(parent);
    let sequence = match (node, destination) {
        (AppNode::SequenceCue(_), Some(AppNode::SequenceCueManager(manager))) => {
            manager.node_data().parent.and_then(|id| engine.nodes.get(id))
        }
        (AppNode::SequenceClipLayer(_), _) => destination,
        (AppNode::SequenceClip(clip), Some(AppNode::SequenceClipLayer(layer))) if clip.timing_id().is_some() => {
            layer.node_data().parent.and_then(|id| engine.nodes.get(id))
        }
        (AppNode::SequenceCue(_) | AppNode::SequenceClip(_), _) => return Err("Invalid timeline parent".into()),
        _ => return Ok(()),
    };
    let Some(AppNode::Sequence(sequence)) = sequence else {
        return Err("Missing timeline owner".into());
    };
    if let Some(binding) = sequence.timeline_binding() {
        if matches!(node, AppNode::SequenceClip(_)) {
            binding.tracks(engine, item)?;
        } else {
            binding.fields(engine, item)?;
        }
    } else if !matches!(node, AppNode::SequenceCue(_))
        || super::source_parameters::children(engine, item)
            .any(|child| engine.authored_extension_type(child.id()).is_some())
    {
        return Err("This timeline does not accept package fields".into());
    }
    Ok(())
}

fn validate_source_copy(engine: &AppEngine, source: NodeId, parent: NodeId) -> Result<(), String> {
    validate_timeline_item(engine, source, parent)?;
    if engine.nodes.get(source).is_some_and(|node| {
        super::particle::groups::is_fixed_child(engine, node) || super::text::is_fixed_gradient(engine, node)
    }) {
        return Err("Copy the owner to copy its fixed sections".into());
    }
    if matches!(engine.nodes.get(parent), Some(AppNode::SequenceMediaBlock(_))) {
        return Err("Drop a source on the Media Layer to create a block".into());
    }
    if matches!(
        engine.nodes.get(source),
        Some(
            AppNode::MediaFx(_)
                | AppNode::MediaChannels(_)
                | AppNode::TextEffects(_)
                | AppNode::Sequence(_)
                | AppNode::ParticleScene(_)
                | AppNode::ParticleCamera(_)
        )
    ) {
        return Err("Copy the media to copy its fixed sections".into());
    }
    if let Some(node) = engine.nodes.get(source)
        && super::particle::is_object(node.get_type())
    {
        if matches!(node, AppNode::ParticleBehaviorInstance(_) | AppNode::ParticleFolder(_))
            && node
                .node_data()
                .parent
                .and_then(|id| super::particle::scene_for_container(engine, id))
                != super::particle::scene_for_container(engine, parent)
        {
            return Err("Copy the Particle System to copy its folders or linked behaviors to another scene".into());
        }
        return particle_admission(engine, parent, node.get_type())?
            .add_node(node, |child| engine.nodes.get(child).map(|node| node as &dyn Node));
    }
    if matches!(engine.nodes.get(parent), Some(AppNode::MediaFx(_)))
        || engine.nodes.get(source).is_some_and(super::fx::is_builtin)
    {
        return super::fx::accepts_effect(engine, source, parent)
            .then_some(())
            .ok_or("FX stacks accept built-in effects or Shader Media with one channel".into());
    }
    if matches!(engine.nodes.get(source), Some(AppNode::NdiAudioRoute(_))) {
        return match engine.nodes.get(parent) {
            Some(AppNode::MediaChannel(channel)) if channel.kind() == super::protocol::MediaKind::Ndi => Ok(()),
            Some(AppNode::Screen(screen)) if screen.is_ndi() => Ok(()),
            _ => Err("additional audio routes can only be copied to an NDI channel or NDI Screen".into()),
        };
    }
    if engine
        .nodes
        .get(source)
        .is_some_and(|node| super::text::is_effect(node.get_type()))
        && !matches!(engine.nodes.get(parent), Some(AppNode::TextEffects(_)))
    {
        return Err("Text Effect items can only be copied to Text Effects".into());
    }
    let Some(AppNode::MediaChannel(channel)) = engine.nodes.get(source) else {
        return Ok(());
    };
    let Some(AppNode::Media(owner)) =
        super::channels::owner(engine, channel.as_ref()).and_then(|id| engine.nodes.get(id))
    else {
        return Err("channel owner is missing".into());
    };
    if !owner.kind().has_authored_channel_variants()
        || owner.channels_node() != Some(parent)
        || super::fx::owner(engine, owner.as_ref()).is_some()
    {
        return Err("only source channel variants may be copied within their media".into());
    }
    Ok(())
}

pub(super) fn validate_move(engine: &AppEngine, id: NodeId, parent: NodeId) -> Result<(), String> {
    validate_timeline_item(engine, id, parent)?;
    let Some(node) = engine.nodes.get(id) else {
        return Ok(());
    };
    let old_parent = node.node_data().parent;
    let destination = engine.nodes.get(parent);
    if super::particle::groups::is_fixed_child(engine, node) {
        return Err("This is a fixed part of its Particle Scene or Group".into());
    }
    if super::text::is_fixed_gradient(engine, node) {
        return Err("This Gradient belongs to its Text Effect".into());
    }
    let valid = match node {
        AppNode::MediaFx(_)
        | AppNode::MediaChannels(_)
        | AppNode::TextEffects(_)
        | AppNode::Sequence(_)
        | AppNode::ParticleScene(_)
        | AppNode::ParticleCamera(_) => {
            return Err("This is a fixed part of its media".into());
        }
        node if super::particle::is_object(node.get_type()) => {
            let kind = node.get_type();
            let scene = particle_scene_for(engine, parent, kind)?;
            old_parent.and_then(|id| super::particle::groups::scene_for_object_parent(engine, id, kind)) == Some(scene)
        }
        node if super::fx::is_builtin(node) => super::fx::accepts_effect(engine, id, parent),
        AppNode::Media(_) | AppNode::ReferenceMedia(_) | AppNode::MediaFolder(_) => {
            let folder = match destination {
                Some(AppNode::MediaFx(_)) if old_parent == Some(parent) => {
                    return Ok(());
                }
                Some(AppNode::MediaManager(_)) => None,
                Some(AppNode::MediaFolder(node)) => Some(node.node_data().meta.uuid),
                Some(AppNode::Media(media)) if media.kind() == super::protocol::MediaKind::Composition => {
                    if !matches!(node, AppNode::Media(_) | AppNode::ReferenceMedia(_)) || old_parent != Some(parent) {
                        return Err("Use a Composition drop to create Reference or copied media".into());
                    }
                    return Ok(());
                }
                _ => return Err("media and folders belong in Medias or its folders".into()),
            };
            super::folders::parent(engine, folder)? == parent
        }
        AppNode::MediaChannel(_) | AppNode::CompositionPlacement(_) | AppNode::NdiAudioRoute(_) => {
            old_parent == Some(parent)
        }
        node if super::text::is_effect(node.get_type()) => matches!(destination, Some(AppNode::TextEffects(_))),
        AppNode::MediaAsset(_) | AppNode::Application(_) => parent == super::authoring::manager(engine)?,
        AppNode::MediaCommand(_) => parent == super::authoring::manager(engine)?,
        AppNode::Screen(_) => {
            matches!(destination, Some(AppNode::ScreenManager(node)) if node.node_data().parent == Some(engine.root))
        }
        AppNode::Surface(_) => {
            matches!(destination, Some(AppNode::Screen(screen)) if screen.node_data().parent.and_then(|id| engine.nodes.get(id)).is_some_and(|node| matches!(node, AppNode::ScreenManager(_))))
        }
        _ => return Ok(()),
    };
    if !valid {
        return Err("this object may be sorted within its owner but cannot change document ownership".into());
    }
    if old_parent != Some(parent) {
        let mut child = destination.and_then(|node| node.node_data().first_child);
        while let Some(sibling) = child {
            let sibling_node = engine.nodes.get(sibling).ok_or("destination child is missing")?;
            if sibling != id && sibling_node.node_data().meta.label == node.node_data().meta.label {
                return Err("destination already contains that label; rename the object before moving it".into());
            }
            child = sibling_node.node_data().next_sibling;
        }
    }
    Ok(())
}

fn validate_removals(engine: &AppEngine, nodes: &[NodeId]) -> Result<(), String> {
    let selected = nodes.iter().copied().collect::<HashSet<_>>();
    #[cfg(particle_gpu)]
    super::extensions::edits::assembly::validate_removals(engine, &selected)?;
    let mut channels_by_owner = HashMap::<NodeId, usize>::new();
    let mut ancestor_removed = HashMap::<NodeId, bool>::new();
    for id in &selected {
        if let Some(node) = engine.nodes.get(*id) {
            if super::particle::groups::is_fixed_child(engine, node) {
                return Err("This is a fixed part of its Particle Scene or Group".into());
            }
            if super::text::is_fixed_gradient(engine, node) {
                return Err("This Gradient belongs to its Text Effect".into());
            }
        }
        if matches!(
            engine.nodes.get(*id),
            Some(AppNode::MediaFx(_) | AppNode::MediaChannels(_) | AppNode::TextEffects(_) | AppNode::Sequence(_))
        ) {
            return Err("This is a fixed part of its media".into());
        }
        let Some(AppNode::MediaChannel(node)) = engine.nodes.get(*id) else {
            continue;
        };
        let parent = node.node_data().parent.ok_or("channel owner is missing")?;
        let mut ancestor = Some(parent);
        let mut removed_with_owner = false;
        let mut path = Vec::new();
        while let Some(id) = ancestor {
            if selected.contains(&id) {
                removed_with_owner = true;
                break;
            }
            if let Some(cached) = ancestor_removed.get(&id) {
                removed_with_owner = *cached;
                break;
            }
            path.push(id);
            ancestor = engine.nodes.get(id).and_then(|node| node.node_data().parent);
        }
        for id in path {
            ancestor_removed.insert(id, removed_with_owner);
        }
        if !removed_with_owner {
            *channels_by_owner.entry(parent).or_default() += 1;
        }
    }
    for (parent, count) in channels_by_owner {
        let total = crate::parameters::domain_children(engine, parent)?
            .into_iter()
            .filter(|id| matches!(engine.nodes.get(*id), Some(AppNode::MediaChannel(_))))
            .count();
        if count >= total {
            return Err("media must retain at least one channel".into());
        }
    }
    Ok(())
}
