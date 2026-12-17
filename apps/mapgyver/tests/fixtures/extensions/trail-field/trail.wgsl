struct Controls {
    motion: vec4f,
    tint: vec4f,
}

@group(0) @binding(0) var<uniform> controls: Controls;
@group(0) @binding(1) var<storage, read_write> state: array<f32>;
@group(0) @binding(2) var<storage, read_write> tick_write: array<u32>;
@group(0) @binding(3) var<storage, read> tick_read: array<u32>;
@group(0) @binding(4) var upstream: texture_2d<f32>;
@group(0) @binding(5) var output: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(6) var<storage, read> state_read: array<f32>;
@group(0) @binding(7) var<uniform> pen_input: vec4f;

const WIDTH: u32 = 128u;

@compute @workgroup_size(1)
fn reset_tick() {
    tick_write[0] = 0u;
}

@compute @workgroup_size(8, 8)
fn reset_field(@builtin(global_invocation_id) at: vec3u) {
    state[at.y * WIDTH + at.x] = 0.0;
}

@compute @workgroup_size(1)
fn advance_tick() {
    tick_write[0] = (tick_write[0] + 1u) % WIDTH;
}

@compute @workgroup_size(8, 8)
fn advance_field(@builtin(global_invocation_id) at: vec3u) {
    let tick = f32(tick_read[0]);
    let center = vec2f(tick, 21.0 + 10.0 * sin(tick * 0.049087385));
    let brush = 1.0 - smoothstep(2.0, 8.0, distance(vec2f(at.xy), center));
    let pointer_center = pen_input.xy * vec2f(128.0, 72.0);
    let pen = (1.0 - smoothstep(2.0, 8.0, distance(vec2f(at.xy), pointer_center))) * pen_input.z * pen_input.w;
    let index = at.y * WIDTH + at.x;
    state[index] = max(state[index] * controls.motion.y, max(brush, pen) * controls.motion.x);
}

@compute @workgroup_size(8, 8)
fn draw_field(@builtin(global_invocation_id) at: vec3u) {
    let sample = textureLoad(upstream, vec2i(at.xy), 0);
    let intensity = clamp(state_read[at.y * WIDTH + at.x] + sample.g * controls.motion.x, 0.0, 1.0);
    let alpha = intensity * controls.tint.a;
    textureStore(output, vec2i(at.xy), vec4f(controls.tint.rgb * alpha, alpha));
}
