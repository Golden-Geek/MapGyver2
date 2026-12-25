@group(0) @binding(0) var<uniform> frame: array<vec4f, 9>;
@group(0) @binding(1) var<storage, read_write> pool: array<f32>;
@group(0) @binding(2) var<storage, read> geometry: array<f32>;
@group(0) @binding(19) var stage: texture_2d<f32>;
@group(0) @binding(20) var picture: texture_2d<f32>;

@compute @workgroup_size(64)
fn advance(@builtin(global_invocation_id) id: vec3u) {
    if id.x >= u32(frame[1].x) { return; }
    pool[id.x] = 0.4;
}

@vertex
fn vertex(@builtin(vertex_index) corner: u32, @builtin(instance_index) index: u32) -> @builtin(position) vec4f {
    let points = array<vec2f, 3>(vec2f(-1, -1), vec2f(3, -1), vec2f(-1, 3));
    if frame[1].w == -3 {
        return vec4f(points[corner], 0, 1);
    }
    return vec4f(points[corner], geometry[index], 1);
}

@fragment
fn pixel(@builtin(position) p: vec4f) -> @location(0) vec4f {
    if frame[1].w == -3 {
        let color = textureLoad(stage, vec2i(p.xy), 0);
        return vec4f(color.gbr, color.a);
    }
    if frame[7].x == 1 {
        let matte = frame[8];
        return vec4f(matte.rgb * matte.a, matte.a);
    }
    let extent = textureDimensions(picture);
    let image = textureLoad(picture, vec2i(p.xy * vec2f(extent) / frame[0].xy), 0);
    // Magenta makes a missing image distinguishable from a missing channel.
    return vec4f(image.rgb + vec3f(1, 0, 1) * (1 - image.a), 1);
}
