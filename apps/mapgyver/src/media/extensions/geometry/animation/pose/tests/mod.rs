use super::*;
use crate::media::extensions::source_contract::Mode;
use golden_core::{
    node::{DeclId, Folder, NodeReference},
    parameter::{Parameter, ParameterChangeCheck},
};
use golden_timeline::Block;
use serde_json::Value;

const NS: u64 = 1_000_000_000;
const EPS: f64 = 1e-8;
fn uuid(n: u128) -> NodeUuid {
    NodeUuid(uuid::Uuid::from_u128(n))
}
fn v(x: f64, y: f64, z: f64) -> ParamValue {
    ParamValue::Vec3(x, y, z)
}
fn reference(to: u128) -> ParamValue {
    ParamValue::Reference(NodeReference::new(uuid(to)))
}
fn vec3(value: DVec3) -> ParamValue {
    v(value.x, value.y, value.z)
}
fn close(actual: DVec3, expected: DVec3) {
    assert!(actual.abs_diff_eq(expected, EPS), "{actual:?} expected {expected:?}");
}

fn folder(engine: &mut AppEngine, parent: NodeId, name: &str, id: NodeUuid, enabled: bool) -> NodeId {
    let mut node = Folder::new("Equal label");
    let meta = &mut node.node_data_mut().meta;
    meta.decl_id = DeclId(name.to_owned());
    meta.can_be_disabled = true;
    meta.enabled = enabled;
    meta.uuid = id;
    engine.add_node(node.into(), Some(parent));
    engine.apply_edits().unwrap();
    engine.node_id_by_uuid(id).unwrap()
}

fn fields(engine: &mut AppEngine, parent: NodeId, values: impl IntoIterator<Item = (&'static str, ParamValue)>) {
    for (name, value) in values {
        let mut parameter = Parameter::new(name, value, ParameterChangeCheck::ValueChange);
        parameter.node_data_mut().meta.decl_id = DeclId(name.into());
        engine.add_node(parameter.into(), Some(parent));
    }
    engine.apply_edits().unwrap();
}

enum Surface {
    Hidden,
    Visible,
    Disabled,
}

struct Rig {
    engine: AppEngine,
    geometry: Geometry,
    settings: NodeId,
    parts: NodeId,
    tracks: Vec<(NodeId, Block, NodeId)>,
}

impl Rig {
    fn new() -> Self {
        let mut engine = crate::media::tests::fixture();
        let root = engine.root;
        let settings = folder(&mut engine, root, "settings", uuid(100), true);
        let lens = folder(&mut engine, settings, "lens", uuid(101), true);
        fields(
            &mut engine,
            lens,
            [
                ("eye", v(0., 2., -5.)),
                ("target", v(0., 0., 0.)),
                ("angle", ParamValue::Float(55.)),
            ],
        );
        let motor = folder(&mut engine, settings, "motor", uuid(102), true);
        fields(&mut engine, motor, [("speed", ParamValue::Float(3.))]);
        let parts = folder(&mut engine, settings, "parts", uuid(103), true);
        let source: Value = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/media-source/rig.json"
        )))
        .unwrap();
        let geometry = serde_json::from_value(source["geometry"].clone()).unwrap();
        Self {
            engine,
            geometry,
            settings,
            parts,
            tracks: vec![],
        }
    }
    fn part(&mut self, id: u128, parent: u128, pos: DVec3, pivot: DVec3, scale: f64, surface: Surface) {
        let enabled = !matches!(surface, Surface::Disabled);
        let visible = !matches!(surface, Surface::Hidden);
        let node = folder(&mut self.engine, self.parts, &format!("part{id}"), uuid(id), enabled);
        fields(
            &mut self.engine,
            node,
            [
                ("parent", reference(parent)),
                ("position", vec3(pos)),
                ("rotation", v(0., 0., 0.)),
                ("scale", ParamValue::Float(scale)),
                ("pivot", vec3(pivot)),
                ("center", v(0., 0., 0.)),
                ("dimensions", v(2., 4., 6.)),
                ("visible", ParamValue::Bool(visible)),
            ],
        );
    }
    fn track(&mut self, target: u128, property: &str, from: ParamValue, to: ParamValue) {
        let i = self.tracks.len() as u128;
        let node = folder(
            &mut self.engine,
            self.settings,
            &format!("track{i}"),
            uuid(200 + i),
            true,
        );
        let role = match property {
            "pan" => "camera",
            "speed" => "global",
            _ => "row",
        };
        let [a, b] = if matches!(from, ParamValue::Float(_)) {
            ["low", "high"]
        } else {
            ["start", "end"]
        };
        fields(
            &mut self.engine,
            node,
            [
                ("role", ParamValue::Enum(role.into())),
                ("target", reference(target)),
                ("property", ParamValue::Str(property.into())),
                (a, from),
                (b, to),
            ],
        );
        let block = Block {
            id: uuid(300 + i).0,
            start: 0,
            length: NS,
            source_offset: 0,
            fade_in: 0,
            fade_out: 0,
        };
        self.tracks.push((self.settings, block, node));
    }
    fn compile(&self, limit: usize) -> Result<Compiled, String> {
        bind::compile(&self.geometry, &self.engine, self.settings, limit, self.tracks.clone())
    }
}

fn key(at_ns: u64) -> Sample {
    Sample {
        clock: Clock::Paused,
        at_ns,
        view: None,
    }
}
fn at(graph: &Compiled, at_ns: u64) -> Arc<Pose> {
    graph.sample(key(at_ns), &Values::new(), &Values::new()).unwrap()
}

fn rotating(turn: f64) -> Rig {
    let mut rig = Rig::new();
    rig.part(2, 1, DVec3::X * 2., DVec3::ZERO, 1., Surface::Visible);
    rig.part(1, 0, DVec3::X * 10., DVec3::ZERO, 1., Surface::Hidden);
    rig.track(1, "turn", v(0., 0., 0.), v(0., turn, 0.));
    rig
}

#[test]
fn forward_parent_drives_the_midpoint_arc_in_both_scrub_directions() {
    let graph = rotating(180.).compile(2).unwrap();
    let child = graph.index(uuid(2)).unwrap();
    let root = graph.index(uuid(1)).unwrap();
    assert_eq!(graph.children(root), &[child]);
    for (time, point) in [
        (0, [12., 0., 0.]),
        (NS / 2, [10., 0., -2.]),
        (NS, [8., 0., 0.]),
        (NS / 2, [10., 0., -2.]),
        (0, [12., 0., 0.]),
    ] {
        let pose = at(&graph, time);
        close(pose.world[child].origin, point.into());
        assert_eq!(pose.draw_rows, vec![child]);
        assert!(pose.active[root] && !pose.drawable[root]);
        assert_eq!(pose.aggregate[root], pose.surface_bounds[child]);
    }
    let at_half = at(&graph, NS / 2);
    let bound = at_half.aggregate[root].unwrap();
    close(bound.min, DVec3::new(7., -2., -3.));
    close(bound.max, DVec3::new(13., 2., -1.));
}

#[test]
fn nested_hinges_keep_their_pins_and_inherit_only_uniform_scale() {
    let mut rig = Rig::new();
    rig.part(1, 0, DVec3::new(8., 0., 1.), DVec3::X, 2., Surface::Visible);
    rig.part(2, 1, DVec3::new(3., 1., 4.), DVec3::NEG_X, 0.5, Surface::Visible);
    rig.part(3, 2, DVec3::X, DVec3::ZERO, 1., Surface::Visible);
    rig.track(1, "turn", v(0., -90., 0.), v(0., -90., 0.));
    rig.track(2, "turn", v(0., 0., 0.), v(0., 180., 0.));
    let graph = rig.compile(3).unwrap();
    let [a, b, c] = [1, 2, 3].map(|id| graph.index(uuid(id)).unwrap());
    let pin = DVec3::new(0., 2., 5.);
    for (time, tip) in [(0, [0., 2., 7.]), (NS / 2, [2., 2., 5.]), (NS, [0., 2., 3.])] {
        let pose = at(&graph, time);
        close(pose.world[b].point(DVec3::NEG_X), pin);
        close(pose.world[b].local_point(pin), DVec3::NEG_X);
        close(pose.world[c].origin, tip.into());
        assert_eq!(pose.world[c].scale, 1.);
        let assembly = pose.aggregate[a].unwrap();
        for bounds in pose.surface_bounds.iter().flatten() {
            assert!(assembly.min.cmple(bounds.min).all() && assembly.max.cmpge(bounds.max).all());
        }
    }
}

#[test]
fn signed_turns_and_normalized_shortest_rotation_are_different() {
    for turn in [-720., 720.] {
        let mut rig = rotating(turn);
        let graph = rig.compile(2).unwrap();
        let i = graph.index(uuid(2)).unwrap();
        close(
            at(&graph, NS / 8).world[i].origin,
            DVec3::new(10., 0., -2. * turn.signum()),
        );
        close(at(&graph, NS / 4).world[i].origin, DVec3::new(8., 0., 0.));
        rig.geometry.animation.as_mut().unwrap().outputs[0].mode = Mode::Rotation;
        let shortest = rig.compile(2).unwrap();
        close(at(&shortest, NS / 8).world[i].origin, DVec3::new(12., 0., 0.));
    }
    let mut rig = rotating(270.);
    rig.geometry.animation.as_mut().unwrap().outputs[0].mode = Mode::Rotation;
    let graph = rig.compile(2).unwrap();
    let pose = at(&graph, NS / 2);
    let d = 2_f64.sqrt();
    close(
        pose.world[graph.index(uuid(2)).unwrap()].origin,
        DVec3::new(10. + d, 0., d),
    );
}

#[test]
fn disabled_assemblies_suppress_descendants_but_cannot_hide_invalid_graphs() {
    let mut rig = Rig::new();
    rig.part(1, 0, DVec3::ZERO, DVec3::ZERO, 1., Surface::Disabled);
    rig.part(2, 1, DVec3::X, DVec3::ZERO, 1., Surface::Visible);
    let graph = rig.compile(2).unwrap();
    let pose = at(&graph, 0);
    assert_eq!(pose.active, [false, false]);
    assert!(pose.draw_rows.is_empty() && pose.aggregate.iter().all(Option::is_none));
    assert!(rig.compile(1).err().unwrap().contains("depth"));
    for (parent, scale, message) in [
        (1, 1., "self-parent"),
        (101, 1., "outside"),
        (2, 1., "Cycle"),
        (0, 0., "positive"),
    ] {
        let mut rig = Rig::new();
        rig.part(1, parent, DVec3::ZERO, DVec3::ZERO, scale, Surface::Disabled);
        rig.part(2, 1, DVec3::X, DVec3::ZERO, 1., Surface::Visible);
        assert!(rig.compile(8).err().unwrap().contains(message));
    }
}

#[test]
fn separate_clocks_inputs_and_overrides_only_reuse_compatible_poses() {
    let graph = rotating(180.).compile(2).unwrap();
    let root = graph.index(uuid(1)).unwrap();
    let child = graph.index(uuid(2)).unwrap();
    let fields = graph.rows()[root].spatial.as_ref().unwrap();
    let empty = Values::new();
    let a = at(&graph, NS / 2);
    assert!(Arc::ptr_eq(&a, &at(&graph, NS / 2)));
    for clock in [
        Clock::Playback,
        Clock::Nested,
        Clock::Draft,
        Clock::Recording,
        Clock::Export,
    ] {
        let b = graph.sample(Sample { clock, ..key(NS / 2) }, &empty, &empty).unwrap();
        assert!(!Arc::ptr_eq(&a, &b));
        assert_eq!(a.world, b.world);
    }
    let at = key(NS / 2);
    let main = graph.sample(at, &empty, &empty).unwrap();
    let view = graph.sample(Sample { view: Some(1), ..at }, &empty, &empty).unwrap();
    assert!(!Arc::ptr_eq(&main, &view));
    let inputs = Values::from([(fields.position, v(5., 1., 0.))]);
    let edits = Values::from([(fields.rotation, v(0., 0., 0.))]);
    let b = graph.sample(at, &inputs, &edits).unwrap();
    close(b.world[child].origin, DVec3::new(7., 1., 0.));
    let c = graph.sample(at, &inputs, &empty).unwrap();
    close(c.world[child].origin, DVec3::new(5., 1., -2.));
    for bad in [
        ParamValue::Float(0.),
        ParamValue::Float(f64::INFINITY),
        ParamValue::Int(1),
    ] {
        assert!(graph.sample(at, &empty, &Values::from([(fields.scale, bad)])).is_err());
    }
    assert_eq!(graph.sample(at, &empty, &empty).unwrap().world, a.world);
}

#[test]
fn camera_and_global_lanes_resolve_after_final_subject_bounds() {
    let mut rig = rotating(180.);
    let lens = rig.engine.node_id_by_uuid(uuid(101)).unwrap();
    fields(
        &mut rig.engine,
        lens,
        [
            ("rig", reference(1)),
            ("subject", reference(1)),
            ("frame", ParamValue::Bool(true)),
        ],
    );
    let camera = rig.geometry.camera.as_mut().unwrap();
    let path = |leaf: &str| Some(vec!["lens".parse().unwrap(), leaf.parse().unwrap()]);
    camera.eye_parent = path("rig");
    camera.target_parent = path("subject");
    camera.target_bounds = path("frame");
    rig.track(0, "pan", v(0., 2., -5.), v(0., 2., -7.));
    rig.track(0, "speed", ParamValue::Float(1.), ParamValue::Float(4.));
    let graph = rig.compile(2).unwrap();
    let pose = at(&graph, NS / 2);
    let inputs = graph.uniforms();
    close(vector(&pose.fields, inputs[0]).unwrap(), DVec3::new(4., 2., 0.));
    close(vector(&pose.fields, inputs[1]).unwrap(), DVec3::new(10., 0., -2.));
    assert_eq!(scalar(&pose.fields, inputs[3]).unwrap(), 2.5);
    fields(&mut rig.engine, lens, [("cycle", reference(101))]);
    rig.geometry.camera.as_mut().unwrap().eye_parent = path("cycle");
    assert!(rig.compile(2).err().unwrap().contains("outside"));
}

#[test]
fn invalid_track_references_properties_endpoints_and_repeated_destinations_fail_at_bind() {
    for (target, name, message) in [
        (0, "turn", "role"),
        (101, "turn", "outside"),
        (1, "pan", "role"),
        (1, "unknown", "property"),
    ] {
        let mut rig = rotating(180.);
        rig.track(target, name, vec3(DVec3::ZERO), vec3(DVec3::Y));
        assert!(rig.compile(2).err().unwrap().contains(message));
    }
    let mut rig = rotating(180.);
    rig.track(1, "turn", vec3(DVec3::ZERO), vec3(DVec3::X));
    rig.tracks[1].1.id = rig.tracks[0].1.id;
    assert!(rig.compile(2).err().unwrap().contains("Duplicate"));
    let mut rig = rotating(180.);
    rig.track(1, "turn", vec3(DVec3::ZERO), ParamValue::Float(2.));
    assert!(rig.compile(2).err().unwrap().contains("endpoint"));
}

#[test]
fn latest_end_is_held_even_if_an_inner_clip_started_later() {
    let mut rig = rotating(180.);
    rig.track(1, "turn", v(0., 10., 0.), v(0., 30., 0.));
    rig.tracks[1].1.start = NS / 4;
    rig.tracks[1].1.length = NS / 2;
    let graph = rig.compile(2).unwrap();
    let child = graph.index(uuid(2)).unwrap();
    close(at(&graph, NS + 1).world[child].origin, DVec3::new(8., 0., 0.));
    close(at(&graph, 0).world[child].origin, DVec3::new(12., 0., 0.));
}

#[test]
fn scaled_rotation_uses_right_handed_xyz_and_local_bounds_centers() {
    let graph = rotating(0.).compile(2).unwrap();
    let i = graph.index(uuid(2)).unwrap();
    let spatial = graph.rows()[i].spatial.as_ref().unwrap();
    let edits = Values::from([
        (spatial.rotation, v(90., 90., 90.)),
        (spatial.center, v(1., 0., 0.)),
        (spatial.scale, ParamValue::Float(2.)),
        (spatial.pivot.unwrap(), v(0., 0., 1.)),
    ]);
    let pose = graph.sample(key(0), &Values::new(), &edits).unwrap();
    // XYZ sends X to -Z and Z to X. The local pin at +Z stays at (12,0,0).
    close(pose.world[i].point(DVec3::Z), DVec3::new(12., 0., 0.));
    close(pose.world[i].origin, DVec3::new(10., 0., 0.));
    let bounds = pose.surface_bounds[i].unwrap();
    close(bounds.center(), DVec3::new(10., 0., -2.));
    close(bounds.max - bounds.min, DVec3::new(12., 8., 4.));
}

#[test]
fn scale_tracks_validate_both_endpoints_before_any_frame() {
    let mut rig = Rig::new();
    rig.part(1, 0, DVec3::ZERO, DVec3::ZERO, 1., Surface::Visible);
    let output = &mut rig.geometry.animation.as_mut().unwrap().outputs[0];
    output.path = vec!["scale".parse().unwrap()];
    output.from = vec!["low".parse().unwrap()];
    output.to = vec!["high".parse().unwrap()];
    output.mode = Mode::Linear;
    rig.track(1, "turn", ParamValue::Float(0.5), ParamValue::Float(0.));
    assert!(rig.compile(1).err().unwrap().contains("scale endpoint"));
}

#[test]
fn an_empty_spatial_collection_still_samples_camera_and_global_properties() {
    let mut rig = Rig::new();
    rig.track(0, "speed", ParamValue::Float(2.), ParamValue::Float(4.));
    let graph = rig.compile(1).unwrap();
    let pose = at(&graph, NS / 2);
    assert!(pose.world.is_empty() && pose.draw_rows.is_empty());
    assert_eq!(scalar(&pose.fields, graph.uniforms()[3]).unwrap(), 3.);
}

#[test]
fn draw_columns_follow_declaration_order_and_guide_identity_stays_local() {
    let mut rig = rotating(180.);
    rig.geometry.columns.rotate_right(1);
    rig.part(3, 0, DVec3::Y, DVec3::ZERO, 3., Surface::Visible);
    let graph = rig.compile(2).unwrap();
    let empty = Values::new();
    let frame = graph.draw(key(NS / 2), &empty, &empty).unwrap();
    assert_eq!(frame.ids, [uuid(2), uuid(3)]);
    assert_eq!(frame.rows.len(), 8);
    assert_eq!(frame.rows[0], [2., 4., 6., 0.]);
    assert_eq!(frame.rows[1], [10., 0., -2., 0.]);
    let q = std::f32::consts::FRAC_1_SQRT_2;
    assert_eq!(frame.rows[2], [0., q, 0., q]);
    assert_eq!(frame.rows[3], [1., 0., 0., 0.]);
    assert_eq!(frame.rows[7], [3., 0., 0., 0.]);
    let guides = frame.guide_input();
    assert_eq!(guides.as_object().unwrap().len(), 2);
    assert_eq!(guides["uniforms"].as_array().unwrap().len(), 4);
    assert_eq!(guides["rows"], serde_json::json!([&frame.rows[..4], &frame.rows[4..]]));
    let child = graph.rows()[graph.index(uuid(2)).unwrap()].spatial.as_ref().unwrap();
    let override_draw = Values::from([(child.drawable, ParamValue::Bool(false))]);
    let filtered = graph.draw(key(NS / 2), &empty, &override_draw).unwrap();
    assert_eq!(filtered.ids, [uuid(3)]);
    assert_eq!(filtered.rows, frame.rows[4..]);
    for value in [f64::MAX, f64::MIN_POSITIVE] {
        let scale = Values::from([(child.scale, ParamValue::Float(value))]);
        assert!(graph.draw(key(0), &empty, &scale).is_err());
    }
}

#[test]
fn a_visibility_track_can_add_a_surface_without_uploading_its_empty_parent() {
    let mut rig = Rig::new();
    rig.part(1, 0, DVec3::ZERO, DVec3::ZERO, 1., Surface::Hidden);
    rig.part(2, 1, DVec3::X, DVec3::ZERO, 1., Surface::Hidden);
    let output = &mut rig.geometry.animation.as_mut().unwrap().outputs[0];
    output.path = vec!["visible".parse().unwrap()];
    output.mode = Mode::Step;
    rig.track(2, "turn", ParamValue::Bool(false), ParamValue::Bool(true));
    let graph = rig.compile(2).unwrap();
    let empty = Values::new();
    for (time, visible) in [(0, false), (NS * 3 / 4, true), (NS / 4, false)] {
        let frame = graph.draw(key(time), &empty, &empty).unwrap();
        assert_eq!(graph.capacity(&frame.pose), 1);
        assert_eq!(frame.rows.len(), if visible { 4 } else { 0 });
        assert_eq!(frame.ids.first().copied(), visible.then(|| uuid(2)));
    }
}
