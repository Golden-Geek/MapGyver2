// Diagnostic fixture. Draw a triangle at the projected hinge pin. Color
// encodes the view and rows outside the live draw count must never appear.
struct Part {
    origin: vec4f,
    rotation: vec4f,
    scale: vec4f,
    size: vec4f,
}
@group(0) @binding(0) var<uniform> frame: array<vec4f, 12>;
@group(0) @binding(1) var<storage, read_write> pool: array<Part>;
@group(0) @binding(2) var<storage, read> geometry: array<Part>;
@group(0) @binding(3) var parts: texture_2d<f32>;

@compute @workgroup_size(64)
fn advance(@builtin(global_invocation_id) id: vec3u) {
    if id.x >= u32(frame[1].x) { return; }
    let i = i32(id.x / u32(frame[6].z));
    pool[id.x] = Part(textureLoad(parts,vec2i(0,i),0), textureLoad(parts,vec2i(1,i),0),
                      textureLoad(parts,vec2i(2,i),0), textureLoad(parts,vec2i(3,i),0));
}

struct Vertex {
    @builtin(position) position: vec4f,
    @location(0) color: vec4f,
}
@vertex
fn vertex(@builtin(vertex_index) corner: u32, @builtin(instance_index) index: u32) -> Vertex {
    if index >= u32(frame[6].y * frame[6].z) {
        return Vertex(vec4f(0,0,0,1), vec4f(0));
    }
    let part = geometry[index];
    let q = part.rotation;
    let local = vec3f(-1,0,0) * part.scale.x;
    let point = part.origin.xyz + local + 2. * cross(q.xyz, cross(q.xyz, local) + q.w * local);
    let triangle = array<vec2f,3>(vec2f(-0.15,-0.1), vec2f(0.15,-0.1), vec2f(0,0.2));
    let center = vec2f(point.x,point.z) * 0.25;
    let color = select(vec4f(0,0,1,1), vec4f(1,0,0,1), frame[6].x == 1.);
    return Vertex(vec4f(center + triangle[corner],0.5,1),color);
}
@fragment
fn pixel(input: Vertex) -> @location(0) vec4f {
    return input.color;
}
