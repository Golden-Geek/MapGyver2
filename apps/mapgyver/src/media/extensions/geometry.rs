//! Named output views over one package-owned geometry dispatch.
use super::{
    AppEngine, AppNode, AuthoredDefinition, ChannelDefinition, ContractKey, ContractResult, DeclId, DiagnosticPhase,
    Field, LocalId, MediaKind, Node, NodeId, NodeUserPermissions, OnceLock, QualifiedId, Samples, Schema, field,
    input::{Lanes, declared_field, live_field},
    invalid,
    source_contract::View,
    string,
};
use crate::media::{
    ChannelNode,
    protocol::{ChannelId, ChannelReference},
    source_parameters::children,
};
use golden_core::{
    application::ProductionRuntime,
    edit::NodeTree,
    extensions::{AuthoredField, ImplementationKey, PreparedContribution},
};
use golden_video::{
    AlphaMode, ColorEncoding, Extent2D, PixelFormat, TextureDescriptor, TextureId,
    extension::{PreparedTriangleProgram, TriangleProgram},
    image::{ImageData, ImageStream},
    plan::{ExternalSource, ExternalTexture, RasterParameters, RenderOperation},
};
use serde::Deserialize;
use std::sync::Arc;

mod animation;
mod graph;
pub use animation::pose;
pub(super) use graph::MAX_DEPTH;
pub(in crate::media::extensions) use graph::PoseSampler;
pub(super) mod items;
pub(in crate::media) use animation::authoring as track_authoring;
pub(in crate::media) use animation::editor;
mod spatial;
pub(in crate::media) use animation::{FrameClock, Playback};

pub(super) fn key() -> &'static ContractKey {
    static KEY: OnceLock<ContractKey> = OnceLock::new();
    KEY.get_or_init(|| "golden.video.triangles@1".parse().unwrap())
}

type Path = Vec<LocalId>;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Binding {
    pub(super) views: Vec<View>,
    uniforms: Vec<Path>,
    collection: Option<Path>,
    fields: Vec<Path>,
    instances_per_row: u32,
    #[serde(default)]
    draw_empty: bool,
    spatial: Option<spatial::Spatial>,
    animation: Option<animation::Binding>,
}

pub(super) fn schema() -> Schema {
    let list = |min_items, max_items, item| Schema::List {
        min_items,
        max_items,
        item: Box::new(item),
    };
    let path = || list(1, 8, string(64));
    Schema::Record {
        fields: vec![
            field(
                "views",
                list(
                    1,
                    super::MAX_VIEWS,
                    Schema::Record {
                        fields: vec![
                            field("id", string(64)),
                            field("label", string(96)),
                            field("enabled", Schema::Boolean),
                            Field {
                                required: false,
                                ..field("resolveWhen", path())
                            },
                        ],
                    },
                ),
            ),
            Field {
                required: false,
                ..field("spatial", spatial::schema(path))
            },
            Field {
                required: false,
                ..field("animation", animation::schema(path))
            },
            field("uniforms", list(0, 128, path())),
            Field {
                required: false,
                ..field("collection", path())
            },
            field("fields", list(0, 128, path())),
            field("instancesPerRow", Schema::Integer { min: 1, max: 4_194_304 }),
            Field {
                required: false,
                ..field("drawEmpty", Schema::Boolean)
            },
        ],
    }
}

// The leading four slots are reserved for a live editor projection. A fifth selects
// the channel at raster time. Neither input can change the shared compute program.
const VIEW_SLOTS: usize = super::source_contract::VIEW_SLOTS as usize;

pub(super) fn vector(value: &super::ParamValue) -> Option<[f32; 4]> {
    let values = Lanes::from_value(value)?.values.map(|f| f as f32);
    values.iter().all(|v| v.is_finite()).then_some(values)
}

pub(super) fn install_channels(views: &[View], channels: &mut NodeTree) {
    channels.children = views
        .iter()
        .map(|view| {
            let mut channel = ChannelNode::from_definition(
                view.label.trim().into(),
                ChannelDefinition::for_media(MediaKind::Extension),
            );
            let meta = &mut channel.node_data_mut().meta;
            meta.decl_id = DeclId(format!("view/{}", view.id.as_str()));
            meta.can_be_disabled = true;
            meta.enabled = view.enabled;
            meta.user_permissions = NodeUserPermissions::none();
            NodeTree::new(channel)
        })
        .collect();
}

impl Binding {
    pub(super) fn supports_guides(&self) -> bool {
        self.collection
            .as_ref()
            .is_some_and(|path| self.spatial.as_ref().is_some_and(|spatial| spatial.has_transform(path)))
    }

    pub(super) fn describe(&self) -> serde_json::Value {
        match &self.spatial {
            Some(spatial) => serde_json::json!({"spatial":spatial,"collection":self.collection}),
            None => serde_json::Value::Null,
        }
    }

    pub(super) fn validate(
        &self,
        program: &TriangleProgram,
        fields: &[AuthoredField],
        context: &golden_core::extensions::ExtensionCatalogContext<'_>,
        timeline: Option<&golden_timeline::extensions::TimelineBinding>,
        editor: bool,
    ) -> ContractResult<()> {
        let reject = |msg| invalid(DiagnosticPhase::Prepare, msg);
        if program.raster_inputs.unwrap_or_default() != 0 {
            return Err(reject("Triangle raster inputs require media source major 2"));
        }
        if self.views.iter().enumerate().any(|(i, v)| {
            v.label.trim().is_empty()
                || self.views[..i]
                    .iter()
                    .any(|prior| prior.id == v.id || prior.label.trim() == v.label.trim())
        }) {
            return Err(reject(
                "Each geometry view needs a unique ID and a unique nonempty label",
            ));
        }
        let numeric = |fields: &[AuthoredField], path: &Path| {
            matches!(
                declared_field(fields, path), Some(AuthoredDefinition::Parameter { default,.. }) if vector(default).is_some()
            )
        };
        if program.parameters as usize != VIEW_SLOTS + self.uniforms.len()
            || self.uniforms.iter().any(|path| !numeric(fields, path))
        {
            return Err(reject(
                "Triangle programs require five view registers followed by one register per required numeric uniform",
            ));
        }
        for path in self.views.iter().filter_map(|view| view.resolve_when.as_ref()) {
            if !program.resolve.unwrap_or_default()
                || !matches!(
                    declared_field(fields, path),
                    Some(AuthoredDefinition::Parameter {
                        default: super::ParamValue::Bool(_),
                        ..
                    })
                )
            {
                return Err(reject(
                    "A geometry resolve requires a resolving program and a Boolean switch",
                ));
            }
        }
        let rows = match &self.collection {
            Some(path) => {
                let Some(AuthoredDefinition::Collection {
                    fields: row, max_rows, ..
                }) = declared_field(fields, path)
                else {
                    return Err(reject("Geometry collection must name a required ordered collection"));
                };
                if program.inputs != 1 || self.fields.is_empty() || self.fields.iter().any(|path| !numeric(row, path)) {
                    return Err(reject(
                        "Geometry rows require one texture with one column per required numeric field",
                    ));
                }
                *max_rows
            }
            None if program.inputs == 0 && self.fields.is_empty() && !self.draw_empty => 1,
            None => return Err(reject("Geometry fields and texture inputs require a collection")),
        };
        if rows
            .checked_mul(self.instances_per_row)
            .is_none_or(|n| n > program.capacity)
        {
            return Err(reject("Geometry rows exceed the shader's declared capacity"));
        }
        if editor != self.spatial.is_some() {
            return Err(reject(
                "A triangle source with a 3D editor must declare geometry.spatial and vice versa",
            ));
        }
        if let Some(spatial) = &self.spatial {
            spatial.validate(self, fields)?;
        }
        if let Some(animation) = &self.animation {
            animation
                .validate(self, fields, context, timeline)
                .map_err(|message| reject(message))?;
        }
        Ok(())
    }

    pub(super) fn capture(
        &self,
        engine: &AppEngine,
        root: NodeId,
        renderer: QualifiedId,
        channel: ChannelId,
        samples: &Samples,
        playback: Playback<'_>,
    ) -> Result<Source, String> {
        let id = engine
            .node_id_by_uuid(channel.0)
            .and_then(|id| engine.nodes.get(id))
            .and_then(|node| node.node_data().meta.decl_id.0.strip_prefix("view/"))
            .ok_or("Missing output identity")?;
        let view = self
            .views
            .iter()
            .position(|v| v.id.as_str() == id)
            .ok_or("Unknown geometry view")? as u32;
        let mut values = std::borrow::Cow::Borrowed(samples);
        if let Some(animation) = &self.animation {
            if let Some(motion) = animation.compile_motion(engine, self, root, &playback, samples)? {
                let mut source = self.assemble(engine, root, renderer, view, samples, None)?;
                source.motion = Some(motion);
                return Ok(source);
            }
            animation.sample(engine, self, root, playback, values.to_mut())?;
        }
        self.assemble(engine, root, renderer, view, &values, None)
    }

    /// Give the package only the same numeric values its shader already consumes.
    /// Keep user labels and all writable parameter addresses on the host side.
    pub(super) fn freeze(
        &self,
        engine: &AppEngine,
        root: NodeId,
        renderer: QualifiedId,
        pose: &Samples,
    ) -> Result<(Source, serde_json::Value, serde_json::Value), String> {
        let targets = self
            .spatial
            .as_ref()
            .ok_or("Missing spatial roles")?
            .frame_targets(engine, root, self)?;
        let source = self.assemble(engine, root, renderer, 0, pose, None)?;
        let data = &source.data;
        let rows = data
            .values
            .chunks(self.fields.len().max(1))
            .take(targets.len())
            .collect::<Vec<_>>();
        let input = serde_json::json!({"uniforms": &data.parameters[VIEW_SLOTS..], "rows":rows});
        Ok((
            source,
            input,
            serde_json::json!({"targets":targets,"editable":self.animation.is_some()}),
        ))
    }

    /// Use the same numeric slots as playback. Replacement rows are complete
    /// Golden trees, including defaults for every omitted field.
    pub(super) fn stage(
        &self,
        engine: &AppEngine,
        root: NodeId,
        renderer: QualifiedId,
        edits: &[golden_core::edit::Edit],
    ) -> Result<Source, String> {
        use golden_core::edit::Edit;
        let mut samples = Samples::new();
        fn collect_rows<'a>(tree: &'a NodeTree, out: &mut Vec<&'a NodeTree>) {
            if tree
                .node
                .as_any()
                .downcast_ref::<golden_core::node::Folder>()
                .is_some_and(|f| f.is_authored_row_folder())
            {
                for child in &tree.children {
                    collect_rows(child, out);
                }
            } else {
                out.push(tree);
            }
        }
        let mut replacements = Vec::new();
        let collection = self.collection.as_ref().and_then(|path| live_field(engine, root, path));
        let mut replaced = false;
        for edit in edits {
            match edit {
                Edit::SetParamsAtomic { values, .. } => samples.extend(values.iter().cloned()),
                Edit::AddNodeTree { parent, tree, .. } if Some(*parent) == collection => {
                    replaced = true;
                    collect_rows(tree, &mut replacements);
                }
                Edit::AddUserItemTrees { items } => {
                    for item in items {
                        if Some(item.parent) == collection {
                            replaced = true;
                            replacements.push(&item.tree);
                        }
                    }
                }
                Edit::RemoveNode { node } => {
                    if collection.is_some() && engine.nodes.get(*node).and_then(|n| n.node_data().parent) == collection
                    {
                        replaced = true;
                    }
                }
                _ => return Err("Unsupported preview edit".into()),
            }
        }
        self.assemble(engine, root, renderer, 0, &samples, replaced.then_some(replacements))
    }

    fn assemble(
        &self,
        engine: &AppEngine,
        root: NodeId,
        renderer: QualifiedId,
        view: u32,
        samples: &Samples,
        staged: Option<Vec<&NodeTree>>,
    ) -> Result<Source, String> {
        let value = |scope, path: &Path| {
            let node = live_field(engine, scope, path).ok_or("Missing geometry parameter")?;
            samples
                .get(&node)
                .cloned()
                .or_else(|| {
                    engine
                        .nodes
                        .get(node)
                        .and_then(Node::engine_param_snapshot)
                        .map(|p| p.value)
                })
                .ok_or("Missing geometry parameter value")
        };
        let read = |scope, path| vector(&value(scope, path)?).ok_or("Expected a finite numeric geometry value");
        let resolve = self.views[view as usize]
            .resolve_when
            .as_ref()
            .map(|path| value(root, path))
            .transpose()?
            .is_some_and(|value| matches!(value, super::ParamValue::Bool(true)));
        let mut parameters = vec![[0.; 4]; VIEW_SLOTS];
        for path in &self.uniforms {
            parameters.push(read(root, path)?);
        }
        let mut values = Vec::new();
        let mut rows = 1u32;
        if let Some(trees) = staged {
            rows = 0;
            for row in trees.into_iter().filter(|row| row.node.node_data().meta.enabled) {
                rows += 1;
                for path in &self.fields {
                    let field = path.iter().try_fold(row, |tree, id| {
                        tree.children
                            .iter()
                            .find(|child| child.node.node_data().meta.decl_id.0.as_str() == id.as_str())
                    });
                    values.push(
                        field
                            .and_then(|tree| tree.node.engine_param_snapshot())
                            .and_then(|p| vector(&p.value))
                            .ok_or("Missing numeric field in preview row")?,
                    );
                }
            }
        } else if let Some(path) = &self.collection {
            let collection = live_field(engine, root, path).ok_or("Missing geometry collection")?;
            rows = 0;
            for row in engine
                .authored_collection_rows(collection)
                .filter(|row| row.node_data().effective_enabled)
            {
                for path in &self.fields {
                    values.push(read(row.id(), path)?);
                }
                rows += 1;
            }
        }
        parameters[VIEW_SLOTS - 1] = [0., rows as f32, self.instances_per_row as f32, 0.];
        // A procedural background can still need a draw when there are no enabled
        // rows. Keep the logical count zero and supply one all-zero input row.
        if rows == 0 && self.draw_empty {
            values.resize(self.fields.len(), [0.; 4]);
            rows = 1;
        }
        let instances = rows
            .checked_mul(self.instances_per_row)
            .ok_or("Excessive geometry instance count")?;
        Ok(Source {
            raster_inputs: Vec::new(),
            motion: None,
            editor: self.spatial.is_some(),
            view,
            resolve,
            data: Arc::new(Data {
                renderer,
                parameters: parameters.into(),
                instances,
                extent: if rows == 0 || self.fields.is_empty() {
                    None
                } else {
                    Some(Extent2D::new(self.fields.len() as u32, rows).map_err(|e| e.to_string())?)
                },
                values,
            }),
        })
    }
}

#[derive(PartialEq)]
struct Data {
    renderer: QualifiedId,
    parameters: Arc<[[f32; 4]]>,
    instances: u32,
    extent: Option<Extent2D>,
    values: Vec<[f32; 4]>,
}

#[derive(Clone, PartialEq)]
pub(in crate::media) struct Source {
    pub(in crate::media) raster_inputs: Vec<Option<ChannelReference>>,
    motion: Option<Arc<animation::frame::Motion>>,
    editor: bool,
    view: u32,
    resolve: bool,
    data: Arc<Data>,
}

pub(in crate::media) struct Prepared {
    source: Source,
    program: PreparedContribution<PreparedTriangleProgram>,
    texture: Option<(TextureDescriptor, ImageStream)>,
}

impl Source {
    pub(in crate::media::extensions) fn review_resources(&self) -> (u32, usize) {
        (self.data.instances, self.data.values.len() * size_of::<[f32; 4]>())
    }

    pub(in crate::media) fn prepare(&self, runtime: &ProductionRuntime<AppNode>) -> Result<Prepared, String> {
        let program = runtime
            .extension_registry()
            .prepared_contribution(&ImplementationKey {
                contract: key().clone(),
                implementation: self.data.renderer.clone(),
            })
            .map_err(|e| e.message.clone())?;
        let texture = if let Some(extent) = self.data.extent {
            let descriptor = TextureDescriptor {
                extent,
                format: PixelFormat::Rgba32Float,
                color_encoding: ColorEncoding::Linear,
                alpha_mode: AlphaMode::Opaque,
            };
            let image = if let Some(motion) = &self.motion {
                ImageStream::sampled(
                    descriptor,
                    Arc::new(animation::frame::Rows {
                        motion: motion.clone(),
                        data: self.data.clone(),
                        descriptor,
                    }),
                )
            } else {
                let bytes = self
                    .data
                    .values
                    .iter()
                    .flatten()
                    .flat_map(|x| x.to_le_bytes())
                    .collect();
                let image = ImageStream::new(descriptor);
                image.publish(Some(ImageData::new(descriptor, bytes).map_err(|e| e.to_string())?))?;
                image
            };
            Some((descriptor, image))
        } else {
            None
        };
        Ok(Prepared {
            source: self.clone(),
            program,
            texture,
        })
    }
}

impl Prepared {
    pub(in crate::media) fn raster_inputs(&self) -> &[Option<ChannelReference>] {
        &self.source.raster_inputs
    }

    pub(in crate::media) fn editor_program(&self) -> Option<&PreparedTriangleProgram> {
        if !self.source.editor {
            return None;
        }
        self.program.value().ok()
    }
    pub(in crate::media) fn has_input(&self) -> bool {
        self.texture.is_some()
    }
    pub(in crate::media) fn empty(&self) -> bool {
        self.source.data.instances == 0
    }
    pub(in crate::media) fn shares_owner(&self, other: &Self) -> bool {
        self.source.motion == other.source.motion && self.source.data == other.source.data
    }

    pub(in crate::media) fn bind(
        &self,
        input: Option<TextureId>,
    ) -> Result<(Option<ExternalTexture>, RenderOperation), String> {
        let lease = self.program.lease();
        let data = &self.source.data;
        let program = self.program.value().map_err(|e| e.message.clone())?;
        let dispatch = program
            .bind(
                lease.identity(),
                lease.guard(),
                data.instances,
                data.parameters.clone(),
                input.as_slice(),
            )
            .map_err(|e| e.to_string())?;
        let dispatch = if let Some(motion) = &self.source.motion {
            dispatch.with_frame_parameters(motion.clone())
        } else {
            dispatch
        };
        let texture = self
            .texture
            .as_ref()
            .zip(input)
            .map(|((descriptor, image), id)| ExternalTexture {
                id,
                descriptor: *descriptor,
                source: Some(ExternalSource::Frames(image.clone())),
            });
        Ok((texture, RenderOperation::Procedure(dispatch)))
    }

    pub(in crate::media) fn has_resolve(&self) -> bool {
        self.source.resolve
    }

    fn view_prefix(&self, intermediate: bool) -> RasterParameters {
        let mut prefix = [[0.; 4]; VIEW_SLOTS];
        prefix[VIEW_SLOTS - 1] = self.source.data.parameters[VIEW_SLOTS - 1];
        prefix[VIEW_SLOTS - 1][0] = self.source.view as f32;
        prefix[VIEW_SLOTS - 1][3] = f32::from(u8::from(intermediate));
        RasterParameters::new(&prefix).unwrap()
    }

    pub(in crate::media) fn view(&self, owner: TextureId, images: &[TextureId]) -> Result<RenderOperation, String> {
        self.program
            .value()
            .map_err(|e| e.message.clone())?
            .view_with_inputs(owner, self.view_prefix(self.has_resolve()), images)
            .map(|raster| self.operation(raster))
            .map_err(|e| e.to_string())
    }

    pub(in crate::media) fn resolve(
        &self,
        owner: TextureId,
        surface: TextureId,
        images: &[TextureId],
    ) -> Result<RenderOperation, String> {
        self.program
            .value()
            .map_err(|e| e.message.clone())?
            .resolve_with_inputs(owner, surface, self.view_prefix(false), images)
            .map(|raster| self.operation(raster))
            .map_err(|e| e.to_string())
    }

    fn operation(&self, raster: golden_video::plan::ProcedureRaster) -> RenderOperation {
        RenderOperation::ProcedureRaster(if let Some(motion) = &self.source.motion {
            raster.with_frame_parameters(motion.clone())
        } else {
            raster
        })
    }
}
