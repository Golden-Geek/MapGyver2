@group(0) @binding(0) var<uniform> frame: array<vec4f, 8>;
@group(0) @binding(1) var<storage, read_write> pool: array<vec4f>;
@group(0) @binding(2) var<storage, read> geometry: array<vec4f>;

@compute @workgroup_size(64)
fn advance(@builtin(global_invocation_id) id: vec3u) {
    if id.x >= u32(frame[1].x) { return; }
    pool[id.x] = frame[7];
}

struct Output {
    @builtin(position) clip: vec4f,
    @location(0) color: vec3f,
}

@vertex
fn vertex(@builtin(vertex_index) corner: u32, @builtin(instance_index) index: u32) -> Output {
    let sheet = array<vec3f, 6>(vec3f(-1, -1, 0.7), vec3f(1, -1, 0.2), vec3f(-1, 1, 0.2),
                              vec3f(-1, 1, 0.2), vec3f(1, -1, 0.2), vec3f(1, 1, 0.7));
    let ink = geometry[index].rgb * select(1.0, 0.8, corner < 3u);
    return Output(vec4f(sheet[corner], 1), ink);
}

@fragment
fn pixel(in: Output) -> @location(0) vec4f {
    return vec4f(select(in.color, in.color.yzx, frame[6].x > 0.5), 1);
}
