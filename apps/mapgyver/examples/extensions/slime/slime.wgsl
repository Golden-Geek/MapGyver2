struct SeedSegment {
    start: vec4f,
    end: vec4f,
}

struct SeedStrokes {
    header: vec4f,
    segments: array<SeedSegment, 96>,
}

@group(0) @binding(0) var<storage, read_write> agents: array<vec4f>;
@group(0) @binding(1) var<storage, read_write> deposit: array<atomic<u32>>;
@group(0) @binding(2) var trail: texture_2d<f32>;
@group(0) @binding(3) var next_trail: texture_storage_2d<r32float, write>;
@group(0) @binding(4) var output: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(5) var<uniform> settings: vec4f;
@group(0) @binding(6) var<uniform> seeds: SeedStrokes;

const extent = vec2i(512, 288);
const tau = 6.2831853;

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

fn read_trail(position: vec2i) -> f32 {
    return textureLoad(trail, (position + extent) % extent, 0).x;
}

fn index(position: vec2u) -> u32 {
    return position.x + position.y * u32(extent.x);
}

fn color(material: f32) -> vec4f {
    let coverage = clamp(material, 0.0, 1.0);
    let pigment = mix(vec3f(0.045, 0.42, 0.21), vec3f(0.65, 0.94, 0.36), coverage);
    return vec4f(pigment * coverage, coverage);
}

fn write_trail(position: vec2i, material: f32) {
    textureStore(next_trail, position, vec4f(material, 0.0, 0.0, 1.0));
}

@compute @workgroup_size(64)
fn reset_agents(@builtin(global_invocation_id) id: vec3u) {
    let angle = random(id.x * 3u + 1u) * tau;
    let spread = random(id.x * 3u + 2u);
    let fraction = random(id.x * 3u + 3u);
    var position = vec2f(extent) * 0.5 + direction(angle) * (28.0 + spread * 6.0);
    let count = u32(seeds.header.x);
    if count > 0u {
        let segment = seeds.segments[hash(id.x) % count];
        let anchor = mix(segment.start, segment.end, fraction);
        position = anchor.xy * vec2f(extent) + direction(angle) * spread * anchor.z * f32(extent.y);
    }
    agents[id.x] = vec4f(wrap(position), angle, 0.0);
}

@compute @workgroup_size(8, 8)
fn reset_field(@builtin(global_invocation_id) id: vec3u) {
    let point = vec2f(id.xy) + 0.5;
    let count = u32(seeds.header.x);
    var material = 0.0;
    if count == 0u {
        let ring = abs(length(point - vec2f(extent) * 0.5) - 30.0);
        material = 0.7 * (1.0 - smoothstep(0.0, 3.0, ring));
    }
    for (var segment_index = 0u; segment_index < count; segment_index += 1u) {
        let segment = seeds.segments[segment_index];
        let start = segment.start.xy * vec2f(extent);
        let edge = segment.end.xy * vec2f(extent) - start;
        let fraction = clamp(dot(point - start, edge) / max(dot(edge, edge), 0.001), 0.0, 1.0);
        let radius = mix(segment.start.z, segment.end.z, fraction) * f32(extent.y);
        let distance = length(point - start - edge * fraction);
        let strength = mix(segment.start.w, segment.end.w, fraction);
        material = max(material, strength * (1.0 - smoothstep(0.45 * radius, radius, distance)));
    }
    atomicStore(&deposit[index(id.xy)], 0u);
    write_trail(vec2i(id.xy), material);
    textureStore(output, vec2i(id.xy), color(material));
}

@compute @workgroup_size(64)
fn move_and_deposit(@builtin(global_invocation_id) id: vec3u) {
    let agent = agents[id.x];
    let angle = agent.z;
    let sense = settings.y;
    let front = read_trail(vec2i(floor(agent.xy + sense * direction(angle))));
    let left = read_trail(vec2i(floor(agent.xy + sense * direction(angle - 0.63))));
    let right = read_trail(vec2i(floor(agent.xy + sense * direction(angle + 0.63))));
    var turn = 0.0;
    if left > front || right > front {
        if left > right {
            turn = -0.46;
        } else if right > left {
            turn = 0.46;
        }
    }
    let clock = u32(agent.w);
    let jitter = (random(id.x + clock * 16384u) - 0.5) * 0.26;
    let heading = (angle + turn + jitter + tau) % tau;
    let position = wrap(agent.xy + direction(heading) * settings.x);
    agents[id.x] = vec4f(position, heading, f32((clock + 1u) % 65536u));
    atomicAdd(&deposit[index(vec2u(position))], 1u);
}

@compute @workgroup_size(8, 8)
fn diffuse_and_decay(@builtin(global_invocation_id) id: vec3u) {
    let position = vec2i(id.xy);
    let neighbors = read_trail(position + vec2i(1, 0)) + read_trail(position - vec2i(1, 0))
                  + read_trail(position + vec2i(0, 1)) + read_trail(position - vec2i(0, 1));
    let amount = atomicExchange(&deposit[index(id.xy)], 0u);
    let diffusion = (4.0 * read_trail(position) + neighbors) * 0.125;
    write_trail(position, min(1.0, diffusion * (1.0 - settings.z) + f32(amount) * 0.036));
}

@compute @workgroup_size(8, 8)
fn publish_field(@builtin(global_invocation_id) id: vec3u) {
    let position = vec2i(id.xy);
    let material = read_trail(position);
    write_trail(position, material);
    textureStore(output, position, color(material));
}
