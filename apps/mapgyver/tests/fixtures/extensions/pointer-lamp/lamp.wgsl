@group(0) @binding(0) var<uniform> extent: vec4<u32>;
@group(0) @binding(1) var<uniform> aim: vec4<f32>;
@group(0) @binding(2) var lamp_output: texture_storage_2d<rgba16float, write>;
@group(0) @binding(3) var<uniform> light: vec4<f32>;

@compute @workgroup_size(8, 8)
fn draw(@builtin(global_invocation_id) id: vec3<u32>) {
    if any(id.xy >= extent.xy) {
        return;
    }
    let uv = (vec2<f32>(id.xy) + 0.5) / vec2<f32>(extent.xy);
    let position = select(vec2<f32>(0.5), aim.xy, aim.w > 0.5);
    let mask = select(0.0, light.a, distance(position, uv) < 0.12);
    textureStore(lamp_output, vec2<i32>(id.xy), vec4<f32>(light.rgb * mask, 1.0));
}
