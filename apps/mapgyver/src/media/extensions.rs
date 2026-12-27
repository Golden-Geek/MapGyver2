//! Catalog and preparation contracts for package-owned media sources.
use crate::app::{AppEngine, AppNode};
use golden_core::{
    blueprints::BlueprintDecl,
    extensions::{
        AuthoredDefinition, Cardinality, ContractDescriptor, ContractKey, ContractResult, Diagnostic, DiagnosticCode,
        DiagnosticPhase, ExecutionClass, ExtensionBuilder, ExtensionCatalogContext, ExtensionViewportAction,
        FallbackPolicy, FeatureBudget, Field, LocalId, NativeSchema, PackageArtifact, Participation, PreparationPolicy,
        QualifiedId, ResolvedContribution, RetirementPolicy, Schema, SchemaDocument, SelectionScope, TaggedVariant,
        extension_blueprint_id,
    },
    node::{DeclId, Node, NodeId, NodeUserPermissions},
    parameter::ParamValue,
};
use golden_timeline::extensions::TimelineDefinition;
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

use super::{
    creation::{MEDIA_CATALOG_PARENTS, MEDIA_ITEM_KIND},
    protocol::{ChannelDefinition, MediaKind, SizePolicy},
    sequence::animation::Samples,
};

mod canvas;
pub(super) mod clip_layout;
pub(super) mod edits;
#[cfg(browser_preview)]
pub(crate) use edits::review::plugin as preview_plugin;
#[cfg(particle_gpu)]
mod field_input;
mod generation;
#[cfg(particle_gpu)]
pub(super) mod geometry;
#[cfg(particle_gpu)]
pub(crate) use geometry::track_authoring::prepare_project as prepare_animation_tracks;
mod input;
#[cfg(native_d3d11)]
pub(crate) mod scene;
#[cfg(particle_gpu)]
pub mod source_contract;
pub(super) mod warning;
#[cfg(particle_gpu)]
pub(super) use field_input::Stream as FieldInput;
#[cfg(not(particle_gpu))]
pub(super) type FieldInput = ();
#[cfg(particle_gpu)]
pub(super) mod field_source;

pub(super) const SETTINGS: &str = "extension_settings";
const MAX_CONTROLS: u32 = 32;
const MAX_VIEWS: u32 = 8;

pub(super) fn validate_channels(engine: &AppEngine, channels: &[NodeId]) -> Result<(), String> {
    let mut ids = std::collections::HashSet::new();
    for &channel in channels {
        let node = engine.nodes.get(channel).ok_or("Missing extension channel")?;
        let name = &node.node_data().meta.decl_id.0;
        if channels.len() == 1 && !name.starts_with("view/") {
            return Ok(());
        }
        let id = name
            .strip_prefix("view/")
            .and_then(|id| id.parse::<LocalId>().ok())
            .ok_or("Expected a named extension channel")?;
        if !ids.insert(id) || ids.len() > MAX_VIEWS as usize {
            return Err("Duplicate or excessive extension channels".into());
        }
    }
    Ok(())
}

fn source_key() -> &'static ContractKey {
    static KEY: OnceLock<ContractKey> = OnceLock::new();
    KEY.get_or_init(|| "mapgyver.media.source@1".parse().unwrap())
}

pub(super) fn color_key() -> &'static ContractKey {
    static KEY: OnceLock<ContractKey> = OnceLock::new();
    KEY.get_or_init(|| "mapgyver.media.render-color@1".parse().unwrap())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Source {
    label: String,
    category: Category,
    icon: Icon,
    settings: QualifiedId,
    output: Output,
    editor: Option<LocalId>,
    renderer: LocalId,
    canvas_input: Option<canvas::InputBinding>,
    timeline: Option<TimelineDefinition>,
    clip_layout: Option<clip_layout::Binding>,
    generation: Option<generation::Binding>,
    #[cfg(particle_gpu)]
    geometry: Option<geometry::Binding>,
    #[cfg(particle_gpu)]
    #[serde(skip)]
    graph: Option<source_contract::Geometry>,
    #[cfg(particle_gpu)]
    #[serde(skip)]
    proposals: Option<source_contract::Policy>,
    #[cfg(particle_gpu)]
    #[serde(skip)]
    reviewed_generation: Option<source_contract::Generation>,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Category {
    Generators,
    Inputs,
}

impl Category {
    fn label(&self) -> &'static str {
        match self {
            Self::Generators => "Generators",
            Self::Inputs => "Inputs",
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Icon {
    Color,
    Media,
}

impl Icon {
    fn catalog_url(self, artifact: &PackageArtifact) -> String {
        artifact.presentation_icon_url().unwrap_or_else(|| {
            let fallback = match self {
                Self::Color => include_bytes!("../../ui/src/lib/icons/nodes/solid_color.svg").as_slice(),
                Self::Media => include_bytes!("../../ui/src/lib/icons/nodes/media.svg").as_slice(),
            };
            super::creation::icon_uri(fallback)
        })
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Output {
    LinearRgba,
    CanvasMarks,
    #[cfg(particle_gpu)]
    GpuField,
    #[cfg(particle_gpu)]
    Triangles,
    #[cfg(native_d3d11)]
    Sprites,
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum Control {
    Color { id: LocalId, value: [f32; 4] },
    Number { id: LocalId, value: f64 },
}

#[derive(Clone, PartialEq)]
pub(super) struct ColorSource {
    pub renderer: QualifiedId,
    controls: Vec<Control>,
}

#[derive(Clone, PartialEq)]
pub(super) enum CapturedSource {
    Failed(std::sync::Arc<str>),
    Color(ColorSource),
    Canvas(canvas::Source),
    #[cfg(particle_gpu)]
    Field(field_source::Source),
    #[cfg(particle_gpu)]
    Geometry(geometry::Source),
    #[cfg(native_d3d11)]
    Sprites(scene::Source),
}

impl CapturedSource {
    pub(super) fn textures(&self) -> impl Iterator<Item = super::protocol::ChannelReference> + '_ {
        let inputs = match self {
            #[cfg(particle_gpu)]
            Self::Field(source) => std::slice::from_ref(&source.input),
            #[cfg(particle_gpu)]
            Self::Geometry(source) => source.raster_inputs.as_slice(),
            _ => &[],
        };
        inputs.iter().flatten().copied()
    }
}

impl ColorSource {
    pub(super) fn prepare(
        &self,
        runtime: &golden_core::application::ProductionRuntime<AppNode>,
    ) -> ContractResult<[f32; 4]> {
        runtime
            .invoke_extension_decision(
                color_key(),
                golden_core::extensions::ChoiceRequest::Keyed(&self.renderer),
                self.controls.clone(),
            )
            .map(|result| result.output)
    }
}

pub(super) fn prepare_solid_color(
    runtime: &golden_core::application::ProductionRuntime<AppNode>,
    rgba: [f32; 4],
) -> ContractResult<[f32; 4]> {
    static RENDERER: OnceLock<QualifiedId> = OnceLock::new();
    let renderer = RENDERER.get_or_init(solid_color_renderer);
    runtime
        .invoke_extension_decision(
            color_key(),
            golden_core::extensions::ChoiceRequest::Keyed(renderer),
            vec![Control::Color {
                id: "color".parse().unwrap(),
                value: rgba,
            }],
        )
        .map(|result| result.output)
}

fn solid_color_renderer() -> QualifiedId {
    "mapgyver:solid-color-renderer".parse().unwrap()
}

fn source_fields() -> Vec<Field> {
    #[cfg(native_d3d11)]
    let outputs = &["linear-rgba", "canvas-marks", "gpu-field", "triangles", "sprites"];
    #[cfg(all(particle_gpu, not(native_d3d11)))]
    let outputs = &["linear-rgba", "canvas-marks", "gpu-field", "triangles"];
    #[cfg(not(particle_gpu))]
    let outputs = &["linear-rgba", "canvas-marks"];
    vec![
        field("label", string(96)),
        field("category", keys(&["generators", "inputs"])),
        field("icon", keys(&["color", "media"])),
        field("settings", string(192)),
        field("output", keys(outputs)),
        Field {
            required: false,
            ..field("editor", string(64))
        },
        field("renderer", string(64)),
        Field {
            required: false,
            ..field("canvasInput", canvas::input_binding_schema())
        },
        Field {
            required: false,
            ..field("timeline", TimelineDefinition::schema())
        },
    ]
}

pub(crate) fn register(builder: &mut ExtensionBuilder<'_>) -> ContractResult<()> {
    let empty = document(Schema::Record { fields: Vec::new() });
    let mut fields = source_fields();
    fields.extend([
        Field {
            required: false,
            ..field("clipLayout", clip_layout::schema())
        },
        Field {
            required: false,
            ..field("generation", generation::schema())
        },
        #[cfg(particle_gpu)]
        Field {
            required: false,
            ..field("geometry", geometry::schema())
        },
    ]);
    let descriptor = ContractDescriptor {
        owner: "mapgyver".parse().unwrap(),
        key: source_key().clone(),
        minor: 19,
        documentation: "Add a media source with typed settings under Media Parameters and a prepared render binding. A canvas-marks source declares its ordered collection paths and parameter record in canvasInput. A gpu-field uses the package's host-sized Golden Video program and its declared shader inputs. A triangles source binds named channels and typed parameter paths to a Golden Video triangle program through geometry. Declare geometry.spatial to bind object and camera parameters to the 3D Editor. An optional timeline names package-owned cue, layer and clip authored types plus the tracks collection on each clip.".into(),
        input: empty.clone(),
        output: empty,
        contribution: Some(document(Schema::Record { fields })),
        cardinality: Cardinality::Multiple,
        participation: [Participation::Contribute].into(),
        selection: SelectionScope::None,
        classes: [ExecutionClass::Rust].into(),
        budget: budget(),
        permissions: Vec::new(),
        default_implementation: None,
        fallback: FallbackPolicy::RejectInvocation,
        preparation: PreparationPolicy::Prepare,
        retirement: RetirementPolicy::Cancel,
    };
    #[cfg(particle_gpu)]
    if cfg!(feature = "media-source-v2") {
        let mut fields = source_fields();
        fields.push(Field {
            required: false,
            ..field("geometry", source_contract::schema::geometry())
        });
        fields.push(source_contract::schema::proposals(cfg!(browser_preview)));
        if cfg!(browser_preview) {
            fields.push(source_contract::schema::generation());
        }
        builder.catalog(ContractDescriptor {
            key: source_contract_key().clone(),
            minor: if cfg!(browser_preview) { source_contract::MINOR } else { 18 },
            documentation: "Declare named media views, a review view, scoped transform references, numeric output columns, raster image References, typed animation tracks and scoped tools for reviewed proposals. The bind operation creates a reviewed bidirectional Golden parameter binding. Check for the generation field to use route-bound desktop generation.".into(),
            contribution: Some(document(Schema::Record { fields })),
            ..descriptor.clone()
        })?;
    }
    builder.catalog(descriptor)?;
    let rgba = super::prepared_color::schema();
    let input = NativeSchema::checked(
        document(Schema::List {
            min_items: 1,
            max_items: MAX_CONTROLS,
            item: Box::new(Schema::TaggedUnion {
                tag: "kind".into(),
                variants: vec![
                    TaggedVariant {
                        id: "color".parse().unwrap(),
                        fields: vec![field("id", string(64)), field("value", rgba.document().root.clone())],
                    },
                    TaggedVariant {
                        id: "number".parse().unwrap(),
                        fields: vec![
                            field("id", string(64)),
                            field("value", Schema::Number { min: None, max: None }),
                        ],
                    },
                ],
            }),
        }),
        |values: &Vec<Control>| {
            if values.is_empty()
                || values.len() > MAX_CONTROLS as usize
                || values.iter().any(|entry| match entry {
                    Control::Number { value, .. } => !value.is_finite(),
                    Control::Color { value, .. } => !valid_color(*value),
                })
            {
                return Err(invalid(DiagnosticPhase::Invoke, "invalid color renderer controls"));
            }
            Ok(())
        },
    );
    let color = builder.decision(
        ContractDescriptor {
            owner: "mapgyver".parse().unwrap(),
            key: color_key().clone(),
            minor: 0,
            documentation:
                "Prepare one uniform straight linear RGBA color from named authored Color and Float controls.".into(),
            input: input.document().clone(),
            output: rgba.document().clone(),
            contribution: None,
            cardinality: Cardinality::Single,
            participation: [Participation::Provide].into(),
            selection: SelectionScope::None,
            classes: [ExecutionClass::Rust, ExecutionClass::QuickJs].into(),
            budget: budget(),
            permissions: Vec::new(),
            default_implementation: None,
            fallback: FallbackPolicy::RejectInvocation,
            preparation: PreparationPolicy::Prepare,
            retirement: RetirementPolicy::Cancel,
        },
        input,
        rgba,
    )?;
    builder.builtin(&color, solid_color_renderer(), |controls| match controls.as_slice() {
        [Control::Color { value, .. }] => Ok(*value),
        _ => Err("Solid Color requires exactly one Color control".into()),
    })?;
    canvas::register(builder)
}

pub(crate) fn prepare_catalog(
    entry: &ResolvedContribution,
    context: &ExtensionCatalogContext<'_>,
) -> ContractResult<BlueprintDecl<AppNode>> {
    let source = decode(entry).ok_or_else(|| invalid(DiagnosticPhase::Prepare, "invalid media source declaration"))?;
    let label = source.label.trim().to_owned();
    if label.is_empty() {
        return Err(invalid(DiagnosticPhase::Prepare, "media source requires a label"));
    }
    let settings = context.embedded_authored_type(&source.settings).ok_or_else(|| {
        invalid(
            DiagnosticPhase::Prepare,
            "media source settings must be declared by the same package",
        )
    })?;
    let fields = &settings.declaration().fields;
    let timeline = source
        .timeline
        .as_ref()
        .map(|declaration| declaration.prepare(context))
        .transpose()
        .map_err(|error| invalid(DiagnosticPhase::Prepare, &error))?;
    #[cfg(particle_gpu)]
    if let Some(policy) = &source.proposals {
        let manifest = context.artifact().manifest();
        policy
            .validate(
                timeline.is_some(),
                source.graph.as_ref().is_some_and(|graph| graph.spatial.is_some()),
            )
            .and_then(|_| policy.validate_views(context, &source.settings))
            .and_then(|_| policy.validate_reviewed_services(&manifest.id, &manifest.publishes_services))
            .map_err(|message| invalid(DiagnosticPhase::Prepare, &message))?;
    }
    if let Some(layout) = &source.clip_layout {
        layout
            .validate(context, fields, timeline.as_ref())
            .map_err(|message| invalid(DiagnosticPhase::Prepare, message))?;
    }
    if let Some(binding) = &source.generation {
        binding.validate(context, fields, timeline.as_ref())?;
        #[cfg(particle_gpu)]
        if binding.frame_guides && !source.geometry.as_ref().is_some_and(geometry::Binding::supports_guides) {
            return Err(invalid(
                DiagnosticPhase::Prepare,
                "Frame guides require a spatial geometry collection",
            ));
        }
    }
    match (source.output, &source.canvas_input) {
        (Output::CanvasMarks, Some(binding)) => binding.validate(fields)?,
        (Output::CanvasMarks, None) => {
            return Err(invalid(
                DiagnosticPhase::Prepare,
                "A canvas source requires canvasInput",
            ));
        }
        (_, Some(_)) => {
            return Err(invalid(
                DiagnosticPhase::Prepare,
                "canvasInput requires a canvas-marks output",
            ));
        }
        (_, None) => {}
    }
    let key = match source.output {
        Output::LinearRgba => {
            if fields.is_empty()
                || fields.len() > MAX_CONTROLS as usize
                || fields.iter().any(|field| {
                    !field.required
                        || !matches!(&field.definition, AuthoredDefinition::Parameter { default, .. }
                            if control(field.id.clone(), default).is_some())
                })
            {
                return Err(invalid(
                    DiagnosticPhase::Prepare,
                    "a color renderer requires 1..32 direct Color or Float controls with valid defaults",
                ));
            }
            color_key()
        }
        #[cfg(native_d3d11)]
        Output::Sprites => scene::key(),
        Output::CanvasMarks => canvas::key(),
        #[cfg(particle_gpu)]
        Output::GpuField => field_source::key(),
        #[cfg(particle_gpu)]
        Output::Triangles => geometry::key(),
    };
    let renderer = source.renderer_id(&entry.key.implementation);
    let missing_renderer = || {
        invalid(
            DiagnosticPhase::Prepare,
            "media source must declare a compatible renderer in the same package",
        )
    };
    let binding = context.contribution(key, &renderer).ok_or_else(missing_renderer)?;
    if matches!(source.output, Output::CanvasMarks)
        && binding.declaration.execution_class() != Some(ExecutionClass::Wasm)
    {
        return Err(missing_renderer());
    }
    let view = if let Some(editor) = source.editor {
        let editor = QualifiedId::new(entry.key.implementation.owner().clone(), editor);
        let Some(view) = context.view(&editor).filter(|view| view.target == source.settings) else {
            return Err(invalid(
                DiagnosticPhase::Prepare,
                "media source editor must target its settings declaration",
            ));
        };
        if matches!(source.output, Output::CanvasMarks)
            && view.actions.iter().any(|action| {
                !matches!(
                    action,
                    ExtensionViewportAction::Stroke { append: Some(_), .. }
                        | ExtensionViewportAction::Command { clear: Some(_), .. }
                )
            })
        {
            return Err(invalid(
                DiagnosticPhase::Prepare,
                "Canvas editors use package-declared collection actions",
            ));
        }
        Some(view)
    } else {
        None
    };
    #[cfg(particle_gpu)]
    let spatial_editor = view.is_some_and(|view| {
        view.host_panel.as_ref().map_or_else(
            || view.category.as_deref() == Some("3D"),
            |panel| panel.owner().as_str() == "mapgyver" && panel.local().as_str() == "spatial-editor",
        )
    });
    #[cfg(particle_gpu)]
    if matches!(source.output, Output::GpuField) {
        let program =
            golden_video::extension::VideoProgram::read(context.artifact(), binding.declaration.data.as_ref())
                .map_err(|error| invalid(DiagnosticPhase::Prepare, &error.to_string()))?;
        field_source::validate(program, fields, view.map_or(&[], |view| &view.actions))?;
    }
    #[cfg(not(particle_gpu))]
    let _ = view;
    #[cfg(particle_gpu)]
    let review_layout = match (&source.output, &source.geometry, &source.graph) {
        (Output::Triangles, layout, graph) => {
            let program =
                golden_video::extension::TriangleProgram::read(context.artifact(), binding.declaration.data.as_ref())
                    .map_err(|error| invalid(DiagnosticPhase::Prepare, &error.to_string()))?;
            if let Some(graph) = graph {
                Some(graph.check_binding(&program, fields, context, timeline.as_ref(), spatial_editor)?)
            } else if let Some(layout) = layout {
                layout.validate(&program, fields, context, timeline.as_ref(), spatial_editor)?;
                None
            } else {
                return Err(invalid(DiagnosticPhase::Prepare, "Missing geometry binding"));
            }
        }
        (_, Some(_), _) | (_, _, Some(_)) => {
            return Err(invalid(
                DiagnosticPhase::Prepare,
                "Only triangle sources require a geometry binding",
            ));
        }
        _ => None,
    };
    #[cfg(particle_gpu)]
    if let Some(generation) = &source.reviewed_generation {
        let policy = source
            .proposals
            .as_ref()
            .ok_or_else(|| invalid(DiagnosticPhase::Prepare, "generation requires a proposal policy"))?;
        let manifest = context.artifact().manifest();
        let cue = timeline
            .as_ref()
            .and_then(|binding| binding.identity_for("golden.timeline.cue"))
            .and_then(|id| context.authored_type(&id.id));
        generation
            .validate(
                &manifest.id,
                &manifest.publishes_services,
                fields,
                cue.as_ref().map(|cue| cue.declaration().fields.as_slice()),
                review_layout.as_ref(),
                policy,
            )
            .map_err(|why| invalid(DiagnosticPhase::Prepare, &why))?;
    }
    let icon = source.icon.catalog_url(context.artifact());
    let identity = entry.key.implementation.clone();
    let root_label = label.clone();
    Ok(BlueprintDecl::new(
        extension_blueprint_id(&identity),
        label.clone(),
        MEDIA_ITEM_KIND,
        move || super::MediaNode::from_kind(root_label.clone(), MediaKind::Extension).into(),
    )
    .with_catalog_parent_types(MEDIA_CATALOG_PARENTS)
    .with_menu_path([source.category.label()])
    .with_icon(icon)
    .with_catalog_tree(move || {
        let (mut media, _) =
            super::authoring::media_tree(label.clone(), ChannelDefinition::for_media(MediaKind::Extension));
        media
            .node
            .as_any_mut()
            .downcast_mut::<super::MediaNode>()
            .unwrap()
            .bind_extension_source(&identity);
        #[cfg(particle_gpu)]
        if let Some(layout) = &source.geometry {
            geometry::install_channels(&layout.views, &mut media.children[0]);
        }
        #[cfg(particle_gpu)]
        if let Some(graph) = &source.graph {
            geometry::install_channels(&graph.views, &mut media.children[0]);
        }
        if let Some(binding) = &timeline {
            media.children.push(super::authoring::timeline_tree(
                golden_timeline::nodes::SequenceNode::with_binding(binding.clone())
                    .with_companion_layers(super::sequence::EXTENSION_TIMELINE_LAYERS),
            ));
        }
        let mut settings = settings.instantiate();
        let meta = &mut settings.node.node_data_mut().meta;
        meta.decl_id = DeclId(SETTINGS.into());
        meta.user_permissions = NodeUserPermissions::none();
        media.with_child(golden_core::edit::NodeTree::new(super::MediaNode::parameters_folder()).with_child(settings))
    }))
}

impl Source {
    fn renderer_id(&self, source: &QualifiedId) -> QualifiedId {
        QualifiedId::new(source.owner().clone(), self.renderer.clone())
    }
}

fn is_source(key: &ContractKey) -> bool {
    #[cfg(particle_gpu)]
    if cfg!(feature = "media-source-v2") && key == source_contract_key() {
        return true;
    }
    key == source_key()
}

#[cfg(particle_gpu)]
fn source_contract_key() -> &'static ContractKey {
    static KEY: OnceLock<ContractKey> = OnceLock::new();
    KEY.get_or_init(|| source_contract::CONTRACT.parse().unwrap())
}

fn decode(entry: &ResolvedContribution) -> Option<Source> {
    let data = entry.declaration.data.as_ref()?;
    #[cfg(particle_gpu)]
    if cfg!(feature = "media-source-v2") && entry.key.contract == *source_contract_key() {
        let mut data = data.clone();
        let graph = data
            .as_object_mut()?
            .remove("geometry")
            .map(serde_json::from_value)
            .transpose()
            .ok()?;
        let proposals = data
            .as_object_mut()?
            .remove("proposals")
            .map(serde_json::from_value)
            .transpose()
            .ok()?;
        let reviewed_generation = data
            .as_object_mut()?
            .remove("generation")
            .map(serde_json::from_value)
            .transpose()
            .ok()?;
        let mut source: Source = serde_json::from_value(data).ok()?;
        source.proposals = proposals;
        source.graph = graph;
        source.reviewed_generation = reviewed_generation;
        return Some(source);
    }
    (entry.key.contract == *source_key())
        .then(|| serde_json::from_value(data.clone()).ok())
        .flatten()
}

pub(super) fn settings_node(engine: &AppEngine, media: NodeId) -> Option<NodeId> {
    let parent = super::source_parameters::parameters(engine, media)?;
    super::source_parameters::children(engine, parent)
        .find(|node| node.node_data().meta.decl_id.0.as_str() == SETTINGS)
        .map(Node::id)
}

fn active_source(engine: &AppEngine, media: &super::MediaNode) -> Result<(NodeId, Source, QualifiedId), String> {
    let identity = media
        .extension_source()
        .ok_or("This media has no valid extension source ID.")?;
    let root = settings_node(engine, media.id())
        .ok_or_else(|| format!("Media Parameters is missing the settings for {identity}."))?;
    let settings = engine
        .authored_extension_type(root)
        .ok_or_else(|| format!("The saved settings for {identity} have no authored type."))?;
    engine.authored_extension_lease(root).map_err(|error| {
        format!(
            "Could not load {} settings (schema {}) because {}. Check the active revision in Manage Extensions.",
            settings.id, settings.schema, error.message
        )
    })?;
    let entry = engine
        .extension_registry()
        .and_then(|registry| registry.plan())
        .and_then(|plan| {
            plan.contributions
                .iter()
                .find(|entry| is_source(&entry.key.contract) && entry.key.implementation == identity)
        })
        .ok_or_else(|| format!("The active revision does not provide {identity}. Check Manage Extensions."))?;
    let source = decode(entry).ok_or_else(|| format!("The active revision has an invalid source for {identity}."))?;
    if settings.id != source.settings {
        return Err(format!(
            "The saved settings for {identity} use {} but the active source requires {}.",
            settings.id, source.settings
        ));
    }
    let renderer = source.renderer_id(&identity);
    Ok((root, source, renderer))
}

#[cfg(particle_gpu)]
fn viewport_media<'a>(
    engine: &'a AppEngine,
    view: &QualifiedId,
    target: NodeId,
) -> Option<(&'a super::MediaNode, Output, QualifiedId)> {
    let parent = engine.nodes.get(engine.nodes.get(target)?.node_data().parent?)?;
    if !crate::parameters::is_parameter_folder(parent) {
        return None;
    }
    let media = engine
        .nodes
        .get(parent.node_data().parent?)?
        .as_any()
        .downcast_ref::<super::MediaNode>()?;
    let (settings, source, renderer) = active_source(engine, media).ok()?;
    let owner = media.extension_source()?;
    let editor = QualifiedId::new(owner.owner().clone(), source.editor?);
    (settings == target && editor == *view).then_some((media, source.output, renderer))
}

#[cfg(particle_gpu)]
pub(crate) fn apply_viewport_pointer(
    engine: &AppEngine,
    view: &QualifiedId,
    target: NodeId,
    tool: &LocalId,
    client: &golden_core::application::UiClientLease,
    gesture: uuid::Uuid,
    input: golden_core::extensions::ExtensionViewportPointer,
) -> Result<(), String> {
    let (media, _, renderer) = viewport_media(engine, view, target)
        .filter(|(_, output, _)| matches!(output, Output::GpuField))
        .ok_or("The pointer tool is not bound to a GPU field")?;
    if !field_source::accepts_pointer(engine, renderer, tool) {
        return Err("The GPU program does not declare this pointer tool".into());
    }
    let lease = engine
        .authored_extension_lease(target)
        .map_err(|error| error.to_string())?;
    media
        .field_input()
        .send(gesture, client, media.route_guard(), lease.guard(), input)
}

#[cfg(particle_gpu)]
pub(super) fn spatial_scene(engine: &AppEngine, payload: &serde_json::Value) -> Result<serde_json::Value, String> {
    let id: NodeId = serde_json::from_value(payload["media"].clone()).map_err(|e| e.to_string())?;
    let Some(AppNode::Media(media)) = engine.nodes.get(id) else {
        return Err("Expected media".into());
    };
    if let Ok((root, source, _)) = active_source(engine, media) {
        if let Some(graph) = source.graph {
            return edits::spatial_snapshot(engine, media, &graph);
        }
        if let Some(binding) = source.geometry {
            return geometry::editor::describe(engine, id, root, &binding, payload.get("live"));
        }
    }
    #[cfg(native_d3d11)]
    return scene::inspect(engine, payload);
    #[cfg(not(native_d3d11))]
    Ok(serde_json::Value::Null)
}

pub(super) fn capture(
    engine: &AppEngine,
    media: &super::MediaNode,
    _channel: super::protocol::ChannelId,
    definition: &ChannelDefinition,
    samples: &Samples,
    #[cfg(particle_gpu)] playback: geometry::Playback<'_>,
    _guards: &mut Vec<golden_io::RevisionGuard>,
) -> Result<Option<CapturedSource>, String> {
    let (root, source, renderer) = match active_source(engine, media) {
        Ok(source) => source,
        Err(error) => return Ok(Some(CapturedSource::Failed(error.into()))),
    };
    match source.output {
        Output::CanvasMarks => {
            let extent = match definition.size {
                SizePolicy::Automatic => super::resolution::default_canvas(),
                SizePolicy::Fixed { extent } => extent,
            };
            let captured = source
                .canvas_input
                .as_ref()
                .ok_or_else(|| "The canvas source has no input bindings".to_owned())
                .and_then(|binding| binding.capture(engine, root, renderer, extent, samples));
            return Ok(Some(match captured {
                Ok(source) => CapturedSource::Canvas(source),
                Err(error) => CapturedSource::Failed(error.into()),
            }));
        }
        #[cfg(particle_gpu)]
        Output::Triangles => {
            let captured = if let Some(graph) = source.graph {
                graph.capture(engine, root, renderer, _channel, samples, playback, _guards)
            } else {
                source
                    .geometry
                    .ok_or("Missing geometry bindings")?
                    .capture(engine, root, renderer, _channel, samples, playback)
            };
            return Ok(Some(match captured {
                Ok(source) => CapturedSource::Geometry(source),
                Err(error) => CapturedSource::Failed(error.into()),
            }));
        }
        #[cfg(particle_gpu)]
        Output::GpuField => {
            let pointer = media.field_input().clone();
            return Ok(Some(
                match field_source::capture(engine, root, renderer, samples, _guards, pointer) {
                    Ok(source) => CapturedSource::Field(source),
                    Err(error) => CapturedSource::Failed(error.into()),
                },
            ));
        }
        #[cfg(native_d3d11)]
        Output::Sprites => {
            let extent = match definition.size {
                SizePolicy::Automatic => super::resolution::default_canvas(),
                SizePolicy::Fixed { extent } => extent,
            };
            return Ok(Some(match scene::capture(engine, root, renderer, samples, extent) {
                Ok(s) => CapturedSource::Sprites(s),
                Err(e) => CapturedSource::Failed(e.into()),
            }));
        }
        Output::LinearRgba => {}
    }
    let controls = super::source_parameters::children(engine, root)
        .map(|node| {
            let id = node.node_data().meta.decl_id.0.as_str().parse().ok()?;
            let snapshot = node.engine_param_snapshot()?;
            control(id, samples.get(&node.id()).unwrap_or(&snapshot.value))
        })
        .collect::<Option<Vec<_>>>();
    Ok(controls.map(|controls| CapturedSource::Color(ColorSource { renderer, controls })))
}

fn control(id: LocalId, value: &ParamValue) -> Option<Control> {
    match *value {
        ParamValue::Float(value) if value.is_finite() => Some(Control::Number { id, value }),
        ParamValue::Color(r, g, b, a) => {
            let value = [r, g, b, a].map(|component| component as f32);
            valid_color(value).then_some(Control::Color { id, value })
        }
        _ => None,
    }
}

fn valid_color(value: [f32; 4]) -> bool {
    value.iter().all(|component| (0.0..=1.0).contains(component))
}

fn document(root: Schema) -> SchemaDocument {
    SchemaDocument {
        root,
        definitions: Vec::new(),
    }
}

fn field(name: &str, schema: Schema) -> Field {
    Field {
        name: name.into(),
        required: true,
        schema,
    }
}

fn string(max_bytes: u32) -> Schema {
    Schema::String { max_bytes }
}

fn keys(values: &[&str]) -> Schema {
    Schema::Enum {
        keys: values.iter().map(|value| value.parse().unwrap()).collect(),
    }
}

fn budget() -> FeatureBudget {
    FeatureBudget {
        max_input_bytes: 8192,
        max_output_bytes: 256,
        timeout_ms: 50,
    }
}

fn invalid(phase: DiagnosticPhase, message: &str) -> Box<Diagnostic> {
    Box::new(Diagnostic::new(phase, DiagnosticCode::InvalidPayload, message))
}
