use super::super::input::declared_field_or_addition;
use super::*;
use golden_core::node::{NodeReference, NodeUuid};
use std::mem::discriminant;

/// Four projection registers followed by the raster view selector. Golden
/// Video supplies its two procedure registers outside this parameter block.
pub const VIEW_SLOTS: u32 = 5;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Geometry {
    pub views: Vec<View>,
    pub review_view: LocalId,
    pub collection: Option<Path>,
    pub spatial: Option<Spatial>,
    pub surface: Option<Surface>,
    pub camera: Option<Camera>,
    pub animation: Option<Animation>,
    #[serde(default)]
    pub duplicate_rows: Vec<DuplicateRows>,
    pub duplicate_keys: Option<DuplicateKeys>,
    pub duplicate_index: Option<DuplicateIndex>,
    pub uniforms: Vec<Path>,
    #[serde(default)]
    pub uniform_choices: Vec<UniformChoice>,
    #[serde(default)]
    optional_uniforms: Vec<OptionalUniform>,
    #[serde(default)]
    pub raster_inputs: Vec<Path>,
    pub columns: Vec<Column>,
    pub instances_per_row: u32,
    #[serde(default)]
    pub draw_empty: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UniformChoice {
    pub path: Path,
    pub keys: Vec<LocalId>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct OptionalUniform {
    path: Path,
    fallback: [f32; 4],
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DuplicateRows {
    pub collection: Path,
    pub owner: Path,
    pub key: Option<Path>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DuplicateKeys {
    pub row: Option<Path>,
    pub track: Option<Path>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DuplicateIndex {
    pub collection: Path,
    pub key: Path,
    pub parent: Option<Path>,
    pub row_link: Option<Path>,
    pub entries: Path,
    pub entry_target: Path,
    pub entry_key: Path,
    pub exclusions: Option<DuplicateExclusions>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DuplicateExclusions {
    pub collection: Path,
    pub key: Path,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct View {
    pub id: LocalId,
    pub label: String,
    pub enabled: bool,
    pub resolve_when: Option<Path>,
    pub resolve_fallback: Option<bool>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Column {
    Field {
        path: Path,
    },
    SurfaceField {
        field: SurfaceField,
        fallback: Option<Path>,
    },
    SurfaceChoice {
        field: SurfaceField,
        keys: Vec<LocalId>,
    },
    BoundsCenter,
    BoundsSize,
    WorldPosition,
    WorldRotation,
    WorldScale,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Surface {
    pub collection: Path,
    pub owner: Path,
    pub visible: Path,
    pub bounds_center: SurfaceField,
    pub bounds_size: SurfaceField,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SurfaceField {
    pub path: Path,
    pub through: Option<SurfaceLink>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SurfaceLink {
    pub link: Path,
    pub collection: Path,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Spatial {
    pub parent: Option<Path>,
    #[serde(default)]
    pub node_hierarchy: bool,
    pub pivot: Option<Path>,
    pub position: Path,
    pub rotation: Path,
    pub scale: Path,
    pub bounds_center: Path,
    pub bounds_size: Path,
    pub drawable: Path,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Camera {
    pub eye: Path,
    pub target: Path,
    pub eye_parent: Option<Path>,
    pub target_parent: Option<Path>,
    pub target_bounds: Option<Path>,
    pub fov: Option<Path>,
    pub roll: Option<Path>,
    pub focus: Option<Path>,
}

#[derive(Debug, Deserialize)]
pub struct Animation {
    pub role: Path,
    pub target: Option<Path>,
    pub property: Path,
    pub progress: Option<Path>,
    pub blend: Option<Path>,
    pub outputs: Vec<Output>,
}

#[derive(Debug, Deserialize)]
pub struct Output {
    pub role: Role,
    pub property: LocalId,
    pub path: Path,
    pub mode: Mode,
    pub from: Path,
    pub to: Path,
}

#[derive(Debug, Deserialize, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Row,
    Camera,
    Global,
}

#[derive(Debug, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Linear,
    Rotation,
    Angular,
    Step,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Layout {
    pub review_index: usize,
    pub uniform_count: u32,
    pub row_width: u32,
    pub max_rows: u32,
    pub max_instances: u32,
}

impl Layout {
    pub fn guide_input(&self) -> SchemaDocument {
        let list = |min_items, max_items, item| Schema::List {
            min_items,
            max_items,
            item: Box::new(item),
        };
        let lane = || list(4, 4, Schema::Number { min: None, max: None });
        document(Schema::Record {
            fields: vec![
                field("uniforms", list(self.uniform_count, self.uniform_count, lane())),
                field(
                    "rows",
                    list(0, self.max_rows, list(self.row_width, self.row_width, lane())),
                ),
            ],
        })
    }

    pub(super) fn check_guides(&self, input: &SchemaDocument) -> Result<(), String> {
        input.check(Default::default()).map_err(|e| e.to_string())?;
        let Schema::Record { fields } = &input.root else {
            return Err("frame-guides.input must be a record".into());
        };
        let Schema::Record { fields: expected } = self.guide_input().root else {
            unreachable!()
        };
        for field in expected {
            let Some(actual) = fields.iter().find(|f| f.name == field.name && f.required) else {
                return Err(format!("Missing frame-guides.input.{}", field.name));
            };
            if actual.schema != field.schema {
                return Err(format!(
                    "frame-guides.input.{} expected {:?}, got {:?}",
                    field.name, field.schema, actual.schema
                ));
            }
        }
        if fields.len() != 2 {
            return Err("Unexpected frame-guides.input field".into());
        }
        Ok(())
    }
}

fn numeric(fields: &[AuthoredField], path: &Path) -> bool {
    parameter(fields, path)
        .ok()
        .and_then(Lanes::from_value)
        .is_some_and(|v| v.values.iter().all(|n| (*n as f32).is_finite()))
}

fn check_copy_key(fields: &[AuthoredField], path: &Path, at: &str) -> Result<(), String> {
    if matches!(parameter(fields, path), Ok(ParamValue::Str(_))) {
        Ok(())
    } else {
        Err(format!("{at} needs a String parameter"))
    }
}

fn check_copy_reference(fields: &[AuthoredField], path: &Path, at: &str) -> Result<(), String> {
    if matches!(
        parameter(fields, path),
        Ok(ParamValue::Reference(link)) if link.is_empty() && link.projection.is_none()
            && link.relative_path_from_root.is_empty()
    ) {
        Ok(())
    } else {
        Err(format!("{at} needs an empty direct Reference"))
    }
}

impl SurfaceField {
    fn definition<'a>(
        &self,
        settings: &'a [AuthoredField],
        surface: &'a [AuthoredField],
    ) -> Result<(&'a ParamValue, &'a golden_core::parameter::ParameterConstraints), String> {
        let fields = if let Some(link) = &self.through {
            check_copy_reference(surface, &link.link, "Surface field link")?;
            collection(settings, &link.collection)?.0
        } else {
            surface
        };
        match declared_field(fields, &self.path) {
            Some(AuthoredDefinition::Parameter { default, constraints }) => Ok((default, constraints)),
            _ => Err("Expected a required surface parameter".into()),
        }
    }
}

impl Surface {
    fn validate<'a>(&self, geometry: &Geometry, settings: &'a [AuthoredField]) -> Result<&'a [AuthoredField], String> {
        if geometry.spatial.is_none() || geometry.collection.as_ref() == Some(&self.collection) {
            return Err("Expected a spatial binding and a distinct surface collection".into());
        }
        let (surface, _) = collection(settings, &self.collection)?;
        check_copy_reference(surface, &self.owner, "Surface owner")?;
        if !matches!(parameter(surface, &self.visible), Ok(ParamValue::Bool(_))) {
            return Err("Surface visible needs a Boolean parameter".into());
        }
        for (binding, size) in [(&self.bounds_center, false), (&self.bounds_size, true)] {
            if !matches!(binding.definition(settings, surface)?.0, ParamValue::Vec3(x, y, z)
                if [*x, *y, *z].into_iter().all(|n| (n as f32).is_finite() && (!size || n >= 0.)))
            {
                return Err("Surface bounds need finite Vec3 values and nonnegative dimensions".into());
            }
        }
        Ok(surface)
    }
}

impl DuplicateIndex {
    fn validate(&self, geometry: &Geometry, settings: &[AuthoredField], rows: &[AuthoredField]) -> Result<(), String> {
        let at = "geometry.duplicateIndex";
        if geometry
            .duplicate_keys
            .as_ref()
            .and_then(|keys| keys.row.as_ref())
            .is_none()
            || geometry.collection.as_ref() == Some(&self.collection)
            || geometry
                .duplicate_rows
                .iter()
                .any(|rule| rule.collection == self.collection)
        {
            return Err(format!("{at} needs a distinct index collection and declared row keys"));
        }
        let (index, _) = collection(settings, &self.collection).map_err(|error| format!("{at}: {error}"))?;
        check_copy_key(index, &self.key, "geometry.duplicateIndex.key")?;
        if let Some(path) = &self.parent {
            check_copy_reference(index, path, "geometry.duplicateIndex.parent")?;
        }
        if let Some(path) = &self.row_link {
            if geometry.spatial.as_ref().and_then(|s| s.parent.as_ref()) == Some(path) {
                return Err(format!("{at}.rowLink must be distinct from the spatial parent"));
            }
            check_copy_reference(rows, path, "geometry.duplicateIndex.rowLink")?;
        }
        let (entries, _) = collection(index, &self.entries).map_err(|error| format!("{at}.entries: {error}"))?;
        check_copy_reference(entries, &self.entry_target, "geometry.duplicateIndex.entryTarget")?;
        check_copy_key(entries, &self.entry_key, "geometry.duplicateIndex.entryKey")?;
        if let Some(exclusions) = &self.exclusions {
            if exclusions.collection == self.entries {
                return Err(format!("{at}.exclusions needs a distinct collection"));
            }
            let (rows, _) =
                collection(index, &exclusions.collection).map_err(|error| format!("{at}.exclusions: {error}"))?;
            check_copy_key(rows, &exclusions.key, "geometry.duplicateIndex.exclusions.key")?;
        }
        Ok(())
    }
}

impl Geometry {
    pub fn optional_uniforms(&self) -> impl Iterator<Item = (&Path, [f32; 4])> {
        self.optional_uniforms
            .iter()
            .map(|binding| (&binding.path, binding.fallback))
    }

    pub(in crate::media::extensions) fn validate(
        &self,
        settings: &[AuthoredField],
        tracks: Option<&[AuthoredField]>,
        program: &TriangleProgram,
    ) -> Result<Layout, String> {
        let mut ids = BTreeSet::new();
        let mut labels = BTreeSet::new();
        for (i, v) in self.views.iter().enumerate() {
            if v.label.trim().is_empty() || !ids.insert(&v.id) || !labels.insert(v.label.trim()) {
                return Err(format!("geometry.views[{i}] needs a unique ID and label"));
            }
            if let Some(path) = &v.resolve_when {
                let expected_fallback = match declared_field_or_addition(settings, path) {
                    Some(AuthoredField {
                        required,
                        definition:
                            AuthoredDefinition::Parameter {
                                default: ParamValue::Bool(default),
                                ..
                            },
                        ..
                    }) if program.resolve.unwrap_or_default() => (!required).then_some(*default),
                    _ => {
                        return Err(format!(
                            "geometry.views[{i}].resolveWhen needs a resolving program and required or compatible Boolean"
                        ));
                    }
                };
                if v.resolve_fallback != expected_fallback {
                    return Err(format!(
                        "geometry.views[{i}].resolveFallback must match the default of a compatible Boolean"
                    ));
                }
            } else if v.resolve_fallback.is_some() {
                return Err(format!("geometry.views[{i}].resolveFallback requires resolveWhen"));
            }
        }
        let review_index = self
            .views
            .iter()
            .position(|v| v.id == self.review_view)
            .ok_or("Unknown geometry.reviewView")?;
        let uniform_count = (self.uniforms.len() + self.uniform_choices.len() + self.optional_uniforms.len()) as u32;
        if program.parameters != VIEW_SLOTS + uniform_count {
            return Err(format!(
                "geometry supplies {uniform_count} uniforms plus {VIEW_SLOTS} reserved, renderer declares {}",
                program.parameters
            ));
        }
        let mut uniforms = BTreeSet::new();
        for (i, path) in self.uniforms.iter().enumerate() {
            if !uniforms.insert(path) || !numeric(settings, path) {
                return Err(format!("geometry.uniforms[{i}] expected a distinct numeric path"));
            }
        }
        for (i, choice) in self.uniform_choices.iter().enumerate() {
            let Some(AuthoredDefinition::Parameter {
                default: ParamValue::Enum(_),
                constraints,
            }) = declared_field(settings, &choice.path)
            else {
                return Err(format!("geometry.uniformChoices[{i}] expected an Enum path"));
            };
            if !uniforms.insert(&choice.path) || !valid_choice_keys(&choice.keys, &constraints.enum_options) {
                return Err(format!(
                    "geometry.uniformChoices[{i}] expected a distinct path and declared keys"
                ));
            }
        }
        for (i, (path, fallback)) in self.optional_uniforms().enumerate() {
            let Some(AuthoredField {
                required: false,
                definition: AuthoredDefinition::Parameter { default, .. },
                ..
            }) = declared_field_or_addition(settings, path)
            else {
                return Err(format!(
                    "geometry.optionalUniforms[{i}] expected a compatible numeric path"
                ));
            };
            if !uniforms.insert(path) || super::super::geometry::vector(default) != Some(fallback) {
                return Err(format!(
                    "geometry.optionalUniforms[{i}] expected a distinct path with its encoded authored default"
                ));
            }
        }
        if self.raster_inputs.len() != program.raster_inputs.unwrap_or_default() as usize {
            return Err("geometry.rasterInputs must match the renderer's raster input count".into());
        }
        for (i, path) in self.raster_inputs.iter().enumerate() {
            if !matches!(
                declared_field_or_addition(settings, path),
                Some(AuthoredField {
                    definition: AuthoredDefinition::Parameter {
                        default: ParamValue::Reference(_),
                        ..
                    },
                    ..
                })
            ) {
                return Err(format!("geometry.rasterInputs[{i}] expected a Reference path"));
            }
        }
        let (rows, max_rows) = if let Some(path) = &self.collection {
            collection(settings, path).map_err(|e| format!("geometry.collection {e}"))?
        } else {
            (&[][..], 0)
        };
        if program.inputs != u32::from(self.collection.is_some())
            || self.collection.is_none() != self.columns.is_empty()
            || (self.collection.is_none() && (self.draw_empty || self.spatial.is_some()))
        {
            return Err("geometry.collection, columns and triangle texture inputs disagree".into());
        }
        let max_instances = max_rows
            .max(1)
            .checked_mul(self.instances_per_row)
            .filter(|&count| count <= program.capacity)
            .ok_or("geometry.instancesPerRow exceeds renderer capacity")?;
        let mut row_paths = BTreeSet::new();
        let mut world = BTreeSet::new();
        let mut bounds = BTreeSet::new();
        let surface = self
            .surface
            .as_ref()
            .map(|s| s.validate(self, settings).map_err(|e| format!("geometry.surface: {e}")))
            .transpose()?;
        for (i, output) in self.columns.iter().enumerate() {
            let surface_field = |field: &SurfaceField| {
                let surface = surface.ok_or("Expected geometry.surface")?;
                field.definition(settings, surface)
            };
            let valid = match output {
                Column::Field { path } => numeric(rows, path) && row_paths.insert(path),
                Column::SurfaceField { field, fallback } => surface_field(field).is_ok_and(|(value, _)| {
                    Lanes::from_value(value).is_some_and(|v| v.values.iter().all(|n| (*n as f32).is_finite()))
                        && fallback.as_ref().is_none_or(|path| {
                            parameter(rows, path).is_ok_and(|base| discriminant(base) == discriminant(value))
                                && numeric(rows, path)
                        })
                }),
                Column::SurfaceChoice { field, keys } => surface_field(field).is_ok_and(|(value, constraints)| {
                    matches!(value, ParamValue::Enum(_)) && valid_choice_keys(keys, &constraints.enum_options)
                }),
                Column::BoundsCenter => self.spatial.is_some() && bounds.insert("center"),
                Column::BoundsSize => self.spatial.is_some() && bounds.insert("size"),
                Column::WorldPosition => world.insert("position"),
                Column::WorldRotation => world.insert("rotation"),
                Column::WorldScale => world.insert("scale"),
            };
            if !valid {
                return Err(format!("geometry.columns[{i}] invalid or duplicate output"));
            }
        }
        let world_columns = if self.spatial.is_some() { 3 } else { 0 };
        if world.len() != world_columns {
            return Err(
                "geometry.columns requires exactly one world position, rotation and scale for spatial rows only".into(),
            );
        }
        if let Some(s) = &self.spatial {
            let nested_rows = self.collection.as_ref().is_some_and(|path| {
                matches!(
                    declared_field(settings, path),
                    Some(AuthoredDefinition::Collection { row_depth: Some(_), .. })
                )
            });
            if s.node_hierarchy != nested_rows || (s.node_hierarchy && s.parent.is_some()) {
                return Err(
                    "geometry.spatial.nodeHierarchy requires nested rows and excludes a parent Reference".into(),
                );
            }
            s.validate(rows)?;
        }
        if let Some(keys) = &self.duplicate_keys {
            if self.spatial.is_none() || (keys.row.is_none() && keys.track.is_none()) {
                return Err("geometry.duplicateKeys needs a spatial binding and at least one key".into());
            }
            if let Some(path) = &keys.row {
                check_copy_key(rows, path, "geometry.duplicateKeys.row")?;
            }
            if let Some(path) = &keys.track {
                if self.animation.as_ref().and_then(|a| a.target.as_ref()).is_none() {
                    return Err("geometry.duplicateKeys.track needs an animation target".into());
                }
                check_copy_key(tracks.unwrap_or_default(), path, "geometry.duplicateKeys.track")?;
            }
        }
        let mut duplicate_collections = BTreeSet::new();
        for (i, rule) in self.duplicate_rows.iter().enumerate() {
            let at = format!("geometry.duplicateRows[{i}]");
            if self.spatial.is_none()
                || self.collection.as_ref() == Some(&rule.collection)
                || !duplicate_collections.insert(&rule.collection)
            {
                return Err(format!("{at} needs a distinct collection and a spatial binding"));
            }
            let (members, _) = collection(settings, &rule.collection).map_err(|e| format!("{at}: {e}"))?;
            check_copy_reference(members, &rule.owner, &format!("{at}.owner"))?;
            if let Some(path) = &rule.key {
                check_copy_key(members, path, &format!("{at}.key"))?;
            }
        }
        if let Some(index) = &self.duplicate_index {
            index.validate(self, settings, rows)?;
        }
        if let Some(camera) = &self.camera {
            let mut used = BTreeSet::new();
            for (name, path) in [
                ("eyeParent", &camera.eye_parent),
                ("targetParent", &camera.target_parent),
            ] {
                if let Some(path) = path
                    && (self.spatial.is_none()
                        || !used.insert(path)
                        || !matches!(parameter(settings,path),Ok(ParamValue::Reference(r)) if r.is_empty() && r.projection.is_none() && r.relative_path_from_root.is_empty()))
                {
                    return Err(format!(
                        "geometry.camera.{name} needs a direct Reference to a spatial row"
                    ));
                }
            }
            if let Some(path) = &camera.target_bounds
                && (camera.target_parent.is_none() || !matches!(parameter(settings, path), Ok(ParamValue::Bool(_))))
            {
                return Err("geometry.camera.targetBounds needs a Boolean and targetParent".into());
            }
            for (name, path, vector) in [
                ("eye", Some(&camera.eye), true),
                ("target", Some(&camera.target), true),
                ("fov", camera.fov.as_ref(), false),
                ("roll", camera.roll.as_ref(), false),
            ] {
                let Some(path) = path else { continue };
                if !used.insert(path)
                    || !uniforms.contains(path)
                    || !matches!(
                        (vector, parameter(settings, path)),
                        (true, Ok(ParamValue::Vec3(..))) | (false, Ok(ParamValue::Float(_)))
                    )
                {
                    return Err(format!("geometry.camera.{name} needs a distinct typed uniform"));
                }
            }
            if let Some(path) = &camera.focus
                && (!used.insert(path)
                    || !uniforms.contains(path)
                    || !matches!(
                        declared_field_or_addition(settings, path),
                        Some(AuthoredField {
                            definition: AuthoredDefinition::Parameter { default: ParamValue::Float(value), .. },
                            ..
                        }) if *value > 0. && value.is_finite()
                    ))
            {
                return Err("geometry.camera.focus needs a distinct positive Float uniform".into());
            }
        }
        if let Some(a) = &self.animation {
            a.validate(
                self,
                tracks.ok_or("geometry.animation requires a timeline")?,
                settings,
                rows,
            )?;
        }
        Ok(Layout {
            review_index,
            uniform_count,
            row_width: self.columns.len() as u32,
            max_rows,
            max_instances,
        })
    }
}

fn valid_choice_keys(keys: &[LocalId], options: &golden_core::parameter::ParameterEnumOptions) -> bool {
    !keys.is_empty()
        && keys.iter().collect::<BTreeSet<_>>().len() == keys.len()
        && keys.iter().all(|key| options.contains_variant(key.as_str()))
}

impl Spatial {
    fn validate(&self, fields: &[AuthoredField]) -> Result<(), String> {
        let mut used = BTreeSet::new();
        for (name, path) in [
            ("position", Some(&self.position)),
            ("rotation", Some(&self.rotation)),
            ("scale", Some(&self.scale)),
            ("parent", self.parent.as_ref()),
            ("pivot", self.pivot.as_ref()),
            ("drawable", Some(&self.drawable)),
            ("boundsCenter", Some(&self.bounds_center)),
            ("boundsSize", Some(&self.bounds_size)),
        ] {
            let Some(path) = path else { continue };
            let valid = match (name, parameter(fields, path)) {
                ("parent", Ok(ParamValue::Reference(r))) => {
                    r.is_empty() && r.projection.is_none() && r.relative_path_from_root.is_empty()
                }
                ("drawable", Ok(ParamValue::Bool(_))) => true,
                ("scale", Ok(ParamValue::Float(s))) => *s > 0. && numeric(fields, path),
                ("boundsSize", Ok(ParamValue::Vec3(x, y, z))) => {
                    [*x, *y, *z].into_iter().all(|v| v >= 0.) && numeric(fields, path)
                }
                ("position" | "rotation" | "pivot" | "boundsCenter", Ok(ParamValue::Vec3(..))) => numeric(fields, path),
                _ => false,
            };
            if !valid || !used.insert(path) {
                return Err(format!("geometry.spatial.{name} invalid or shared role"));
            }
        }
        Ok(())
    }
}

impl Animation {
    fn validate(
        &self,
        geometry: &Geometry,
        track: &[AuthoredField],
        settings: &[AuthoredField],
        rows: &[AuthoredField],
    ) -> Result<(), String> {
        if self.role == self.property
            || !matches!(parameter(track,&self.role),Ok(ParamValue::Enum(s)) if matches!(s.as_str(),"row"|"camera"|"global"))
            || !matches!(
                parameter(track, &self.property),
                Ok(ParamValue::Enum(_) | ParamValue::Str(_))
            )
        {
            return Err("animation.role and property require distinct typed selectors".into());
        }
        if let Some(path) = &self.target
            && !matches!(parameter(track,path),Ok(ParamValue::Reference(r)) if r.is_empty() && r.projection.is_none() && r.relative_path_from_root.is_empty())
        {
            return Err("animation.target must be an empty Reference".into());
        }
        if let Some(path) = &self.progress
            && !matches!(declared_field(track, path), Some(AuthoredDefinition::Curve { .. }))
        {
            return Err("animation.progress must name a curve".into());
        }
        if let Some(path) = &self.blend
            && (path == &self.role
                || path == &self.property
                || !matches!(parameter(track,path),Ok(ParamValue::Enum(mode)) if mode=="override"||mode=="add"))
        {
            return Err("animation.blend must name a blend mode".into());
        }
        let mut selectors = BTreeSet::new();
        let mut destinations = BTreeSet::new();
        for (i, o) in self.outputs.iter().enumerate() {
            let row = o.role == Role::Row;
            let source = if row { rows } else { settings };
            let spatial = geometry.spatial.as_ref();
            let path = &o.path;
            let optional = !row && geometry.optional_uniforms().any(|(uniform, _)| path == uniform);
            let bound = if row {
                self.target.is_some()
                    && (geometry
                        .columns
                        .iter()
                        .any(|c| matches!(c,Column::Field{path:p} if p==path))
                        || spatial.is_some_and(|s| {
                            [
                                &s.position,
                                &s.rotation,
                                &s.scale,
                                &s.drawable,
                                &s.bounds_size,
                                &s.bounds_center,
                            ]
                            .contains(&path)
                                || s.pivot.as_ref() == Some(path)
                        }))
            } else {
                let camera = geometry.camera.as_ref().is_some_and(|c| {
                    path == &c.eye
                        || path == &c.target
                        || c.fov.as_ref() == Some(path)
                        || c.roll.as_ref() == Some(path)
                        || c.focus.as_ref() == Some(path)
                });
                camera == (o.role == Role::Camera) && (geometry.uniforms.contains(path) || optional)
            };
            let at = format!("animation.outputs[{i}]");
            if !bound || !selectors.insert((o.role, &o.property)) || !destinations.insert((row, path)) {
                return Err(format!("{at} invalid target, property or duplicate binding"));
            }
            let default = if optional {
                let Some(AuthoredField {
                    definition: AuthoredDefinition::Parameter { default, .. },
                    ..
                }) = declared_field_or_addition(source, path)
                else {
                    return Err(format!("{at} needs a compatible numeric setting"));
                };
                default
            } else {
                parameter(source, path)?
            };
            if o.from == o.to
                || [&o.from, &o.to]
                    .iter()
                    .any(|p| !parameter(track, p).is_ok_and(|v| discriminant(v) == discriminant(default)))
            {
                return Err(format!("{at} endpoints must match the property type"));
            }
            let rotation = row && spatial.is_some_and(|s| &s.rotation == path);
            let valid = match o.mode {
                Mode::Step => true,
                Mode::Linear => {
                    !rotation
                        && matches!(
                            default,
                            ParamValue::Float(_) | ParamValue::Vec2(..) | ParamValue::Vec3(..) | ParamValue::Color(..)
                        )
                }
                Mode::Rotation => matches!(default, ParamValue::Vec3(..)),
                Mode::Angular => matches!(default, ParamValue::Float(_) | ParamValue::Vec3(..)),
            };
            if !valid {
                return Err(format!("{at}.mode incompatible with property"));
            }
        }
        Ok(())
    }
}

/// Membership comes exclusively from the bound collection on a single media
/// instance. Include disabled rows. Display labels and runtime hints never bind.
pub struct TransformRows(BTreeSet<NodeUuid>);

impl TransformRows {
    pub fn new(rows: impl IntoIterator<Item = NodeUuid>) -> Result<Self, String> {
        let mut ids = BTreeSet::new();
        for id in rows {
            if id.is_nil() || !ids.insert(id) {
                return Err("Missing or repeated transform identity".into());
            }
        }
        Ok(Self(ids))
    }

    pub fn parent(&self, child: NodeUuid, parent: &NodeReference) -> Result<Option<NodeUuid>, String> {
        if !self.0.contains(&child) || parent.uuid == child {
            return Err("Invalid transform child or self-parent".into());
        }
        self.resolve(parent)
    }

    pub(in crate::media::extensions) fn resolve(&self, target: &NodeReference) -> Result<Option<NodeUuid>, String> {
        // Golden records a recovery path even on a direct reference. It is
        // never a selector here. Only a scoped, persistent UUID can bind.
        if target.projection.is_some() || (target.uuid.is_nil() && !target.relative_path_from_root.is_empty()) {
            return Err("Expected a direct row reference".into());
        }
        if target.uuid.is_nil() {
            return Ok(None);
        }
        if !self.0.contains(&target.uuid) {
            return Err("Target outside the bound media collection".into());
        }
        Ok(Some(target.uuid))
    }

    pub fn track<'a>(
        &self,
        animation: &'a Animation,
        role: Role,
        target: &NodeReference,
        property: &LocalId,
    ) -> Result<(Option<NodeUuid>, &'a Output), String> {
        let row = self.resolve(target)?;
        if row.is_some() != (role == Role::Row) {
            return Err("Track reference does not match target role".into());
        }
        let output = animation
            .outputs
            .iter()
            .find(|o| o.role == role && &o.property == property)
            .ok_or("Unknown animation property")?;
        Ok((row, output))
    }
}
