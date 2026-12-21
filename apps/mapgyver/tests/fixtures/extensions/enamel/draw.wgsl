@group(0) @binding(0) var<uniform> frame: array<vec4f, 7>;
@group(0) @binding(1) var<storage, read_write> pool: array<vec4f>;
@group(0) @binding(2) var<storage, read> geometry: array<vec4f>;
@group(0) @binding(3) var tiles: texture_2d<f32>;
@compute @workgroup_size(64)
fn advance(@builtin(global_invocation_id) id: vec3u) {
    if id.x >= u32(frame[1].x) { return; }
    let row = i32(id.x / u32(frame[6].z));
    let paint = textureLoad(tiles, vec2i(1, row), 0);
    let z = textureLoad(tiles, vec2i(0, row), 0).x;
    // The second triangle would obscure the first without depth testing.
    pool[id.x] = select(vec4f(paint.rgb, z), vec4f(0, 0, 1, 0.9), id.x % 2u == 1u);
}

struct Output {
    @builtin(position) clip: vec4f,
    @location(0) color: vec3f,
}

@vertex
fn vertex(@builtin(vertex_index) corner: u32, @builtin(instance_index) index: u32) -> Output {
    let points = array<vec2f, 3>(vec2f(-1, -1), vec2f(3, -1), vec2f(-1, 3));
    let tile = geometry[index];
    let size = select(1.0, 0.35, index % 2u == 0u);
    return Output(vec4f(points[corner] * size, tile.w, 1), tile.xyz);
}

@fragment
fn pixel(in: Output) -> @location(0) vec4f {
    return vec4f(select(in.color, vec3f(in.clip.z), frame[6].x > 0.5), 1);
}
