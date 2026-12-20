struct Profile {
    color: vec4f,
    size: f32,
    opacity: f32,
    speed: f32,
    blur: f32,
    sensor_angle: f32,
    rotate_angle: f32,
    distance: f32,
    evaporation: f32,
}

struct Controls {
    count: f32,
    mode: f32,
    weight: f32,
    additive: f32,
    background: vec4f,
    base: Profile,
    influenced: Profile,
    texture_weight: f32,
    path_weight: f32,
    padding: vec2f,
}

// Three scalars keep the storage stride at 12 bytes for the two million slots.
struct Agent {
    x: f32,
    y: f32,
    heading: f32,
}

@group(0) @binding(0) var<uniform> settings: Controls;
@group(0) @binding(1) var<uniform> extent: vec4u;
@group(0) @binding(2) var<storage, read_write> agents: array<Agent>;
@group(0) @binding(3) var<storage, read_write> field: array<atomic<u32>>;
@group(0) @binding(4) var upstream: texture_2d<f32>;
@group(0) @binding(5) var output: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(6) var<storage, read_write> pixels: array<u32>;
@group(0) @binding(7) var<storage, read> density: array<u32>;
@group(0) @binding(8) var intermediate: texture_2d<f32>;

const TAU = 6.28318530718;
const MASK = 65535u;
const UNIT = 1024.0;

fn index_of(p: vec2u) -> u32 {
    return p.y * extent.x + p.x;
}

fn wrap(p: vec2f) -> vec2f {
    let size = vec2f(extent.xy);
    return p - floor(p / size) * size;
}

fn texel(p: vec2f) -> vec2u {
    return min(vec2u(wrap(p)), extent.xy - 1u);
}

fn input_at(p: vec2u) -> vec4f {
    let uv = (vec2f(p) + 0.5) / vec2f(extent.xy);
    return textureLoad(upstream, vec2i(uv * vec2f(textureDimensions(upstream))), 0);
}

fn mask(c: vec4f) -> f32 {
    // The host supplies linear premultiplied RGBA. Missing inputs are transparent.
    return select(dot(c.rgb, vec3f(0.2126, 0.7152, 0.0722)), c.a, settings.mode > 0.5);
}

fn random(seed_value: u32) -> f32 {
    var v = seed_value * 747796405u + 2891336453u;
    v = ((v >> ((v >> 28u) + 4u)) ^ v) * 277803737u;
    return f32((v ^ (v >> 22u)) >> 8u) / 16777216.0;
}

@compute @workgroup_size(8, 8)
fn clear_field(@builtin(global_invocation_id) id: vec3u) {
    if any(id.xy >= extent.xy) { return; }
    pixels[index_of(id.xy)] = 0u;
}

@compute @workgroup_size(128)
fn seed(@builtin(global_invocation_id) id: vec3u) {
    let n = id.x * 3u;
    agents[id.x] = Agent(random(n) * f32(extent.x), random(n + 1u) * f32(extent.y), TAU * random(n + 2u));
}

// Square-root encoding gives faint trails extra precision across repeated
// diffusion steps. The high half counts fresh deposits until publish.
fn encode_history(level: f32) -> u32 {
    return min(MASK, u32(round(sqrt(level) * 8192.0)));
}

fn history(cell: u32) -> f32 {
    let value = f32(cell & MASK) / 8192.0;
    return value * value;
}

fn trail(p: vec2u) -> f32 {
    return history(atomicLoad(&field[index_of(p)]));
}

fn direction(angle: f32) -> vec2f {
    return vec2f(cos(angle), sin(angle));
}

fn sense(pos: vec2f, angle: f32, radius: f32) -> vec2f {
    let p = texel(pos + radius * direction(angle));
    return vec2f(saturate(trail(p)), mask(input_at(p)));
}

fn deposit(p: vec2u, opacity: f32) {
    let i = index_of(p);
    let amount = u32(round(opacity * UNIT));
    var old = atomicLoad(&field[i]);
    loop {
        let total = min(MASK, (old >> 16u) + amount);
        let updated = (old & MASK) | (total << 16u);
        if updated == old { break; }
        let result = atomicCompareExchangeWeak(&field[i], old, updated);
        if result.exchanged { break; }
        old = result.old_value;
    }
}

fn stamp(pos: vec2f, diameter: f32, opacity: f32) {
    if diameter <= 1.0 {
        deposit(texel(pos), opacity);
        return;
    }
    let reach = 0.5 * (diameter + 1.0);
    let first = vec2i(floor(pos - reach));
    let last = vec2i(floor(pos + reach));
    for (var y = first.y; y <= last.y; y++) {
        for (var x = first.x; x <= last.x; x++) {
            let center = vec2f(f32(x), f32(y)) + 0.5;
            let coverage = reach - length(center - pos);
            if coverage > 0.0 {
                deposit(texel(center), opacity * min(coverage, 1.0));
            }
        }
    }
}

@compute @workgroup_size(128)
fn advance(@builtin(global_invocation_id) id: vec3u) {
    if id.x >= u32(settings.count) { return; }
    let a = agents[id.x];
    let pos = vec2f(a.x, a.y);
    let t = settings.weight * mask(input_at(texel(pos)));
    let base = settings.base;
    let other = settings.influenced;
    let offset = radians(mix(base.sensor_angle, other.sensor_angle, t));
    let turn = radians(mix(base.rotate_angle, other.rotate_angle, t));
    let radius = mix(base.distance, other.distance, t);
    let front = sense(pos, a.heading, radius);
    let left = sense(pos, a.heading - offset, radius);
    let right = sense(pos, a.heading + offset, radius);
    let trails = vec3f(front.x, left.x, right.x);
    let paths = vec3f(front.y, left.y, right.y);
    // Sample ahead even when the agent is outside the mask. Only transfer
    // steering to the texture when it provides a directional cue.
    let guided = any(paths.yz != paths.xx);
    let bias = select(0.0, settings.weight * settings.path_weight, guided);
    let score = mix(trails, paths, bias);

    var steering = 0.0;
    if score.x < max(score.y, score.z) {
        steering = sign(score.z - score.y);
        if score.y == score.z || (bias == 0.0 && score.x < min(score.y, score.z)) {
            // Split at forks without randomly leaving a stronger texture path.
            let coin = random(id.x ^ bitcast<u32>(a.x) ^ bitcast<u32>(a.y));
            steering = select(-1.0, 1.0, coin > 0.5);
        }
    }
    let heading = (a.heading + steering * turn + TAU) % TAU;
    let next = wrap(pos + direction(heading) * mix(base.speed, other.speed, t));
    agents[id.x] = Agent(next.x, next.y, heading);
    let local = settings.weight * mask(input_at(texel(next)));
    stamp(next, mix(base.size, other.size, local), mix(base.opacity, other.opacity, local));
}

fn history_at(p: vec2u) -> f32 {
    return history(density[index_of(p)]);
}

// The RGBA8 output holds the four bytes of one float between the two passes.
fn read_row(p: vec2u) -> f32 {
    return bitcast<f32>(pack4x8unorm(textureLoad(intermediate, vec2i(p), 0)));
}

fn diffusion_radius(t: f32) -> f32 {
    let blur = mix(settings.base.blur, settings.influenced.blur, t);
    // Keep fine control over short distances and widen rapidly near maximum.
    return blur + 15.0 * pow(blur, 6.0);
}

fn wrapped(x: u32, offset: i32, size: u32) -> u32 {
    return u32((i32(x) + offset % i32(size) + i32(size)) % i32(size));
}

// A normalized bell spreads the previous frame only, with wraparound edges.
fn kernel(offset: i32, radius: f32) -> f32 {
    let x = f32(offset) / (radius + 1.0);
    let w = 1.0 - x * x;
    return w * w * w;
}

@compute @workgroup_size(8, 8)
fn horizontal(@builtin(global_invocation_id) id: vec3u) {
    let p = id.xy;
    if any(p >= extent.xy) { return; }
    let radius = diffusion_radius(settings.weight * mask(input_at(p)));
    var total = history_at(p);
    var norm = 1.0;
    for (var k = 1; k <= i32(ceil(radius)); k++) {
        let pair = history_at(vec2u(wrapped(p.x, -k, extent.x), p.y))
                 + history_at(vec2u(wrapped(p.x, k, extent.x), p.y));
        let w = kernel(k, radius);
        total += pair * w;
        norm += 2.0 * w;
    }
    textureStore(output, vec2i(p), unpack4x8unorm(bitcast<u32>(total / norm)));
}

@compute @workgroup_size(8, 8)
fn vertical(@builtin(global_invocation_id) id: vec3u) {
    let p = id.xy;
    if any(p >= extent.xy) { return; }
    let t = settings.weight * mask(input_at(p));
    let radius = diffusion_radius(t);
    var total = read_row(p);
    var norm = 1.0;
    for (var k = 1; k <= i32(ceil(radius)); k++) {
        let pair = read_row(vec2u(p.x, wrapped(p.y, -k, extent.y)))
                 + read_row(vec2u(p.x, wrapped(p.y, k, extent.y)));
        let w = kernel(k, radius);
        total += pair * w;
        norm += 2.0 * w;
    }
    let remaining = (total / norm) * (1.0 - mix(settings.base.evaporation, settings.influenced.evaporation, t));
    let i = index_of(p);
    pixels[i] = (pixels[i] & ~MASK) | encode_history(remaining);
}

fn draw(p: vec2u, level: f32) {
    let source = input_at(p);
    let t = settings.weight * mask(source);
    let color = mix(settings.base.color, settings.influenced.color, t);
    let weight = settings.texture_weight * t;
    let rgb = color.rgb * (1.0 - weight * source.a) + source.rgb * weight;
    let alpha = color.a * saturate(level);
    let energy = rgb * (color.a * level);
    // A single hit keeps its tint. Bright cores roll toward white, including
    // when the chosen color has a zero component that addition alone cannot lift.
    let peak = max(energy.r, max(energy.g, energy.b));
    let glow = mix(saturate(energy), vec3f(1.0), smoothstep(1.0, 5.0, peak));
    let light = mix(rgb * alpha, glow, settings.additive);
    let coverage = alpha * (1.0 - settings.additive);
    let background = settings.background;
    let behind = background.a * (1.0 - coverage);
    // The host discards RGB at zero alpha. Preserve emissive pixels with the
    // smallest representable coverage, keeping empty pixels fully transparent.
    let minimum = select(0.0, 1.0 / 255.0, any(light >= vec3f(0.5 / 255.0)));
    textureStore(output, vec2i(p), vec4f(light + background.rgb * behind, max(coverage + behind, minimum)));
}

// Add sharp deposits after diffusion. This exact trail drives the next tick.
@compute @workgroup_size(8, 8)
fn publish(@builtin(global_invocation_id) id: vec3u) {
    if any(id.xy >= extent.xy) { return; }
    let i = index_of(id.xy);
    let cell = pixels[i];
    let level = min(history(cell) + f32(cell >> 16u) / UNIT, 64.0);
    pixels[i] = encode_history(level);
    draw(id.xy, level);
}
