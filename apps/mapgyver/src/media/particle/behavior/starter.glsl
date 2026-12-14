// Add an instance of this definition to apply it to a particle scene with an emitter.
// The Hook setting selects which function runs. Force is selected on a new definition.
// Write hook functions directly. MapGyver supplies Particle, Context, and Parameters.
// To make strength editable, declare a Float named strength, set its default to 4,
// then use inputs.strength in place of 4.0 below.

// Force runs at each simulation step and returns world-space acceleration.
// +X is right, +Y is up. ctx.time and p.age are seconds.
vec3 force(Particle p, Context ctx, Parameters inputs) {
    // Vary the push over time and by age so the emitter's trail bends into waves.
    float phase = ctx.time * 2.0 + p.age * 4.0;
    float strength = 4.0;
    return vec3(sin(phase) * strength, 0.0, 0.0);
}

// Select Spawn to run this function once for each new particle.
// The inout particle carries the changes back to the simulation.
void spawn(inout Particle p, Context ctx, Parameters inputs) {
    // Spread births around the emitter in the horizontal XZ plane.
    // ctx.index is the particle's pool slot. Adjacent slots use different angles.
    float angle = float(ctx.index) * 2.399963;
    float radius = 0.3;
    p.position += vec3(cos(angle), 0.0, sin(angle)) * radius;

    // Tint alternating particles while preserving their existing alpha.
    if (ctx.index % 2u == 0u) {
        p.tint.rgb *= vec3(0.25, 0.8, 1.0);
    }
}
