// No geometry texture. The lens position is the only scene input.
@group(0) @binding(0) var<uniform> frame: array<vec4f, 11>;
@group(0) @binding(1) var<storage, read_write> pool: array<vec4f>;
@group(0) @binding(2) var<storage, read> geometry: array<vec4f>;

@compute @workgroup_size(64)
fn advance(@builtin(global_invocation_id) id: vec3u) {
    if id.x >= u32(frame[1].x) { return; }
    pool[id.x] = vec4f(frame[6].y, abs(frame[7].z) / 5., 0, 1);
}

struct Vertex {
    @builtin(position) position: vec4f,
    @location(0) color: vec4f,
}
@vertex
fn vertex(@builtin(vertex_index) corner: u32, @builtin(instance_index) index: u32) -> Vertex {
    let points = array<vec2f,3>(vec2f(-1,-1),vec2f(3,-1),vec2f(-1,3));
    return Vertex(vec4f(points[corner],0.5,1),geometry[index]);
}
@fragment
fn pixel(input: Vertex) -> @location(0) vec4f {
    return input.color;
}
