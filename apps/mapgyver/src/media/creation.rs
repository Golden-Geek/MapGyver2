//! One backend catalog and complete subtree factory for every document creation surface.
use super::{
    ChannelNode, MediaFolderNode,
    authoring::media_tree,
    protocol::{ChannelDefinition, ChannelId, ChannelReference, ChannelSource, MediaId, MediaKind},
};
use crate::app::{AppEngine, AppNode};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use golden_core::{
    blueprints::{BlueprintDecl, BlueprintId},
    edit::NodeTree,
    node::{Node, UserCreatableItem, UserItemCreationContext},
    process_ctx::ProcessCtx,
};

const SOLID_COLOR_TYPE: &str = "mapgyver.media.solid_color";
pub(super) const MEDIA_ITEM_KIND: &str = "mapgyver.media";
pub(super) const MEDIA_CATALOG_PARENTS: [&str; 2] = ["mapgyver.media.manager", "mapgyver.media.folder"];
const SOURCES: [(&str, MediaKind); 15] = [
    (SOLID_COLOR_TYPE, MediaKind::SolidColor),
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

fn catalog_kind(node_type: &str) -> Option<MediaKind> {
    if node_type == super::reference::NODE_TYPE {
        return Some(MediaKind::Reference);
    }
    SOURCES
        .into_iter()
        .find(|(alias, _)| *alias == node_type)
        .map(|(_, kind)| kind)
}

pub(super) enum MediaCategory {
    Files,
    Generators,
    Inputs,
    Compositing,
    Simulation,
}

impl MediaCategory {
    fn for_kind(kind: MediaKind) -> Self {
        match kind {
            MediaKind::Picture | MediaKind::Video => Self::Files,
            MediaKind::SolidColor | MediaKind::Text | MediaKind::Shader | MediaKind::Web | MediaKind::Extension => {
                Self::Generators
            }
            MediaKind::Webcam | MediaKind::KinectV2 | MediaKind::SharedTexture | MediaKind::Ndi | MediaKind::Omt => {
                Self::Inputs
            }
            MediaKind::Composition | MediaKind::Matrix | MediaKind::Sequence | MediaKind::Reference => {
                Self::Compositing
            }
            MediaKind::ParticleSystem => Self::Simulation,
        }
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Files => "Files",
            Self::Generators => "Generators",
            Self::Inputs => "Inputs",
            Self::Compositing => "Compositing",
            Self::Simulation => "Simulation",
        }
    }
}

pub(crate) fn register(engine: &mut AppEngine) {
    let kind = MediaKind::SolidColor;
    let label = kind.default_label();
    let icon = include_bytes!("../../ui/src/lib/icons/nodes/solid_color.svg");
    let declaration =
        BlueprintDecl::<AppNode>::new(BlueprintId::new(SOLID_COLOR_TYPE), label, MEDIA_ITEM_KIND, move || {
            super::MediaNode::from_kind(label.into(), kind).into()
        })
        .with_unprefixed_catalog_id()
        .with_catalog_parent_types(MEDIA_CATALOG_PARENTS)
        .with_menu_path([MediaCategory::for_kind(kind).label()])
        .with_icon(icon_uri(icon))
        .with_catalog_tree(move || default_media_tree(kind, label.into()).0);
    engine.register_blueprint(declaration);
}

pub(super) fn icon_uri(svg: &[u8]) -> String {
    format!("data:image/svg+xml;base64,{}", STANDARD.encode(svg))
}

pub(crate) fn media_choices(engine: &AppEngine) -> Vec<super::protocol::MediaCreationChoice> {
    use super::protocol::MediaCreationChoice;

    let Ok(parent) = super::authoring::manager(engine) else {
        return Vec::new();
    };
    engine
        .catalog_creatable_items(parent)
        .into_iter()
        .filter_map(|item| {
            Some(MediaCreationChoice {
                media_kind: catalog_kind(&item.node_type)
                    .or_else(|| (item.item_kind == MEDIA_ITEM_KIND).then_some(MediaKind::Extension))?,
                media_type: item.node_type,
                label: item.label,
            })
        })
        .collect()
}

pub(crate) enum Factory<'a> {
    BuiltIn(MediaKind),
    Registered { node_type: &'a str, label: String },
}

impl<'a> Factory<'a> {
    pub(crate) fn by_type(engine: &AppEngine, node_type: &'a str) -> Result<Self, String> {
        if let Some(kind) = catalog_kind(node_type) {
            return Ok(Self::BuiltIn(kind));
        }
        let parent = super::authoring::manager(engine)?;
        let item = engine
            .catalog_creatable_items(parent)
            .into_iter()
            .find(|item| item.item_kind == MEDIA_ITEM_KIND && item.node_type == node_type)
            .ok_or("unknown media type")?;
        Ok(Self::Registered {
            node_type,
            label: item.label,
        })
    }

    pub(crate) fn label(&self) -> &str {
        match self {
            Self::BuiltIn(kind) => kind.default_label(),
            Self::Registered { label, .. } => label,
        }
    }

    pub(crate) fn tree(self, engine: &AppEngine, label: String) -> Result<NodeTree, String> {
        match self {
            Self::BuiltIn(MediaKind::Reference) => Ok(NodeTree::new(super::ReferenceNode::from_source(label, None))),
            Self::BuiltIn(MediaKind::Extension) => Err("choose an Extension Media type from the catalog".into()),
            Self::BuiltIn(kind) => Ok(builtin_tree(engine, kind, label)),
            Self::Registered { node_type, .. } => {
                let mut tree = engine
                    .prepare_blueprint_catalog_tree(node_type, MEDIA_ITEM_KIND)
                    .ok_or("media source is unavailable")?;
                tree.node.node_data_mut().meta.label = label;
                Ok(tree)
            }
        }
    }
}

pub(super) fn reference(tree: &NodeTree) -> Result<ChannelReference, String> {
    let channel = tree
        .children
        .iter()
        .find(|child| child.node.node_data().meta.decl_id.0.as_str() == "channels")
        .and_then(|channels| channels.children.first())
        .ok_or("media factory requires an output channel")?;
    Ok(ChannelReference {
        media: MediaId(tree.node.node_data().meta.uuid),
        channel: ChannelId(channel.node.node_data().meta.uuid),
    })
}

fn builtin_tree(engine: &AppEngine, kind: MediaKind, label: String) -> NodeTree {
    if let Some((node_type, _)) = SOURCES.iter().find(|(_, candidate)| *candidate == kind)
        && let Some(mut tree) = engine.prepare_blueprint_catalog_tree(node_type, MEDIA_ITEM_KIND)
    {
        tree.node.node_data_mut().meta.label = label;
        return tree;
    }
    let lookup = |id| engine.nodes.get(id).map(|node| node as &dyn Node);
    let context = UserItemCreationContext::new(engine.root, &lookup);
    live_media(&context, kind, label).0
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
    items.extend(
        SOURCES
            .into_iter()
            .filter(|(node_type, _)| *node_type != SOLID_COLOR_TYPE)
            .map(|(node_type, kind)| {
                UserCreatableItem::new(node_type, MEDIA_ITEM_KIND, kind.default_label())
                    .with_menu_path([MediaCategory::for_kind(kind).label()])
            }),
    );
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
