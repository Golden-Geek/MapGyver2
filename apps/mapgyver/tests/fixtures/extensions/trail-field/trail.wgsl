struct Controls {
    motion: vec4f,
    tint: vec4f,
}

@group(0) @binding(0) var<uniform> controls: Controls;
@group(0) @binding(1) var<storage, read_write> state: array<f32>;
@group(0) @binding(2) var<storage, read_write> tick_write: array<u32>;
@group(0) @binding(3) var<storage, read> tick_read: array<u32>;
@group(0) @binding(4) var upstream: texture_2d<f32>;
@group(0) @binding(5) var output: texture_storage_2d<rgba16float, write>;
@group(0) @binding(6) var<storage, read> state_read: array<f32>;
@group(0) @binding(7) var<uniform> pen_input: vec4f;
@group(0) @binding(8) var<uniform> render_extent: vec4u;

const CYCLE_STEPS: u32 = 128u;
const DEFAULT_RADIUS: f32 = 8.0 / 72.0;

fn brush(point: vec2f, center: vec2f, radius: f32, aspect: f32) -> f32 {
    let delta = (point - center) * vec2f(aspect, 1.0);
    return 1.0 - smoothstep(radius * 0.25, radius, length(delta));
}

@compute @workgroup_size(1)
fn reset_tick() {
    tick_write[0] = 0u;
}

@compute @workgroup_size(8, 8)
fn reset_field(@builtin(global_invocation_id) at: vec3u) {
    if any(at.xy >= render_extent.xy) { return; }
    state[at.y * render_extent.x + at.x] = 0.0;
}

@compute @workgroup_size(1)
fn advance_tick() {
    tick_write[0] = (tick_write[0] + 1u) % CYCLE_STEPS;
}

@compute @workgroup_size(8, 8)
fn advance_field(@builtin(global_invocation_id) at: vec3u) {
    if any(at.xy >= render_extent.xy) { return; }
    let extent = vec2f(render_extent.xy);
    let point = (vec2f(at.xy) + 0.5) / extent;
    let aspect = extent.x / extent.y;
    let phase = f32(tick_read[0]) / f32(CYCLE_STEPS);
    let center = vec2f(phase, (21.0 + 10.0 * sin(phase * 6.2831853)) / 72.0);
    let emitter = brush(point, center, DEFAULT_RADIUS, aspect);
    let radius = select(DEFAULT_RADIUS, controls.motion.z, controls.motion.z > 0.0);
    let pen = brush(point, pen_input.xy, radius, aspect) * pen_input.z * pen_input.w;
    let index = at.y * render_extent.x + at.x;
    let trail = max(state[index] * controls.motion.y, emitter * controls.motion.x);
    state[index] = select(max(trail, pen * controls.motion.x), trail * (1.0 - pen), controls.motion.w == 1.0);
}

@compute @workgroup_size(8, 8)
fn draw_field(@builtin(global_invocation_id) at: vec3u) {
    if any(at.xy >= render_extent.xy) { return; }
    let sample = textureLoad(upstream, vec2i(at.xy), 0);
    let intensity = clamp(state_read[at.y * render_extent.x + at.x] + sample.g * controls.motion.x, 0.0, 1.0);
    let alpha = intensity * controls.tint.a;
    textureStore(output, vec2i(at.xy), vec4f(controls.tint.rgb * alpha, alpha));
}
