//! Validate the new media contract independently of rendering and project mutation.
#![cfg(particle_gpu)]
use golden_core::{
    extensions::{AuthoredType, Schema, ServiceDescriptor, structural::Change},
    node::{NodeReference, NodeUuid},
    parameter::ParamValue,
};
use golden_video::extension::TriangleProgram;
use mapgyver::media::source_contract::{Alias, Layout, Package, Prepared, Role, TransformRows, schema};
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[path = "media_source/pose.rs"]
mod pose;

include!("fixtures/media-source/types.rs");

struct Fixture {
    source: Value,
    types: Vec<Value>,
    service: ServiceDescriptor,
    program: Option<TriangleProgram>,
}

fn rig() -> Fixture {
    let types = rig_types();
    let layout = Layout {
        review_index: 1,
        uniform_count: 4,
        row_width: 4,
        max_rows: 64,
        max_instances: 128,
    };
    let methods = ["prepare", "finish", "compose-generation", "frame-guides", "preflight"].map(|id| {
        let empty = json!({"root":{"kind":"record","fields":[]}});
        let input = if id == "frame-guides" {
            json!(layout.guide_input())
        } else {
            empty.clone()
        };
        let output = if id == "compose-generation" {
            json!(schema::result())
        } else {
            empty
        };
        json!({"id":id,"handler":id,"scope":"plan","input":input,"output":output,
        "budget":{"maxInputBytes":196608,"maxOutputBytes":196608,"timeoutMs":400}})
    });
    let service = serde_json::from_value(json!({"owner":"lab.rig","key":"lab.rig.plan@1","minor":0,
        "effect":"readOnly","cancellation":"cancel","methods":methods}))
    .unwrap();
    let program = serde_json::from_value(json!({"shader":"draw.wgsl","capacity":128,"stride":32,"vertices":3,
        "inputs":1,"parameters":9,"resolve":true}))
    .unwrap();
    Fixture {
        source: serde_json::from_str(include_str!("fixtures/media-source/rig.json")).unwrap(),
        types,
        service,
        program: Some(program),
    }
}

impl Fixture {
    fn prepare(&self) -> Result<Prepared, String> {
        let types: Vec<AuthoredType> = self
            .types
            .iter()
            .cloned()
            .map(|t| serde_json::from_value(t).unwrap())
            .collect();
        Package {
            owner: &"lab.rig".parse().unwrap(),
            types: &types,
            services: std::slice::from_ref(&self.service),
            triangles: self.program.as_ref(),
        }
        .prepare(&self.source)
    }
}

#[test]
fn resolve_when_accepts_only_required_or_compatible_booleans() {
    let mut fixture = rig();
    fixture.prepare().unwrap();
    fixture.source["geometry"]["views"][1]["resolveFallback"] = json!(false);
    assert!(
        fixture
            .prepare()
            .unwrap_err()
            .contains("geometry.views[1].resolveFallback")
    );
    fixture.source["geometry"]["views"][1]
        .as_object_mut()
        .unwrap()
        .remove("resolveFallback");
    let lens = fixture.types[0]["fields"]
        .as_array()
        .unwrap()
        .iter()
        .position(|f| f["id"] == "lens")
        .unwrap();
    let mut compatible = param("post", ParamValue::Bool(true));
    compatible["required"] = json!(false);
    compatible["compatibleAddition"] = json!(true);
    let fields = fixture.types[0]["fields"][lens]["definition"]["fields"]
        .as_array_mut()
        .unwrap();
    let added = fields.len();
    fields.push(compatible.clone());
    fixture.source["geometry"]["views"][1]["resolveWhen"] = json!(["lens", "post"]);
    assert!(
        fixture
            .prepare()
            .unwrap_err()
            .contains("geometry.views[1].resolveFallback")
    );
    fixture.source["geometry"]["views"][1]["resolveFallback"] = json!(false);
    assert!(
        fixture
            .prepare()
            .unwrap_err()
            .contains("geometry.views[1].resolveFallback")
    );
    fixture.source["geometry"]["views"][1]["resolveFallback"] = json!(true);
    fixture.prepare().unwrap();

    let replace =
        |fixture: &mut Fixture, field| fixture.types[0]["fields"][lens]["definition"]["fields"][added] = field;
    let mut unsupported = compatible.clone();
    unsupported["compatibleAddition"] = Value::Null;
    replace(&mut fixture, unsupported);
    assert!(fixture.prepare().unwrap_err().contains("geometry.views[1].resolveWhen"));
    let mut wrong_type = compatible.clone();
    wrong_type["definition"]["default"] = json!({"Float":0.});
    replace(&mut fixture, wrong_type);
    assert!(fixture.prepare().unwrap_err().contains("geometry.views[1].resolveWhen"));
    replace(&mut fixture, compatible);
    fixture.program.as_mut().unwrap().resolve = Some(false);
    assert!(fixture.prepare().unwrap_err().contains("geometry.views[1].resolveWhen"));
}

#[test]
fn choice_uniforms_and_compatible_raster_fields_bind_to_declared_types() {
    let mut fixture = rig();
    fixture.source.as_object_mut().unwrap().remove("generation");
    let fields = fixture.types[0]["fields"].as_array_mut().unwrap();
    let choices =
        ["clear", "gradient", "texture"].map(|kind| json!({"variant_id":kind,"label":kind,"value":{"Enum":kind}}));
    let mut image = param("image", ParamValue::Reference(NodeReference::empty()));
    image["required"] = json!(false);
    image["compatibleAddition"] = json!(true);
    fields.push(folder(
        "backdrop",
        vec![
            field(
                "kind",
                json!({"kind":"parameter","default":{"Enum":"gradient"},"constraints":{"enum_options":choices}}),
            ),
            image,
        ],
    ));
    let geometry = &mut fixture.source["geometry"];
    geometry["uniformChoices"] = json!([{"path":["backdrop","kind"],"keys":["clear","gradient","texture"]}]);
    geometry["rasterInputs"] = json!([["backdrop", "image"]]);
    let program = fixture.program.as_mut().unwrap();
    program.parameters += 1;
    program.raster_inputs = Some(1);
    assert_eq!(fixture.prepare().unwrap().layout.unwrap().uniform_count, 5);
    for keys in [json!(["clear", "clear"]), json!(["absent"])] {
        fixture.source["geometry"]["uniformChoices"][0]["keys"] = keys;
        assert!(fixture.prepare().unwrap_err().contains("geometry.uniformChoices[0]"));
    }
    fixture.source["geometry"]["uniformChoices"][0]["keys"] = json!(["gradient", "texture"]);
    fixture.source["geometry"]["rasterInputs"] = json!([["backdrop", "kind"]]);
    assert!(fixture.prepare().unwrap_err().contains("geometry.rasterInputs[0]"));
}

#[test]
fn optional_uniforms_require_distinct_compatible_numeric_fields() {
    let mut fixture = rig();
    fixture.source.as_object_mut().unwrap().remove("generation");
    let fields = fixture.types[0]["fields"].as_array_mut().unwrap();
    let mut distance = param("distance", ParamValue::Float(1.));
    distance["required"] = json!(false);
    distance["compatibleAddition"] = json!(true);
    fields.push(distance);
    let binding = json!({"path":["distance"],"fallback":[1,0,0,0]});
    fixture.source["geometry"]["optionalUniforms"] = json!([binding]);
    fixture.program.as_mut().unwrap().parameters += 1;
    let prepared = fixture.prepare().unwrap();
    assert_eq!(prepared.layout.unwrap().uniform_count, 5);
    assert_eq!(
        prepared.geometry.unwrap().optional_uniforms().next().unwrap().1,
        [1., 0., 0., 0.]
    );
    for path in [json!(["lens", "angle"]), json!(["absent"])] {
        fixture.source["geometry"]["optionalUniforms"][0]["path"] = path;
        assert!(fixture.prepare().unwrap_err().contains("geometry.optionalUniforms[0]"));
    }
    fixture.source["geometry"]["optionalUniforms"][0] = json!({"path":["distance"],"fallback":[0,0,0,0]});
    assert!(fixture.prepare().unwrap_err().contains("encoded authored default"));
    fixture.source["geometry"]["optionalUniforms"] = json!([binding, binding]);
    fixture.program.as_mut().unwrap().parameters += 1;
    assert!(fixture.prepare().unwrap_err().contains("geometry.optionalUniforms[1]"));
}

#[test]
fn camera_focus_accepts_an_animated_compatible_float_uniform() {
    let mut fixture = rig();
    fixture.source.as_object_mut().unwrap().remove("generation");
    let fields = fixture.types[0]["fields"].as_array_mut().unwrap();
    let mut focus = param("distance", ParamValue::Float(5.));
    focus["required"] = json!(false);
    focus["compatibleAddition"] = json!(true);
    fields.push(focus);
    let geometry = &mut fixture.source["geometry"];
    geometry["optionalUniforms"] = json!([{"path":["distance"],"fallback":[5,0,0,0]}]);
    geometry["camera"]["focus"] = json!(["distance"]);
    geometry["animation"]["outputs"].as_array_mut().unwrap().push(
        json!({"role":"camera","property":"focus","path":["distance"],"mode":"linear","from":["low"],"to":["high"]}),
    );
    fixture.program.as_mut().unwrap().parameters += 1;
    assert!(fixture.prepare().is_ok());
    fixture.source["geometry"]["camera"]["focus"] = json!(["lens", "angle"]);
    assert!(fixture.prepare().unwrap_err().contains("geometry.camera.focus"));
}

#[test]
fn proposal_pose_sampling_is_bounded_and_requires_scoped_spatial_settings() {
    let mut fixture = rig();
    fixture.source.as_object_mut().unwrap().remove("generation");
    fixture.source["proposals"]["tools"] = json!([{
        "view":"inspect", "id":"measure", "label":"Measure",
        "poseSamples":{"count":3,"spanSeconds":1}
    }]);
    assert!(fixture.prepare().is_ok());
    for (count, span) in [(0, 0), (34, 1), (2, 0), (1, 1), (2, 11)] {
        fixture.source["proposals"]["tools"][0]["poseSamples"] = json!({"count":count,"spanSeconds":span});
        assert!(fixture.prepare().unwrap_err().contains("poseSamples"));
    }
    fixture.source["proposals"]["tools"][0]["poseSamples"] = json!({"count":3,"spanSeconds":1});
    fixture.source["proposals"]["roots"] = json!(["clip"]);
    assert!(fixture.prepare().unwrap_err().contains("settings proposal root"));
    fixture.source["proposals"]["roots"] = json!(["settings"]);
    fixture.source.as_object_mut().unwrap().remove("timeline");
    fixture.source["geometry"].as_object_mut().unwrap().remove("animation");
    assert!(fixture.prepare().unwrap_err().contains("bound timeline"));
    fixture.source["proposals"]["tools"][0]["poseSamples"] = json!({"count":1,"spanSeconds":0});
    assert!(fixture.prepare().is_ok());
    fixture.source["proposals"]["tools"][0]["trackInputs"] = json!([["role"]]);
    assert!(fixture.prepare().unwrap_err().contains("trackInputs"));
}

#[test]
fn duplicate_rows_bind_distinct_collections_and_direct_owner_fields() {
    let mut f = rig();
    f.types[0]["fields"].as_array_mut().unwrap().push(collection(
        "mounts",
        vec![folder(
            "link",
            vec![param("owner", ParamValue::Reference(NodeReference::empty()))],
        )],
    ));
    let rule = json!({"collection":["mounts"], "owner":["link","owner"]});
    f.source["geometry"]["duplicateRows"] = json!([rule]);
    assert_eq!(f.prepare().unwrap().geometry.unwrap().duplicate_rows.len(), 1);
    for invalid in [
        json!([rule, rule]),
        json!([{"collection":["parts"], "owner":["parent"]}]),
        json!([{"collection":["motor"], "owner":["speed"]}]),
        json!([{"collection":["mounts"], "owner":["link"]}]),
    ] {
        f.source["geometry"]["duplicateRows"] = invalid;
        assert!(f.prepare().unwrap_err().contains("geometry.duplicateRows"));
    }
}

#[test]
fn copy_keys_bind_strings_on_spatial_rows_and_tracks() {
    let mut f = rig();
    f.source["geometry"]["duplicateKeys"] = json!({"row":["label"],"track":["property"]});
    assert!(f.prepare().unwrap().geometry.unwrap().duplicate_keys.is_some());
    for (field, wrong_path) in [("row", "rotation"), ("track", "target")] {
        let valid = f.source["geometry"]["duplicateKeys"][field].take();
        f.source["geometry"]["duplicateKeys"][field] = json!([wrong_path]);
        assert!(
            f.prepare()
                .unwrap_err()
                .contains(&format!("geometry.duplicateKeys.{field}"))
        );
        f.source["geometry"]["duplicateKeys"][field] = valid;
    }
}

#[test]
fn copy_indexes_require_distinct_typed_membership_paths() {
    let mut f = rig();
    let key = || param("key", ParamValue::Str(String::new()));
    let link = |id| param(id, ParamValue::Reference(NodeReference::empty()));
    f.types[0]["fields"].as_array_mut().unwrap().push(collection(
        "index",
        vec![
            key(),
            link("parent"),
            collection("entries", vec![key(), link("target")]),
            collection("excluded", vec![key()]),
        ],
    ));
    f.source["geometry"]["duplicateKeys"] = json!({"row":["label"]});
    let declaration = json!({
        "collection":["index"], "key":["key"], "parent":["parent"], "entries":["entries"],
        "entryTarget":["target"], "entryKey":["key"], "exclusions":{"collection":["excluded"],"key":["key"]}
    });
    f.source["geometry"]["duplicateIndex"] = declaration.clone();
    assert!(f.prepare().unwrap().geometry.unwrap().duplicate_index.is_some());
    for (field, invalid) in [
        ("collection", json!(["parts"])),
        ("entryTarget", json!(["key"])),
        ("parent", json!(["key"])),
        ("rowLink", json!(["parent"])),
        ("exclusions", json!({"collection":["entries"],"key":["key"]})),
    ] {
        f.source["geometry"]["duplicateIndex"] = declaration.clone();
        f.source["geometry"]["duplicateIndex"][field] = invalid;
        assert!(f.prepare().unwrap_err().contains("geometry.duplicateIndex"));
    }
}

#[test]
fn camera_attachment_paths_are_typed_and_scoped() {
    let mut f = rig();
    let lens = f.types[0]["fields"][0]["definition"]["fields"].as_array_mut().unwrap();
    for name in ["mount", "subject"] {
        lens.push(param(name, ParamValue::Reference(NodeReference::empty())));
    }
    lens.push(param("frame", ParamValue::Bool(false)));
    let camera = &mut f.source["geometry"]["camera"];
    camera["eyeParent"] = json!(["lens", "mount"]);
    camera["targetParent"] = json!(["lens", "subject"]);
    camera["targetBounds"] = json!(["lens", "frame"]);
    f.prepare().unwrap();
    for (field, leaf) in [
        ("targetBounds", "speed"),
        ("eyeParent", "frame"),
        ("targetParent", "mount"),
    ] {
        let saved = f.source["geometry"]["camera"][field].take();
        f.source["geometry"]["camera"][field] = json!(["lens", leaf]);
        assert!(f.prepare().unwrap_err().contains(field));
        f.source["geometry"]["camera"][field] = saved;
    }
    f.source["geometry"]["camera"]
        .as_object_mut()
        .unwrap()
        .remove("targetParent");
    assert!(f.prepare().unwrap_err().contains("targetBounds"));
}

#[test]
fn repeated_leaves_and_review_by_id() {
    let rig = rig().prepare().unwrap();
    assert_eq!(
        rig.layout.unwrap(),
        Layout {
            review_index: 1,
            uniform_count: 4,
            row_width: 4,
            max_rows: 64,
            max_instances: 128
        }
    );
    let generation = rig.generation.unwrap();
    let project = |bindings: &[Alias]| {
        Alias::project(bindings, |p| {
            Some(ParamValue::Float(match p[0].as_str() {
                "lens" => 2.,
                "motor" => 3.,
                "focus" => 4.,
                "travel" => 5.,
                _ => unreachable!(),
            }))
        })
        .unwrap()
    };
    assert_eq!(project(&generation.settings), json!({"lensSpeed":2.,"motorSpeed":3.}));
    assert_eq!(
        project(&generation.cue_fields),
        json!({"focusSpeed":4.,"travelSpeed":5.})
    );
}

#[test]
fn reviewed_generation_accepts_a_compatible_settings_folder() {
    let mut fixture = rig();
    fixture.types[0]["fields"].as_array_mut().unwrap().push(json!({
        "id": "planning", "label": "Planning", "required": false, "compatibleAddition": true,
        "definition": {"kind": "folder", "fields": [{
            "id": "speed", "label": "Speed", "definition": {"kind": "parameter", "default": {"Float": 2.0}}
        }]}
    }));
    fixture.source["generation"]["settings"][0]["path"] = json!(["planning", "speed"]);
    fixture.prepare().unwrap();

    let addition = fixture.types[0]["fields"].as_array_mut().unwrap().last_mut().unwrap();
    addition["compatibleAddition"] = json!(false);
    assert!(fixture.prepare().unwrap_err().contains("planning.speed"));
}

#[test]
fn generation_outlines_require_a_declared_input_and_output() {
    let mut fixture = rig();
    let policy = fixture.prepare().unwrap().proposals.unwrap();
    fixture.source["generation"]["outlines"] = json!(true);
    assert!(fixture.prepare().unwrap_err().contains("optional outline input"));

    let preflight = fixture
        .service
        .methods
        .iter_mut()
        .find(|method| method.id.as_str() == "preflight")
        .unwrap();
    let golden_core::extensions::Schema::Record { fields } = &mut preflight.input.root else {
        panic!("expected a record input");
    };
    fields.push(mapgyver::media::source_contract::schema::outline_field());
    assert!(fixture.prepare().unwrap_err().contains("compose-generation.output"));

    let compose = fixture
        .service
        .methods
        .iter_mut()
        .find(|method| method.id.as_str() == "compose-generation")
        .unwrap();
    compose.output = mapgyver::media::source_contract::schema::outline_proposal(policy.result_schema());
    fixture.prepare().unwrap();
}

#[test]
fn generation_inspection_requires_local_observations_and_the_generation_scope() {
    let mut fixture = rig();
    let policy = fixture.prepare().unwrap().proposals.unwrap();
    fixture.source["generation"]["inspection"] = json!(true);
    assert!(fixture.prepare().unwrap_err().contains("missing inspect-generation"));
    let mut inspection = fixture.service.methods[0].clone();
    inspection.id = "inspect-generation".parse().unwrap();
    inspection.handler = Some("inspect-generation".parse().unwrap());
    let context = Schema::Boolean;
    inspection.input = schema::generation_inspection_input(context.clone());
    inspection.output = schema::generation_inspection_result();
    fixture.service.methods.push(inspection.clone());
    assert!(fixture.prepare().unwrap_err().contains("compose-generation.output"));
    fixture.service.methods[2].output = schema::inspected_generation_proposal(policy.result_schema(), context, None);
    assert!(fixture.prepare().unwrap().generation.unwrap().inspection);

    let mut refinement = inspection.clone();
    refinement.id = "refine-generation".parse().unwrap();
    refinement.handler = Some("refine-generation".parse().unwrap());
    refinement.output = schema::generation_refinement_result();
    fixture.service.methods.push(refinement);
    assert!(fixture.prepare().is_ok());
    fixture.service.methods[6].scope = "other".parse().unwrap();
    assert!(fixture.prepare().unwrap_err().contains("share the inspection scope"));
    fixture.service.methods.pop();

    fixture.service.methods[5].scope = "other".parse().unwrap();
    assert!(fixture.prepare().unwrap_err().contains("share the generation scope"));
    fixture.service.methods[5] = inspection;
    fixture.source["generation"]["repairs"] = json!(true);
    let Schema::Record { fields } = &mut fixture.service.methods[4].input.root else {
        unreachable!();
    };
    fields.push(schema::inspected_repair_input(false, Schema::Boolean));
    assert!(fixture.prepare().unwrap().generation.unwrap().repairs);
    fixture.source["generation"]["inspection"] = json!(false);
    assert!(fixture.prepare().unwrap_err().contains("require the source to opt in"));
}

#[test]
fn rejects_aliases_paths_and_views_before_activation() {
    for (pointer, value, why) in [
        ("/generation/settings/1/alias", json!("lensSpeed"), "duplicate"),
        ("/generation/cueFields/0/alias", json!("motorSpeed"), "duplicate"),
        ("/generation/cueFields/1/alias", json!("at"), "reserved"),
        ("/generation/settings/1/alias", json!("frameSize"), "reserved"),
        ("/generation/settings/0/alias", json!("references"), "reserved"),
        ("/generation/settings/0/alias", json!("__proto__"), "reserved"),
        ("/generation/settings/1/path", json!(["speed"]), "speed"),
        (
            "/generation/settings/1/path",
            json!(["parts", "position"]),
            "parts.position",
        ),
        ("/generation/cueFields/1/path", json!(["travel"]), "travel"),
        (
            "/generation/settings/0/path",
            json!(["lens", "missing"]),
            "lens.missing",
        ),
        ("/geometry/reviewView", json!("normal"), "reviewView"),
        ("/geometry/views/0/id", json!("color"), "views[1]"),
        ("/geometry/views/1/resolveWhen", json!(["lens", "angle"]), "resolveWhen"),
        ("/geometry/camera/fov", json!(["lens", "target"]), "camera.fov"),
        ("/timeline/tracks", json!("parts"), "timeline.tracks"),
        ("/settings", json!("other.rig:settings"), "package-owned"),
        ("/proposals/roots/1", json!("settings"), "Duplicate"),
        ("/proposals/operations/0", json!("launch"), "operations"),
    ] {
        let mut f = rig();
        *f.source.pointer_mut(pointer).unwrap() = value;
        let error = f.prepare().unwrap_err();
        assert!(error.contains(why), "{pointer} returned {error}");
    }
    let mut f = rig();
    f.types[0]["fields"][1]["required"] = json!(false);
    assert!(f.prepare().is_err());
    let mut f = rig();
    f.source["generation"]["settings"][0] = json!(["lens", "speed"]);
    assert!(f.prepare().is_err());
}

#[test]
fn reject_mismatched_gpu_and_authoring_roles() {
    for (pointer, value, why) in [
        ("/spatial/scale", json!(["dimensions"]), "spatial.scale"),
        ("/spatial/parent", json!(["label"]), "spatial.parent"),
        ("/spatial/pivot", json!(["position"]), "spatial.pivot"),
        ("/spatial/drawable", json!(["scale"]), "spatial.drawable"),
        ("/columns/3/path", json!(["parent"]), "columns[3]"),
        ("/columns/3/path", json!(["label"]), "columns[3]"),
        ("/columns/2", json!({"kind":"world-rotation"}), "columns[2]"),
        ("/columns/1", json!({"kind":"field","path":["rotation"]}), "world"),
        ("/uniforms/3", json!(["lens", "target"]), "uniforms[3]"),
        ("/instancesPerRow", json!(4194304), "capacity"),
        ("/animation/target", json!(["property"]), "animation.target"),
        ("/animation/outputs/0/from", json!(["low"]), "endpoints"),
        ("/animation/outputs/0/mode", json!("linear"), "mode"),
        ("/animation/outputs/1/role", json!("global"), "invalid target"),
        ("/animation/outputs/2/path", json!(["motor", "error"]), "invalid target"),
        ("/animation/progress", json!(["target"]), "progress"),
    ] {
        let mut f = rig();
        *f.source["geometry"].pointer_mut(pointer).unwrap() = value;
        let error = f.prepare().unwrap_err();
        assert!(error.contains(why), "{pointer} returned {error}");
    }
    let mut f = rig();
    f.types[0]["fields"][2]["definition"]["fields"][4]["definition"]["default"] = json!({"Float":0.0});
    assert!(f.prepare().unwrap_err().contains("spatial.scale"));
    let mut f = rig();
    f.program.as_mut().unwrap().parameters = 4;
    assert!(f.prepare().unwrap_err().contains("5 reserved"));
    let mut f = rig();
    f.program.as_mut().unwrap().inputs = 2;
    assert!(f.prepare().unwrap_err().contains("texture inputs"));
    let mut f = rig();
    f.program.as_mut().unwrap().capacity = 127;
    assert!(f.prepare().unwrap_err().contains("capacity"));
}

#[test]
fn guide_limits_must_match_supplied_arrays() {
    let mut f = rig();
    for index in 0..20 {
        let id = format!("gain{index}");
        f.types[0]["fields"]
            .as_array_mut()
            .unwrap()
            .push(param(&id, ParamValue::Float(1.0)));
        f.source["geometry"]["uniforms"]
            .as_array_mut()
            .unwrap()
            .push(json!([id]));
    }
    f.program.as_mut().unwrap().parameters = 29;
    let mut expected = Layout {
        review_index: 1,
        uniform_count: 22,
        row_width: 4,
        max_rows: 64,
        max_instances: 128,
    };
    f.service.methods[3].input = expected.guide_input();
    let error = f.prepare().unwrap_err();
    assert!(
        error.contains("frame-guides.input.uniforms") && error.contains("24") && error.contains("22"),
        "{error}"
    );
    expected.uniform_count = 24;
    f.service.methods[3].input = expected.guide_input();
    assert_eq!(f.prepare().unwrap().layout.unwrap(), expected);
    expected.max_rows = 63;
    f.service.methods[3].input = expected.guide_input();
    assert!(f.prepare().unwrap_err().contains("frame-guides.input.rows"));
    expected.max_rows = 64;
    expected.row_width = 3;
    f.service.methods[3].input = expected.guide_input();
    assert!(f.prepare().unwrap_err().contains("frame-guides.input.rows"));
}

#[test]
fn references_survive_matching_labels_renaming_and_reordering() {
    let animation = rig().prepare().unwrap().geometry.unwrap().animation.unwrap();
    let uuid = |n| NodeUuid(uuid::Uuid::from_u128(n));
    let row = |n| {
        let mut r = NodeReference::new(uuid(n));
        r.cached_name = Some("Bearing".into());
        r
    };
    let turn = "turn".parse().unwrap();
    let a = row(1);
    let mut b = row(2);
    for order in [[uuid(1), uuid(2)], [uuid(2), uuid(1)]] {
        let rows = TransformRows::new(order).unwrap();
        for r in [&a, &b] {
            let (id, output) = rows.track(&animation, Role::Row, r, &turn).unwrap();
            assert_eq!(id, Some(r.uuid));
            assert_eq!(output.path[0].as_str(), "rotation");
        }
        assert_eq!(rows.parent(uuid(2), &a).unwrap(), Some(uuid(1)));
        assert_eq!(rows.parent(uuid(1), &NodeReference::empty()).unwrap(), None);
        b.cached_name = Some("Renamed".into());
    }
    let rows = TransformRows::new([a.uuid, b.uuid]).unwrap();
    let mut projected = a.clone();
    projected.projection = Some(golden_core::parameter::ParamValueProjection::Vec3X);
    let mut hinted = a.clone();
    hinted.relative_path_from_root = vec!["old".into(), "path".into()];
    assert_eq!(rows.parent(b.uuid, &hinted).unwrap(), Some(a.uuid));
    let mut path_only = NodeReference::empty();
    path_only.relative_path_from_root = hinted.relative_path_from_root;
    let other_media = row(3);
    let non_transform = row(4);
    for invalid in [other_media, non_transform, projected, path_only] {
        assert!(rows.parent(b.uuid, &invalid).is_err());
        assert!(rows.track(&animation, Role::Row, &invalid, &turn).is_err());
    }
    assert!(rows.parent(a.uuid, &a).is_err());
    assert!(TransformRows::new([a.uuid, a.uuid]).is_err());
    assert!(rows.track(&animation, Role::Row, &a, &"pan".parse().unwrap()).is_err());
    assert!(
        rows.track(&animation, Role::Row, &NodeReference::empty(), &turn)
            .is_err()
    );
    for (role, key) in [(Role::Camera, "pan"), (Role::Global, "speed")] {
        let property = key.parse().unwrap();
        assert!(rows.track(&animation, role, &a, &property).is_err());
        assert_eq!(
            rows.track(&animation, role, &NodeReference::empty(), &property)
                .unwrap()
                .0,
            None
        );
    }
}

#[test]
fn proposals_decode_to_golden_changes_inside_captured_roots() {
    let policy = rig().prepare().unwrap().proposals.unwrap();
    let handles = BTreeMap::from([
        ("root".parse().unwrap(), "settings".into()),
        ("cue".parse().unwrap(), "cue".into()),
    ]);
    let parent = json!({"handle":"root","fields":["parts"]});
    let create = |id| json!({"kind":"create","handle":id,"parent":parent,"branch":"row","label":"Rotor"});
    let link =
        json!({"kind":"reference","at":{"handle":"joint","fields":["parent"]},"target":{"handle":"body","fields":[]}});
    let set = json!({"kind":"set","at":{"handle":"joint","fields":["scale"]},"value":{"kind":"float","value":2.5}});
    let result = json!({"changes":[
        create("joint"),link,set,create("body"),
        {"kind":"move","handle":"joint","parent":parent,"after":"body"},
        {"kind":"enable","at":{"handle":"joint","fields":[]},"enabled":false},
        {"kind":"delete","handle":"joint"}
    ]});
    let changes = policy.decode(&result, &handles).unwrap();
    assert!(matches!(&changes[..],[
        Change::Create{..},Change::Reference(_,Some(path)),Change::Set(_,ParamValue::Float(2.5)),Change::Create{..},
        Change::Move{..},Change::Enable(_,false),Change::Delete(_)
    ] if path.handle.as_str()=="body"));
    for (path, bad) in [
        ("/changes/0/parent/handle", json!("unknown")),
        ("/changes/0/handle", json!("root")),
        ("/changes/1/target/handle", json!("cue")),
        ("/changes/1/target/handle", json!("foreign")),
        ("/changes/2/at/handle", json!("cue")),
        ("/changes/2/at/fields", json!(["..", "secrets"])),
        (
            "/changes/2/value",
            json!({"kind":"reference","value":uuid::Uuid::new_v4()}),
        ),
        ("/changes/4/after", json!("unknown")),
        ("/changes/6/handle", json!("cue")),
    ] {
        let mut attempt = result.clone();
        *attempt.pointer_mut(path).unwrap() = bad;
        assert!(policy.decode(&attempt, &handles).is_err(), "accepted {path}");
    }
    let mut policy = policy;
    let mut reviewed = result.clone();
    reviewed["review"] = json!({"diagnostics":[{"code":"clearance","severity":"warning",
        "subjects":["joint"],"expected":"Clearance of 0.1 m","actual":"Clearance of 0.02 m"}]});
    assert!(policy.decode(&reviewed, &handles).is_err());
    policy.review_metadata = true;
    assert!(policy.decode(&result, &handles).is_ok());
    assert!(policy.decode(&reviewed, &handles).is_ok());
    reviewed["review"]["diagnostics"][0]["source"] = json!("mapgyver.timeline");
    assert!(policy.decode(&reviewed, &handles).is_err());
    policy.operations.retain(|op| op != "delete");
    assert!(
        policy
            .decode(&result, &handles)
            .unwrap_err()
            .contains("Undeclared operation")
    );
}

#[test]
fn timeline_append_requires_opt_in_and_reviewed_preparation() {
    let result = json!({
        "changes": [],
        "timelineAppend": [{
            "handle": "motion",
            "label": "Motion",
            "clips": [{"handle": "turn", "label": "Turn", "startFrame": 0, "endFrame": 30}]
        }]
    });
    let valid = |policy: &mapgyver::media::source_contract::Policy| {
        policy.result_schema().compile().unwrap().validate(&result).is_ok()
    };
    let mut f = rig();
    assert!(!valid(&f.prepare().unwrap().proposals.unwrap()));
    f.source["proposals"]["timelineAppend"] = json!(true);
    assert!(
        f.prepare()
            .unwrap_err()
            .contains("requires layer and clip proposal roots")
    );
    f.source["proposals"]["roots"] = json!(["settings", "cue", "layer", "clip"]);
    let policy = f.prepare().unwrap().proposals.unwrap();
    assert!(valid(&policy));
    assert!(
        policy
            .decode(&result, &BTreeMap::new())
            .unwrap_err()
            .contains("requires a prepared review")
    );
    let compose = f
        .service
        .methods
        .iter_mut()
        .find(|method| method.id.as_str() == "compose-generation")
        .unwrap();
    compose.output = policy.result_schema();
    f.prepare().unwrap();
    f.source["proposals"]["timelineAppend"] = json!(false);
    assert!(f.prepare().unwrap_err().contains("compose-generation.output"));
}

#[test]
#[ignore = "set MAPGYVER_PROPOSAL_CASES to an author-generated JSON file"]
fn decode_external_media_proposals() {
    // Exercise the real decoder without linking a source package into the host.
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Case {
        policy: mapgyver::media::source_contract::Policy,
        handles: BTreeMap<String, String>,
        proposal: Value,
    }

    let path = std::env::var_os("MAPGYVER_PROPOSAL_CASES").expect("Missing proposal cases");
    let cases: Vec<Case> = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert!(!cases.is_empty());
    for (index, case) in cases.into_iter().enumerate() {
        let handles = case
            .handles
            .into_iter()
            .map(|(key, root)| (key.parse().unwrap(), root))
            .collect();
        let edits = case
            .policy
            .decode(&case.proposal, &handles)
            .unwrap_or_else(|e| panic!("case {index}: {e}"));
        assert_eq!(edits.len(), case.proposal["changes"].as_array().unwrap().len());
        println!("case {index} decoded {} edits", edits.len());
    }
}

#[test]
fn bind_requires_an_opted_in_operation_and_two_scoped_parameter_paths() {
    let mut policy: mapgyver::media::source_contract::Policy =
        serde_json::from_value(json!({"roots":["settings"],"operations":["create"]})).unwrap();
    let handles = BTreeMap::from([
        ("settings".parse().unwrap(), "settings".into()),
        ("foreign".parse().unwrap(), "clip".into()),
    ]);
    let result = json!({"changes":[
        {"kind":"bind","anchor":{"handle":"settings","fields":["exposure"]},
                      "member":{"handle":"knob","fields":["gain"]}},
        {"kind":"create","handle":"knob","parent":{"handle":"settings","fields":["knobs"]},
                         "branch":"row","label":"Exposure knob"}
    ]});
    assert!(policy.decode(&result, &handles).is_err());
    policy.operations.push("bind".into());
    assert!(matches!(
        policy.decode(&result, &handles).unwrap().as_slice(),
        [Change::Bind { anchor, member }, Change::Create { .. }]
            if anchor.handle.as_str() == "settings" && member.handle.as_str() == "knob"
    ));
    for (field, invalid) in [
        ("/changes/0/anchor/handle", json!("foreign")),
        ("/changes/0/member/handle", json!("foreign")),
        ("/changes/0/member/handle", json!("unlisted")),
        (
            "/changes/0/member",
            json!({"uuid":uuid::Uuid::new_v4(),"fields":["gain"]}),
        ),
    ] {
        let mut attempt = result.clone();
        *attempt.pointer_mut(field).unwrap() = invalid;
        assert!(policy.decode(&attempt, &handles).is_err(), "{field}");
    }

    let preflight = |field: golden_core::extensions::Field| golden_core::extensions::SchemaDocument {
        root: Schema::Record { fields: vec![field] },
        ..schema::result()
    };
    let input = json!({"repair":{"changes":result["changes"],"diagnostics":[{
        "code":"needs-edit","severity":"error","constraint":false,"source":"fixture",
        "subjects":[],"expected":"A valid knob","actual":"A missing knob"
    }],"omittedDiagnostics":0}});
    assert!(
        preflight(schema::repair_input())
            .compile()
            .unwrap()
            .validate(&input)
            .is_err()
    );
    assert!(
        preflight(schema::binding_repair_input())
            .compile()
            .unwrap()
            .validate(&input)
            .is_ok()
    );
}

#[test]
fn approval_carries_only_the_review_handle() {
    let schema = schema::request().compile().unwrap();
    for request in [
        json!({"kind":"begin"}),
        json!({"kind":"preview","session":"s1","changes":[]}),
        json!({"kind":"inspect","review":"r1"}),
        json!({"kind":"apply","review":"r1"}),
        json!({"kind":"discard","session":"s1"}),
    ] {
        schema.validate(&request).unwrap();
    }
    for request in [
        json!({"kind":"begin","project":"arbitrary"}),
        json!({"kind":"preview","session":"s1","changes":[{"kind":"replace","path":"scene"}]}),
        json!({"kind":"apply","session":"s1"}),
        json!({"kind":"apply","review":"r1","changes":[]}),
        json!({"kind":"apply","review":"r1","target":"anything"}),
    ] {
        assert!(schema.validate(&request).is_err(), "{request}");
    }
}

#[test]
fn generation_requires_scoped_methods_and_the_shared_result() {
    let mut f = rig();
    f.service.methods[2].output.root = Schema::Boolean;
    assert!(f.prepare().unwrap_err().contains("compose-generation.output"));
    let mut f = rig();
    f.service.methods[3].scope = "other".parse().unwrap();
    assert!(f.prepare().unwrap_err().contains("frame-guides"));
    let mut f = rig();
    f.source.as_object_mut().unwrap().remove("proposals");
    assert!(f.prepare().unwrap_err().contains("proposal policy"));

    let mut f = rig();
    f.source["generation"]["repairs"] = json!(true);
    assert!(f.prepare().unwrap_err().contains("optional repair input"));
    let Schema::Record { fields } = &mut f.service.methods[4].input.root else {
        unreachable!("fixture preflight record");
    };
    fields.push(schema::repair_input());
    assert!(f.prepare().unwrap().generation.unwrap().repairs);
    f.source["generation"]["settings"][0]["alias"] = json!("repair");
    assert!(f.prepare().unwrap_err().contains("reserved alias"));
}

#[test]
fn spatial_rows_are_optional_for_camera_only_and_non_geometry_sources() {
    let mut f = rig();
    let geometry = f.source["geometry"].as_object_mut().unwrap();
    for name in ["animation", "collection", "spatial"] {
        geometry.remove(name);
    }
    geometry.insert("columns".into(), json!([]));
    f.program.as_mut().unwrap().inputs = 0;
    f.source.as_object_mut().unwrap().remove("generation");
    let layout = f.prepare().unwrap().layout.unwrap();
    assert_eq!((layout.review_index, layout.max_rows, layout.row_width), (1, 0, 0));
    f.source = json!({"label":"Solid","settings":"lab.rig:solid","category":"generators","icon":"color","output":"linear-rgba","renderer":"fill"});
    f.types = vec![authored(
        "solid",
        vec![param("tint", ParamValue::Color(0., 0., 0., 1.))],
    )];
    f.program = None;
    let prepared = f.prepare().unwrap();
    assert!(prepared.layout.is_none() && prepared.generation.is_none() && prepared.proposals.is_none());
}
