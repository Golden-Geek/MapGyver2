use super::*;
use crate::media::particle::optical::analysis;
use golden_core::node::{Node, NodeId, NodeUuid};
use golden_core::parameter::{NodeReference, ParamValue, ParameterEventBehaviour};
use golden_video::plan::RenderOperation;

fn object(engine: &mut AppEngine, scene: ChannelReference, kind: &str) -> NodeId {
    let owner = engine.node_id_by_uuid(scene.media.0).unwrap();
    let parent = engine
        .process_tree_snapshot()
        .find_child_by_decl_id(owner, "particle_scene")
        .unwrap();
    let ack = apply_project_intent(
        engine,
        UiEditIntent::CreateUserItem {
            parent,
            node_type: format!("mapgyver.particle.{kind}"),
            label: None,
            initial_params: vec![],
        },
    );
    assert!(ack.success, "{ack:?}");
    ack.created_node.unwrap().node_id
}

fn write(engine: &mut AppEngine, object: NodeId, key: &str, value: ParamValue) {
    let tree = engine.process_tree_snapshot();
    let flow = tree.find_child_by_decl_id(object, "flow").unwrap();
    let node = tree
        .child_ids(flow)
        .into_iter()
        .find(|&id| {
            engine
                .nodes
                .get(id)
                .is_some_and(|node| node.node_data().meta.decl_id.0.rsplit('/').next() == key.rsplit('/').next())
        })
        .unwrap_or_else(|| panic!("missing Optical Flow parameter {key}"));
    let ack = apply_project_intent(
        engine,
        UiEditIntent::SetParam {
            node,
            value,
            behaviour: ParameterEventBehaviour::Append,
        },
    );
    assert!(ack.success, "{ack:?}");
}

#[test]
fn particle_optical_consumers_share_one_analysis_per_pair_and_keep_its_identity_on_edit() {
    let mut engine = engine();
    let motion = create(&mut engine, MediaKind::SolidColor);
    let depth = create(&mut engine, MediaKind::SolidColor);
    let first = create(&mut engine, MediaKind::ParticleSystem);
    let second = create(&mut engine, MediaKind::ParticleSystem);
    for channel in [motion, depth, first, second] {
        resize(&mut engine, channel, 64);
    }
    let emitter = object(&mut engine, first, "optical_emitter");
    let force = object(&mut engine, first, "optical_force");
    let other = object(&mut engine, second, "optical_force");
    let reference = |uuid: NodeUuid| ParamValue::Reference(NodeReference::new(uuid));
    for node in [emitter, force, other] {
        write(&mut engine, node, "flow/texture", reference(motion.media.0));
        write(&mut engine, node, "flow/depth_texture", reference(depth.channel.0));
    }

    let renderer = renderer();
    let mut observations = renderer.source_observations();
    observations.gpu_procedures = true;
    let mut next = PreviewLayout::RESERVED_TEXTURES;
    let mut prepare = |engine: &AppEngine, previous: &HashMap<_, _>| {
        let capture = capture_channels(engine, &[first, second], 8).unwrap();
        let particles = prepare_particles(&capture, &[first, second]);
        let worker_demand = derived::ordered(&capture, &[first, second], 32, 32, 16, |_| (0, 0)).unwrap();
        assert!(
            worker_demand.references.contains(&motion),
            "the flow must wake its source worker"
        );
        let routes = [
            ChannelRoute {
                channel: first,
                output: OutputId::new(1).unwrap(),
            },
            ChannelRoute {
                channel: second,
                output: OutputId::new(2).unwrap(),
            },
        ];
        plan::build(
            &capture,
            plan::Targets {
                screens: &[],
                routes: &routes,
                preview: None,
            },
            plan::Previous {
                channels: previous,
                screens: &Default::default(),
                preview_images: &Default::default(),
            },
            &mut next,
            config().plan_limits,
            plan::Sources {
                observations: &observations,
                colors: &Default::default(),
                pictures: None,
                particles: Some(&particles),
                #[cfg(native_d3d11)]
                shaders: None,
                #[cfg(feature = "video-files")]
                videos: None,
                calibration: &mut Default::default(),
            },
        )
        .unwrap()
    };
    let count = |plan: &plan::Prepared| {
        plan.submission
            .plan
            .passes
            .iter()
            .filter(|pass| matches!(pass.operation, RenderOperation::Procedure(_)))
            .count()
    };
    let initial = prepare(&engine, &Default::default());
    assert_eq!(count(&initial), 3, "two scenes plus one shared field");
    assert!(
        !initial.entries.contains_key(&depth),
        "2D must not demand the authored depth map"
    );
    let (key, target) = initial.entries[&first].optical_flows[0];
    assert_eq!(initial.entries[&second].optical_flows[0], (key, target));
    assert_eq!(
        key.inputs,
        analysis::Inputs {
            motion: initial.entries[&motion].target,
            depth: None
        }
    );

    write(&mut engine, emitter, "flow/sensitivity", ParamValue::Float(0.9));
    write(&mut engine, force, "flow/mode", ParamValue::Enum("3D".into()));
    let edited = prepare(&engine, &initial.entries);
    assert_eq!(count(&edited), 4, "3D adds one shared depth-aware variant");
    assert!(edited.entries[&first].optical_flows.contains(&(key, target)));
    assert_eq!(edited.entries[&second].optical_flows, [(key, target)]);
    assert!(
        edited.entries[&first]
            .optical_flows
            .iter()
            .any(|(key, _)| key.inputs.depth == Some(edited.entries[&depth].target))
    );
    assert_eq!(edited.entries[&first].target, initial.entries[&first].target);

    close(renderer);
}
