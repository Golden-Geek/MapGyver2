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
    pub(super) fn validate(&self, layout: &Binding, fields: &[AuthoredField]) -> ContractResult<()> {
        let reject = |msg| invalid(DiagnosticPhase::Prepare, msg);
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
