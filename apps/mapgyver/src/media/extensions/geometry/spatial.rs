//! Bind editor roles to the same typed fields that feed the geometry program.
use super::{
    AuthoredDefinition, AuthoredField, Binding, ContractResult, DiagnosticPhase, Field, Path, Schema, declared_field,
    field, invalid,
};
use golden_core::parameter::ParamValue;
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Spatial {
    objects: Vec<Object>,
    camera: Option<Camera>,
    pub(super) items: Option<super::items::Catalog>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Object {
    path: Path,
    position: Path,
    rotation: Option<Path>,
    scale: Option<Path>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Camera {
    path: Path,
    eye: Path,
    target: Path,
    fov: Option<Path>,
    roll: Option<Path>,
}

pub(super) fn schema(path: impl Fn() -> Schema) -> Schema {
    let optional = |name| Field {
        required: false,
        ..field(name, path())
    };
    let object = Schema::Record {
        fields: vec![
            field("path", path()),
            field("position", path()),
            optional("rotation"),
            optional("scale"),
        ],
    };
    let camera = Schema::Record {
        fields: vec![
            field("path", path()),
            field("eye", path()),
            field("target", path()),
            optional("fov"),
            optional("roll"),
        ],
    };
    Schema::Record {
        fields: vec![
            Field {
                required: false,
                ..field("items", super::items::schema())
            },
            field(
                "objects",
                Schema::List {
                    min_items: 0,
                    max_items: 32,
                    item: Box::new(object),
                },
            ),
            Field {
                required: false,
                ..field("camera", camera)
            },
        ],
    }
}

impl Spatial {
    pub(super) fn has_transform(&self, path: &Path) -> bool {
        self.objects.iter().any(|role| &role.path == path)
    }

    pub(super) fn frame_targets(
        &self,
        engine: &super::AppEngine,
        root: super::NodeId,
        layout: &Binding,
    ) -> Result<Vec<serde_json::Value>, String> {
        use super::{Node, live_field};
        let path = layout.collection.as_ref().ok_or("Missing frame collection")?;
        let parent = live_field(engine, root, path).ok_or("Missing frame objects")?;
        let roles = self
            .objects
            .iter()
            .find(|o| o.path == *path)
            .ok_or("Missing frame transforms")?;
        let key = self.items.as_ref().and_then(|i| i.key.as_ref());
        let mut targets = Vec::new();
        for row in engine
            .authored_collection_rows(parent)
            .filter(|r| r.node_data().effective_enabled)
        {
            let field = |path: &[super::LocalId]| engine.nodes.get(live_field(engine, row.id(), path)?);
            let name = key
                .and_then(|k| field(std::slice::from_ref(k))?.engine_param_snapshot())
                .and_then(|p| match p.value {
                    ParamValue::Str(s) if !s.trim().is_empty() => Some(s),
                    _ => None,
                })
                .unwrap_or_else(|| row.node_data().meta.label.to_string());
            let uuid = |path: &Path| field(path).map(|p| p.node_data().meta.uuid);
            targets.push(serde_json::json!({
                "id": row.node_data().meta.uuid,
                "name": name,
                "position": uuid(&roles.position).ok_or("Missing position")?,
                "scale": roles.scale.as_ref().and_then(uuid)
            }));
        }
        Ok(targets)
    }

    /// Only actual gizmo bindings are writable from the viewport.
    pub(super) fn handles(
        &self,
        engine: &super::AppEngine,
        root: super::NodeId,
        layout: &Binding,
    ) -> std::collections::HashSet<super::NodeId> {
        use super::{Node, live_field};
        let mut ids = std::collections::HashSet::new();
        for object in &self.objects {
            let Some(owner) = live_field(engine, root, &object.path) else {
                continue;
            };
            let mut add = |id| {
                for path in [Some(&object.position), object.rotation.as_ref(), object.scale.as_ref()]
                    .into_iter()
                    .flatten()
                {
                    ids.extend(live_field(engine, id, path));
                }
            };
            if layout.collection.as_ref() == Some(&object.path) {
                for row in engine.authored_collection_rows(owner) {
                    add(row.id());
                }
            } else {
                add(owner);
            }
        }
        if let Some(camera) = &self.camera
            && let Some(id) = live_field(engine, root, &camera.path)
        {
            ids.extend(live_field(engine, id, &camera.eye));
            ids.extend(live_field(engine, id, &camera.target));
        }
        ids
    }

    pub(super) fn validate(&self, layout: &Binding, fields: &[AuthoredField]) -> ContractResult<()> {
        let reject = |msg| invalid(DiagnosticPhase::Prepare, msg);
        if let Some(items) = &self.items {
            let path = layout
                .collection
                .as_ref()
                .ok_or_else(|| reject("Scene items require a geometry collection"))?;
            if !self.has_transform(path) {
                return Err(reject("Scene items require spatial bindings on their collection"));
            }
            items.validate(fields, path).map_err(|why| reject(why))?;
        }
        if self.objects.is_empty() && self.camera.is_none() {
            return Err(reject("A spatial editor requires at least one object or camera"));
        }
        let mut roots = std::collections::HashSet::new();
        let mut check = |path: &Path, allow_rows: bool, vectors: &[Option<&Path>], scalars: &[Option<&Path>]| {
            if !roots.insert(path.clone()) {
                return Err(reject("Each spatial object or camera needs its own path"));
            }
            let (scope, prefix, inputs) = match declared_field(fields, path) {
                Some(AuthoredDefinition::Folder { fields: children, .. }) => {
                    (children, path.as_slice(), &layout.uniforms)
                }
                Some(AuthoredDefinition::Collection { fields: row, .. })
                    if allow_rows && layout.collection.as_ref() == Some(path) =>
                {
                    (row, &[][..], &layout.fields)
                }
                _ => {
                    return Err(reject(
                        "Spatial bindings must name a required folder or the geometry collection",
                    ));
                }
            };
            let mut used = std::collections::HashSet::new();
            for (relative, scalar) in vectors
                .iter()
                .flatten()
                .map(|p| (*p, false))
                .chain(scalars.iter().flatten().map(|p| (*p, true)))
            {
                let input = [prefix, relative.as_slice()].concat();
                if !inputs.contains(&input) || !used.insert(input) {
                    return Err(reject("Each spatial role must name a distinct bound geometry input"));
                }
                let Some(AuthoredDefinition::Parameter { default, .. }) = declared_field(scope, relative) else {
                    return Err(reject("Spatial roles require typed parameters"));
                };
                if !matches!(
                    (scalar, default),
                    (true, ParamValue::Float(_)) | (false, ParamValue::Vec3(..))
                ) {
                    return Err(reject(
                        "Spatial transforms need Vec3 parameters and lens controls need Float parameters",
                    ));
                }
            }
            Ok(())
        };
        for object in &self.objects {
            check(
                &object.path,
                true,
                &[Some(&object.position), object.rotation.as_ref(), object.scale.as_ref()],
                &[],
            )?;
        }
        if let Some(camera) = &self.camera {
            check(
                &camera.path,
                false,
                &[Some(&camera.eye), Some(&camera.target)],
                &[camera.fov.as_ref(), camera.roll.as_ref()],
            )?;
        }
        Ok(())
    }
}
