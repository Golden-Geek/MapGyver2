struct Tile {
    coat: vec4f,
    center: vec4f,
    turn: vec4f,
    size: vec4f,
}
@group(0) @binding(0) var<uniform> frame: array<vec4f, 10>;
@group(0) @binding(1) var<storage, read_write> pool: array<Tile>;
@group(0) @binding(2) var<storage, read> geometry: array<Tile>;
@group(0) @binding(3) var tiles: texture_2d<f32>;
@compute @workgroup_size(64)
fn advance(@builtin(global_invocation_id) id: vec3u) {
    if id.x >= u32(frame[1].x) { return; }
    let row = i32(id.x / u32(frame[6].z));
    let paint = textureLoad(tiles, vec2i(1, row), 0);
    let z = textureLoad(tiles, vec2i(0, row), 0).x;
    let bottom = id.x % 2u == 1u;
    let coat = select(vec4f(paint.rgb,z), vec4f(0.06,0.12,0.9,0.9), bottom);
    pool[id.x] = Tile(coat, textureLoad(tiles,vec2i(2,row),0), textureLoad(tiles,vec2i(3,row),0),
                      textureLoad(tiles,vec2i(4,row),0) * select(1.0,1.8,bottom));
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
    @location(0) color: vec4f,
}

@vertex
fn vertex(@builtin(vertex_index) corner: u32, @builtin(instance_index) index: u32) -> Output {
    if frame[6].y == 0.0 {
        let screen = array<vec2f,3>(vec2f(-1,-1),vec2f(3,-1),vec2f(-1,3));
        return Output(vec4f(screen[corner%3u],0.99,1), vec4f(0.03,0.12,0.36,1));
    }
    let points = array<vec2f, 3>(vec2f(-0.5, -0.5), vec2f(0.5, -0.5), vec2f(0, 0.5));
    let tile = geometry[index];
    let local = vec3f(points[corner], tile.coat.w - 0.25) * tile.size.xyz;
    let world = tile.center.xyz + rotate(local,tile.turn.xyz);
    return Output(project(world), tile.coat);
}

@fragment
fn pixel(in: Output) -> @location(0) vec4f {
    return vec4f(select(in.color.rgb, vec3f(in.color.w), frame[6].x > 0.5), 1);
}
