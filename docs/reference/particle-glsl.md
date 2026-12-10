# Particle GLSL hooks

Open [Particle Spirals](../../apps/mapgyver/examples/particle-spirals.mapgyver) with **File → Open**.
Select **Particle Spirals** in Medias, then **Open Particle Editor**. **Spiral Births** applies one
Spawn definition to both emitters. **Ember Attractor** and **Mint Attractor** share one Force
definition, but their Group, Center and Radius are independent. Mint's Strength follows Ember's
through a Golden binding. Select an attractor to drag its center or radius, or edit the same values
in the Inspector. The Screen is already mapped to the media, with its output disabled until you
choose a destination.

The desktop bundle includes `examples/particle-spirals.mapgyver` in its resources. Use **Save As**
to make a working copy before editing it.

Live GPU particles and GLSL run through D3D11 on Windows and through wgpu in portable builds.
Windows x64 is hardware-qualified. The portable path has been verified on software Vulkan.
The source and authored values are part of the project, with no external shader files to install.

## Write a hook

In the Particle Editor, add a **GLSL Behavior Definition**, pick **Spawn** or **Force** in the
Inspector, and select the definition to open its shared source editor. Declare up to four inputs.
Use the Inspector to set default values, then **Add instance**. Each instance has its own typed
controls and an **All** or **Group 1–8** target. Float, Vec3 and Color are visible in GLSL as
`float`, `vec3` and `vec4`; for example, an input declared as `radius` is `inputs.radius`.
Give a Vec3 the **Center**, **Rotation** or **Extent** role, or a Float the **Radius** role,
to make it available to the standard 3D handles.

```glsl
void spawn(inout Particle p, Context ctx, Parameters inputs) {
    float angle = float(ctx.index) * 0.41;
    float radius = inputs.width * fract(float(ctx.index) * 0.027);
    p.position.xy += vec2(cos(angle), sin(angle)) * radius;
}
```

The Spawn example declares one Float named `width`. The engine calls Spawn at birth. It uses
changes to `position`, `velocity`, `lifetime` and `tint`, but owns `age` and the particle's group.

```glsl
vec3 force(Particle p, Context ctx, Parameters inputs) {
    vec3 delta = inputs.center - p.position;
    float distance = max(length(delta), 0.0001);
    float reach = max(inputs.radius, 0.0001);
    float falloff = clamp(1.0 - distance / reach, 0.0, 1.0);
    return delta * (inputs.strength / distance) * falloff;
}
```

The Force example declares `center` as a Vec3 with the Center role, `radius` as a Float with the
Radius role, and `strength` as a Float. It returns world-space acceleration in units per second
squared. Matching Force instances add their accelerations. MapGyver integrates and retires
particles itself.

| Value                                | Meaning                                                                                                     |
| ------------------------------------ | ----------------------------------------------------------------------------------------------------------- |
| `p.position`, `p.velocity`           | World space, with +X right, +Y up, and the default camera looking down −Z. Velocity is in units per second. |
| `p.age`, `p.lifetime`, `p.tint`      | Seconds since birth, lifetime in seconds, and straight linear RGBA.                                         |
| `ctx.time`, `ctx.elapsed`, `ctx.dt`  | Show clock, simulation time since reset, and step length, in seconds.                                       |
| `ctx.seed`, `ctx.index`, `ctx.group` | Deterministic unsigned seed, zero-based pool slot, and emitter group (1–8).                                 |
| `ctx.emitter`                        | World-space emitter origin for Spawn. Zero for Force.                                                       |

Write GLSL 450 functions without a `#version` line or `main`. Helpers are allowed. Globals,
resources, preprocessor directives, loops and synchronization are not. MapGyver owns dispatch,
buffers and integration, and bounds the returned values. **Apply GLSL behavior** compiles the
source. On an error, the editor shows the diagnostic and keeps running the last valid program.
A valid update keeps the existing particles and clock. Parameter and target changes do not
recompile. Keep input symbols and types to preserve their bindings as you edit the source.
