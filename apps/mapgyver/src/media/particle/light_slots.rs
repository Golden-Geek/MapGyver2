use super::{FOLDER, LIGHT, MAX_ACTIVE_LIGHTS, force_slots::Activity, groups};
use golden_core::{node::NodeId, parameter::ParamValue, process_ctx::ProcessTreeSnapshot};

#[derive(Default)]
pub(super) struct Selection {
    #[cfg(particle_gpu)]
    pub authored: bool,
    #[cfg(particle_gpu)]
    pub ids: Vec<(NodeId, usize)>,
    pub overflow: bool,
    pub shadow_overflow: bool,
}

// Keep the full atlas within 8192 per axis and 384 MiB of RGBA16F plus D32.
// Prefer a compact aspect ratio, then the least padding, then a wider layout.
pub(super) fn atlas_grid(faces: u32, side: u32) -> Option<(u32, u32)> {
    if faces == 0 || !matches!(side, 512 | 1024 | 2048) {
        return None;
    }
    let axis = 8192 / side;
    (1..=axis.min(faces))
        .map(|cols| (cols, faces.div_ceil(cols)))
        .filter(|&(cols, rows)| rows <= axis && cols >= rows && cols * rows * side * side <= 32 * 1024 * 1024)
        .min_by_key(|&(cols, rows)| (cols, cols * rows))
}

pub(super) fn resolution(value: &str) -> u32 {
    match value {
        "512" => 512,
        "2048" => 2048,
        _ => 1024,
    }
}

struct Shadows {
    enabled: bool,
    available: usize,
    side: u32,
    faces: u32,
}

impl Shadows {
    fn read(tree: &ProcessTreeSnapshot, scene: NodeId, mut watch: impl FnMut(NodeId)) -> Self {
        let mut read = |folder, key| {
            let settings = tree.find_child_by_decl_id(scene, "particles")?;
            let folder = tree.find_child_by_decl_id(settings, folder)?;
            let id = tree.find_child_by_decl_id(folder, key)?;
            watch(id);
            tree.node(id)?.param_value.as_ref()
        };
        let solid = matches!(read("appearance","appearance/render_mode"),Some(ParamValue::Enum(mode)) if mode.as_str()=="Solid Mesh");
        let cast = matches!(
            read("solid_mesh", "solid_mesh/cast_shadows"),
            Some(ParamValue::Bool(true))
        );
        let available = match read("solid_mesh", "solid_mesh/shadow_limit") {
            Some(ParamValue::Int(n)) => (*n).clamp(1, 4) as usize,
            _ => 2,
        };
        let side = match read("solid_mesh", "solid_mesh/shadow_resolution") {
            Some(ParamValue::Enum(value)) => resolution(value.as_str()),
            _ => 1024,
        };
        let volume_only = matches!(
            read("volumetric_light", "volumetric_light/volume_only"),
            Some(ParamValue::Bool(true))
        ) && tree
            .find_child_by_decl_id(scene, "particles")
            .and_then(|settings| tree.find_child_by_decl_id(settings, "volumetric_light"))
            .is_some_and(|id| {
                watch(id);
                tree.node(id).is_some_and(|node| node.enabled)
            });
        Self {
            enabled: solid && cast && !volume_only,
            available,
            side,
            faces: 0,
        }
    }

    fn take(&mut self, count: usize, omni: bool) -> usize {
        let faces = if omni { 6 } else { 1 };
        let mut taken = 0;
        while taken < count && self.available > 0 && atlas_grid(self.faces + faces, self.side).is_some() {
            self.available -= 1;
            self.faces += faces;
            taken += 1;
        }
        taken
    }
}

pub(super) fn select(
    tree: &ProcessTreeSnapshot,
    scene: NodeId,
    mut watch: impl FnMut(NodeId),
    mut report: impl FnMut(NodeId, Activity),
) -> Selection {
    let mut selection = Selection::default();
    let mut free = MAX_ACTIVE_LIGHTS;
    let mut shadows = Shadows::read(tree, scene, &mut watch);
    let mut pending = tree.child_ids_slice(scene).iter().rev().copied().collect::<Vec<_>>();
    while let Some(id) = pending.pop() {
        let Some(node) = tree.node(id) else { continue };
        let (light, count) = match node.node_type.as_str() {
            FOLDER => {
                pending.extend(tree.child_ids_slice(id).iter().rev().copied());
                continue;
            }
            LIGHT => (id, 1),
            groups::LIGHT_GROUP => {
                let Some(light) = tree.find_child_by_decl_id(id, "template") else {
                    continue;
                };
                let count = tree
                    .find_child_by_decl_id(id, "pattern")
                    .and_then(|pattern| tree.find_child_by_decl_id(pattern, "count"))
                    .and_then(|parameter| {
                        watch(parameter);
                        match tree.node(parameter)?.param_value {
                            Some(ParamValue::Int(count)) if (2..=groups::MAX_COUNT).contains(&count) => {
                                Some(count as usize)
                            }
                            _ => None,
                        }
                    })
                    .unwrap_or(0);
                (light, count)
            }
            _ => continue,
        };
        #[cfg(particle_gpu)]
        {
            selection.authored = true;
        }
        let mut read = |key| {
            let id = tree.find_child_by_decl_id(light, key)?;
            watch(id);
            tree.node(id)?.param_value.as_ref()
        };
        let intensity = matches!(read("intensity"), Some(ParamValue::Float(value)) if *value > 0.0);
        let cast = matches!(read("cast_shadows"), Some(ParamValue::Bool(true)));
        let omni = matches!(read("shape"),Some(ParamValue::Enum(shape)) if shape.as_str()=="Omni");
        let color =
            matches!(read("color"), Some(ParamValue::Color(r,g,b,a)) if *a > 0.0 && (*r > 0.0 || *g > 0.0 || *b > 0.0));
        let live = node.enabled && tree.node(light).is_some_and(|node| node.enabled) && intensity && color;
        let activity = if !live || count == 0 {
            Activity::Inactive
        } else if count > free {
            selection.overflow = true;
            Activity::Bypassed
        } else {
            free -= count;
            let shadow_count = if cast && shadows.enabled {
                let admitted = shadows.take(count, omni);
                selection.shadow_overflow |= admitted < count;
                admitted
            } else {
                0
            };
            #[cfg(not(particle_gpu))]
            let _ = shadow_count;
            #[cfg(particle_gpu)]
            selection.ids.push((id, shadow_count));
            Activity::Active
        };
        report(id, activity);
        if light != id {
            report(
                light,
                if activity == Activity::Active {
                    activity
                } else {
                    Activity::Inactive
                },
            );
        }
    }
    selection
}

#[cfg(test)]
#[path = "tests/shadows.rs"]
mod tests;
