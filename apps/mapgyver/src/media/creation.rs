//! One backend catalog and complete subtree factory for every document creation surface.
use super::{
    ChannelNode, MediaFolderNode,
    authoring::media_tree,
    protocol::{ChannelDefinition, ChannelId, ChannelReference, ChannelSource, MediaId, MediaKind},
};
use crate::app::{AppEngine, AppNode};
use golden_core::{
    edit::NodeTree,
    node::{Node, UserCreatableItem, UserItemCreationContext},
    process_ctx::ProcessCtx,
};
use serde::Deserialize;

const SOURCES: [(&str, MediaKind); 15] = [
    ("mapgyver.media.solid_color", MediaKind::SolidColor),
    ("mapgyver.media.text", MediaKind::Text),
    ("mapgyver.media.picture", MediaKind::Picture),
    ("mapgyver.media.video", MediaKind::Video),
    ("mapgyver.media.shader", MediaKind::Shader),
    ("mapgyver.media.particle_system", MediaKind::ParticleSystem),
    ("mapgyver.media.web", MediaKind::Web),
    ("mapgyver.media.webcam", MediaKind::Webcam),
    ("mapgyver.media.kinect_v2", MediaKind::KinectV2),
    ("mapgyver.media.shared_texture", MediaKind::SharedTexture),
    ("mapgyver.media.ndi", MediaKind::Ndi),
    ("mapgyver.media.omt", MediaKind::Omt),
    ("mapgyver.media.composition", MediaKind::Composition),
    ("mapgyver.media.matrix", MediaKind::Matrix),
    ("mapgyver.media.sequence", MediaKind::Sequence),
];

fn kind_for_item(node_type: &str) -> Option<MediaKind> {
    if node_type == super::reference::NODE_TYPE {
        Some(MediaKind::Reference)
    } else {
        SOURCES
            .into_iter()
            .find(|(alias, _)| *alias == node_type)
            .map(|(_, kind)| kind)
    }
}

#[derive(Clone, Copy, Default, Deserialize)]
pub(super) enum MediaCategory {
    Files,
    Generators,
    Inputs,
    Compositing,
    Simulation,
    #[default]
    Extensions,
}

impl MediaCategory {
    fn for_kind(kind: MediaKind) -> Self {
        match kind {
            MediaKind::Picture | MediaKind::Video => Self::Files,
            MediaKind::SolidColor | MediaKind::Text | MediaKind::Shader | MediaKind::Web => Self::Generators,
            MediaKind::Webcam | MediaKind::KinectV2 | MediaKind::SharedTexture | MediaKind::Ndi | MediaKind::Omt => {
                Self::Inputs
            }
            MediaKind::Composition | MediaKind::Matrix | MediaKind::Sequence | MediaKind::Reference => {
                Self::Compositing
            }
            MediaKind::ParticleSystem => Self::Simulation,
            MediaKind::Extension => Self::Extensions,
        }
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Files => "Files",
            Self::Generators => "Generators",
            Self::Inputs => "Inputs",
            Self::Compositing => "Compositing",
            Self::Simulation => "Simulation",
            Self::Extensions => "Extensions",
        }
    }
}

pub(crate) fn media_choices(engine: &AppEngine) -> Vec<super::protocol::MediaCreationChoice> {
    use super::protocol::MediaCreationChoice;

    let mut choices: Vec<_> = std::iter::once((super::reference::NODE_TYPE, MediaKind::Reference))
        .chain(SOURCES)
        .map(|(alias, media_kind)| MediaCreationChoice {
            media_kind,
            media_type: alias.into(),
            label: media_kind.default_label().into(),
        })
        .collect();
    if let Some(registry) = registry(engine) {
        choices.extend(registry.items().map(|item| MediaCreationChoice {
            media_kind: MediaKind::Extension,
            media_type: item.node_type,
            label: item.label,
        }));
    }
    choices
}

#[derive(Clone, Copy)]
pub(crate) enum MediaType<'a> {
    BuiltIn(MediaKind),
    Extension(&'a str),
}

impl<'a> MediaType<'a> {
    pub(crate) fn from_catalog(media_type: &'a str) -> Result<Self, String> {
        if let Some(id) = media_type.strip_prefix(super::extensions::CATALOG_PREFIX) {
            return Ok(Self::Extension(id));
        }
        kind_for_item(media_type)
            .map(Self::BuiltIn)
            .ok_or_else(|| "unknown media type".into())
    }

    pub(crate) fn label(self, engine: &AppEngine) -> Result<&str, String> {
        match self {
            Self::BuiltIn(kind) => Ok(kind.default_label()),
            Self::Extension(id) => registry(engine)
                .and_then(|registry| registry.label(id))
                .ok_or_else(|| unavailable(id)),
        }
    }

    pub(crate) fn owned_tree(self, engine: &AppEngine, label: String) -> Result<NodeTree, String> {
        match self {
            Self::BuiltIn(MediaKind::Reference) => Ok(NodeTree::new(super::ReferenceNode::from_source(label, None))),
            _ => Ok(self.media(engine, label)?.0),
        }
    }

    pub(super) fn media(self, engine: &AppEngine, label: String) -> Result<(NodeTree, ChannelReference), String> {
        match self {
            Self::BuiltIn(kind) => media(engine, kind, label),
            Self::Extension(id) => registry(engine)
                .and_then(|registry| registry.create(id, Some(label)))
                .ok_or_else(|| unavailable(id)),
        }
    }
}

fn unavailable(id: &str) -> String {
    format!("media extension '{id}' is unavailable")
}

pub(super) fn registry(engine: &AppEngine) -> Option<&super::extensions::Registry> {
    let AppNode::MediaManager(manager) = engine.nodes.get(super::authoring::manager(engine).ok()?)? else {
        return None;
    };
    Some(&manager.extensions)
}

pub(crate) fn media(
    engine: &AppEngine,
    kind: MediaKind,
    label: String,
) -> Result<(NodeTree, ChannelReference), String> {
    if kind == MediaKind::Extension {
        return Err("Choose an installed media type from the catalog".into());
    }
    let lookup = |id| engine.nodes.get(id).map(|node| node as &dyn Node);
    let context = UserItemCreationContext::new(engine.root, &lookup);
    Ok(live_media(&context, kind, label))
}

pub(super) fn channel(engine: &AppEngine, kind: MediaKind, label: String) -> ChannelNode {
    let lookup = |id| engine.nodes.get(id).map(|node| node as &dyn Node);
    live_channel(&UserItemCreationContext::new(engine.root, &lookup), kind, label)
}

pub(super) fn live_channel(context: &UserItemCreationContext<'_>, kind: MediaKind, label: String) -> ChannelNode {
    if !matches!(kind, MediaKind::Ndi | MediaKind::Omt) {
        return ChannelNode::from_definition(label, ChannelDefinition::for_media(kind));
    }
    let catalog = sender_catalog(context, kind);
    let external_only = catalog.default_sender.is_some();
    let mut channel = ChannelNode::from_definition(
        label,
        ChannelDefinition {
            source: sender_source(kind, catalog.default_sender),
            ..ChannelDefinition::for_media(kind)
        },
    );
    channel.initialize_sender_defaults(catalog.options, external_only);
    channel
}

pub(super) fn tree_with_context(node_type: &str, context: &UserItemCreationContext<'_>) -> Option<NodeTree> {
    if let Some(extension_type) = node_type.strip_prefix(super::extensions::CATALOG_PREFIX) {
        return manager(context)?
            .extensions
            .create(extension_type, None)
            .map(|(tree, _)| tree);
    }
    let Some((_, kind)) = SOURCES.into_iter().find(|(alias, _)| *alias == node_type) else {
        return tree(node_type);
    };
    let (mut tree, _) = live_media(context, kind, kind.default_label().into());
    if matches!(kind, MediaKind::Video | MediaKind::Picture) {
        tree.node
            .as_any_mut()
            .downcast_mut::<super::MediaNode>()?
            .pick_source_on_creation();
    }
    Some(tree)
}

/// Route the first newly authored manager media, not media owned by another editor.
pub(super) fn assign_first_media(ctx: &mut ProcessCtx, media: &dyn Node) {
    let Some(tree) = ctx.tree_snapshot() else { return };
    let Some(manager) = tree.child_ids_slice(tree.root()).iter().copied().find(|&id| {
        tree.node(id)
            .is_some_and(|node| node.node_type == "mapgyver.media.manager")
    }) else {
        return;
    };

    let mut pending = vec![tree.child_ids_slice(manager).iter()];
    let mut found = false;
    while let Some(children) = pending.last_mut() {
        let Some(&id) = children.next() else {
            pending.pop();
            continue;
        };
        let Some(node) = tree.node(id) else { continue };
        match node.node_type.as_str() {
            "mapgyver.media.folder" => pending.push(tree.child_ids_slice(id).iter()),
            "mapgyver.media" | super::reference::NODE_TYPE if node.id == media.id() => found = true,
            "mapgyver.media" | super::reference::NODE_TYPE => return,
            _ => {}
        }
    }
    if found
        && let Some(channels) = tree.find_child_by_decl_id(media.id(), "channels")
        && let Some(output) = tree
            .child_ids_slice(channels)
            .iter()
            .filter_map(|&id| tree.node(id))
            .find(|node| {
                matches!(
                    node.node_type.as_str(),
                    "mapgyver.media.channel" | super::reference::OUTPUT_TYPE
                )
            })
    {
        let source = ChannelReference {
            media: MediaId(media.node_data().meta.uuid),
            channel: ChannelId(output.uuid),
        };
        crate::screens::creation::assign_initial_source(ctx, source);
    }
}

fn manager<'a>(context: &UserItemCreationContext<'a>) -> Option<&'a super::MediaManagerNode> {
    let mut next = context
        .node(context.root())
        .and_then(|node| node.node_data().first_child);
    while let Some(id) = next {
        let node = context.node(id)?;
        if let Some(manager) = node.as_any().downcast_ref::<super::MediaManagerNode>() {
            return Some(manager);
        }
        next = node.node_data().next_sibling;
    }
    None
}

fn sender_catalog(context: &UserItemCreationContext<'_>, kind: MediaKind) -> super::sender_catalog::Snapshot {
    manager(context).map_or_else(Default::default, |manager| manager.sender_catalog(kind).snapshot())
}

fn live_media(context: &UserItemCreationContext<'_>, kind: MediaKind, label: String) -> (NodeTree, ChannelReference) {
    if !kind.has_sender_selection() {
        return default_media_tree(kind, label);
    }
    let catalog = sender_catalog(context, kind);
    let external_only = catalog.default_sender.is_some();
    let definition = ChannelDefinition {
        source: sender_source(kind, catalog.default_sender),
        ..ChannelDefinition::for_media(kind)
    };
    let (mut tree, reference) = media_tree(label, definition);
    tree.node
        .as_any_mut()
        .downcast_mut::<super::MediaNode>()
        .unwrap()
        .initialize_auto_sender_selection();
    for child in &mut tree.children[0].children {
        if let Some(channel) = child.node.as_any_mut().downcast_mut::<super::ChannelNode>() {
            channel.initialize_sender_defaults(catalog.options.clone(), external_only);
        }
    }
    (tree, reference)
}

fn default_media_tree(kind: MediaKind, label: String) -> (NodeTree, ChannelReference) {
    #[allow(unused_mut)]
    let (mut tree, reference) = media_tree(label, ChannelDefinition::for_media(kind));
    #[cfg(webcam_runtime)]
    if kind == MediaKind::Webcam {
        tree.children[0].children[0]
            .node
            .as_any_mut()
            .downcast_mut::<ChannelNode>()
            .unwrap()
            .select_initial_webcam();
    }
    (tree, reference)
}

fn sender_source(kind: MediaKind, sender: Option<String>) -> ChannelSource {
    match kind {
        MediaKind::Ndi => ChannelSource::Ndi { sender },
        MediaKind::Omt => ChannelSource::Omt { sender },
        _ => ChannelSource::Spout { sender },
    }
}

pub(super) fn items() -> Vec<UserCreatableItem> {
    let mut items = vec![UserCreatableItem::new(
        "mapgyver.media.folder",
        "mapgyver.media.folder",
        "Folder",
    )];
    items.extend(SOURCES.into_iter().map(|(node_type, kind)| {
        UserCreatableItem::new(node_type, "mapgyver.media", kind.default_label())
            .with_menu_path([MediaCategory::for_kind(kind).label()])
    }));
    items.push(
        UserCreatableItem::new(super::reference::NODE_TYPE, super::reference::NODE_TYPE, "Reference")
            .with_menu_path([MediaCategory::Compositing.label()]),
    );
    items
}

pub(super) fn tree(node_type: &str) -> Option<NodeTree> {
    if node_type == super::reference::NODE_TYPE {
        return Some(NodeTree::new(super::ReferenceNode::new()));
    }
    if node_type == "mapgyver.media.folder" {
        return Some(NodeTree::new(MediaFolderNode::new("Folder".into())));
    }
    let (_, kind) = SOURCES.into_iter().find(|(alias, _)| *alias == node_type)?;
    Some(default_media_tree(kind, kind.default_label().into()).0)
}
