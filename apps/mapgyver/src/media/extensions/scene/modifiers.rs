//! Package-defined sprite layers, each backed by a Golden collection.
use super::*;
use golden_core::node::NodeUuid;

pub(super) const MAX_LAYERS: usize = 16;
pub(super) const FIRST_LAYER: usize = 22;
pub(super) const STRIDE: usize = 11;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Collection {
    path: String,
    #[serde(default)]
    label: Option<String>,
    bindings: BTreeMap<String, String>,
    #[serde(default)]
    programs: BTreeMap<String, String>,
    #[serde(default)]
    helpers: String,
}
impl Collection {
    pub(super) fn describe(&self, engine: &AppEngine, root: NodeId) -> Value {
        json!({"collection":parameter(engine,root,&self.path),"label":self.label.as_deref().unwrap_or("Modifier"),
            "bindings":self.bindings,"programs":self.programs.keys().collect::<Vec<_>>()})
    }
}
#[derive(Clone, PartialEq, Default)]
pub(super) struct Shader {
    pub helpers: String,
    pub body: String,
}
impl Shader {
    pub fn body(body: &str) -> Self {
        Self {
            body: body.into(),
            ..Default::default()
        }
    }
}
#[derive(Clone, PartialEq)]
pub(super) struct Layer {
    id: NodeUuid,
    order: i64,
    pub source: Shader,
    pub registers: [[f32; 4]; STRIDE],
}

// Store the clock by row identity. Relinking, changing speed and moving another
// row do not rewind this row. Expired clocks are released with their GPU plans.
#[derive(Debug, Default)]
struct Phase {
    last: Option<f64>,
    elapsed: f64,
}
type Clock = Mutex<Phase>;
#[derive(Default)]
pub(super) struct Phases(Mutex<HashMap<NodeUuid, Weak<Clock>>>);
#[derive(Debug)]
pub(super) struct Clocks(Vec<Arc<Clock>>);
impl Phases {
    pub fn bind(&self, layers: &[Layer]) -> Clocks {
        let mut phases = self.0.lock().unwrap();
        phases.retain(|_, clock| clock.strong_count() > 0);
        Clocks(
            layers
                .iter()
                .map(|layer| {
                    let entry = phases.entry(layer.id).or_default();
                    entry.upgrade().unwrap_or_else(|| {
                        let clock = Arc::new(Clock::default());
                        *entry = Arc::downgrade(&clock);
                        clock
                    })
                })
                .collect(),
        )
    }
}
impl Clocks {
    pub fn sample(&self, now: f64, params: &mut [[f32; 4]]) {
        for (index, clock) in self.0.iter().enumerate() {
            let time = &mut params[FIRST_LAYER + index * STRIDE + 2][2];
            let mut phase = clock.lock().unwrap();
            let dt = now - phase.last.replace(now).unwrap_or(now);
            phase.elapsed += dt * f64::from(*time);
            *time = phase.elapsed as f32;
        }
    }
    pub fn retained_bytes(&self) -> usize {
        self.0.capacity() * (size_of::<Arc<Clock>>() + size_of::<Clock>() + 2 * size_of::<usize>())
    }
}

pub(super) fn capture(engine: &AppEngine, root: NodeId, samples: &Samples, scene: &Spec) -> Result<Vec<Layer>, String> {
    let mut result = Vec::new();
    let tree = std::cell::OnceCell::new();
    for spec in scene.modifiers.iter().chain(&scene.modifier_types) {
        let collection = parameter(engine, root, &spec.path).ok_or("Missing modifier collection")?;
        for row in crate::media::source_parameters::children(engine, collection) {
            let get = |key: &str| {
                let id = parameter(engine, row.id(), spec.bindings.get(key)?)?;
                if !binding_enabled(engine, id) {
                    return None;
                }
                samples
                    .get(&id)
                    .cloned()
                    .or_else(|| engine.nodes.get(id)?.engine_param_snapshot().map(|p| p.value))
            };
            if !binding_enabled(engine, row.id()) || matches!(get("active"), Some(ParamValue::Bool(false))) {
                continue;
            }
            if result.len() >= MAX_LAYERS {
                return Err("A scene supports at most 16 active modifiers".into());
            }
            let n = |key: &str, default: f32| match get(key) {
                Some(ParamValue::Float(v)) => v as f32,
                _ => default,
            };
            let vector = |key: &str| match get(key) {
                Some(ParamValue::Vec3(x, y, z)) => Vec3::new(x as f32, y as f32, z as f32),
                _ => Vec3::ZERO,
            };
            let center = vector("position");
            let a = vector("rotation") * std::f32::consts::PI / 180.;
            let axis = Quat::from_euler(EulerRot::ZYX, a.z, a.y, a.x) * Vec3::Y;
            let radius = if matches!(get("global"), Some(ParamValue::Bool(true))) {
                -1.
            } else {
                n("radius", 1.).max(0.)
            };
            let program = match get("mode") {
                Some(ParamValue::Enum(v)) => spec.programs.get(&v).cloned(),
                _ => spec.programs.get("default").cloned(),
            };
            let body = program
                .or_else(|| match get("code") {
                    Some(ParamValue::Str(v)) => Some(v),
                    _ => None,
                })
                .ok_or("Missing modifier shader")?;
            let mut registers = [[0.; 4]; STRIDE];
            registers[0] = center.extend(radius).to_array();
            registers[1] = axis.extend(n("falloff", 0.5)).to_array();
            registers[2] = [n("amount", 1.), n("frequency", 1.), n("speed", 1.), n("react", 0.)];
            // Match particle forces. Only local layers with an enabled profile need a snapshot.
            let profile = spec
                .bindings
                .get("curve")
                .filter(|_| radius >= 0.)
                .and_then(|path| parameter(engine, row.id(), path))
                .filter(|id| binding_enabled(engine, *id))
                .and_then(|id| {
                    golden_core::node::curve::curve_from_snapshot(
                        tree.get_or_init(|| engine.process_tree_snapshot()),
                        id,
                    )
                })
                .filter(|curve| !curve.keys().is_empty());
            if let Some(curve) = profile {
                let samples = registers[3..].as_flattened_mut();
                let last = (samples.len() - 1) as f64;
                for (i, sample) in samples.iter_mut().enumerate() {
                    let t = i as f64 / last;
                    *sample = curve
                        .sample(t)
                        .filter(|v| v.is_finite())
                        .unwrap_or(t * t * (3. - 2. * t))
                        .clamp(0., 1.) as f32;
                }
            } else {
                registers[3][0] = -1.;
            }
            result.push(Layer {
                id: row.node_data().meta.uuid,
                order: match get("order") {
                    Some(ParamValue::Int(i)) => i as i64,
                    _ => 0,
                },
                source: Shader {
                    helpers: spec.helpers.clone(),
                    body,
                },
                registers,
            });
        }
    }
    result.sort_by_key(|layer| layer.order);
    Ok(result)
}
