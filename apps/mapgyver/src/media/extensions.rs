//! MapGyver's contribution point for media backed by Golden extension packages.
use crate::app::{AppEngine, AppNode};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use golden_core::{
    edit::{Edit, NodeTree},
    extensions::{
        ExtensionDiscovery, ExtensionNode, ExtensionNodeAvailability, ExtensionPackage, HostCapabilities, NodeField,
        qualified_id, split_qualified_id,
    },
    node::{DeclId, Folder, Node, NodeId, NodeUserPermissions, UserCreatableItem},
    parameter::{ParamValue, Parameter},
};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, HashSet},
    sync::{Arc, Mutex},
};

use super::{
    MediaNode,
    creation::MediaCategory,
    protocol::{
        ChannelDefinition, ChannelReference, MediaExtensionEditor, MediaExtensionMenu, MediaExtensionMenuAction,
        MediaExtensionMenuContribution, MediaId, MediaKind,
    },
    sequence::{animation::Samples, preset_layers},
};

pub(super) mod canvas;
#[cfg(particle_gpu)]
pub(super) mod compute;
pub(crate) use canvas::MAX_CANVAS_COMMANDS;

const POINT: &str = "mapgyver.media";
pub(super) const CATALOG_PREFIX: &str = "mapgyver.media.extension:";
const PARAMETERS: &str = "parameters";
const SETTINGS: &str = "parameters/extension_settings";

pub(crate) fn capabilities() -> HostCapabilities {
    HostCapabilities {
        apis: [
            (POINT.into(), 1),
            ("mapgyver.media.editor-frame".into(), 1),
            ("mapgyver.media.canvas".into(), 1),
            ("mapgyver.media.menu".into(), 1),
            (preset_layers::POINT.into(), 1),
            #[cfg(particle_gpu)]
            ("mapgyver.media.compute".into(), 2),
        ]
        .into(),
        extension_points: [POINT.into(), preset_layers::POINT.into()].into(),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Definition {
    label: String,
    node: String,
    #[serde(default)]
    category: MediaCategory,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    menu: Option<MediaExtensionMenu>,
    #[serde(default)]
    editor: Option<String>,
    #[serde(default)]
    viewport: Option<Viewport>,
    renderer: Renderer,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Viewport {
    inspector: Vec<String>,
    #[serde(default)]
    embed_panel: Option<super::protocol::ViewportPanelPlacement>,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
enum Renderer {
    FlatColor {
        parameter: String,
    },
    Canvas {
        layout: canvas::Layout,
        #[serde(skip)]
        prepared: Option<golden_extension_runtime::CompiledOperation>,
    },
    #[cfg(particle_gpu)]
    Compute {
        layout: compute::Layout,
        #[serde(skip)]
        prepared: Option<golden_video::compute::ComputeInvocation>,
    },
}

struct Registration {
    label: String,
    node_type: String,
    category: MediaCategory,
    icon: Option<String>,
    menu: Option<MediaExtensionMenu>,
    renderer: Renderer,
    editor: Option<MediaExtensionEditor>,
}

#[derive(Default)]
pub(super) struct Registry {
    discovery: Option<Arc<ExtensionDiscovery>>,
    registrations: BTreeMap<String, Registration>,
    pub(super) preset_layers: preset_layers::Catalog,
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
        let preset_layers = preset_layers::Catalog::new(discovery.as_deref(), |id| {
            registrations
                .get(id)
                .map(|registration| registration.node_type.as_str())
        });
        Self {
            discovery,
            registrations,
            preset_layers,
        }
    }

    pub(super) fn items(&self) -> impl Iterator<Item = UserCreatableItem> + '_ {
        self.registrations.iter().map(|(id, registration)| {
            let mut item =
                UserCreatableItem::new(format!("{CATALOG_PREFIX}{id}"), "mapgyver.media", &registration.label)
                    .with_menu_path([registration.category.label()]);
            item.icon.clone_from(&registration.icon);
            item
        })
    }

    pub(super) fn label(&self, id: &str) -> Option<&str> {
        self.registrations.get(id).map(|item| item.label.as_str())
    }

    pub(super) fn discovery(&self) -> Option<&ExtensionDiscovery> {
        self.discovery.as_deref()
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
        // The media declaration fills the built-in fields in this folder when inserted.
        let mut parameters = Folder::new_schema_owned("Media Parameters");
        let meta = &mut parameters.node_data_mut().meta;
        meta.decl_id = DeclId(PARAMETERS.into());
        meta.short_name = PARAMETERS.into();
        meta.presentation.default_color = Some(crate::parameters::folder_colors::MEDIA);
        tree.push_child(NodeTree::new(parameters).with_child(settings));
        Some((tree, reference))
    }
}

fn registration(package: &ExtensionPackage, id: &str, definition: &serde_json::Value) -> Result<Registration, String> {
    let manifest = package.manifest();
    let mut definition: Definition = serde_json::from_value(definition.clone()).map_err(|error| error.to_string())?;
    if definition.label.trim().is_empty() {
        return Err("media contribution requires a label".into());
    }
    let node = manifest
        .nodes
        .iter()
        .find(|node| node.id == definition.node)
        .ok_or("media settings node is missing")?;
    let node_type = qualified_id(&manifest.id, &node.id);
    if let Some(menu) = &definition.menu {
        if menu.label.trim().is_empty() || menu.items.is_empty() || menu.items.len() > 16 {
            return Err("media menu requires a label and between 1 and 16 items".into());
        }
        for item in &menu.items {
            if item.label.trim().is_empty() {
                return Err("media menu item requires a label".into());
            }
            match &item.action {
                MediaExtensionMenuAction::ClearRecords { collection }
                    if !matches!(field(&node.fields, collection), Some(NodeField::Collection { .. })) =>
                {
                    return Err("clearRecords requires a record collection on the media settings node".into());
                }
                MediaExtensionMenuAction::ClearRecords { .. } => {}
            }
        }
    }
    let mut editor = if let Some(editor) = &definition.editor {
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
            viewport: None,
        })
    } else {
        None
    };
    match &mut definition.renderer {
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
        Renderer::Canvas { layout, prepared } => *prepared = Some(layout.prepare(package, &node.fields)?),
        #[cfg(particle_gpu)]
        Renderer::Compute { layout, prepared } => {
            let program = layout.prepare(package, &node.fields)?;
            if let Some(viewport) = &definition.viewport {
                let editor = editor.as_mut().ok_or("native viewport requires an editor panel")?;
                let mut config = layout.viewport(&program, &node.fields, &viewport.inspector)?;
                config.embed_panel = viewport.embed_panel;
                editor.viewport = Some(config);
            }
            *prepared = Some(program);
        }
        Renderer::FlatColor { .. } => {}
    }
    if definition.viewport.is_some() && editor.as_ref().is_none_or(|editor| editor.viewport.is_none()) {
        return Err("native viewport requires a compute renderer".into());
    }
    Ok(Registration {
        label: definition.label,
        node_type,
        category: definition.category,
        icon: definition
            .icon
            .as_deref()
            .map(|path| media_icon(package, path))
            .transpose()?,
        menu: definition.menu,
        renderer: definition.renderer,
        editor,
    })
}

fn media_icon(package: &ExtensionPackage, path: &str) -> Result<String, String> {
    let mime = if path.ends_with(".svg") {
        "image/svg+xml"
    } else if path.ends_with(".png") {
        "image/png"
    } else {
        return Err("media icon must be an SVG or PNG package asset".into());
    };
    let bytes = package.asset(path).ok_or("media icon asset is missing")?;
    if bytes.is_empty() || bytes.len() > 8 * 1024 {
        return Err("media icon must contain between 1 and 8192 bytes".into());
    }
    // Workbench icons from packages are displayed as images in the browser's image context.
    Ok(format!("data:{mime};base64,{}", STANDARD.encode(bytes)))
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

pub(super) fn menus(engine: &AppEngine) -> Vec<MediaExtensionMenuContribution> {
    super::creation::registry(engine).map_or_else(Vec::new, |registry| {
        registry
            .registrations
            .iter()
            .filter_map(|(id, item)| {
                Some(MediaExtensionMenuContribution {
                    extension_type: id.clone(),
                    menu: item.menu.clone()?,
                })
            })
            .collect()
    })
}

pub(super) fn run_menu_item(engine: &mut AppEngine, media: MediaId, item: u32) -> Result<(), String> {
    let (id, _) = super::authoring::media(engine, media)?;
    let Some(AppNode::Media(media)) = engine.nodes.get(id) else {
        return Err("select extension media first".into());
    };
    let settings = active_settings(engine, media).ok_or("media extension settings are unavailable")?;
    let action = super::creation::registry(engine)
        .and_then(|registry| registry.registrations.get(media.extension_type()))
        .and_then(|registration| registration.menu.as_ref())
        .and_then(|menu| menu.items.get(item as usize))
        .ok_or("media menu item is unavailable")?;
    match &action.action {
        MediaExtensionMenuAction::ClearRecords { collection } => {
            let folder = child_path(engine, settings, collection)
                .filter(|id| engine.nodes.get(*id).is_some_and(|node| node.as_any().is::<Folder>()))
                .ok_or("media record collection is missing")?;
            let records: Vec<_> = children(engine, folder).collect();
            for node in records {
                engine.edits.push(Edit::RemoveNode { node });
            }
        }
    }
    Ok(())
}

pub(super) fn field<'a>(fields: &'a [NodeField], path: &str) -> Option<&'a NodeField> {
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
            let Some(folder) = parent
                .and_then(|id| engine.nodes.get(id))
                .filter(|node| crate::parameters::is_parameter_folder(*node))
            else {
                return false;
            };
            return matches!(folder.node_data().parent.and_then(|id| engine.nodes.get(id)),
                Some(AppNode::Media(media)) if media.kind() == MediaKind::Extension);
        }
        if matches!(node, AppNode::Media(_)) {
            break;
        }
        current = parent;
    }
    false
}

fn parameters(engine: &AppEngine, media: &MediaNode) -> Option<NodeId> {
    let id = child(engine, media, PARAMETERS)?;
    crate::parameters::is_parameter_folder(engine.nodes.get(id)?).then_some(id)
}

pub(super) fn validate_settings(engine: &AppEngine, media: &MediaNode) -> Result<bool, String> {
    let mut found = false;
    for id in parameters(engine, media)
        .into_iter()
        .flat_map(|id| children(engine, id))
    {
        let Some(node) = engine.nodes.get(id) else { continue };
        if !matches!(node, AppNode::ExtensionNode(_)) && node.node_data().meta.decl_id.0 != SETTINGS {
            continue;
        }
        let AppNode::ExtensionNode(settings) = node else {
            return Err("invalid settings node for extension media".into());
        };
        let identity = settings
            .identity()
            .and_then(|identity| split_qualified_id(&identity.id));
        if media.kind() != MediaKind::Extension
            || found
            || settings.node_data().meta.decl_id.0 != SETTINGS
            || !matches!((split_qualified_id(media.extension_type()), identity),
                (Some((media_package, _)), Some((settings_package, _))) if media_package == settings_package)
        {
            return Err("invalid settings owner for extension media".into());
        }
        found = true;
    }
    Ok(found)
}

fn binding<'a>(engine: &'a AppEngine, media: &MediaNode) -> Option<(&'a Renderer, NodeId)> {
    let registry = super::creation::registry(engine)?;
    let item = registry.registrations.get(media.extension_type())?;
    let settings = child(engine, engine.nodes.get(parameters(engine, media)?)?, SETTINGS)?;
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

pub(super) fn active_settings(engine: &AppEngine, media: &MediaNode) -> Option<NodeId> {
    binding(engine, media).map(|(_, settings)| settings)
}

pub(super) fn animation_parameters(engine: &AppEngine, media: &MediaNode) -> Option<(NodeId, HashSet<NodeId>)> {
    let (renderer, settings) = binding(engine, media)?;
    let resolve = |path: &str| child_path(engine, settings, path);
    let parameters = match renderer {
        Renderer::FlatColor { parameter } => resolve(parameter).into_iter().collect(),
        Renderer::Canvas { .. } => return None,
        #[cfg(particle_gpu)]
        Renderer::Compute { layout, .. } => layout.parameter_paths().filter_map(resolve).collect(),
    };
    Some((settings, parameters))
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
        Renderer::Canvas { .. } => Some(ChannelSource::ExtensionCanvas),
        #[cfg(particle_gpu)]
        Renderer::Compute { prepared, .. } => Some(ChannelSource::ExtensionCompute {
            canvas: prepared.as_ref()?.output_descriptor().extent,
        }),
    }
}

pub(super) fn canvas(engine: &AppEngine, media: &MediaNode, samples: &Samples) -> Option<Arc<canvas::Scene>> {
    let (Renderer::Canvas { layout, prepared }, settings) = binding(engine, media)? else {
        return None;
    };
    media.extensions.canvas.get(media.preview_revision(), samples, || {
        canvas::Scene::capture(engine, layout, prepared.as_ref()?, settings, samples)
    })
}

#[cfg(particle_gpu)]
pub(super) fn compute(engine: &AppEngine, media: &MediaNode, samples: &Samples) -> Option<Arc<compute::Capture>> {
    let (Renderer::Compute { layout, prepared }, settings) = binding(engine, media)? else {
        return None;
    };
    let prepared = prepared.as_ref()?;
    media.extensions.compute.get(media.preview_revision(), samples, || {
        let mut live = media.extensions.live_uniform.lock().ok()?;
        layout.capture(prepared, engine, settings, samples, &mut live)
    })
}

#[derive(Default)]
pub(super) struct RuntimeCapture {
    canvas: CaptureCache<canvas::Scene>,
    #[cfg(particle_gpu)]
    compute: CaptureCache<compute::Capture>,
    #[cfg(particle_gpu)]
    live_uniform: Mutex<Option<golden_video::compute::LiveUniform>>,
}

#[cfg(particle_gpu)]
pub(super) fn live_editor_operation(
    engine: &mut AppEngine,
    operation: &str,
    payload: serde_json::Value,
) -> Result<serde_json::Value, String> {
    use golden_core::node::NodeUuid;
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Write {
        media: MediaId,
        name: String,
        bytes: Vec<u8>,
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Remove {
        media: MediaId,
        row: NodeUuid,
    }
    enum Input {
        Write(String, Vec<u8>),
        Remove(NodeUuid),
    }
    let (media_id, input) = if operation == "write-compute-input" {
        let Write { media, name, bytes } = serde_json::from_value(payload).map_err(|error| error.to_string())?;
        (media, Input::Write(name, bytes))
    } else {
        let Remove { media, row } = serde_json::from_value(payload).map_err(|error| error.to_string())?;
        (media, Input::Remove(row))
    };
    let (id, _) = super::authoring::media(engine, media_id)?;
    let Some(AppNode::Media(media)) = engine.nodes.get(id) else {
        return Err("select compute media first".into());
    };
    let Some((Renderer::Compute { layout, .. }, settings)) = binding(engine, media) else {
        return Err("compute media is unavailable".into());
    };
    if let Input::Write(name, bytes) = input {
        let mut live = media
            .extensions
            .live_uniform
            .lock()
            .map_err(|_| "transient input is unavailable")?;
        layout.write_input(&mut live, &name, bytes)?;
    } else if let Input::Remove(row) = input {
        let folder = layout
            .texture_rows_folder(engine, settings)
            .ok_or("texture collection is unavailable")?;
        let node = engine
            .node_id_by_uuid(row)
            .filter(|id| children(engine, folder).any(|child| child == *id))
            .ok_or("texture row is outside the collection")?;
        engine.edits.push(Edit::RemoveNode { node });
    }
    Ok(serde_json::Value::Null)
}

struct CaptureCache<T>(Mutex<Option<(u64, Option<Arc<T>>)>>);

impl<T> Default for CaptureCache<T> {
    fn default() -> Self {
        Self(Mutex::default())
    }
}

impl<T> CaptureCache<T> {
    fn get(&self, revision: u64, samples: &Samples, capture: impl FnOnce() -> Option<T>) -> Option<Arc<T>> {
        if !samples.is_empty() {
            return capture().map(Arc::new);
        }
        let mut slot = self.0.lock().ok()?;
        if let Some((cached_revision, cached)) = &*slot
            && *cached_revision == revision
        {
            return cached.clone();
        }
        let captured = capture().map(Arc::new);
        *slot = Some((revision, captured.clone()));
        captured
    }
}

fn children(engine: &AppEngine, parent: NodeId) -> impl Iterator<Item = NodeId> + '_ {
    let first = engine.nodes.get(parent).and_then(|node| node.node_data().first_child);
    std::iter::successors(first, |id| {
        engine.nodes.get(*id).and_then(|node| node.node_data().next_sibling)
    })
}

fn value<'a>(engine: &'a AppEngine, owner: NodeId, path: &str, samples: &'a Samples) -> Option<&'a ParamValue> {
    let parameter = child_path(engine, owner, path)?;
    let field = engine.nodes.get(parameter)?.as_any().downcast_ref::<Parameter>()?;
    Some(samples.get(&parameter).unwrap_or(&field.value))
}

pub(super) fn child_path(engine: &AppEngine, mut parent: NodeId, path: &str) -> Option<NodeId> {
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
