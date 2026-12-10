//! Bounded GLSL function linking. The app supplies the particle ABI and all buffer writes.
use super::{MAX_INPUTS, ParticleInputType, inputs};
use crate::app::{AppEngine, AppNode};
use crate::media::protocol::ChannelReference;
use golden_core::{
    node::{Node, NodeId, NodeUuid},
    parameter::ParamValue,
};
use golden_io::{BoundedWorker, RetirementPool, WorkerLimits, WorkerNotifier};
use golden_video::procedure::ProcedureProgram;
#[cfg(native_d3d11)]
use golden_video::shader::lower_glsl_functions_hlsl;
#[cfg(portable_preview)]
use golden_video::shader::lower_glsl_functions_wgsl;
use std::{
    collections::{HashMap, HashSet},
    num::NonZeroUsize,
    sync::{Arc, OnceLock},
};

#[cfg(test)]
mod tests;

const ABI: &str = "struct Particle { vec3 position; vec3 velocity; float age; float lifetime; vec4 tint; };\n\
struct Context { float time; float elapsed; float dt; uint seed; uint index; uint group; vec3 emitter; };\n";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Hook {
    Spawn,
    Force,
}

#[derive(Clone, PartialEq, Eq, Debug)]
struct Definition {
    id: NodeUuid,
    hook: Hook,
    source: Arc<str>,
    fields: Arc<[(String, ParticleInputType)]>,
    legacy_z: bool,
}

#[derive(Clone, Debug)]
pub(in crate::media) struct BehaviorScene {
    definitions: Arc<[Definition]>,
    instances: Vec<Instance>,
}

#[derive(Clone, Debug)]
struct Instance {
    id: NodeUuid,
    definition: NodeUuid,
    target: f32,
    values: Vec<(String, ParticleInputType, [f32; 4])>,
}

impl BehaviorScene {
    pub(in crate::media) fn has_definitions(&self) -> bool {
        !self.definitions.is_empty()
    }
    pub(in crate::media) fn capture(engine: &AppEngine, scene: NodeId) -> Option<Self> {
        let mut definitions = Vec::new();
        let mut instances = Vec::new();
        for id in super::super::scene_contents(engine, scene).ok()? {
            match engine.nodes.get(id)? {
                AppNode::ParticleBehaviorDefinition(def) if def.node_data().effective_enabled => {
                    definitions.push(Definition {
                        id: def.node_data().meta.uuid,
                        hook: if def.hook.get_ref().as_str() == "Spawn" {
                            Hook::Spawn
                        } else {
                            Hook::Force
                        },
                        source: Arc::from(def.source.get_ref().as_str()),
                        legacy_z: def.legacy_z,
                        fields: inputs(engine, id)
                            .ok()?
                            .into_iter()
                            .map(|(name, param)| {
                                (
                                    name.to_owned(),
                                    ParticleInputType::from_value(param.get()).expect("validated GLSL input"),
                                )
                            })
                            .collect(),
                    })
                }
                AppNode::ParticleBehaviorInstance(instance) if instance.node_data().effective_enabled => {
                    let definition = instance.definition.get_ref().uuid();
                    let legacy_z = matches!(engine.node_id_by_uuid(definition).and_then(|id| engine.nodes.get(id)),
                        Some(AppNode::ParticleBehaviorDefinition(definition)) if definition.legacy_z);
                    instances.push(Instance {
                        id: instance.node_data().meta.uuid,
                        definition,
                        target: super::super::TARGETS
                            .iter()
                            .position(|name| *name == instance.target.get_ref().as_str())
                            .unwrap_or(0) as f32,
                        values: inputs(engine, id)
                            .ok()?
                            .into_iter()
                            .map(|(name, param)| {
                                let (kind, mut value) = vector(param.get());
                                if legacy_z
                                    && kind == ParticleInputType::Vec3
                                    && param
                                        .node_data()
                                        .meta
                                        .tags
                                        .iter()
                                        .any(|tag| tag == "mapgyver.spatial.translation")
                                {
                                    value[2] = -value[2];
                                }
                                (name.to_owned(), kind, value)
                            })
                            .collect(),
                    });
                }
                _ => {}
            }
        }
        // Node ordering does not affect program identity. Instance ordering still determines
        // which spawn hooks run first and the order in which acceleration is accumulated.
        definitions.sort_by_key(|def| def.id.0);
        instances.retain(|item| definitions.iter().any(|def| def.id == item.definition));
        Some(Self {
            definitions: definitions.into(),
            instances,
        })
    }

    pub(in crate::media) fn write(&self, compiled: &Linked, dst: &mut [[f32; 4]]) -> f32 {
        let mut count = 0;
        for item in &self.instances {
            let Some((index, definition)) = compiled
                .definitions
                .iter()
                .enumerate()
                .find(|(_, def)| def.id == item.definition)
            else {
                continue;
            };
            // Until the new program is installed, bind by the last valid schema, not by
            // the new order. Missing or retyped inputs must never feed the wrong register.
            let mut values = [[0.; 4]; MAX_INPUTS];
            let mut valid = true;
            for (slot, (name, kind)) in definition.fields.iter().enumerate() {
                let live = item
                    .values
                    .iter()
                    .find(|(symbol, expected, _)| symbol == name && expected == kind)
                    .map(|(_, _, value)| value);
                if let Some(value) = live.or_else(|| compiled.last_inputs.get(&item.id)?.get(slot)?.as_ref()) {
                    values[slot] = *value;
                } else {
                    valid = false;
                    break;
                }
            }
            if !valid {
                continue;
            }
            let first = count * (1 + MAX_INPUTS);
            // W is reserved for shared raster settings.
            dst[first][..3].copy_from_slice(&[
                (index + 1) as f32,
                item.target,
                if definition.hook == Hook::Force { 1. } else { 0. },
            ]);
            dst[first + 1..first + 1 + MAX_INPUTS].copy_from_slice(&values);
            count += 1;
        }
        count as f32
    }
}

fn vector(value: &ParamValue) -> (ParticleInputType, [f32; 4]) {
    match *value {
        ParamValue::Float(value) => (ParticleInputType::Float, [value as f32, 0., 0., 0.]),
        ParamValue::Vec3(x, y, z) => (ParticleInputType::Vec3, [x as f32, y as f32, z as f32, 0.]),
        ParamValue::Color(r, g, b, a) => (ParticleInputType::Color, [r as f32, g as f32, b as f32, a as f32]),
        _ => unreachable!("validated GLSL input"),
    }
}

pub(in crate::media) struct Linked {
    pub program: ProcedureProgram,
    definitions: Arc<[Definition]>,
    last_inputs: HashMap<NodeUuid, [Option<[f32; 4]>; MAX_INPUTS]>,
}

impl Linked {
    fn remember(&mut self, scene: &BehaviorScene) {
        self.last_inputs
            .retain(|id, _| scene.instances.iter().any(|item| item.id == *id));
        for item in &scene.instances {
            let Some(definition) = self.definitions.iter().find(|def| def.id == item.definition) else {
                continue;
            };
            let remembered = self.last_inputs.entry(item.id).or_default();
            for (slot, (name, kind)) in definition.fields.iter().enumerate() {
                if let Some((_, _, value)) = item
                    .values
                    .iter()
                    .find(|(symbol, expected, _)| symbol == name && expected == kind)
                {
                    remembered[slot] = Some(*value);
                }
            }
        }
    }
}

const ARGUMENTS: &str = "float age, float time, float elapsed, float dt, uint seed, uint index, uint group, vec3 emitter, vec4 a, vec4 b, vec4 c, vec4 d";

fn hook_source(definition: &Definition) -> Result<(String, usize), String> {
    use std::fmt::Write;
    if definition
        .source
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .any(|word| word == "mgAbi")
    {
        return Err("mgAbi is reserved by the GLSL hook wrapper".into());
    }
    let mut source = String::from(ABI);
    source.push_str("struct Parameters {\n");
    let mut args = Vec::new();
    if definition.fields.is_empty() {
        source.push_str("    float unused;\n");
        args.push("0.0".to_owned());
    }
    for (index, (name, kind)) in definition.fields.iter().enumerate() {
        let (ty, suffix) = match kind {
            ParticleInputType::Float => ("float", ".x"),
            ParticleInputType::Vec3 => ("vec3", ".xyz"),
            ParticleInputType::Color => ("vec4", ""),
        };
        writeln!(source, "    {ty} {name};").unwrap();
        args.push(format!("{}{suffix}", ['a', 'b', 'c', 'd'][index]));
    }
    source.push_str("};\n");
    let first_user_line = source.lines().count() + 2; // The compiler inserts GLSL's version line.
    source.push_str(&definition.source);
    source.push('\n');
    let inputs = args.join(", ");
    // Older authored GLSL keeps its coordinate ABI even though the simulation is +Z forward.
    let reflect = if definition.legacy_z {
        " * vec3(1.0, 1.0, -1.0)"
    } else {
        ""
    };
    let particle = format!("Particle(position{reflect}, velocity{reflect}, age, lifetime, tint)");
    let context = format!("Context(time, elapsed, dt, seed, index, group, emitter{reflect})");
    match definition.hook {
        Hook::Spawn => writeln!(source, "void mgAbi(inout vec3 position, inout vec3 velocity, inout float lifetime, inout vec4 tint, {ARGUMENTS}) {{\n    Particle particle = {particle};\n    spawn(particle, {context}, Parameters({inputs}));\n    position = particle.position{reflect}; velocity = particle.velocity{reflect}; lifetime = particle.lifetime; tint = particle.tint;\n}}").unwrap(),
        Hook::Force => writeln!(source, "vec3 mgAbi(vec3 position, vec3 velocity, float lifetime, vec4 tint, {ARGUMENTS}) {{ return force({particle}, {context}, Parameters({inputs})){reflect}; }}").unwrap(),
    }
    Ok((source, first_user_line))
}

fn lower(definition: &Definition, _slot: usize) -> Result<String, String> {
    let (source, first_user_line) = hook_source(definition)?;
    #[cfg(native_d3d11)]
    let lowered = lower_glsl_functions_hlsl(&source);
    #[cfg(portable_preview)]
    let lowered = lower_glsl_functions_wgsl(&source, &format!("mgHook{_slot}"), "mgAbi");
    let lowered = lowered
        .map_err(|error| format!("GLSL source begins at line {first_user_line} in the diagnostic below.\n{error}"))?;
    #[cfg(native_d3d11)]
    if !lowered.contains(" mgAbi(") {
        return Err("The GLSL compiler did not export the expected hook wrapper".into());
    }
    Ok(lowered)
}

#[cfg(native_d3d11)]
fn link_program(definitions: &[Definition]) -> Result<ProcedureProgram, String> {
    use std::fmt::Write;
    let mut library = String::new();
    let mut spawn = String::new();
    let mut force = String::new();
    let args = "p.position, p.velocity, p.lifetime, p.tint, p.age, work.y, work.z, frame.z, seed, index, p.group";
    for (index, def) in definitions.iter().enumerate() {
        let slot = index + 1;
        let lowered =
            lower(def, slot).map_err(|error| format!("GLSL definition {} ({:?})\n{error}", def.id.0, def.hook))?;
        writeln!(library, "namespace mgHook{slot} {{\n{lowered}\n}}\n").unwrap();
        let fields = "hook.a, hook.b, hook.c, hook.d";
        match def.hook {
            Hook::Spawn => writeln!(
                spawn,
                "case {slot}: mgHook{slot}::mgAbi({args}, emitter, {fields}); break;"
            )
            .unwrap(),
            Hook::Force => writeln!(
                force,
                "case {slot}: return mgHook{slot}::mgAbi({args}, float3(0,0,0), {fields});"
            )
            .unwrap(),
        }
    }
    if !spawn.is_empty() {
        writeln!(library, "#define MG_HAS_SPAWN 1\nvoid mgSpawn(inout Particle p, Hook hook, uint seed, uint index, float3 emitter) {{ switch ((uint)hook.configuration.x) {{\n{spawn}\n}} }}").unwrap();
    }
    if !force.is_empty() {
        writeln!(library, "#define MG_HAS_FORCE 1\nfloat3 mgForce(Particle p, Hook hook, uint seed, uint index) {{ switch ((uint)hook.configuration.x) {{\n{force}\ndefault: return float3(0,0,0); }} }}").unwrap();
    }
    ProcedureProgram::compile_hlsl_with_setup(
        &super::super::gpu::PROGRAM_SOURCE.replace("// MG_HOOK_LIBRARY", &library),
    )
    .map_err(|error| format!("GLSL hook link failed on D3D11\n{error}"))
}

#[cfg(portable_preview)]
fn link_program(definitions: &[Definition]) -> Result<ProcedureProgram, String> {
    use std::fmt::Write;
    let mut library = String::new();
    let mut spawn = String::new();
    let mut force = String::new();
    let args = "p.motion.age, registers[1].y, registers[1].z, registers[0].z, seed, index, p.ids.y";
    let fields = "hook.a, hook.b, hook.c, hook.d";
    for (index, definition) in definitions.iter().enumerate() {
        let slot = index + 1;
        let lowered = lower(definition, slot)
            .map_err(|error| format!("GLSL definition {} ({:?})\n{error}", definition.id.0, definition.hook))?;
        writeln!(library, "{lowered}").unwrap();
        match definition.hook {
            Hook::Spawn => writeln!(spawn, r#"case {slot}u: {{
                var position = p.motion.position;
                var velocity = p.motion.velocity;
                var lifetime = p.motion.lifetime;
                var tint = p.motion.tint;
                mgHook{slot}_entry(&position, &velocity, &lifetime, &tint, {args}, emitter, {fields});
                return Particle(Motion(position, p.motion.age, velocity, lifetime, tint), p.ids);
            }}"#).unwrap(),
            Hook::Force => writeln!(force, "case {slot}u: {{ return mgHook{slot}_entry(p.motion.position, p.motion.velocity, p.motion.lifetime, p.motion.tint, {args}, vec3f(0.0), {fields}); }}").unwrap(),
        }
    }
    writeln!(
        library,
        r#"
const HAS_SPAWN = {};
const HAS_FORCE = {};
fn mg_spawn(p: Particle, hook: Hook, seed: u32, index: u32, emitter: vec3f) -> Particle {{
    switch u32(hook.configuration.x) {{ {spawn} default: {{ return p; }} }}
}}
fn mg_force(p: Particle, hook: Hook, seed: u32, index: u32) -> vec3f {{
    switch u32(hook.configuration.x) {{ {force} default: {{ return vec3f(0.0); }} }}
}}
"#,
        !spawn.is_empty(),
        !force.is_empty()
    )
    .unwrap();
    ProcedureProgram::compile_wgsl(&super::super::gpu::PROGRAM_SOURCE.replace("// MG_HOOK_LIBRARY", &library))
        .map_err(|error| format!("GLSL hook link failed on wgpu\n{error}"))
}

pub(in crate::media) fn default_program() -> Result<ProcedureProgram, String> {
    link_program(&[])
}

fn link(definitions: Arc<[Definition]>) -> Result<Linked, String> {
    let program = link_program(&definitions)?;
    Ok(Linked {
        program,
        definitions,
        last_inputs: HashMap::new(),
    })
}

#[derive(Clone)]
struct Job {
    project: uuid::Uuid,
    reference: ChannelReference,
    requested: Arc<[Definition]>,
}
struct Entry {
    requested: Arc<[Definition]>,
    revision: u64,
    status: Option<Result<(), String>>,
    active: Option<Linked>,
}

/// One coalescing compile lane per renderer, with last-good programs local to that project.
pub(in crate::media) struct Programs {
    worker: BoundedWorker<Job, (Job, Result<Linked, String>)>,
    entries: HashMap<ChannelReference, Entry>,
    project: Option<uuid::Uuid>,
    busy: bool,
}

impl Programs {
    pub(in crate::media) fn new(notify: WorkerNotifier) -> Result<Self, String> {
        static WORKERS: OnceLock<RetirementPool> = OnceLock::new();
        let pool = WORKERS.get_or_init(|| RetirementPool::new(NonZeroUsize::new(16).unwrap()));
        let worker = BoundedWorker::<Job, (Job, Result<Linked, String>)>::spawn_notified(
            "mapgyver-particle-glsl",
            pool,
            WorkerLimits {
                command_items: 1,
                command_weight: 1,
                event_items: 1,
                event_weight: 1,
            },
            notify,
            |worker| {
                while let Some(job) = worker.receive() {
                    let result = link(job.requested.clone());
                    if worker.publish_weighted((job, result), 1).is_err() {
                        break;
                    }
                }
            },
        )
        .map_err(|error| error.to_string())?;
        Ok(Self {
            worker,
            entries: HashMap::new(),
            project: None,
            busy: false,
        })
    }

    pub(in crate::media) fn sync<'a>(
        &mut self,
        project: uuid::Uuid,
        scenes: impl Iterator<Item = (ChannelReference, &'a BehaviorScene)>,
    ) {
        if self.project != Some(project) {
            self.entries.clear();
            self.project = Some(project);
        }
        let mut wanted = HashSet::new();
        for (reference, scene) in scenes.filter(|(_, scene)| !scene.definitions.is_empty()) {
            wanted.insert(reference);
            let entry = self.entries.entry(reference).or_insert_with(|| Entry {
                requested: scene.definitions.clone(),
                revision: 1,
                status: None,
                active: None,
            });
            if entry.requested != scene.definitions {
                entry.requested = scene.definitions.clone();
                entry.revision = entry.revision.saturating_add(1);
                // A failed draft undone to the active source requires no recompile.
                entry.status = entry
                    .active
                    .as_ref()
                    .filter(|program| program.definitions == entry.requested)
                    .map(|_| Ok(()));
            }
            if let Some(active) = &mut entry.active {
                active.remember(scene);
            }
        }
        self.entries.retain(|reference, _| wanted.contains(reference));
        self.service();
    }

    pub(in crate::media) fn service(&mut self) -> bool {
        let mut results = Vec::new();
        self.worker.drain_events(&mut results, NonZeroUsize::MIN);
        let mut changed = false;
        for (job, result) in results {
            self.busy = false;
            if self.project == Some(job.project)
                && let Some(entry) = self.entries.get_mut(&job.reference)
                && entry.requested == job.requested
            {
                entry.status = Some(result.map(|program| {
                    entry.active = Some(program);
                }));
                changed = true;
            }
        }
        if !self.busy
            && let Some(project) = self.project
            && let Some((&reference, entry)) = self.entries.iter().find(|(_, entry)| entry.status.is_none())
        {
            self.busy = self
                .worker
                .send_weighted(
                    Job {
                        project,
                        reference,
                        requested: entry.requested.clone(),
                    },
                    1,
                )
                .is_ok();
        }
        changed
    }

    pub(in crate::media) fn active(&self, reference: ChannelReference) -> Option<&Linked> {
        self.entries.get(&reference)?.active.as_ref()
    }

    pub(in crate::media) fn status(&self, reference: ChannelReference) -> Option<String> {
        let entry = self.entries.get(&reference)?;
        Some(match &entry.status {
            None => format!("GLSL behaviors compiling · revision {}", entry.revision),
            Some(Ok(())) => format!("GLSL behaviors ready · revision {}", entry.revision),
            Some(Err(error)) => format!(
                "GLSL compile failed · revision {} · {}\n{}",
                entry.revision,
                if entry.active.is_some() {
                    "Previous program still running"
                } else {
                    "Using built-in simulation"
                },
                error.chars().take(4096).collect::<String>()
            ),
        })
    }
}
