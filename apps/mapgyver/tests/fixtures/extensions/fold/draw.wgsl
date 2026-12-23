@group(0) @binding(0) var<uniform> frame: array<vec4f, 14>;
@group(0) @binding(1) var<storage, read_write> pool: array<vec4f>;
@group(0) @binding(2) var<storage, read> geometry: array<vec4f>;
@group(0) @binding(19) var paper: texture_2d<f32>;

@compute @workgroup_size(64)
fn advance(@builtin(global_invocation_id) id: vec3u) {
    if id.x >= u32(frame[1].x) { return; }
    pool[id.x] = frame[10];
}

// The editor overrides the projection rows at draw time. The output camera uses
// the authored eye, aim and vertical field of view, in degrees.
fn project(point: vec3f) -> vec4f {
    var eye = frame[7].xyz;
    let aim = frame[8].xyz - eye;
    var forward = normalize(select(vec3f(0,0,1), aim, length(aim) > 0.00001));
    var right = normalize(cross(select(vec3f(0,1,0), vec3f(0,0,1), abs(forward.y)>0.999),forward));
    var up = cross(forward, right);
    var aspect = frame[0].x / frame[0].y;
    var slope = tan(radians(clamp(frame[9].x, 1.0, 175.0)) * 0.5);
    var offset = 0.0;
    if frame[5].w > 0.0 {
        eye = frame[2].xyz;
        right = frame[3].xyz;
        up = frame[4].xyz;
        forward = frame[5].xyz;
        slope = frame[2].w;
        offset = -frame[3].w;
        aspect = -frame[4].w / frame[5].w;
    }
    let delta = point - eye;
    let depth = dot(delta,forward);
    let half_height = slope * depth + offset;
    let clip_z = (depth - 0.01) * (slope * 1000.0 + offset) / 999.99;
    return vec4f(dot(delta,right)/aspect, dot(delta,up), clip_z, half_height);
}

fn rotate(point: vec3f, angles: vec3f) -> vec3f {
    let a = radians(angles * vec3f(-1,-1,1));
    let s = sin(a);
    let c = cos(a);
    let x = vec3f(point.x, c.x * point.y - s.x * point.z, s.x * point.y + c.x * point.z);
    let y = vec3f(c.y * x.x + s.y * x.z, x.y, -s.y * x.x + c.y * x.z);
    return vec3f(c.z * y.x - s.z * y.y, s.z * y.x + c.z * y.y, y.z);
}

struct Output {
    @builtin(position) clip: vec4f,
    @location(0) color: vec3f,
}

@vertex
fn vertex(@builtin(vertex_index) corner: u32, @builtin(instance_index) index: u32) -> Output {
    if frame[1].w < -2.5 {
        let corners = array<vec2f,3>(vec2f(-1,-1),vec2f(3,-1),vec2f(-1,3));
        return Output(vec4f(corners[corner],0,1),vec3f(0));
    }
    let sheet = array<vec3f, 6>(vec3f(-0.5, -0.5, 0.4), vec3f(0.5, -0.5, 0), vec3f(-0.5, 0.5, 0),
                              vec3f(-0.5, 0.5, 0), vec3f(0.5, -0.5, 0), vec3f(0.5, 0.5, 0.4));
    let ink = geometry[index].rgb * select(1.0, 0.55, corner < 3u);
    let world = frame[11].xyz + rotate(sheet[corner] * frame[13].xyz, frame[12].xyz);
    return Output(project(world), ink);
}

@fragment
fn pixel(in: Output) -> @location(0) vec4f {
    if frame[1].w < -2.5 {
        let ink = textureLoad(paper,vec2i(in.clip.xy),0);
        return vec4f(ink.brg,ink.a);
    }
    return vec4f(select(in.color, in.color.yzx, frame[6].x > 0.5), 1);
}
