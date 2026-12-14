use super::*;
mod starter;

#[test]
fn built_in_particle_program_matches_the_renderer_abi() {
    default_program().as_ref().unwrap_or_else(|error| panic!("{error}"));
}

#[test]
fn particle_z_forward_basis_keeps_x_right_y_up_and_default_emission_upward() {
    let basis = crate::media::particle::gpu::basis;
    assert_eq!(
        basis(golden_core::parameter::Vec3::new(0.0, 0.0, 0.0)),
        [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]]
    );
    let up = basis(golden_core::parameter::Vec3::new(90.0, 0.0, 0.0))[2];
    assert_eq!(up[1], 1.);
    assert!(up[2].abs() < 1e-6);
}

#[test]
fn linked_particle_hooks_compile_namespaced_spawn_and_force_while_values_use_one_abi() {
    let spawn_id = NodeUuid(uuid::Uuid::new_v4());
    let force_id = NodeUuid(uuid::Uuid::new_v4());
    let definitions: Arc<[Definition]> = vec![
        Definition { id: spawn_id, hook: Hook::Spawn,
            legacy_z: true,
            source: "float helper(float x) { return x * 2.0; }\nvoid spawn(inout Particle p, Context ctx, Parameters inputs) { p.position.y += helper(inputs.width); }".into(),
            fields: Arc::from([("width".into(), ParticleInputType::Float)]),
        },
        Definition { id: force_id, hook: Hook::Force,
            legacy_z: false,
            source: "float helper(float x) { return 1.0 / max(x, .0001); }\nvec3 force(Particle p, Context ctx, Parameters inputs) { vec3 v = inputs.center - p.position; return v * helper(length(v)) * inputs.power; }".into(),
            fields: Arc::from([("center".into(), ParticleInputType::Vec3), ("power".into(), ParticleInputType::Float)]),
        },
    ].into();
    let mut linked = link(definitions.clone()).unwrap_or_else(|error| panic!("{error}"));
    let mut current = BehaviorScene {
        definitions: definitions.clone(),
        instances: vec![Instance {
            id: NodeUuid(uuid::Uuid::new_v4()),
            definition: force_id,
            target: 3.0,
            values: vec![
                ("center".into(), ParticleInputType::Vec3, [0., 4., 0., 0.]),
                ("power".into(), ParticleInputType::Float, [14., 0., 0., 0.]),
            ],
        }],
    };
    linked.remember(&current);
    // Removing a declaration before the next code revision compiles still leaves the last
    // working shader alive and its retired register populated with the last coherent value.
    current.instances[0].values.remove(0);
    current.instances[0].values[0].2[0] = 18.;
    let mut registers = [[0.; 4]; 10];
    assert_eq!(current.write(&linked, &mut registers), 1);
    assert_eq!(registers[0], [2., 3., 1., 0.]);
    assert_eq!(registers[1], [0., 4., 0., 0.]);
    assert_eq!(registers[2], [18., 0., 0., 0.]);
    assert_eq!(current.definitions, definitions);
    Arc::make_mut(&mut current.definitions)[0].source =
        "void spawn(inout Particle p, Context ctx, Parameters inputs) { bad(); }".into();
    assert!(link(current.definitions).err().unwrap().contains("bad"));
}
