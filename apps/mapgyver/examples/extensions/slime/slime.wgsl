struct PaintSegment {
    line: vec4f,
    scale: f32,
    pressure: f32,
    sequence: u32,
    padding: u32,
}

struct LivePaint {
    header: vec4u,
    segments: array<PaintSegment, 32>,
}

struct Influence {
    values: vec4f,
    options: vec4f,
}

struct Settings {
    motion: vec4f,
    appearance: vec4f,
    count: u32,
    paused: u32,
    padding: vec2u,
}

@group(0) @binding(0) var<storage, read_write> agents: array<vec4f>;
@group(0) @binding(1) var<storage, read_write> deposit: array<atomic<u32>>;
@group(0) @binding(2) var trail: texture_2d<f32>;
@group(0) @binding(3) var next_trail: texture_storage_2d<r32float, write>;
@group(0) @binding(4) var output: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(5) var<uniform> settings: Settings;
@group(0) @binding(6) var<uniform> paint: LivePaint;
@group(0) @binding(7) var atlas: texture_2d<f32>;
@group(0) @binding(8) var<uniform> influences: array<Influence, 4>;

const extent = vec2i(512, 288);
const paint_cursor = 147456u;
const tau = 6.2831853;
const radians = 0.017453293;

fn hash(index: u32) -> u32 {
    var bits = index;
    bits = (bits ^ (bits >> 16u)) * 0x7feb352du;
    bits = (bits ^ (bits >> 15u)) * 0x846ca68bu;
    return bits ^ (bits >> 16u);
}

fn random(index: u32) -> f32 {
    return f32(hash(index) & 0x00ffffffu) / 16777216.0;
}

fn direction(angle: f32) -> vec2f {
    return vec2f(cos(angle), sin(angle));
}

fn wrap(position: vec2f) -> vec2f {
    let size = vec2f(extent);
    return clamp(position - size * floor(position / size), vec2f(0.0), size - 0.001);
}

fn wrap_pixel(position: vec2i) -> vec2i {
    return (position + extent) % extent;
}

fn read_trail(position: vec2i) -> f32 {
    return textureLoad(trail, wrap_pixel(position), 0).x;
}

fn index(position: vec2i) -> u32 {
    return u32(position.x + position.y * extent.x);
}

fn texture_at(position: vec2f, slot: u32, column: i32) -> vec4f {
    let tile = clamp(vec2i(position * 0.5), vec2i(0), vec2i(255, 143));
    let sampled = textureLoad(atlas, tile + vec2i(column * 256, i32(slot) * 144), 0);
    return vec4f(sampled.rgb / max(sampled.a, 0.0001), sampled.a);
}

fn weight(position: vec2f, slot: u32, selector: f32) -> f32 {
    let texel = texture_at(position, slot, 0);
    switch u32(selector) {
        case 1u: { return texel.a; }
        case 2u: { return texel.r; }
        case 3u: { return texel.g; }
        case 4u: { return texel.b; }
        default: { return dot(texel.rgb, vec3f(0.2126, 0.7152, 0.0722)); }
    }
}

fn color(point: vec2i, material: f32) -> vec4f {
    let coverage = clamp(material, 0.0, 1.0);
    var pigment = mix(vec3f(0.045, 0.42, 0.21), vec3f(0.65, 0.94, 0.36), coverage);
    for (var slot = 0u; slot < 4u; slot += 1u) {
        let options = influences[slot].options;
        if options.y != 0.0 && options.w != 0.0 {
            let mapped = texture_at(vec2f(point), slot, 1);
            pigment = mix(pigment, mapped.rgb, clamp(weight(vec2f(point), slot, options.z) * mapped.a, 0.0, 1.0));
        }
    }
    return vec4f(pigment * coverage, coverage);
}

fn painted(point: vec2i, material: f32, previous: u32) -> f32 {
    if paint.header.y == previous { return material; }
    var result = material;
    let pixel = vec2f(point) + 0.5;
    for (var slot = 0u; slot < paint.header.x; slot += 1u) {
        let segment = paint.segments[slot];
        if segment.sequence <= previous { continue; }
        let start = segment.line.xy * vec2f(extent);
        let edge = segment.line.zw * vec2f(extent) - start;
        let fraction = clamp(dot(pixel - start, edge) / max(dot(edge, edge), 0.001), 0.0, 1.0);
        let pressure = 0.25 + 0.75 * segment.pressure;
        let radius = segment.scale * pressure * f32(extent.y);
        let distance = length(pixel - start - edge * fraction);
        result = max(result, pressure * (1.0 - smoothstep(0.45 * radius, radius, distance)));
    }
    return result;
}

fn write_trail(position: vec2i, material: f32) {
    textureStore(next_trail, position, vec4f(material, 0.0, 0.0, 1.0));
}

@compute @workgroup_size(64)
fn reset_agents(@builtin(global_invocation_id) id: vec3u) {
    let angle = random(id.x * 3u + 1u) * tau;
    let spread = random(id.x * 3u + 2u);
    let position = vec2f(extent) * 0.5 + direction(angle) * (28.0 + spread * 6.0);
    agents[id.x] = vec4f(wrap(position), angle, 0.0);
}

@compute @workgroup_size(8, 8)
fn reset_field(@builtin(global_invocation_id) id: vec3u) {
    let position = vec2i(id.xy);
    let ring = abs(length(vec2f(position) + 0.5 - vec2f(extent) * 0.5) - 30.0);
    let material = 0.7 * (1.0 - smoothstep(0.0, 3.0, ring));
    atomicStore(&deposit[index(position)], 0u);
    if all(id.xy == vec2u(0u)) { atomicStore(&deposit[paint_cursor], paint.header.y); }
    write_trail(position, material);
    textureStore(output, position, color(position, material));
}

@compute @workgroup_size(64)
fn move_and_deposit(@builtin(global_invocation_id) id: vec3u) {
    if id.x >= settings.count || settings.paused != 0u { return; }
    let agent = agents[id.x];
    let angle = agent.z;
    var values = vec4f(settings.appearance.xy, settings.motion.y, settings.appearance.z);
    var rotation = settings.appearance.w;
    for (var slot = 0u; slot < 4u; slot += 1u) {
        let influence = influences[slot];
        if influence.options.y == 0.0 { continue; }
        let amount = clamp(weight(agent.xy, slot, influence.options.z), 0.0, 1.0);
        values = mix(values, influence.values, amount);
        rotation = mix(rotation, influence.options.x, amount);
    }
    let sense = values.z;
    let sensing_angle = values.w * radians;
    let front = read_trail(vec2i(floor(agent.xy + sense * direction(angle))));
    let left = read_trail(vec2i(floor(agent.xy + sense * direction(angle - sensing_angle))));
    let right = read_trail(vec2i(floor(agent.xy + sense * direction(angle + sensing_angle))));
    var turn = 0.0;
    if left > front || right > front {
        if left > right { turn = -rotation * radians; }
        else if right > left { turn = rotation * radians; }
    }
    let clock = u32(agent.w);
    let jitter = (random(id.x + clock * 65536u) - 0.5) * 0.26;
    let heading = (angle + turn + jitter + tau) % tau;
    let position = wrap(agent.xy + direction(heading) * settings.motion.x);
    agents[id.x] = vec4f(position, heading, f32((clock + 1u) % 65536u));
    let half_size = values.x * 0.5;
    let radius = i32(ceil(half_size));
    for (var y = -radius; y <= radius; y += 1) {
        for (var x = -radius; x <= radius; x += 1) {
            let offset = vec2i(x, y);
            let coverage = clamp(half_size + 0.5 - length(vec2f(offset)), 0.0, 1.0);
            let material = u32(round(256.0 * coverage * values.y));
            if material > 0u { atomicAdd(&deposit[index(wrap_pixel(vec2i(position) + offset))], material); }
        }
    }
}

@compute @workgroup_size(8, 8)
fn diffuse_and_decay(@builtin(global_invocation_id) id: vec3u) {
    let position = vec2i(id.xy);
    let previous = read_trail(position);
    var material = previous;
    if settings.paused == 0u {
        let neighbors = read_trail(position + vec2i(1, 0)) + read_trail(position - vec2i(1, 0))
                      + read_trail(position + vec2i(0, 1)) + read_trail(position - vec2i(0, 1));
        let amount = atomicExchange(&deposit[index(position)], 0u);
        let diffusion = mix(previous, neighbors * 0.25, settings.motion.w);
        material = min(1.0, diffusion * (1.0 - settings.motion.z) + f32(amount) * (0.036 / 256.0));
    }
    write_trail(position, painted(position, material, atomicLoad(&deposit[paint_cursor])));
}

@compute @workgroup_size(8, 8)
fn publish_field(@builtin(global_invocation_id) id: vec3u) {
    let position = vec2i(id.xy);
    let material = read_trail(position);
    write_trail(position, material);
    textureStore(output, position, color(position, material));
    if all(id.xy == vec2u(0u)) { atomicStore(&deposit[paint_cursor], paint.header.y); }
}
