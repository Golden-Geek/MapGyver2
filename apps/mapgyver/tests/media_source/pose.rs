//! Exercise the candidate geometry binding on real package-owned rows and
//! timeline clips in the shipping host. Only registration uses the current
//! source version, with the existing Enamel fixture's triangle program.
use super::{Fixture, rig};
use golden_core::{
    app::{create_new_project_engine, prepare_engine_for_runtime},
    application::ProductionRuntime,
    extensions::{ArchiveLimits, PackageArtifact, PackageStore},
    node::{NodeId, NodeReference},
    parameter::{ParamValue, ParameterEventBehaviour},
    ui_sync::{UiEditIntent, UiProjectFileSpec},
};
use golden_timeline::nodes::{CLIP, CLIP_LAYER};
use mapgyver::{
    app::AppNode,
    media::source_contract::pose::{Clock, Sample, Values},
};
use serde_json::json;

fn archive(f: &Fixture) -> PackageArtifact {
    let manifest = json!({
        "format":"golden.package/1","sdkAbi":1,"id":"lab.rig","name":"Inspection","version":"1.0.0",
        "requires":[{"id":"mapgyver.media.source","major":1,"minMinor":19},{"id":"golden.video.triangles","major":1,"minMinor":1}],
        "permissions":[{"kind":"gpu","scope":"triangles","required":true}],
        "authoredTypes":f.types,
        "contributes":[
            {"id":"source","contract":"mapgyver.media.source","major":1,"kind":"contribute","data":{
                "label":"Inspection","category":"generators","icon":"media","settings":"lab.rig:settings",
                "output":"triangles","renderer":"draw","timeline":f.source["timeline"],
                "geometry":{"views":[{"id":"color","label":"Color","enabled":true}],
                    "uniforms":[["lens","eye"],["lens","target"],["lens","angle"]],
                    "collection":["parts"],"fields":[["scale"],["center"],["position"],["rotation"],["dimensions"]],
                    "instancesPerRow":2}
            }},
            {"id":"draw","contract":"golden.video.triangles","major":1,"kind":"contribute","execution":"video",
             "permissions":[{"kind":"gpu","scope":"triangles"}],"data":{"program":"draw.json"}}
        ]
    });
    let assets = [
        (
            "draw.json".parse().unwrap(),
            include_bytes!("../fixtures/extensions/enamel/draw.json").to_vec(),
        ),
        (
            "draw.wgsl".parse().unwrap(),
            include_bytes!("../fixtures/extensions/enamel/draw.wgsl").to_vec(),
        ),
    ];
    PackageArtifact::pack(
        serde_json::from_value(manifest).unwrap(),
        assets.into(),
        ArchiveLimits::default(),
    )
    .unwrap()
}

#[test]
fn installed_rows_follow_references_after_a_move_and_paused_edit() {
    let f = rig();
    let geometry = f.prepare().unwrap().geometry.unwrap();
    let profile = tempfile::tempdir().unwrap();
    let mut engine = create_new_project_engine::<AppNode>().unwrap();
    prepare_engine_for_runtime(&mut engine).unwrap();
    let runtime = ProductionRuntime::with_extension_store(
        engine,
        UiProjectFileSpec::default(),
        Some(PackageStore::open(profile.path(), ArchiveLimits::default()).unwrap()),
    )
    .unwrap();
    let extensions = runtime.extensions();
    let selection = extensions.stage(archive(&f).archive_bytes().to_vec()).unwrap();
    extensions
        .activate_local(&selection, runtime.extension_registry().epoch())
        .unwrap();
    let apply = |intent| {
        let result = runtime.apply_ui_transaction(intent, None).unwrap().acknowledgement;
        assert!(result.success, "{result:?}");
        result
    };
    let add = |parent: NodeId, kind: &str| {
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
    let child = |parent: NodeId, key: &str| {
        let graph = runtime.read_model().current_snapshot();
        let children = &graph.nodes.iter().find(|n| n.node_id == parent).unwrap().children;
        graph
            .nodes
            .iter()
            .find(|n| children.contains(&n.node_id) && n.decl_id.0 == key)
            .unwrap_or_else(|| panic!("missing {key} under {parent:?}"))
            .node_id
    };
    let id = |node| {
        runtime
            .read_model()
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
    let manager = runtime
        .read_model()
        .current_snapshot()
        .nodes
        .iter()
        .find(|n| n.node_type == "mapgyver.media.manager")
        .unwrap()
        .node_id;
    let media = add(manager, "blueprint::extensions::lab.rig:source");
    let parts = child(child(child(media, "parameters"), "extension_settings"), "parts");
    let a = add(parts, "golden.extension.row");
    let b = add(parts, "golden.extension.row");
    let a_id = id(a);
    let b_id = id(b);
    set(a, "position", ParamValue::Vec3(10., 0., 0.));
    set(b, "position", ParamValue::Vec3(2., 0., 0.));
    set(b, "visible", ParamValue::Bool(true));
    set(b, "parent", ParamValue::Reference(NodeReference::new(a_id)));
    let layer = add(child(media, "timeline"), CLIP_LAYER.node_type);
    let clip = add(layer, CLIP);
    let track = add(
        child(child(clip, "extension_settings"), "tracks"),
        "golden.extension.row",
    );
    set(track, "target", ParamValue::Reference(NodeReference::new(a_id)));
    set(track, "end", ParamValue::Vec3(0., 180., 0.));
    let geometry = std::sync::Arc::new(geometry);
    let compile = || {
        let geometry = geometry.clone();
        runtime
            .capture_app(move |engine| geometry.compile_pose(engine, media, 64))
            .unwrap()
            .unwrap()
    };
    let sample = |graph: &mapgyver::media::source_contract::pose::Compiled| {
        let pose = graph
            .sample(
                Sample {
                    clock: Clock::Paused,
                    at_ns: 500_000_000,
                    view: None,
                },
                &Values::new(),
                &Values::new(),
            )
            .unwrap();
        let index = graph.index(b_id).unwrap();
        assert_eq!(pose.draw_rows, [index]);
        assert_eq!(graph.rows()[index].parent, graph.index(a_id));
        pose.world[index].origin
    };
    let graph = compile();
    let midpoint = glam::DVec3::new(10., 0., -2.);
    assert!(sample(&graph).abs_diff_eq(midpoint, 1e-6));
    let first = graph.rows()[0].node;
    let last = graph.rows()[1].node;
    apply(UiEditIntent::MoveNode {
        node: first,
        new_parent: parts,
        new_prev_sibling: Some(last),
    });
    let reordered = compile();
    assert_eq!(reordered.rows()[0].node, last);
    assert!(sample(&reordered).abs_diff_eq(midpoint, 1e-6));
    set(a, "position", ParamValue::Vec3(20., 0., 0.));
    assert!(sample(&compile()).abs_diff_eq(glam::DVec3::new(20., 0., -2.), 1e-6));
    assert!(sample(&graph).abs_diff_eq(midpoint, 1e-6));
    apply(UiEditIntent::Undo);
    assert!(sample(&compile()).abs_diff_eq(midpoint, 1e-6));
}
