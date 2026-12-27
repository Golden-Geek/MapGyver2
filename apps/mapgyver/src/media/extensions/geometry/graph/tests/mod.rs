use super::*;
use crate::{
    media::{
        capture::{CaptureTime, CapturedChannels, ExportSample, capture_channels_with_time, capture_export_channels},
        extensions::{CapturedSource, edits, spatial_scene},
        protocol::{ChannelReference, MEDIA_NAMESPACE, MEDIA_OPERATION, MediaEdit, MediaId, SizePolicy},
        rendering,
    },
    preview::browser::drafts,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use golden_core::{
    app::{ProjectLifecycle, create_new_project_engine, ensure_preferences_defaults, prepare_engine_for_runtime},
    extensions::{ArchiveLimits, PackageArtifact, PackageStore},
    node::{NodeReference, NodeUuid},
    parameter::ParameterEventBehaviour,
    ui_sync::{UiEditIntent, UiProjectFileSpec},
};
use golden_time::{PlaybackRate, ShowPosition, SystemClock, TimeAuthority};
use golden_timeline::nodes::CLIP_LAYER;
use golden_video::procedure::ProcedureFrameParameters;
use serde_json::{Value, json};
use std::sync::atomic::AtomicBool;
mod assembly;
mod generation;
mod nested;
#[cfg(browser_preview)]
mod proposal;

include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/media-source/types.rs"
));

fn package(node_hierarchy: bool) -> PackageArtifact {
    let mut source: Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/media-source/rig.json"
    )))
    .unwrap();
    let data = source.as_object_mut().unwrap();
    let mut generation = data.remove("generation").unwrap();
    generation["frameGuides"] = json!(false);
    generation["referenceImages"] = json!(true);
    generation["repairs"] = json!(true);
    data["geometry"]["views"][1]
        .as_object_mut()
        .unwrap()
        .remove("resolveWhen");
    let mut camera = source.clone();
    camera["label"] = json!("Camera");
    camera["renderer"] = json!("background");
    camera.as_object_mut().unwrap().remove("timeline");
    camera.as_object_mut().unwrap().remove("proposals");
    for key in ["collection", "spatial", "animation"] {
        camera["geometry"].as_object_mut().unwrap().remove(key);
    }
    camera["geometry"]["columns"] = json!([]);
    camera["geometry"]["instancesPerRow"] = json!(1);
    source["editor"] = json!("scene");
    source["generation"] = generation;
    source["geometry"]["optionalUniforms"] = json!([
        {"path":["lens","focus-distance"],"fallback":[5,0,0,0]}
    ]);
    source["proposals"]["operations"]
        .as_array_mut()
        .unwrap()
        .push(json!("rename"));
    source["proposals"]["tools"] = json!([
        {"id":"calibrate","view":"assembly-tools","label":"Calibrate hinge"},
        {"id":"refit","view":"assembly-tools","label":"Review refit"},
        {"id":"clearance","view":"assembly-tools","label":"Check clearance"},
        {"id":"retire","view":"assembly-tools","label":"Retire probes"}
    ]);
    source["proposals"]["reviewMetadata"] = json!(true);
    let policy: crate::media::source_contract::Policy = serde_json::from_value(source["proposals"].clone()).unwrap();
    let mut types = rig_types();
    let fields = types[0]["fields"].as_array_mut().unwrap();
    let lens = fields.iter_mut().find(|f| f["id"] == "lens").unwrap();
    let mut focus_distance = param("focus-distance", ParamValue::Float(5.));
    focus_distance["required"] = json!(false);
    focus_distance["compatibleAddition"] = json!(true);
    lens["definition"]["fields"]
        .as_array_mut()
        .unwrap()
        .push(focus_distance);
    let parts = fields.iter_mut().find(|f| f["id"] == "parts").unwrap();
    if node_hierarchy {
        let spatial = source["geometry"]["spatial"].as_object_mut().unwrap();
        spatial.remove("parent");
        spatial.insert("nodeHierarchy".into(), json!(true));
        let definition = parts["definition"].as_object_mut().unwrap();
        definition.remove("folderDepth");
        definition.insert("rowDepth".into(), json!(8));
        definition
            .get_mut("fields")
            .unwrap()
            .as_array_mut()
            .unwrap()
            .retain(|field| field["id"] != "parent");
    }
    parts["definition"]["fields"].as_array_mut().unwrap().push(folder(
        "socket",
        vec![param("link", ParamValue::Reference(NodeReference::empty()))],
    ));
    fields.push(param("bookmark", ParamValue::Reference(NodeReference::empty())));
    for (key, id) in [("eyeParent", "eye-parent"), ("targetParent", "target-parent")] {
        fields.push(param(id, ParamValue::Reference(NodeReference::empty())));
        source["geometry"]["camera"][key] = json!([id]);
    }
    fields.push(param("target-bounds", ParamValue::Bool(false)));
    source["geometry"]["camera"]["targetBounds"] = json!(["target-bounds"]);
    let manifest = json!({
        "format":"golden.package/1","sdkAbi":1,"id":"lab.rig","name":"Inspection","version":"1.0.0",
        "requires":[{"id":"mapgyver.media.source","major":2,"minMinor":if node_hierarchy { 23 } else { 6 }},{"id":"golden.video.triangles","major":1,"minMinor":1}],
        "permissions":[
            {"kind":"gpu","scope":"triangles","required":true},
            {"kind":"aiGeneration","scope":"plan","required":false},
            {"kind":"service","scope":"plan","required":true},
            {"kind":"projectRead","scope":"assembly-tools","required":false},
            {"kind":"command","scope":"assembly-tools","required":false},
            {"kind":"projectWrite","scope":"assembly-tools","required":false}
        ],
        "authoredTypes":types,
        "behavior":"behavior.js",
        "publishes":[generation::motion()],
        "usesServices":[{"owner":"lab.rig","key":"lab.rig.plan@1",
            "methods":["preflight","prepare","finish","compose-generation"]}],
        "publishesServices":[generation::service(&policy)],
        "views":[
            {"id":"assembly-tools","label":"Inspection tools","target":"lab.rig:settings","module":"ui/tools.js"},
            {"id":"scene","label":"3D Editor","target":"lab.rig:settings","module":"ui/guide.js","category":"3D"}
        ],
        "contributes":[
            {"id":"lens","contract":"mapgyver.media.source","major":2,"kind":"contribute","data":camera},
            {"id":"background","contract":"golden.video.triangles","major":1,"kind":"contribute","execution":"video",
             "permissions":[{"kind":"gpu","scope":"triangles"}],"data":{"program":"camera.json"}},
            {"id":"source","contract":"mapgyver.media.source","major":2,"kind":"contribute","data":source},
            {"id":"draw","contract":"golden.video.triangles","major":1,"kind":"contribute","execution":"video",
             "permissions":[{"kind":"gpu","scope":"triangles"}],"data":{"program":"draw.json"}}
        ]
    });
    let assets = [
        (
            "behavior.js".parse().unwrap(),
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/media-source/rig-generation.js"
            ))
            .to_vec(),
        ),
        (
            "ui/tools.js".parse().unwrap(),
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/extensions/inspection-rig/ui/tools.js"
            ))
            .to_vec(),
        ),
        (
            "ui/guide.js".parse().unwrap(),
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/extensions/inspection-rig/ui/guide.js"
            ))
            .to_vec(),
        ),
        (
            "camera.json".parse().unwrap(),
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/extensions/inspection-rig/camera.json"
            ))
            .to_vec(),
        ),
        (
            "camera.wgsl".parse().unwrap(),
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/extensions/inspection-rig/camera.wgsl"
            ))
            .to_vec(),
        ),
        (
            "draw.json".parse().unwrap(),
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/extensions/inspection-rig/draw.json"
            ))
            .to_vec(),
        ),
        (
            "draw.wgsl".parse().unwrap(),
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/extensions/inspection-rig/draw.wgsl"
            ))
            .to_vec(),
        ),
    ];
    PackageArtifact::pack(
        serde_json::from_value(manifest).unwrap(),
        assets.into(),
        ArchiveLimits::default(),
    )
    .unwrap()
}

struct Rig {
    host: ProductionRuntime<AppNode>,
    _profile: tempfile::TempDir,
    media: NodeId,
    panel: NodeId,
    panel_id: NodeUuid,
    camera: ChannelReference,
    depth: ChannelReference,
    color: ChannelReference,
}

impl Rig {
    fn request(&self, snapshot: &Value, action: Value) -> UiEditIntent {
        UiEditIntent::InvokeAppOperation {
            namespace: MEDIA_NAMESPACE.into(),
            operation: "editSpatialGraph".into(),
            payload: json!({"media":self.color.media,"guard":snapshot["guard"],"at":snapshot["at"],"action":action}),
        }
    }

    fn apply(&self, action: Value) {
        self.edit(self.request(&self.snapshot(), action));
    }

    fn reject(&self, snapshot: &Value, action: Value) {
        let before = self.snapshot();
        let ack = self
            .host
            .apply_ui_transaction(self.request(snapshot, action), None)
            .unwrap()
            .acknowledgement;
        assert!(!ack.success, "{ack:?}");
        assert_eq!(before, self.snapshot());
    }

    fn new() -> Self {
        Self::with_node_hierarchy(false)
    }

    fn with_node_hierarchy(node_hierarchy: bool) -> Self {
        let profile = tempfile::tempdir().unwrap();
        let mut engine = create_new_project_engine::<AppNode>().unwrap();
        ensure_preferences_defaults(
            &mut engine,
            AppNode::preferences_tree(profile.path().display().to_string()),
        );
        prepare_engine_for_runtime(&mut engine).unwrap();
        let host = ProductionRuntime::with_extension_store(
            engine,
            UiProjectFileSpec::default(),
            Some(PackageStore::open(profile.path(), ArchiveLimits::default()).unwrap()),
        )
        .unwrap();
        let extensions = host.extensions();
        let selection = extensions
            .stage(package(node_hierarchy).archive_bytes().to_vec())
            .unwrap();
        extensions
            .activate_local(&selection, host.extension_registry().epoch())
            .unwrap();
        let apply = |intent| {
            let ack = host.apply_ui_transaction(intent, None).unwrap().acknowledgement;
            assert!(ack.success, "{ack:?}");
            ack
        };
        let add = |parent, kind: &str| {
            apply(UiEditIntent::CreateUserItem {
                parent,
                node_type: kind.into(),
                label: None,
                initial_params: vec![],
            })
            .created_node
            .unwrap()
            .node_id
        };
        let child = |parent, key: &str| {
            let graph = host.read_model().current_snapshot();
            let children = &graph.nodes.iter().find(|n| n.node_id == parent).unwrap().children;
            graph
                .nodes
                .iter()
                .find(|n| children.contains(&n.node_id) && n.decl_id.0 == key)
                .unwrap_or_else(|| panic!("Missing {key}"))
                .node_id
        };
        let id = |node| {
            host.read_model()
                .current_snapshot()
                .nodes
                .iter()
                .find(|n| n.node_id == node)
                .unwrap()
                .uuid
        };
        let set = |parent, name: &str, value| {
            apply(UiEditIntent::SetParam {
                node: child(parent, name),
                value,
                behaviour: ParameterEventBehaviour::Append,
            });
        };
        let manager = host
            .read_model()
            .current_snapshot()
            .nodes
            .iter()
            .find(|n| n.node_type == "mapgyver.media.manager")
            .unwrap()
            .node_id;
        let lens = add(manager, "blueprint::extensions::lab.rig:lens");
        let camera = ChannelReference {
            media: MediaId(id(lens)),
            channel: ChannelId(id(child(child(lens, "channels"), "view/color"))),
        };
        set(
            child(child(child(lens, "parameters"), "extension_settings"), "lens"),
            "eye",
            ParamValue::Vec3(0., 0., -5.),
        );
        let media = add(manager, "blueprint::extensions::lab.rig:source");
        let channel = |name| ChannelReference {
            media: MediaId(id(media)),
            channel: ChannelId(id(child(child(media, "channels"), name))),
        };
        let depth = channel("view/depth");
        let color = channel("view/color");
        let settings = child(child(media, "parameters"), "extension_settings");
        set(child(settings, "lens"), "eye", ParamValue::Vec3(0., 0., -5.));
        set(child(settings, "lens"), "angle", ParamValue::Float(45.));
        let parts = child(settings, "parts");
        let pivot = add(parts, "golden.extension.row");
        let panel = add(if node_hierarchy { pivot } else { parts }, "golden.extension.row");
        let panel_id = id(panel);
        set(pivot, "position", ParamValue::Vec3(1., 0., 0.));
        if !node_hierarchy {
            set(panel, "parent", ParamValue::Reference(NodeReference::new(id(pivot))));
        }
        set(panel, "pivot", ParamValue::Vec3(-1., 0., 0.));
        set(panel, "dimensions", ParamValue::Vec3(2., 2., 0.1));
        set(panel, "visible", ParamValue::Bool(true));
        let layer = add(child(media, "timeline"), CLIP_LAYER.node_type);
        let clip = add(layer, CLIP);
        let track = add(
            child(child(clip, "extension_settings"), "tracks"),
            "golden.extension.row",
        );
        set(track, "target", ParamValue::Reference(NodeReference::new(panel_id)));
        set(track, "end", ParamValue::Vec3(0., 180., 0.));
        Self {
            host,
            _profile: profile,
            media,
            panel,
            panel_id,
            camera,
            depth,
            color,
        }
    }

    fn edit(&self, intent: UiEditIntent) {
        let ack = self.host.apply_ui_transaction(intent, None).unwrap().acknowledgement;
        assert!(ack.success, "{ack:?}");
    }
    fn snapshot(&self) -> Value {
        let media = self.media;
        self.host
            .capture_app(move |engine| spatial_scene(engine, &json!({"media":media})))
            .unwrap()
            .unwrap()
    }
    fn export(&self, reference: ChannelReference, position: u64) -> Source {
        let capture = self
            .host
            .capture_app(move |engine| {
                capture_export_channels(
                    engine,
                    reference,
                    4,
                    ExportSample {
                        take: uuid::Uuid::new_v4(),
                        position,
                    },
                )
            })
            .unwrap()
            .unwrap();
        source(&capture, reference)
    }
    fn hide(&self) {
        let panel = self.panel;
        let node = self
            .host
            .capture_app(move |engine| {
                children(engine, panel)
                    .find(|n| n.node_data().meta.decl_id.0 == "visible")
                    .unwrap()
                    .id()
            })
            .unwrap();
        self.edit(UiEditIntent::SetParam {
            node,
            value: ParamValue::Bool(false),
            behaviour: ParameterEventBehaviour::Append,
        });
    }
}
fn source(capture: &CapturedChannels, reference: ChannelReference) -> Source {
    let channel = capture.channels.iter().find(|c| c.reference == reference).unwrap();
    match &channel.extension_source {
        Some(CapturedSource::Geometry(source)) => source.clone(),
        Some(CapturedSource::Failed(message)) => panic!("{message}"),
        _ => panic!("missing geometry"),
    }
}

fn assert_pin(values: &[[f32; 4]]) {
    assert_eq!(values.len(), 4);
    let origin = glam::Vec4::from_array(values[0]).truncate();
    let q = glam::Quat::from_array(values[1]);
    let pin = origin + q * (glam::Vec3::NEG_X * values[2][0]);
    assert!(pin.abs_diff_eq(glam::Vec3::X, 1e-5), "{pin:?}");
}

fn close(actual: &Value, expected: [f64; 3]) {
    for (i, n) in expected.into_iter().enumerate() {
        assert!(
            (actual[i].as_f64().unwrap() - n).abs() < 1e-8,
            "{actual} != {expected:?}"
        );
    }
}

#[test]
fn world_handles_invert_parent_and_group_updates_into_one_undo() {
    let rig = Rig::new();
    let before = rig.snapshot();
    let pivot = &before["graph"][0]["id"];
    let panel = rig.panel_id;
    rig.apply(json!({"kind":"transform","row":pivot,"rotation":[0,0,90],"scale":2}));
    let mut start = rig.snapshot();
    rig.edit(UiEditIntent::BeginEdit {
        client_edit_id: "handle".into(),
        label: Some("Move".into()),
    });
    for x in [2, 3] {
        rig.edit(rig.request(&start, json!({"kind":"transform","row":panel,"position":[x,4,0]})));
        start = rig.snapshot();
    }
    rig.edit(UiEditIntent::EndEdit {
        client_edit_id: "handle".into(),
    });
    close(&rig.snapshot()["graph"][1]["pin"], [3., 4., 0.]);
    rig.edit(UiEditIntent::Undo);
    close(&rig.snapshot()["graph"][1]["pin"], [1., 0., 0.]);
    rig.apply(json!({"kind":"transform","row":panel,"scale":3,"rotation":[0,0,30]}));
    let moved = rig.snapshot();
    let row = &moved["graph"][1];
    close(&row["angles"], [0., 0., 30.]);
    assert_eq!(row["scale"], 3.);
    rig.apply(json!({"kind":"pivot","row":panel,"point":[-2,3,1]}));
    let adjusted = rig.snapshot();
    close(&adjusted["graph"][1]["pin"], [-2., 3., 1.]);
    close(
        &adjusted["graph"][1]["origin"],
        serde_json::from_value(row["origin"].clone()).unwrap(),
    );
    let media = rig.media;
    for (field, value) in [
        ("eye-parent", ParamValue::Reference(NodeReference::new(panel))),
        (
            "target-parent",
            ParamValue::Reference(NodeReference::new(serde_json::from_value(pivot.clone()).unwrap())),
        ),
        ("target-bounds", ParamValue::Bool(true)),
    ] {
        let node = rig
            .host
            .capture_app(move |engine| {
                let settings = crate::media::extensions::settings_node(engine, media).unwrap();
                children(engine, settings)
                    .find(|n| n.node_data().meta.decl_id.0 == field)
                    .unwrap()
                    .id()
            })
            .unwrap();
        rig.edit(UiEditIntent::SetParam {
            node,
            value,
            behaviour: ParameterEventBehaviour::Append,
        });
    }
    close(
        &rig.snapshot()["guides"]["target"],
        serde_json::from_value(row["origin"].clone()).unwrap(),
    );
    rig.apply(json!({"kind":"camera","eye":[0,1,-6],"target":[0,1,0]}));
    close(&rig.snapshot()["guides"]["eye"], [0., 1., -6.]);
    close(&rig.snapshot()["guides"]["target"], [0., 1., 0.]);
}

#[test]
fn reparent_preserves_the_sampled_hinge_or_keeps_local_and_rejects_stale_or_invalid_actions() {
    let rig = Rig::new();
    let panel = rig.panel_id;
    let initial = rig.snapshot();
    let pivot = &initial["graph"][0]["id"];
    let detach = |mode: &str| json!({"kind":"reparent","row":panel,"parent":null,"mode":mode,"confirmPathChange":true});
    rig.reject(
        &initial,
        json!({"kind":"reparent","row":panel,"parent":null,"mode":"world"}),
    );
    rig.reject(
        &initial,
        json!({"kind":"reparent","row":pivot,"parent":panel,"mode":"local","confirmPathChange":true}),
    );
    rig.reject(&initial, detach("path"));
    rig.reject(
        &initial,
        json!({"kind":"transform","row":panel,"scale":0,"position":[2,1,0]}),
    );
    rig.reject(&initial, json!({"kind":"transform","row":rig.camera.media,"scale":2}));
    let mut stale = initial.clone();
    stale["at"] = json!("500000000");
    rig.reject(&stale, detach("world"));
    rig.apply(detach("local"));
    close(&rig.snapshot()["graph"][1]["pin"], [0., 0., 0.]);
    rig.reject(&initial, detach("world"));
    rig.edit(UiEditIntent::Undo);
    rig.apply(json!({"kind":"transform","row":pivot,"rotation":[0,0,90],"scale":2}));
    let media = rig.media;
    let position = rig
        .host
        .capture_app(move |engine| {
            let timeline = sequence::sequence_node(engine, media).unwrap();
            children(engine, timeline.id())
                .find(|n| n.node_data().meta.decl_id.0 == "position_ms")
                .unwrap()
                .id()
        })
        .unwrap();
    rig.edit(UiEditIntent::SetParam {
        node: position,
        value: ParamValue::Float(500.),
        behaviour: ParameterEventBehaviour::Append,
    });
    let before = rig.export(rig.color, 500_000_000);
    assert_pin(&before.data.values);
    rig.apply(detach("world"));
    assert!(rig.snapshot()["graph"][1]["parent"].is_null());
    let after = rig.export(rig.color, 500_000_000);
    for (a, b) in before
        .data
        .values
        .iter()
        .flatten()
        .zip(after.data.values.iter().flatten())
    {
        assert!((a - b).abs() < 1e-5, "{a} != {b}");
    }
    for at in [0, 250_000_000, 500_000_000, 750_000_000] {
        assert_pin(&rig.export(rig.depth, at).data.values);
    }
    rig.edit(UiEditIntent::Undo);
    assert_eq!(&rig.snapshot()["graph"][1]["parent"], pivot);
    assert_pin(&rig.export(rig.color, 500_000_000).data.values);
}

#[test]
fn installed_graph_shares_views_and_keeps_the_hinge_pinned_during_recording_and_export() {
    if let Some(path) = std::env::var_os("MAPGYVER_TEST_RIG_ARCHIVE") {
        std::fs::write(path, package(false).archive_bytes()).unwrap();
    }
    let rig = Rig::new();
    let camera = rig.export(rig.camera, 0).prepare(&rig.host).unwrap();
    assert!(!camera.has_input() && !camera.empty());
    assert_eq!(camera.source.data.instances, 1);
    assert_eq!(camera.source.data.parameters[4][1], 0.);
    let snapshot = rig.snapshot();
    assert_eq!(snapshot["reviewView"], "color");
    assert_eq!(snapshot["graph"].as_array().unwrap().len(), 2);
    assert_eq!(snapshot["targets"].as_array().unwrap().len(), 1);
    assert_eq!(snapshot["guides"]["items"][0]["id"], json!(rig.panel_id));
    let media = rig.media;
    let position = rig
        .host
        .capture_app(move |engine| {
            let timeline = sequence::sequence_node(engine, media).unwrap();
            children(engine, timeline.id())
                .find(|n| n.node_data().meta.decl_id.0 == "position_ms")
                .unwrap()
                .id()
        })
        .unwrap();
    rig.edit(UiEditIntent::SetParam {
        node: position,
        value: ParamValue::Float(500.),
        behaviour: ParameterEventBehaviour::Append,
    });
    assert_eq!(rig.snapshot()["at"], "500000000");
    let time = TimeAuthority::new(SystemClock::new(), ShowPosition::from_nanos(0), PlaybackRate::NORMAL)
        .unwrap()
        .sample()
        .unwrap();
    let refs = [rig.depth, rig.color];
    let channels = rig
        .host
        .capture_app(move |engine| capture_channels_with_time(engine, &refs, 4, CaptureTime::Recording(time), &[]))
        .unwrap()
        .unwrap();
    let depth = source(&channels, rig.depth).prepare(&rig.host).unwrap();
    let color = source(&channels, rig.color).prepare(&rig.host).unwrap();
    assert!(depth.shares_owner(&color));
    assert_eq!(depth.source.view, 0);
    assert_eq!(color.source.view, 1);
    assert_eq!(color.source.data.values[0], [2., 0., 0., 0.]);
    let motion = color.source.motion.as_ref().unwrap();
    let (descriptor, stream) = color.texture.unwrap();
    assert_eq!(descriptor.extent, Extent2D::new(4, 1).unwrap());
    for at in [0, 250_000_000, 500_000_000, 750_000_000, 125_000_000] {
        let export = rig.export(rig.color, at);
        assert_pin(&export.data.values);
        if at == 500_000_000 {
            assert!((export.data.values[0][2] + 1.).abs() < 1e-5);
        }
        let instant = time
            .at_monotonic(golden_time::MonotonicTime::from_nanos(time.monotonic().as_nanos() + at))
            .unwrap();
        let mut parameters = color.source.data.parameters.to_vec();
        parameters[4][0] = 1.;
        motion.apply(instant, &mut parameters);
        assert_eq!(parameters[4], [1., 1., 2., 0.]);
        let frame = stream.sample_at(instant).unwrap().image.unwrap();
        let floats = frame
            .pixels()
            .chunks_exact(4)
            .map(|p| f32::from_le_bytes(p.try_into().unwrap()));
        for (x, y) in floats.zip(export.data.values.iter().flatten()) {
            assert!((x - y).abs() < 1e-4, "{at} {x} != {y}");
        }
    }
    rig.hide();
    assert!(rig.snapshot()["targets"].as_array().unwrap().is_empty());
    assert_eq!(rig.export(rig.color, 0).data.instances, 0);
    rig.edit(UiEditIntent::Undo);
    assert_pin(&rig.export(rig.color, 500_000_000).data.values);
}

#[test]
#[ignore = "requires a desktop rendering adapter"]
fn installed_depth_and_review_render_the_same_pin_with_different_views_and_sizes() {
    let rig = Rig::new();
    let media = rig.color.media;
    let extent = Extent2D::new(320, 180).unwrap();
    let camera = rig.export(rig.camera, 0).prepare(&rig.host).unwrap();
    let images = drafts::render(
        &rig.host,
        |limits| rendering::stage_plan(rig.camera.media, &[camera], extent, limits),
        extent,
        || Ok(()),
    )
    .unwrap();
    let image = image::load_from_memory(&STANDARD.decode(&images[0]).unwrap())
        .unwrap()
        .to_rgb8();
    assert!(image.pixels().all(|p| p[1] > 200 && p[0] < 30));
    let frames = [rig.depth, rig.color].map(|view| rig.export(view, 500_000_000).prepare(&rig.host).unwrap());
    assert!(frames[0].shares_owner(&frames[1]));
    let images = drafts::render(
        &rig.host,
        |limits| {
            let plan = rendering::stage_plan(media, &frames, extent, limits)?;
            assert_eq!(plan.external_textures.len(), 1);
            assert_eq!(plan.passes.len(), 3);
            Ok(plan)
        },
        extent,
        || Ok(()),
    )
    .unwrap();
    let check = |encoded: &str, w: u32, h: u32, channel: usize| {
        let image = image::load_from_memory(&STANDARD.decode(encoded).unwrap())
            .unwrap()
            .to_rgb8();
        assert_eq!(image.dimensions(), (w, h));
        let color = image.get_pixel(w * 5 / 8, h / 2);
        assert!(color[channel] > 180 && color[2 - channel] < 55, "{color:?}");
        let mut pixels = 0;
        let mut total = (0., 0.);
        for (x, y, p) in image.enumerate_pixels() {
            if p[channel] > 128 && p[2 - channel] < 100 {
                total.0 += x as f64 + 0.5;
                total.1 += y as f64 + 0.5;
                pixels += 1;
            }
        }
        assert!(pixels > 30);
        let x = total.0 / pixels as f64;
        let y = total.1 / pixels as f64;
        eprintln!("{w}x{h} channel {channel}, projected pin ({x:.2}, {y:.2})");
        assert!((x - w as f64 * 0.625).abs() <= 1. && (y - h as f64 * 0.5).abs() <= 1.);
    };
    check(&images[0], 320, 180, 2);
    check(&images[1], 320, 180, 0);
    for (w, h) in [(384, 256), (608, 342)] {
        let extent = Extent2D::new(w, h).unwrap();
        rig.edit(UiEditIntent::InvokeAppOperation {
            namespace: MEDIA_NAMESPACE.into(),
            operation: MEDIA_OPERATION.into(),
            payload: serde_json::to_value(MediaEdit::ConfigureMediaResolution {
                media,
                size: SizePolicy::Fixed { extent },
            })
            .unwrap(),
        });
        let snapshot = rig.snapshot();
        for at in [0, 500_000_000, 750_000_000] {
            let frame = edits::review::freeze(
                &rig.host,
                media,
                snapshot["guard"].clone(),
                Some(at),
                &AtomicBool::new(false),
            )
            .unwrap();
            assert_eq!(frame["reviewView"], "color");
            assert_eq!(frame["guides"]["items"][0]["id"], json!(rig.panel_id));
            assert_eq!(frame["targets"][0]["id"], json!(rig.panel_id));
            check(frame["image"].as_str().unwrap(), w, h, 0);
        }
    }
    let old = rig.snapshot();
    rig.hide();
    let freeze = |guard| edits::review::freeze(&rig.host, media, guard, Some(0), &AtomicBool::new(false));
    assert!(freeze(old["guard"].clone()).unwrap_err().contains("changed"));
    let frame = freeze(rig.snapshot()["guard"].clone()).unwrap();
    assert_eq!(frame["targets"], json!([]));
    let image = image::load_from_memory(&STANDARD.decode(frame["image"].as_str().unwrap()).unwrap())
        .unwrap()
        .to_rgb8();
    assert!(image.pixels().all(|p| p[0] < 20 && p[2] < 20));
}

#[test]
fn live_transport_samples_the_pin_without_recapturing_the_project() {
    let rig = Rig::new();
    let media = rig.media;
    let play = rig
        .host
        .capture_app(move |engine| {
            let timeline = sequence::sequence_node(engine, media).unwrap();
            children(engine, timeline.id())
                .find(|n| n.node_data().meta.decl_id.0 == "play")
                .unwrap()
                .id()
        })
        .unwrap();
    rig.edit(UiEditIntent::SetParam {
        node: play,
        value: ParamValue::Trigger(),
        behaviour: ParameterEventBehaviour::Append,
    });
    let reference = rig.color;
    let channels = rig
        .host
        .capture_app(move |engine| capture_channels_with_time(engine, &[reference], 4, None, &[]))
        .unwrap()
        .unwrap();
    let frame = source(&channels, reference).prepare(&rig.host).unwrap();
    assert!(frame.source.motion.is_some());
    let stream = frame.texture.unwrap().1;
    let time = TimeAuthority::new(SystemClock::new(), ShowPosition::from_nanos(0), PlaybackRate::NORMAL)
        .unwrap()
        .sample()
        .unwrap();
    let sample = |delta| {
        let at = time
            .at_monotonic(golden_time::MonotonicTime::from_nanos(
                time.monotonic().as_nanos() + delta,
            ))
            .unwrap();
        let image = stream.sample_at(at).unwrap().image.unwrap();
        let rows: Vec<[f32; 4]> = image
            .pixels()
            .chunks_exact(16)
            .map(|p| std::array::from_fn(|i| f32::from_le_bytes(p[i * 4..i * 4 + 4].try_into().unwrap())))
            .collect();
        assert_pin(&rows);
        rows
    };
    let a = sample(0);
    let b = sample(450_000_000);
    assert!((a[0][0] - b[0][0]).abs() > 0.4);
}
