@group(0) @binding(0) var<uniform> frame: array<vec4f, 7>;
@group(0) @binding(1) var<storage, read_write> colors: array<vec4f>;
@group(0) @binding(2) var<storage, read> data: array<vec4f>;
@group(0) @binding(19) var stage: texture_2d<f32>;
@group(0) @binding(20) var under: texture_2d<f32>;
@group(0) @binding(21) var over: texture_2d<f32>;

@compute @workgroup_size(64)
fn advance(@builtin(global_invocation_id) id: vec3u) {
    if id.x >= u32(frame[1].x) { return; }
    colors[id.x] = vec4f(0, 0, 0.6, 1);
}

@vertex
fn vertex(@builtin(vertex_index) corner: u32, @builtin(instance_index) index: u32) -> @builtin(position) vec4f {
    if frame[1].w == -3 {
        let triangle = array<vec2f, 3>(vec2f(-1, -1), vec2f(3, -1), vec2f(-1, 3));
        return vec4f(triangle[corner], 0, 1);
    }
    let quad = array<vec2f, 6>(vec2f(-1, -1), vec2f(1, -1), vec2f(-1, 1), vec2f(1, -1), vec2f(1, 1), vec2f(-1, 1));
    return vec4f(quad[corner], data[index].z, 1);
}

@fragment
fn pixel(@builtin(position) p: vec4f) -> @location(0) vec4f {
    if frame[1].w == -3 {
        let base = textureLoad(stage, vec2i(p.xy), 0);
        let top = textureLoad(over, vec2i(textureDimensions(over)) - vec2i(1), 0);
        return vec4f(mix(base.rgb, top.rgb, 0.5 * top.a), 1);
    }
    return textureLoad(under, vec2i(textureDimensions(under)) - vec2i(1), 0);
}
