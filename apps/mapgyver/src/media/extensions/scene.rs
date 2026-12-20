//! Shared streaming sprite scene. Packages decide how to produce and select geometry.
use super::*;
use glam::{EulerRot, Mat4, Quat, Vec3};
use golden_core::{
    application::ProductionRuntime,
    extensions::{ImplementationKey, ModuleExtensions, PermissionKind, PermissionNeed, PreparedContribution},
};
use golden_video::{
    AlphaMode, ColorEncoding, Extent2D, PixelFormat, TextureDescriptor, TextureId,
    image::ImageStream,
    plan::{ExternalSource, ExternalTexture, RenderOperation},
    procedure::{MAX_PROCEDURE_TEXTURES, Procedure, ProcedureBlend, ProcedureLayout, ProcedureProgram},
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, Mutex, Weak},
};
mod modifiers;
mod worker;
const DRAFT_COUNT: u32 = 131072;
const DRAFT_ROWS: u32 = DRAFT_COUNT.div_ceil(1024);
fn seconds() -> f32 {
    static ORIGIN: OnceLock<std::time::Instant> = OnceLock::new();
    ORIGIN.get_or_init(std::time::Instant::now).elapsed().as_secs_f32()
}
#[derive(Debug)]
struct RevealClock(modifiers::Clocks);
impl golden_video::procedure::ProcedureFrameParameters for RevealClock {
    fn apply(&self, time: golden_time::TimeSnapshot, parameters: &mut [[f32; 4]]) {
        self.0.sample(time.show_position().as_nanos() as f64 * 1e-9, parameters);
        parameters[13][0] = seconds();
    }
    fn retained_bytes(&self) -> usize {
        std::mem::size_of::<Self>() + self.0.retained_bytes()
    }
}

pub(super) fn key() -> &'static ContractKey {
    static KEY: OnceLock<ContractKey> = OnceLock::new();
    KEY.get_or_init(|| "mapgyver.scene.sprites@1".parse().unwrap())
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Spec {
    module: String,
    modifiers: Option<modifiers::Collection>,
    #[serde(default, rename = "modifierTypes")]
    modifier_types: Vec<modifiers::Collection>,
    #[serde(default, rename = "unitFactors")]
    unit_factors: BTreeMap<String, f32>,
    capacity: u32,
    bindings: BTreeMap<String, String>,
    #[serde(default)]
    siblings: Vec<String>,
    #[serde(default)]
    imports: Vec<String>,
    #[serde(default)]
    inputs: Vec<String>,
    #[serde(default)]
    variants: BTreeMap<String, Vec<String>>,
}
struct Program {
    spec: Spec,
    module: wasmtime::Module,
    cache_key: String,
    streams: Mutex<HashMap<NodeId, Weak<Stream>>>,
}
pub(crate) fn register(modules: &mut ModuleExtensions<'_>) -> ContractResult<()> {
    let permission = |kind, scope: &str, required| PermissionNeed {
        kind,
        scope: scope.parse().unwrap(),
        required,
    };
    let descriptor = ContractDescriptor {
        owner: "mapgyver.scene".parse().unwrap(),
        key: key().clone(),
        minor: 2,
        documentation:
            "Draw a package's streamed 3D sprites with the shared camera, particle shading and scene editor.".into(),
        input: document(Schema::Record { fields: vec![] }),
        output: document(Schema::Record { fields: vec![] }),
        contribution: Some(document(Schema::Record {
            fields: vec![field("program", string(240))],
        })),
        participation: [Participation::Contribute].into(),
        cardinality: Cardinality::Multiple,
        selection: SelectionScope::None,
        classes: [ExecutionClass::Video].into(),
        budget: FeatureBudget {
            max_input_bytes: 1024,
            max_output_bytes: 1024,
            timeout_ms: 1000,
        },
        permissions: vec![
            permission(PermissionKind::Gpu, "sprites", true),
            permission(PermissionKind::File, "scene-files", false),
        ],
        default_implementation: None,
        fallback: FallbackPolicy::RejectInvocation,
        preparation: PreparationPolicy::Prepare,
        retirement: RetirementPolicy::Cancel,
    };
    modules.prepared_contribution(descriptor, |input| {
        let reject = |msg: &str| invalid(DiagnosticPhase::Prepare, msg);
        let decl = &input.binding.declaration;
        let name = decl
            .data
            .as_ref()
            .and_then(|d| d["program"].as_str())
            .ok_or_else(|| reject("Missing scene program"))?;
        let spec: Spec = serde_json::from_slice(
            input
                .artifact
                .file(name)
                .filter(|b| b.len() <= 32768)
                .ok_or_else(|| reject("Missing or oversized scene descriptor"))?,
        )
        .map_err(|e| reject(&e.to_string()))?;
        let allowed = |kind, scope: &str| {
            decl.permissions
                .iter()
                .any(|p| p.kind == kind && p.scope.as_str() == scope && input.grants.allows(input.artifact, p))
        };
        if !allowed(PermissionKind::Gpu, "sprites")
            || (spec.bindings.contains_key("file") && !allowed(PermissionKind::File, "scene-files"))
        {
            return Err(reject("Scene needs approved GPU and declared file permissions"));
        }
        if !(1..=3145728).contains(&spec.capacity)
            || spec.modifier_types.len() > 32
            || spec.bindings.len() > 96
            || spec.inputs.len() > 32
            || spec.siblings.len() > 8
            || spec.siblings.iter().any(|s| {
                s.is_empty()
                    || s.starts_with('.')
                    || s.ends_with('.')
                    || !s.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
            })
            || (!spec.imports.is_empty() || !spec.siblings.is_empty()) && !spec.bindings.contains_key("file")
            || spec.imports.len() > 32
        {
            return Err(reject("Invalid scene bounds or file names"));
        }
        let bytes = input
            .artifact
            .file(&spec.module)
            .filter(|b| b.len() <= 2 * 1024 * 1024)
            .ok_or_else(|| reject("Missing or oversized scene module"))?;
        let module = worker::compile(bytes).map_err(|e| reject(&e))?;
        use sha2::{Digest, Sha256};
        Ok(Program {
            cache_key: format!("{:x}", Sha256::digest(bytes)),
            spec,
            module,
            streams: Mutex::default(),
        })
    })
}
fn implementation(renderer: QualifiedId) -> ImplementationKey {
    ImplementationKey {
        contract: key().clone(),
        implementation: renderer,
    }
}
fn active(engine: &AppEngine, renderer: QualifiedId) -> Result<PreparedContribution<Program>, String> {
    engine
        .extension_registry()
        .ok_or("No registry")?
        .prepared_contribution(&implementation(renderer))
        .map_err(|e| e.message.clone())
}
fn binding_enabled(engine: &AppEngine, id: NodeId) -> bool {
    let mut next = Some(id);
    while let Some(node) = next {
        let Some(entry) = engine.nodes.get(node) else {
            return false;
        };
        let data = entry.node_data();
        if !data.meta.enabled {
            return false;
        }
        next = data.parent;
    }
    true
}
fn parameter(engine: &AppEngine, root: NodeId, path: &str) -> Option<NodeId> {
    path.split('/').try_fold(root, |parent, segment| {
        crate::media::source_parameters::children(engine, parent)
            .find(|child| child.node_data().meta.decl_id.0 == segment)
            .map(Node::id)
    })
}
#[derive(Clone, PartialEq)]
pub(in crate::media) struct Source {
    root: NodeId,
    renderer: QualifiedId,
    extent: Extent2D,
    values: BTreeMap<String, ParamValue>,
    modifiers: Vec<modifiers::Layer>,
}
pub(super) fn capture(
    engine: &AppEngine,
    root: NodeId,
    renderer: QualifiedId,
    samples: &Samples,
    extent: Extent2D,
) -> Result<Source, String> {
    let p = active(engine, renderer.clone())?;
    let mut values = BTreeMap::new();
    for (role, path) in &p.value().map_err(|e| e.message.clone())?.spec.bindings {
        let id = parameter(engine, root, path).ok_or_else(|| format!("Unknown scene binding {path}"))?;
        if !binding_enabled(engine, id) {
            continue;
        }
        let value = samples
            .get(&id)
            .cloned()
            .or_else(|| engine.nodes.get(id)?.engine_param_snapshot().map(|p| p.value))
            .ok_or("Expected a scene parameter")?;
        if role == "file" && !matches!(value, ParamValue::File(_)) {
            return Err("Scene source must be a File".into());
        }
        values.insert(role.clone(), value);
    }
    let modifiers = modifiers::capture(engine, root, samples, &p.value().map_err(|e| e.message.clone())?.spec)?;
    Ok(Source {
        modifiers,
        root,
        renderer,
        extent,
        values,
    })
}
#[derive(Default)]
struct Status {
    message: String,
    shader_error: String,
    draft: Vec<[f32; 4]>,
    count: usize,
    bounds: [f32; 3],
    failure: bool,
    revision: u64,
}
struct Stream {
    descriptor: TextureDescriptor,
    image: ImageStream,
    worker: worker::Worker,
    shader: Mutex<Option<(Vec<modifiers::Shader>, ProcedureProgram)>>,
    phases: modifiers::Phases,
    status: Arc<Mutex<Status>>,
}
pub(in crate::media) struct Prepared {
    owner: PreparedContribution<Program>,
    stream: Arc<Stream>,
    shader: ProcedureProgram,
    parameters: Arc<[[f32; 4]]>,
    blend: ProcedureBlend,
    clock: Arc<RevealClock>,
    draft_count: u32,
}

impl Source {
    pub(in crate::media) fn prepare(&self, runtime: &ProductionRuntime<AppNode>) -> Result<Prepared, String> {
        let owner = runtime
            .extension_registry()
            .prepared_contribution::<Program>(&implementation(self.renderer.clone()))
            .map_err(|e| e.message.clone())?;
        let program = owner.value().map_err(|e| e.message.clone())?;
        let spec = &program.spec;
        let stream = {
            let mut map = program.streams.lock().unwrap();
            map.retain(|_, s| s.strong_count() > 0);
            if let Some(s) = map.get(&self.root).and_then(Weak::upgrade) {
                s
            } else {
                let descriptor = TextureDescriptor {
                    extent: Extent2D::new(
                        1024,
                        spec.capacity.div_ceil(1024) + spec.capacity.div_ceil(4096) + DRAFT_ROWS,
                    )
                    .unwrap(),
                    format: PixelFormat::Rgba32Float,
                    color_encoding: ColorEncoding::Linear,
                    alpha_mode: AlphaMode::Opaque,
                };
                let image = ImageStream::new(descriptor);
                let status = Arc::new(Mutex::new(Status::default()));
                let worker = worker::start(
                    program,
                    owner.lease().guard(),
                    descriptor,
                    image.clone(),
                    status.clone(),
                )?;
                let stream = Arc::new(Stream {
                    descriptor,
                    image,
                    worker,
                    status,
                    shader: Mutex::default(),
                    phases: Default::default(),
                });
                map.insert(self.root, Arc::downgrade(&stream));
                stream
            }
        };
        let get = |key: &str| self.values.get(key);
        let text = |key: &str| match get(key) {
            Some(ParamValue::File(s) | ParamValue::Str(s) | ParamValue::Enum(s)) => s.as_str(),
            _ => "",
        };
        let n = |key: &str, default: f32| match get(key) {
            Some(ParamValue::Float(x)) => *x as f32,
            Some(ParamValue::Int(x)) => *x as f32,
            Some(ParamValue::Bool(x)) => u8::from(*x) as f32,
            Some(ParamValue::Enum(s)) => spec
                .variants
                .get(key)
                .and_then(|v| v.iter().position(|x| x == s))
                .map_or(default, |i| i as f32),
            _ => default,
        };
        let v = |key: &str, default: Vec3| match get(key) {
            Some(ParamValue::Vec3(x, y, z)) => Vec3::new(*x as f32, *y as f32, *z as f32),
            _ => default,
        };
        let rotate = |key: &str| {
            let a = v(key, Vec3::ZERO) * std::f32::consts::PI / 180.;
            Quat::from_euler(EulerRot::YXZ, a.y, a.x, a.z)
        };
        let unit = spec
            .unit_factors
            .get(text("unit"))
            .copied()
            .unwrap_or_else(|| n("metersPerUnit", 1.))
            .max(1e-8);
        let a = v("rotation", Vec3::ZERO) * std::f32::consts::PI / 180.;
        let model = Mat4::from_scale_rotation_translation(
            v("scale", Vec3::ONE) * unit,
            Quat::from_euler(EulerRot::ZYX, a.z, a.y, a.x),
            v("position", Vec3::ZERO),
        );
        let eye = v("eye", Vec3::Z * 12.);
        let view = if get("target").is_some() {
            let direction = (v("target", Vec3::ZERO) - eye).try_normalize().unwrap_or(Vec3::NEG_Z);
            // Match the shared editor's yaw, pitch and roll, including an exact
            // vertical aim. The guest still receives negative view-space Z.
            let right = Vec3::Y.cross(direction).try_normalize().unwrap_or(Vec3::X);
            let up = direction.cross(right);
            let pose = Mat4::from_cols(right.extend(0.), up.extend(0.), (-direction).extend(0.), eye.extend(1.));
            Mat4::from_rotation_z(-n("roll", 0.).to_radians()) * pose.inverse()
        } else {
            Mat4::from_rotation_translation(rotate("angles"), eye).inverse()
        };
        let mut params = (view * model).to_cols_array_2d().to_vec();
        let projection = match text("projection") {
            "Orthographic" => 1.,
            "Cylinder" => 2.,
            "Dome" => 3.,
            "Equirectangular" => 4.,
            _ => 0.,
        };
        params.push([
            projection,
            (n("fov", 55.).to_radians() * 0.5).tan(),
            n("span", 7.),
            n("near", 0.005),
        ]);
        params.push([
            n("far", 1000.),
            self.extent.width() as f32,
            self.extent.height() as f32,
            spec.capacity as f32,
        ]);
        let mut inputs = params.iter().flatten().copied().collect::<Vec<_>>();
        inputs.extend(spec.inputs.iter().map(|k| n(k, 0.)));
        stream.worker.request(text("file"), inputs);
        params.push([n("size", 2.), n("feather", 0.1), n("opacity", 1.), n("gain", 1.)]);
        params.push([n("distance", 12.), n("range", 1.), n("blur", 0.), n("brightness", 1.)]);
        params.push([n("amount", 0.), n("frequency", 1.), n("speed", 1.), n("react", 0.)]);
        params.push(match get("tint") {
            Some(ParamValue::Color(r, g, b, a)) => [*r as f32, *g as f32, *b as f32, *a as f32],
            _ => [1.; 4],
        });
        params.push([
            match text("shape") {
                "Soft" => 1.,
                "Square" => 2.,
                _ => 0.,
            },
            if text("aperture") == "Bokeh" { 1. } else { 0. },
            0.,
            0.,
        ]);
        let blend = match text("blend") {
            "Additive" => ProcedureBlend::AdditiveLight,
            "Screen" => ProcedureBlend::Screen,
            _ => ProcedureBlend::Alpha,
        };
        params.push([n("nearFade", 0.), n("farFade", 0.), n("fadeIn", 0.), n("stagger", 0.)]);
        params.push([
            n("referenceDistance", 0.),
            n("minSize", 0.),
            n("maxSize", 512.),
            n("farSize", -1.),
        ]);
        params.push([
            0., // Sample the reveal clock on every rendered frame.
            spec.capacity.div_ceil(1024) as f32,
            (spec.capacity.div_ceil(1024) + spec.capacity.div_ceil(4096)) as f32,
            0.,
        ]);
        params.extend(model.to_cols_array_2d());
        params.extend(view.transpose().to_cols_array_2d().into_iter().take(3));
        params.push([
            n("previewSize", 3.3),
            n("previewOpacity", 1.),
            n("previewGain", 1.),
            n("previewFloor", 0.08),
        ]);
        let draft_count = (n("previewCount", 20000.) as u32).clamp(1, DRAFT_COUNT);
        let clock = Arc::new(RevealClock(stream.phases.bind(&self.modifiers)));
        let mut code = vec![modifiers::Shader::body(text("code"))];
        for layer in &self.modifiers {
            code.push(layer.source.clone());
            params.extend(layer.registers);
        }
        // A failed edit can retain a longer previous shader.
        params.resize(
            modifiers::FIRST_LAYER + modifiers::MAX_LAYERS * modifiers::STRIDE,
            [0.; 4],
        );
        let code = &code;

        let shader = {
            let mut last = stream.shader.lock().unwrap();
            if last.as_ref().is_none_or(|(s, _)| s != code) {
                let (shader, error) = match compile_shader(code) {
                    Ok(p) => (p, String::new()),
                    Err(e) => (
                        match &*last {
                            Some((_, p)) => p.clone(),
                            None => compile_shader(&[modifiers::Shader::default()])?,
                        },
                        e,
                    ),
                };
                stream.status.lock().unwrap().shader_error = error;
                *last = Some((code.clone(), shader));
            }
            last.as_ref().unwrap().1.clone()
        };
        Ok(Prepared {
            owner,
            stream,
            shader,
            parameters: params.into(),
            blend,
            clock,
            draft_count,
        })
    }
}
fn compile_shader(code: &[modifiers::Shader]) -> Result<ProcedureProgram, String> {
    let mut library = String::new();
    let mut calls = String::new();
    for (i, modifiers::Shader { helpers, body }) in code.iter().enumerate() {
        if body.len() > 16384 {
            return Err("GLSL exceeds 16 KiB".into());
        }
        let source = format!(
            "{helpers}\nvoid mgAbi(inout vec3 p, inout vec4 color, inout float radius, vec3 rest, float time, float amount, float frequency, float react, vec3 center, vec3 axis) {{\n{body}\n}}"
        );
        let lowered =
            golden_video::shader::lower_glsl_functions_hlsl(&source).map_err(|e| format!("GLSL layer {i}\n{e}"))?;
        library.push_str(&format!("namespace hook{i} {{\n{lowered}\n}}\n"));
        if i > 0 {
            let j = i - 1;
            calls.push_str(&format!("{{ Layer m=layers[{j}]; float weight=maskAt(p,m); if(weight>0){{float3 pos=p;float4 col=color;float rad=radius; hook{i}::mgAbi(pos,col,rad,rest,m.fx.z,m.fx.x,m.fx.y,m.fx.w,m.zone.xyz,m.axis.xyz); p=lerp(p,pos,weight);color=lerp(color,col,weight);radius=lerp(radius,rad,weight);}} }}\n"));
        }
    }
    ProcedureProgram::compile_hlsl(
        &include_str!("scene/sprites.hlsl")
            .replace("/*library*/", &library)
            .replace("/*layers*/", &calls),
    )
}
impl Prepared {
    pub(in crate::media) fn bind(
        &self,
        id: TextureId,
    ) -> Result<(ExternalTexture, RenderOperation, RenderOperation), String> {
        let capacity = self.owner.value().map_err(|e| e.message.clone())?.spec.capacity;
        let layout = ProcedureLayout::new(capacity.div_ceil(3), 60, 18).ok_or("Unsupported scene capacity")?;
        let mut textures = [None; MAX_PROCEDURE_TEXTURES];
        textures[0] = Some(id);
        let pass = Procedure::with_parameter_block(self.shader.clone(), layout, self.parameters.clone())
            .ok_or("Invalid scene parameters")?
            .with_frame_parameters(self.clock.clone())
            .with_blend(self.blend)
            .with_compute_textures(textures);
        let mut params = self.parameters.to_vec();
        params[13][3] = 1.;
        let draft = Procedure::with_parameter_block(
            self.shader.clone(),
            ProcedureLayout::new(self.draft_count, 60, 6).unwrap(),
            params.into(),
        )
        .ok_or("Invalid draft parameters")?
        .with_compute_textures(textures)
        .without_raster();
        Ok((
            ExternalTexture {
                id,
                descriptor: self.stream.descriptor,
                source: Some(ExternalSource::Frames(self.stream.image.clone())),
            },
            RenderOperation::Procedure(pass),
            RenderOperation::Procedure(draft),
        ))
    }
}
pub(in crate::media) fn inspect(engine: &AppEngine, payload: &Value) -> Result<Value, String> {
    let id: NodeId = serde_json::from_value(payload["media"].clone()).map_err(|e| e.to_string())?;
    let media = engine
        .nodes
        .get(id)
        .and_then(|n| n.as_any().downcast_ref::<crate::media::MediaNode>())
        .ok_or("Expected media")?;
    let Some((root, source, renderer)) = active_source(engine, media) else {
        return Ok(Value::Null);
    };
    if !matches!(source.output, Output::Sprites) {
        return Ok(Value::Null);
    }
    let p = active(engine, renderer)?;
    let program = p.value().map_err(|e| e.message.clone())?;
    let controls: BTreeMap<_, _> = program
        .spec
        .bindings
        .iter()
        .map(|(k, path)| (k, parameter(engine, root, path)))
        .collect();
    let mut result = json!({"controls":controls,"unitFactors":program.spec.unit_factors,
            "modifierTypes":program.spec.modifiers.iter().chain(&program.spec.modifier_types).map(|spec|spec.describe(engine,root)).collect::<Vec<_>>()});
    if let Some(s) = program.streams.lock().unwrap().get(&root).and_then(Weak::upgrade) {
        let status = s.status.lock().unwrap();
        result["message"] = json!(status.message);
        result["error"] = json!(status.shader_error);
        result["count"] = json!(status.count);
        result["revision"] = json!(status.revision);
        result["draftCount"] = json!(status.draft.len());
        result["bounds"] = json!(status.bounds);
        result["failure"] = json!(status.failure);
    }
    Ok(result)
}
