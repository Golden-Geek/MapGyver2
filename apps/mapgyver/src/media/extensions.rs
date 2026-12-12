//! MapGyver's contribution point for media backed by Golden extension packages.
use crate::app::{AppEngine, AppNode};
use golden_core::{
    edit::NodeTree,
    extensions::{
        ExtensionDiscovery, ExtensionNode, ExtensionNodeAvailability, ExtensionPackage, HostCapabilities, NodeField,
        qualified_id, split_qualified_id,
    },
    node::{DeclId, Node, NodeId, NodeUserPermissions, UserCreatableItem},
    parameter::{ParamValue, Parameter},
};
use serde::Deserialize;
use std::{collections::BTreeMap, sync::Arc};

use super::{
    MediaNode,
    protocol::{ChannelDefinition, ChannelReference, MediaExtensionEditor, MediaKind},
    sequence::animation::Samples,
};

pub(super) mod drawing;
pub(crate) use drawing::MAX_DRAWING_DABS;

const POINT: &str = "mapgyver.media";
pub(super) const CATALOG_PREFIX: &str = "mapgyver.media.extension:";
const SETTINGS: &str = "extension_settings";

pub(crate) fn capabilities() -> HostCapabilities {
    HostCapabilities {
        apis: [(POINT.into(), 1), ("mapgyver.media.canvas-strokes".into(), 1)].into(),
        extension_points: [POINT.into()].into(),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Definition {
    label: String,
    node: String,
    #[serde(default)]
    editor: Option<String>,
    renderer: Renderer,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
enum Renderer {
    FlatColor { parameter: String },
    CanvasStrokes { layout: drawing::Layout },
}

struct Registration {
    label: String,
    node_type: String,
    renderer: Renderer,
    editor: Option<MediaExtensionEditor>,
}

#[derive(Default)]
pub(super) struct Registry {
    discovery: Option<Arc<ExtensionDiscovery>>,
    registrations: BTreeMap<String, Registration>,
}

impl Registry {
    pub(super) fn new(discovery: Option<Arc<ExtensionDiscovery>>) -> Self {
        let mut registrations = BTreeMap::new();
        if let Some(discovery) = &discovery {
            for package in discovery.packages() {
                let manifest = package.manifest();
                for contribution in manifest.contributions.iter().filter(|item| item.point == POINT) {
                    let id = qualified_id(&manifest.id, &contribution.id);
                    match registration(package, &id, &contribution.definition) {
                        Ok(registration) => {
                            registrations.insert(id, registration);
                        }
                        Err(error) => eprintln!("[mapgyver-media-extension] {id}: {error}"),
                    }
                }
            }
        }
        Self {
            discovery,
            registrations,
        }
    }

    pub(super) fn items(&self) -> impl Iterator<Item = UserCreatableItem> + '_ {
        self.registrations
            .iter()
            .map(|(id, item)| UserCreatableItem::new(format!("{CATALOG_PREFIX}{id}"), "mapgyver.media", &item.label))
    }

    pub(super) fn label(&self, id: &str) -> Option<&str> {
        self.registrations.get(id).map(|item| item.label.as_str())
    }

    pub(super) fn create(&self, id: &str, label: Option<String>) -> Option<(NodeTree, ChannelReference)> {
        let item = self.registrations.get(id)?;
        let mut settings =
            ExtensionNode::create_catalog_item(self.discovery.as_deref()?, &format!("extension:{}", item.node_type))?;
        let meta = &mut settings.node.node_data_mut().meta;
        meta.decl_id = DeclId(SETTINGS.into());
        meta.user_permissions = NodeUserPermissions::none();

        let (mut tree, reference) = super::authoring::media_tree(
            label.unwrap_or_else(|| item.label.clone()),
            ChannelDefinition::for_media(MediaKind::Extension),
        );
        tree.node
            .as_any_mut()
            .downcast_mut::<MediaNode>()?
            .set_extension_type(id.into());
        tree.children.push(settings);
        Some((tree, reference))
    }
}

fn registration(package: &ExtensionPackage, id: &str, definition: &serde_json::Value) -> Result<Registration, String> {
    let manifest = package.manifest();
    let definition: Definition = serde_json::from_value(definition.clone()).map_err(|error| error.to_string())?;
    if definition.label.trim().is_empty() {
        return Err("media contribution requires a label".into());
    }
    let node = manifest
        .nodes
        .iter()
        .find(|node| node.id == definition.node)
        .ok_or("media settings node is missing")?;
    let node_type = qualified_id(&manifest.id, &node.id);
    let editor = if let Some(editor) = &definition.editor {
        let panel = manifest
            .panels
            .iter()
            .find(|panel| &panel.id == editor && panel.nodes.contains(&node.id))
            .ok_or("editor panel must declare access to the media settings node")?;
        Some(MediaExtensionEditor {
            extension_type: id.into(),
            node_type: node_type.clone(),
            panel_id: qualified_id(&manifest.id, &panel.id),
            label: panel.label.clone(),
        })
    } else {
        None
    };
    match &definition.renderer {
        Renderer::FlatColor { parameter }
            if !matches!(
                field(&node.fields, parameter),
                Some(NodeField::Parameter {
                    default: ParamValue::Color(..),
                    ..
                })
            ) =>
        {
            return Err("flatColor requires a Color parameter on the media settings node".into());
        }
        Renderer::CanvasStrokes { layout } => layout.validate(&node.fields)?,
        Renderer::FlatColor { .. } => {}
    }
    Ok(Registration {
        label: definition.label,
        node_type,
        renderer: definition.renderer,
        editor,
    })
}

pub(super) fn editors(engine: &AppEngine) -> Vec<MediaExtensionEditor> {
    super::creation::registry(engine).map_or_else(Vec::new, |registry| {
        registry
            .registrations
            .values()
            .filter_map(|item| item.editor.clone())
            .collect()
    })
}

fn field<'a>(fields: &'a [NodeField], path: &str) -> Option<&'a NodeField> {
    if let Some((folder, rest)) = path.split_once('/') {
        let fields = fields.iter().find_map(|field| match field {
            NodeField::Folder { id, fields, .. } if id == folder => Some(fields),
            _ => None,
        })?;
        return field(fields, rest);
    }
    fields.iter().find(|field| match field {
        NodeField::Folder { id, .. } | NodeField::Parameter { id, .. } | NodeField::Collection { id, .. } => id == path,
    })
}

/// A loaded project reconstructs its catalog from this startup's discovery.
pub(crate) fn configure(engine: &mut AppEngine) -> Result<(), String> {
    let id = super::authoring::manager(engine)?;
    let discovery = engine.extension_discovery().cloned();
    let Some(AppNode::MediaManager(manager)) = engine.nodes.get_mut(id) else {
        return Err("Medias is missing".into());
    };
    if manager.extensions.discovery.is_none() {
        manager.extensions = Registry::new(discovery);
    }
    Ok(())
}

pub(super) fn is_fixed_settings(engine: &AppEngine, id: NodeId) -> bool {
    let mut current = Some(id);
    while let Some(node) = current.and_then(|id| engine.nodes.get(id)) {
        let parent = node.node_data().parent;
        if matches!(node, AppNode::ExtensionNode(_)) && node.node_data().meta.decl_id.0 == SETTINGS {
            return matches!(parent.and_then(|id| engine.nodes.get(id)),
                Some(AppNode::Media(media)) if media.kind() == MediaKind::Extension);
        }
        if matches!(node, AppNode::Media(_)) {
            break;
        }
        current = parent;
    }
    false
}

pub(super) fn validate_settings(
    media: &MediaNode,
    settings: &ExtensionNode,
    already_present: bool,
) -> Result<(), String> {
    let identity = settings
        .identity()
        .and_then(|identity| split_qualified_id(&identity.id));
    if media.kind() != MediaKind::Extension
        || already_present
        || settings.node_data().meta.decl_id.0 != SETTINGS
        || !matches!((split_qualified_id(media.extension_type()), identity),
            (Some((media_package, _)), Some((settings_package, _))) if media_package == settings_package)
    {
        return Err("invalid settings owner for extension media".into());
    }
    Ok(())
}

fn binding<'a>(engine: &'a AppEngine, media: &MediaNode) -> Option<(&'a Renderer, NodeId)> {
    let registry = super::creation::registry(engine)?;
    let item = registry.registrations.get(media.extension_type())?;
    let settings = child(engine, media, SETTINGS)?;
    let AppNode::ExtensionNode(node) = engine.nodes.get(settings)? else {
        return None;
    };
    let identity = node.identity()?;
    if identity.id != item.node_type
        || identity.availability(registry.discovery.as_deref()?) != ExtensionNodeAvailability::Available
    {
        return None;
    }

    Some((&item.renderer, settings))
}

pub(super) fn source(
    engine: &AppEngine,
    media: &MediaNode,
    samples: &Samples,
) -> Option<super::protocol::ChannelSource> {
    use super::protocol::ChannelSource;
    let (renderer, settings) = binding(engine, media)?;
    match renderer {
        Renderer::FlatColor { parameter } => {
            let ParamValue::Color(r, g, b, a) = value(engine, settings, parameter, samples)? else {
                return None;
            };
            Some(ChannelSource::Extension {
                rgba: Some([*r as f32, *g as f32, *b as f32, *a as f32]),
            })
        }
        Renderer::CanvasStrokes { .. } => Some(ChannelSource::ExtensionCanvas),
    }
}

pub(super) fn canvas(engine: &AppEngine, media: &MediaNode, samples: &Samples) -> Option<Arc<drawing::Scene>> {
    let (Renderer::CanvasStrokes { layout }, settings) = binding(engine, media)? else {
        return None;
    };
    media
        .drawing
        .capture(media.preview_revision(), engine, layout, settings, samples)
}

fn value<'a>(engine: &'a AppEngine, owner: NodeId, path: &str, samples: &'a Samples) -> Option<&'a ParamValue> {
    let parameter = child_path(engine, owner, path)?;
    let field = engine.nodes.get(parameter)?.as_any().downcast_ref::<Parameter>()?;
    Some(samples.get(&parameter).unwrap_or(&field.value))
}

fn child_path(engine: &AppEngine, mut parent: NodeId, path: &str) -> Option<NodeId> {
    let mut end = 0;
    for segment in path.split('/') {
        end += segment.len();
        parent = child(engine, engine.nodes.get(parent)?, &path[..end])?;
        end += 1;
    }
    Some(parent)
}

fn child(engine: &AppEngine, parent: &dyn Node, declaration: &str) -> Option<NodeId> {
    let mut next = parent.node_data().first_child;
    while let Some(id) = next {
        let node = engine.nodes.get(id)?;
        if node.node_data().meta.decl_id.0 == declaration {
            return Some(id);
        }
        next = node.node_data().next_sibling;
    }
    None
}
