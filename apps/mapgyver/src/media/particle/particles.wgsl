// Same float4 constants, slot layout, and update order as particles.hlsl.
const MAX_EMITTERS = 8u;
const POOL_HEADER = 9u;
const EMITTERS = 9u;
const FORCES = 57u;
const HOOKS = 81u;
const ROUTES = 121u;
const GRADIENTS = 122u;
const OPTICAL_EMITTERS = 130u;
const OPTICAL_FORCES = 138u;
const GLOBAL_FORCE = 1u << 14u;
const SOFT_ADDITIVE = 1u << 15u;
const LOOK = 8u; // packed counts/pool, capacity, focus half-range, flags

fn emitter_count() -> u32 { return u32(registers[LOOK].x) & 15u; }
fn force_count() -> u32 { return (u32(registers[LOOK].x) >> 4u) & 15u; }
fn pool_count() -> u32 { return u32(registers[LOOK].x) >> 11u; }
fn pool_index() -> u32 { return (u32(registers[LOOK].x) >> 8u) & 7u; }
fn scene_index(slot: u32) -> u32 { return (slot - POOL_HEADER) * pool_count() + pool_index(); }
fn hook_count() -> u32 { return (u32(registers[LOOK].w) >> 16u) & 15u; }

struct Emitter {
    position_rate: vec4f,
    up_lifetime: vec4f,
    forward_speed: vec4f,
    extent_group: vec4f,
    tint: vec4f,
    identity: vec4f,
}
struct Force { center_radius: vec4f, axis_strength: vec4f, target_kind: vec4f }
struct Hook { configuration: vec4f, a: vec4f, b: vec4f, c: vec4f, d: vec4f }
struct Motion { position: vec3f, age: f32, velocity: vec3f, lifetime: f32, tint: vec4f }
// The three IDs are generation, group and emitter seed. Only the global header uses claims.
struct Particle { motion: Motion, ids: vec3u }
struct ComputeSlot { motion: Motion, ids: vec3u, claims: atomic<u32> }
struct RasterSlot { motion: Motion, ids: vec4u }

@group(0) @binding(0) var<uniform> registers: array<vec4f, 154>;
@group(0) @binding(1) var<storage, read_write> pool: array<ComputeSlot>;
@group(0) @binding(2) var<storage, read> particles: array<RasterSlot>;
@group(0) @binding(3) var optical_image_0: texture_2d<f32>;
@group(0) @binding(4) var optical_image_1: texture_2d<f32>;
@group(0) @binding(5) var optical_image_2: texture_2d<f32>;
@group(0) @binding(6) var optical_image_3: texture_2d<f32>;
@group(0) @binding(7) var optical_image_4: texture_2d<f32>;
@group(0) @binding(8) var optical_image_5: texture_2d<f32>;
@group(0) @binding(9) var optical_image_6: texture_2d<f32>;
@group(0) @binding(10) var optical_image_7: texture_2d<f32>;
@group(0) @binding(11) var optical_image_8: texture_2d<f32>;
@group(0) @binding(12) var optical_image_9: texture_2d<f32>;
@group(0) @binding(13) var optical_image_10: texture_2d<f32>;
@group(0) @binding(14) var optical_image_11: texture_2d<f32>;
@group(0) @binding(15) var optical_image_12: texture_2d<f32>;
@group(0) @binding(16) var optical_image_13: texture_2d<f32>;
@group(0) @binding(17) var optical_image_14: texture_2d<f32>;
@group(0) @binding(18) var optical_image_15: texture_2d<f32>;

fn optical_texel(image: texture_2d<f32>, uv: vec2f) -> vec4f {
    let size = textureDimensions(image);
    let position = clamp(uv * vec2f(size) - 0.5, vec2f(0.0), vec2f(size - 1u));
    let low = vec2i(position);
    let high = min(low + 1, vec2i(size) - 1);
    let f = fract(position);
    let a = mix(textureLoad(image, low, 0), textureLoad(image, vec2i(high.x, low.y), 0), f.x);
    let b = mix(textureLoad(image, vec2i(low.x, high.y), 0), textureLoad(image, high, 0), f.x);
    return mix(a, b, f.y);
}

fn optical_at(source: u32, uv: vec2f) -> vec4f {
    switch source {
        case 1u: { return optical_texel(optical_image_0, uv); }
        case 2u: { return optical_texel(optical_image_1, uv); }
        case 3u: { return optical_texel(optical_image_2, uv); }
        case 4u: { return optical_texel(optical_image_3, uv); }
        case 5u: { return optical_texel(optical_image_4, uv); }
        case 6u: { return optical_texel(optical_image_5, uv); }
        case 7u: { return optical_texel(optical_image_6, uv); }
        case 8u: { return optical_texel(optical_image_7, uv); }
        case 9u: { return optical_texel(optical_image_8, uv); }
        case 10u: { return optical_texel(optical_image_9, uv); }
        case 11u: { return optical_texel(optical_image_10, uv); }
        case 12u: { return optical_texel(optical_image_11, uv); }
        case 13u: { return optical_texel(optical_image_12, uv); }
        case 14u: { return optical_texel(optical_image_13, uv); }
        case 15u: { return optical_texel(optical_image_14, uv); }
        case 16u: { return optical_texel(optical_image_15, uv); }
        default: { return vec4f(0.0); }
    }
}

fn optical_weight(velocity: vec3f, sensitivity: f32) -> f32 {
    let floor = mix(0.005, 0.35, (1.0 - sensitivity) * (1.0 - sensitivity));
    return smoothstep(floor, 1.8 * floor, length(velocity));
}

fn optical_depth(field: vec4f) -> f32 { return clamp(2.0 * field.w - 1.0, 0.0, 1.0); }

fn optical_acceleration(force: Force, index: u32, offset: vec3f, sensitivity: f32) -> vec3f {
    let source = u32(force.target_kind.z);
    if source == 0u { return vec3f(0.0); }
    let right = force.axis_strength.xyz;
    let up = registers[OPTICAL_FORCES + index * 2u];
    let forward = registers[OPTICAL_FORCES + index * 2u + 1u];
    let xy = vec2f(dot(offset, right) / up.w, -dot(offset, up.xyz) / forward.w);
    let uv = xy + 0.5;
    if any(uv < vec2f(0.0)) || any(uv > vec2f(1.0)) { return vec3f(0.0); }
    let field = optical_at(source, uv);
    let depth = force.target_kind.w;
    var weight = optical_weight(vec3f(field.xy, select(0.0, field.z, depth != 0.0)), sensitivity);
    let fade = force.center_radius.w;
    if fade > 0.0 {
        let distance = abs(dot(offset, forward.xyz) - optical_depth(field) * depth);
        weight *= 1.0 - smoothstep(0.0, fade, distance);
    }
    return force.axis_strength.w * weight
        * (right * (field.x * up.w) - up.xyz * (field.y * forward.w) + forward.xyz * (field.z * depth));
}

fn route_at(index: u32, category: u32) -> u32 {
    let packed = bitcast<u32>(registers[ROUTES][category]);
    if index == 0u { return (packed & 1u) << 3u; }
    return (packed >> (4u * index - 3u)) & 15u;
}
// Match the cyclic trajectory in trajectory.rs: position/rate and initial momentum weights.
fn trajectory_weights(elapsed: f32, fade: f32, fastest: f32) -> vec2f {
    if fade < 0.0 {
        let u = clamp(elapsed / -fade, 0.0, 1.0);
        var duration = -fade;
        if fastest > 0.0 { duration = min(duration, 0.25 / fastest); }
        let rest = 1.0 - clamp(elapsed / duration, 0.0, 1.0);
        return vec2f((1.0 - u) * (1.0 - u) * (1.0 + 2.0 * u), min(elapsed, duration) * rest * rest);
    }
    if fade > 0.0 {
        let t = min(elapsed, fade);
        let u = t / fade;
        let ramp = t * u * u * (1.0 - 0.5 * u);
        return vec2f(ramp + (elapsed - t), t - ramp);
    }
    return vec2f(elapsed, 0.0);
}
fn pattern_offset(b: u32, member: u32) -> vec3f {
    let right_size = registers[b];
    let up_fade = registers[b + 1u];
    let settings = registers[b + 2u];
    let packed = abs(settings.x);
    let count = floor(packed);
    let weights = trajectory_weights(max(0.0, registers[1].y - settings.w), up_fade.w, abs(settings.z));
    let time = 2.0 * fract(packed) + dot(settings.yz, weights);
    if settings.x < 0.0 {
        let phase = fract(time + 0.5 * f32(member) / (count - 1.0));
        let line = 0.5 - abs(2.0 * phase - 1.0);
        return right_size.xyz * (right_size.w * line);
    }
    let angle = 6.2831853 * fract(time + f32(member) / count);
    return right_size.w * (cos(angle) * right_size.xyz + sin(angle) * up_fade.xyz);
}
fn emitter_at(index: u32) -> Emitter {
    let route = route_at(index, 0u);
    let base = route & 7u;
    let b = EMITTERS + base * 6u;
    var emitter = Emitter(registers[b], registers[b+1u], registers[b+2u], registers[b+3u], registers[b+4u], registers[b+5u]);
    if route >= 8u {
        let member = index - base;
        emitter.position_rate += vec4f(pattern_offset(b + 6u, member), 0.0);
        emitter.identity.x += f32(member * 104729u);
    }
    return emitter;
}
fn force_at(index: u32) -> Force {
    let route = route_at(index, 1u);
    let base = route & 7u;
    let b = FORCES + base * 3u;
    var force = Force(registers[b], registers[b+1u], registers[b+2u]);
    if route >= 8u && (u32(force.target_kind.x) & GLOBAL_FORCE) == 0u {
        force.center_radius += vec4f(pattern_offset(b + 3u, index - base), 0.0);
    }
    return force;
}
fn hook_at(index: u32) -> Hook {
    let b = HOOKS + index * 5u;
    return Hook(registers[b], registers[b+1u], registers[b+2u], registers[b+3u], registers[b+4u]);
}
fn load_particle(slot: u32) -> Particle { return Particle(pool[slot].motion, pool[slot].ids); }
fn store_particle(slot: u32, p: Particle) { pool[slot].motion = p.motion; pool[slot].ids = p.ids; }
fn finite(value: vec4f) -> bool {
    return all((bitcast<vec4u>(value) & vec4u(0x7f800000u)) < vec4u(0x7f800000u));
}
fn random(initial: u32) -> f32 {
    var seed = initial;
    seed ^= seed >> 16u;
    seed *= 0x7feb352du;
    seed ^= seed >> 15u;
    seed *= 0x846ca68bu;
    seed ^= seed >> 16u;
    return f32(seed & 0x00ffffffu) / 16777216.0;
}

// MG_HOOK_LIBRARY

fn applies(hook: Hook, p: Particle, mode: u32) -> bool {
    let group = u32(hook.configuration.y);
    return u32(hook.configuration.z) == mode && (group == 0u || p.ids.y == group);
}

fn torus_point(dimensions: vec2f, seed: u32) -> vec3f {
    let tube = dimensions.y;
    let major = dimensions.x + tube;
    let azimuth = 6.2831853 * random(seed + 87u);
    // Surface area is proportional to major + tube * cos(angle). Invert its CDF.
    let sample_angle = 6.2831853 * random(seed + 911u);
    var angle = sample_angle;
    if tube > 0.0 {
        var low = 0.0;
        var high = 6.2831853;
        let ratio = tube / major;
        for (var i = 0u; i < 12u; i++) {
            angle = 0.5 * (low + high);
            if angle + ratio * sin(angle) < sample_angle { low = angle; }
            else { high = angle; }
        }
    }
    let ring = major + tube * cos(angle);
    return vec3f(ring * cos(azimuth), ring * sin(azimuth), tube * sin(angle));
}

fn spawn(emitter: Emitter, index: u32, slot: u32, generation: u32, age: f32) -> Particle {
    let seed = u32(registers[7].w) ^ (u32(emitter.identity.x) * 0x85ebca6bu)
        ^ (scene_index(slot) + POOL_HEADER + 0x9e3779b9u * (generation + 1u));
    let phi = 6.2831853 * random(seed);
    let cosine = mix(emitter.identity.y, 1.0, random(seed + 1747u));
    let radial = sqrt(clamp(1.0 - cosine * cosine, 0.0, 1.0));
    let up = emitter.up_lifetime.xyz;
    let forward = emitter.forward_speed.xyz;
    let right = cross(up, forward);
    let direction = right * (radial * cos(phi)) + up * (radial * sin(phi)) + forward * cosine;
    let shape_group = u32(emitter.extent_group.w);
    var jitter: vec3f;
    var velocity = direction * (emitter.forward_speed.w * mix(0.65, 1.15, random(seed + 3559u)));
    if (shape_group >> 4u) == 2u {
        let settings = registers[OPTICAL_EMITTERS + index];
        var empty = Particle();
        empty.ids.x = generation;
        if settings.x == 0.0 { return empty; }
        var accepted = false;
        for (var attempt = 0u; attempt < 4u; attempt++) {
            let draw = seed + attempt * 12979u;
            let uv = vec2f(random(draw + 87u), random(draw + 911u));
            let field = optical_at(u32(settings.x), uv);
            let weight = optical_weight(vec3f(field.xy, select(0.0, field.z, settings.w != 0.0)), settings.y);
            if weight <= random(draw + 2459u) { continue; }
            let size = emitter.extent_group.xy;
            jitter = vec3f((uv.x - 0.5) * size.x, (0.5 - uv.y) * size.y, optical_depth(field) * settings.w);
            velocity = settings.z * weight * (right * (field.x * size.x) - up * (field.y * size.y)
                + forward * (field.z * settings.w));
            accepted = true;
            break;
        }
        if !accepted { return empty; }
    }
    else if (shape_group >> 4u) == 1u { jitter = torus_point(emitter.extent_group.xy, seed); }
    else {
        jitter = (vec3f(random(seed + 87u), random(seed + 911u), random(seed + 2459u)) * 2.0 - 1.0)
            * emitter.extent_group.xyz;
    }
    var p = Particle(Motion(
        emitter.position_rate.xyz + jitter.x * right + jitter.y * up + jitter.z * forward,
        age, velocity,
        emitter.up_lifetime.w, emitter.tint), vec3u(generation, shape_group & 15u, u32(emitter.identity.x)));
    if HAS_SPAWN {
        for (var i = 0u; i < hook_count(); i++) {
            let hook = hook_at(i);
            if !applies(hook, p, 0u) { continue; }
            let edited = mg_spawn(p, hook, seed, scene_index(slot), emitter.position_rate.xyz).motion;
            if finite(vec4f(edited.position, 0.0)) { p.motion.position = clamp(edited.position, vec3f(-32768.0), vec3f(32768.0)); }
            if finite(vec4f(edited.velocity, 0.0)) { p.motion.velocity = clamp(edited.velocity, vec3f(-4096.0), vec3f(4096.0)); }
            if finite(vec4f(edited.lifetime)) { p.motion.lifetime = clamp(edited.lifetime, 0.05, 30.0); }
            if finite(edited.tint) { p.motion.tint = clamp(edited.tint, vec4f(0.0), vec4f(1.0)); }
        }
        p.motion.age = min(p.motion.age, 0.999 * p.motion.lifetime);
    }
    p.motion.position += max(p.motion.age, 0.0) * p.motion.velocity;
    return p;
}

@compute @workgroup_size(1)
fn setup() {
    let frame = registers[0];
    let count = emitter_count();
    var total = Particle();
    var first = 0u;
    if frame.w == 0.0 && count > 0u { first = pool[0].ids.x % count; }
    for (var rank = 0u; rank < count; rank++) {
        let index = (first + rank) % count;
        let emitter = emitter_at(index);
        var counters = Particle();
        counters.ids.x = u32(emitter.identity.x);
        counters.ids.y = total.ids.y;
        counters.motion.age = f32(pool_index()) / f32(pool_count());
        if frame.w == 0.0 && emitter.position_rate.w > 0.0 {
            let previous = load_particle(1u + index);
            let pending = emitter.position_rate.w * frame.z / f32(pool_count())
                + select(counters.motion.age, previous.motion.age, previous.ids.x == counters.ids.x);
            let whole = floor(pending);
            counters.motion.age = pending - whole;
            // Bound the ticket count before converting an unrestricted authored rate.
            total.ids.y += u32(min(whole, f32(u32(registers[1].x) - POOL_HEADER - total.ids.y)));
        }
        counters.ids.z = total.ids.y;
        store_particle(1u + index, counters);
    }
    for (var unused = count; unused < MAX_EMITTERS; unused++) { store_particle(1u + unused, Particle()); }
    total.ids.x = first + 1u;
    store_particle(0u, total);
    atomicStore(&pool[0].claims, 0u);
}

fn prewarm(slot: u32) -> Particle {
    var population = 0.0;
    let emitters = emitter_count();
    for (var i = 0u; i < emitters; i++) {
        let emitter = emitter_at(i);
        if (u32(emitter.extent_group.w) >> 4u) == 2u { continue; }
        population += emitter.position_rate.w * emitter.up_lifetime.w;
    }
    var ticket = (f32(scene_index(slot)) + 0.5) * max(1.0, population / registers[LOOK].y);
    for (var i = 0u; i < emitters; i++) {
        let emitter = emitter_at(i);
        if (u32(emitter.extent_group.w) >> 4u) == 2u { continue; }
        let count = emitter.position_rate.w * emitter.up_lifetime.w;
        if ticket < count { return spawn(emitter, i, slot, 0u, ticket / emitter.position_rate.w); }
        ticket -= count;
    }
    return Particle();
}

fn lattice_gradient(cell: vec4u) -> vec4f {
    let seed = (cell.x * 0x8da6b343u) ^ (cell.y * 0xd8163841u)
        ^ (cell.z * 0xcb1ab31fu) ^ (cell.w * 0x165667b1u);
    let gradient = u32(random(seed) * 64.0);
    let axes = vec4u(0, 1, 2, 3);
    let signs = 1.0 - 2.0 * vec4f((vec4u(gradient) >> axes) & vec4u(1));
    return select(vec4f(0.0), signs, axes != vec4u(gradient >> 4u));
}

// 4D gradient noise. xyz are analytic spatial derivatives, w is the scalar field.
fn perlin(p: vec4f) -> vec4f {
    let cell = floor(p);
    let lattice = vec4u(cell - 256.0 * floor(cell / 256.0));
    let fraction = p - cell;
    let fade = fraction * fraction * fraction * (fraction * (fraction * 6.0 - 15.0) + 10.0);
    let spatial = fraction.xyz;
    let slope = 30.0 * spatial * spatial * (spatial - 1.0) * (spatial - 1.0);
    var result = vec4f(0.0);
    for (var index = 0u; index < 16u; index++) {
        let corner = (vec4u(index) >> vec4u(0, 1, 2, 3)) & vec4u(1);
        let corner_offset = vec4f(corner);
        let gradient = lattice_gradient((lattice + corner) & vec4u(255));
        let weight = mix(1.0 - fade, fade, corner_offset);
        let derivative = slope * (2.0 * corner_offset.xyz - 1.0);
        let product = weight.x * weight.y * weight.z * weight.w;
        let value = dot(gradient, fraction - corner_offset);
        result += vec4f(gradient.xyz * product + value * derivative * weight.yzx * weight.zxy * weight.w, value * product);
    }
    return result;
}

fn unit_or_zero(v: vec3f) -> vec3f {
    let square = dot(v, v);
    if square <= 1e-8 { return vec3f(0.0); }
    return v * inverseSqrt(square);
}

fn noise_vector(at: vec4f, curl: bool) -> vec3f {
    let a = perlin(at);
    let b = perlin(at + vec4f(19.1, 33.4, 47.2, 0.0));
    let c = perlin(at + vec4f(53.8, 11.7, 29.5, 0.0));
    if !curl { return vec3f(a.w, b.w, c.w); }
    return 0.5 * vec3f(c.y - b.z, a.z - c.x, b.x - a.y);
}

fn layered_noise(at: vec4f, settings: vec3f, curl: bool) -> vec3f {
    var sum = noise_vector(at, curl);
    var total = 1.0;
    var amp = settings.y;
    var sample_at = at;
    // Weight the resulting velocity field, not the vector potential. This keeps roughness
    // independent of lacunarity for Curl, while each octave still contributes a curl field.
    for (var i = 1u; i < u32(settings.x) && amp > 0.0; i++) {
        sample_at *= settings.z;
        sum += amp * noise_vector(sample_at, curl);
        total += amp;
        amp *= settings.y;
    }
    return sum / total;
}

fn field_vector(force: Force, kind: u32, offset: vec3f) -> vec3f {
    let axis = force.axis_strength.xyz;
    if kind == 0u || kind == 4u || kind == 8u { return axis; }
    if kind == 1u || kind == 3u { return unit_or_zero(cross(offset, axis)); }
    if kind == 2u { return unit_or_zero(offset); }
    if kind == 5u { return unit_or_zero(offset - axis * dot(axis, offset)); }
    let reflect_z = vec3f(1.0, 1.0, -1.0);
    let at = vec4f(offset * reflect_z * force.target_kind.z, registers[1].z * force.target_kind.w);
    return reflect_z * layered_noise(at, axis, kind == 7u);
}

fn force_weight(target_fade: u32, kind_factors: u32, offset: vec3f, radius: f32) -> f32 {
    if (target_fade & GLOBAL_FORCE) != 0u { return 1.0; }
    let fade = target_fade >> 4u;
    let inside = (kind_factors >> 4u) & 1023u;
    let outside = kind_factors >> 14u;
    if fade == 0u && inside == outside { return f32(inside) / 1023.0; }
    let distance = length(offset) / radius;
    let in_sphere = distance <= 1.0;
    let factor = f32(select(outside, inside, in_sphere)) / 1023.0;
    if factor == 0.0 || fade == 0u { return factor; }
    let progress = select(2.0 - distance, distance, in_sphere);
    return factor * (1.0 - (f32(fade) / 1023.0) * smoothstep(0.0, 1.0, progress));
}

// XYZ is acceleration and W is the sum of local linear drag rates.
fn forces_at(p: Particle, slot: u32) -> vec4f {
    var sum = vec3f(0.0);
    var damping = 0.0;
    for (var i = 0u; i < force_count(); i++) {
        let force = force_at(i);
        let target_fade = u32(force.target_kind.x);
        let group = target_fade & 15u;
        if group != 0u && group != p.ids.y { continue; }
        let strength = force.axis_strength.w;
        if strength == 0.0 { continue; }
        let offset = p.motion.position - force.center_radius.xyz;
        let kind_factors = u32(force.target_kind.y);
        let kind = kind_factors & 15u;
        if kind == 10u {
            sum += optical_acceleration(force, i, offset, f32(target_fade >> 4u) / 1023.0);
            continue;
        }
        let weighted = strength * force_weight(target_fade, kind_factors, offset, force.center_radius.w);
        if weighted == 0.0 { continue; }
        if kind == 9u {
            damping += weighted;
        } else {
            sum += weighted * field_vector(force, kind, offset);
        }
    }
    if HAS_FORCE {
        let seed = u32(registers[7].w) ^ (p.ids.z * 0x85ebca6bu)
            ^ (scene_index(slot) + POOL_HEADER + 0x9e3779b9u * (p.ids.x + 1u));
        for (var i = 0u; i < hook_count(); i++) {
            let hook = hook_at(i);
            if !applies(hook, p, 1u) { continue; }
            let extra = mg_force(p, hook, seed, scene_index(slot));
            if finite(vec4f(extra, 0.0)) { sum += clamp(extra, vec3f(-4096.0), vec3f(4096.0)); }
        }
    }
    return vec4f(sum, damping);
}

@compute @workgroup_size(64)
fn advance(@builtin(global_invocation_id) invocation: vec3u) {
    let slot = invocation.x;
    let frame = registers[0];
    if slot < POOL_HEADER || slot >= u32(registers[1].x) { return; }
    if frame.w != 0.0 { store_particle(slot, prewarm(slot)); return; }
    var p = load_particle(slot);
    if p.motion.lifetime > 0.0 {
        p.motion.age += frame.z;
        if p.motion.age >= p.motion.lifetime { p.motion.lifetime = 0.0; }
        else {
            let force = forces_at(p, slot);
            let drag = force.w * frame.z;
            if drag == 0.0 {
                p.motion.velocity += force.xyz * frame.z;
            } else {
                let decay = exp(-drag);
                // Integrate dv/dt = force - damping * v with rates held for this step.
                // The small-argument limit avoids cancellation in 1 - exp(-drag).
                var response = 1.0 - 0.5 * drag;
                if drag > 0.001 { response = (1.0 - decay) / drag; }
                p.motion.velocity = decay * p.motion.velocity + force.xyz * (frame.z * response);
            }
            p.motion.position += p.motion.velocity * frame.z;
        }
    }
    let births = pool[0].ids.y;
    if p.motion.lifetime == 0.0 && births != 0u {
        let ticket = atomicAdd(&pool[0].claims, 1u);
        if ticket < births {
            for (var i = 0u; i < emitter_count(); i++) {
                let counters = pool[1u + i].ids;
                if ticket >= counters.y && ticket < counters.z {
                    p = spawn(emitter_at(i), i, slot, p.ids.x + 1u, frame.z * (f32(ticket) + 0.5) / f32(births));
                    break;
                }
            }
        }
    }
    store_particle(slot, p);
}

struct Raster {
    @builtin(position) position: vec4f,
    @location(0) local: vec2f,
    @location(1) tint: vec4f,
    @location(2) @interpolate(flat) defocus: vec3f, // sharp half size XY and blur radius, in pixels
}

fn size_sample(i: u32) -> f32 {
    let lane = 1u + i / 2u;
    let packed = u32(registers[EMITTERS + 6u * (lane / 2u) + 5u][2u + lane % 2u]);
    return f32((packed >> (12u * (i % 2u))) & 4095u) * (1.0 / 4095.0);
}

fn size_at(age: f32, flags: u32) -> f32 {
    if (flags & 2u) == 0u { return 1.0; }
    let sample = clamp(age, 0.0, 1.0) * 29.0;
    let a = u32(sample);
    let b = min(a + 1u, 29u);
    return mix(size_sample(a), size_sample(b), fract(sample));
}

fn gradient_stop(start: u32, i: u32) -> vec2f {
    let pair = registers[GRADIENTS + start + i / 2u];
    return select(pair.zw, pair.xy, i % 2u == 0u);
}

fn stop_color(packed: f32) -> vec4f {
    let bits = bitcast<u32>(packed);
    let rgba = (((bits & 0x7fffffffu) << 1u) - 0x01000000u) | (bits >> 31u);
    return vec4f(f32(rgba & 255u), f32((rgba >> 8u) & 255u), f32((rgba >> 16u) & 255u), f32(rgba >> 24u))
        / vec4f(255.0, 255.0, 255.0, 127.0);
}

fn gradient_at(start: u32, count: u32, position: f32) -> vec4f {
    var left = gradient_stop(start, 0u);
    for (var i = 1u; i < count; i++) {
        let right = gradient_stop(start, i);
        let end = right.x % 2.0;
        if position < end {
            let begin = left.x % 2.0;
            if position <= begin || (left.x >= 2.0 && left.x < 4.0) { return stop_color(left.y); }
            var amount = clamp((position - begin) / (end - begin), 0.0, 1.0);
            if left.x >= 4.0 { amount = amount * amount * (3.0 - 2.0 * amount); }
            return mix(stop_color(left.y), stop_color(right.y), amount);
        }
        left = right;
    }
    return stop_color(left.y);
}

fn orbit_yaw(v: vec3f, s: f32, c: f32) -> vec3f {
    return vec3f(c * v.x + s * v.z, v.y, c * v.z - s * v.x);
}

// Four raster-prefix registers are enough for a face or panorama. The simulation
// keeps its original register layout and never reads these raster-only lanes.
fn immersive_clip(mode: i32, world_view: vec3f) -> vec3f {
    let q = -registers[4].xyz;
    let qw = sqrt(clamp(1.0 - dot(q, q), 0.0, 1.0));
    let t = 2.0 * cross(q, world_view);
    let view = world_view + qw * t + cross(q, t);
    let geometry = registers[3];
    if mode == 1 {
        if view.z <= 0.0001 || registers[4].w <= 0.0001 { return vec3f(0.0); }
        let scale = registers[4].w / view.z;
        return vec3f(view.xy * geometry.xy * scale + geometry.zw, 1.0 / (scale * geometry.y));
    }
    let distance = length(view);
    if distance <= 0.0001 { return vec3f(0.0); }
    let pi = 3.14159265359;
    if mode == 2 {
        let eye = vec3f(registers[HOOKS + 25u].w, registers[HOOKS + 30u].w, registers[HOOKS + 35u].w);
        let ray = view / distance;
        let a = dot(ray.xz, ray.xz);
        let b = dot(eye.xz, ray.xz);
        let c = dot(eye.xz, eye.xz) - geometry.x * geometry.x;
        let discriminant = b * b - a * c;
        if a <= 0.00000001 || discriminant < 0.0 { return vec3f(0.0); }
        let root = sqrt(discriminant);
        var hit = (-b - root) / a;
        if hit <= 0.00001 { hit = (-b + root) / a; }
        if hit <= 0.00001 { return vec3f(0.0); }
        let point = eye + hit * ray;
        let angle = atan2(point.x, point.z) - geometry.z;
        let wrapped = (fract(angle / (2.0 * pi) + 0.5) - 0.5) * (2.0 * pi);
        return vec3f(wrapped / geometry.w, 2.0 * point.y / geometry.y - 1.0,
                     (0.5 * geometry.y) * (distance / hit));
    }
    // Scale a non-hemispherical dome into the angular master. +Z is the front,
    // placed at the bottom of the circular master; the zenith is at its center.
    let horizontal = length(view.xz);
    let vertical = view.y * geometry.x;
    let theta = atan2(horizontal, vertical);
    if mode == 5 {
        var azimuth = 0.0;
        if horizontal > 0.000001 { azimuth = atan2(view.x, view.z); }
        return vec3f(azimuth / pi, 1.0 - 2.0 * theta / pi, distance * (pi * 0.5));
    }
    let half_fov = select(pi / 2.0, 7.0 * pi / 12.0, mode == 4);
    if horizontal <= 0.000001 && vertical < 0.0 { return vec3f(0.0); }
    return vec3f(vec2f(view.x, -view.z) * ((theta / half_fov) / max(horizontal, 0.000001)), distance * half_fov);
}

@vertex
fn vertex(@builtin(vertex_index) id: u32, @builtin(instance_index) slot: u32) -> Raster {
    let quad = array<vec2f, 6>(vec2f(-1, -1), vec2f(-1, 1), vec2f(1, -1), vec2f(1, -1), vec2f(-1, 1), vec2f(1, 1));
    let p = particles[slot].motion;
    let appearance = registers[7];
    let local = quad[id % 6u];
    let hidden = Raster(vec4f(2.0, 2.0, 0.5, 1.0), local, vec4f(0.0), vec3f(0.0));
    if slot < POOL_HEADER || p.lifetime <= 0.0 { return hidden; }
    let mode = i32(max(-registers[2].w, 0.0));
    let wrapping = mode == 5 || (mode == 2 && registers[3].w >= 3.1415925);
    if mode == 6 || (id >= 6u && !wrapping) { return hidden; }
    var eye = registers[2].xyz;
    var right = registers[3].xyz;
    var up = registers[4].xyz;
    var forward = registers[5].xyz;
    let editor_view = mode == 0 && registers[4].w < 0.0;
    if mode == 0 && !editor_view {
        right.y = 0.0;
        up = cross(forward, right);
    }
    let speed = vec2f(registers[HOOKS + 25u].w, registers[HOOKS + 30u].w);
    // Standard output encodes the initial pan sign in look so a negative width still marks the editor.
    let pan = registers[4].w;
    let initial_speed = vec2f(select(pan, -pan, (u32(registers[LOOK].w) & (1u << 20u)) != 0u), registers[5].w);
    if mode == 0 && !editor_view && (any(speed != vec2f(0.0)) || any(initial_speed != vec2f(0.0))) {
        let elapsed = max(0.0, registers[1].y - registers[ROUTES].z);
        let weights = trajectory_weights(elapsed, registers[ROUTES].w, max(abs(initial_speed.x), abs(initial_speed.y)));
        let angle = fract(speed * weights.x + initial_speed * weights.y) * 6.28318530718;
        let s = sin(angle);
        let c = cos(angle);
        right = orbit_yaw(right, s.x, c.x);
        up = orbit_yaw(up, s.x, c.x);
        forward = orbit_yaw(forward, s.x, c.x);
        let pitched = c.y * forward + s.y * up;
        up = c.y * up - s.y * forward;
        eye += (registers[5].xyz - pitched) * registers[HOOKS + 35u].w;
        forward = pitched;
    }
    let view = p.position - eye;
    let depth = select(dot(view, forward), length(view), mode > 0);
    if mode == 0 && depth <= 0.05 { return hidden; }
    var distance_alpha = 1.0;
    if !editor_view {
        let limits = select(vec4f(registers[4].xyz, registers[3].y), registers[5], mode > 0);
        if depth < limits.x || (limits.z >= 0.0 && depth > limits.z) { return hidden; }
        if limits.y > 0.0 { distance_alpha *= smoothstep(0.0, limits.y, depth - limits.x); }
        if limits.w > 0.0 { distance_alpha *= smoothstep(0.0, limits.w, limits.z - depth); }
    }
    let flags = u32(registers[LOOK].w);
    let age = clamp(p.age / max(p.lifetime, 0.0001), 0.0, 1.0);
    var tint = select(p.tint, registers[6], (flags & 1u) != 0u);
    let life_stops = (flags >> 2u) & 31u;
    let speed_stops = (flags >> 7u) & 31u;
    if life_stops > 0u { tint *= gradient_at(0u, life_stops, age); }
    if speed_stops > 0u {
        let speed = clamp(length(p.velocity) / registers[EMITTERS + 5u].z, 0.0, 1.0);
        tint *= gradient_at((life_stops + 1u) / 2u, speed_stops, speed);
    }
    if appearance.y > 0.0 { tint.a *= clamp((1.0 - age) / appearance.y, 0.0, 1.0); }
    tint.a *= distance_alpha;
    let ortho = registers[3].w;
    // Positive W is the fixed output ortho half-height. Negative W blends the editor projection.
    var denominator = select(depth * registers[2].w - ortho, ortho, ortho > 0.0);
    let frame = registers[0];
    let viewport = select(frame.xy, vec2f(-registers[4].w, registers[5].w), editor_view);
    var view_plane = vec2f(0.0);
    var clip = vec2f(0.0);
    if mode == 0 {
        view_plane = vec2f(dot(view, right), dot(view, up)) / denominator;
        clip = view_plane * vec2f(viewport.y / viewport.x, 1.0);
    } else {
        let projected = immersive_clip(mode, view);
        if projected.z <= 0.0 { return hidden; }
        clip = projected.xy;
        denominator = max(projected.z, 0.0001);
    }
    var offset = local;
    var along = vec2f(1.0, 0.0);
    var aspect = 1.0;
    let stretch = registers[HOOKS].w;
    if stretch > 0.0 {
        var motion = vec2f(dot(p.velocity, right), dot(p.velocity, up));
        if mode > 0 {
            let next_view = view + p.velocity * (max(length(view), 0.01) * 0.001 / max(length(p.velocity), 0.0001));
            let next = immersive_clip(mode, next_view);
            motion = select(vec2f(0.0), next.xy - clip, next.z > 0.0);
            if wrapping { motion.x -= 2.0 * round(0.5 * motion.x); }
            motion.x *= viewport.x / viewport.y;
        } else if ortho <= 0.0 {
            // Differentiate the projected position up to a common positive scale.
            motion -= view_plane * (dot(p.velocity, forward) * registers[2].w);
        }
        let speed = length(motion);
        if speed > 0.00001 {
            along = motion / speed;
            aspect = stretch;
            offset = along * (local.x * aspect) + vec2f(-along.y, along.x) * local.y;
        }
    }
    // At the default framing the visible half-height is about 2.67 world units.
    // Use the center's projection for the quad too, including the editor's blended lens.
    let diameter = appearance.x * size_at(age, flags) * (2.67 / denominator);
    if id >= 6u { clip.x += select(2.0, -2.0, clip.x >= 0.0); }
    clip += offset * diameter / viewport;
    let max_blur = registers[HOOKS + 15u].w;
    var defocus = vec3f(0.0);
    // The negative viewport-width marker selects the unblurred editor camera.
    if !editor_view && max_blur > 0.0 && diameter > 0.0 {
        let focus = registers[HOOKS + 10u].w;
        let outside_focus = max(abs(depth - focus) - registers[LOOK].z, 0.0);
        let blur = max_blur * clamp(outside_focus / select(max(depth, 0.0001), focus, mode == 0 && ortho > 0.0), 0.0, 1.0);
        if blur > 0.0 {
            let half_size = max((0.5 * diameter) * vec2f(aspect, 1.0), vec2f(0.0001));
            let halo = along * local.x + vec2f(-along.y, along.x) * local.y;
            clip += halo * (2.0 * blur) / viewport;
            let coverage = half_size / (half_size + blur);
            let opacity_scale = coverage.x * coverage.y;
            // Increase emitted light if requested, without increasing the particle's coverage.
            tint = vec4f(tint.rgb * mix(1.0, appearance.z, 1.0 - opacity_scale), tint.a * opacity_scale);
            defocus = vec3f(half_size, blur);
        }
    }
    return Raster(vec4f(clip, 0.5, 1.0), local, tint, defocus);
}

fn defocus_shape(uv: vec2f, half_size: vec2f, blur: f32, edge: f32, square: bool, style: u32) -> f32 {
    let transition = clamp(blur / max(min(half_size.x, half_size.y), 1.0), 0.0, 1.0);
    if style == 1u {
        // Fast path: polynomial falloff in squared space, with no length or exponential.
        let extent = max(uv.x, uv.y);
        let radius2 = select(dot(uv, uv), extent * extent, square);
        let inner = (1.0 - transition) * (1.0 - edge);
        return clamp((1.0 - radius2) / max(1.0 - inner * inner, 0.0001), 0.0, 1.0);
    }

    var aperture = 0.0;
    if style == 2u {
        // Elliptical Gaussian with a continuous cutoff at the expanded quad's edge.
        aperture = clamp((exp2(-4.0 * dot(uv, uv)) - 0.0625) * (16.0 / 15.0), 0.0, 1.0);
    } else if style == 3u {
        // Six-bladed aperture with a short feather along its rim.
        let hex = max(uv.y * 1.15470054, uv.x + uv.y * 0.57735027);
        aperture = 1.0 - smoothstep(0.82, 1.0, hex);
    }
    if style != 0u && transition >= 1.0 { return aperture; }

    // Keep the original edge near focus, including for the alternative aperture shapes.
    let local = uv * (1.0 + blur / half_size);
    let radius = select(length(local), max(local.x, local.y), square);
    let pixel_scale = select(min(half_size.x, half_size.y), length(local * half_size) / max(radius, 0.0001), radius > 0.0001);
    let soft = smoothstep(-blur, blur + edge * pixel_scale, (1.0 - radius) * pixel_scale);
    return select(mix(soft, aperture, transition), soft, style == 0u);
}

@fragment
fn pixel(input: Raster) -> @location(0) vec4f {
    let mode = i32(max(-registers[2].w, 0.0));
    if mode == 3 || mode == 4 {
        let circle = input.position.xy * 2.0 / registers[0].xy - vec2f(1.0);
        if dot(circle, circle) > 1.0 { discard; }
    }
    let uv = abs(input.local);
    let flags = u32(registers[LOOK].w);
    let square = (flags & (1u << 12u)) != 0u;
    let edge = registers[HOOKS + 5u].w; // The second hook's configuration W is raster-only.
    var shape: f32;
    if input.defocus.z > 0.0 {
        shape = defocus_shape(uv, input.defocus.xy, input.defocus.z, edge, square, (flags >> 13u) & 3u);
    } else {
        let radius = select(length(uv), max(uv.x, uv.y), square);
        shape = step(radius, 1.0);
        if edge > 0.0 { shape = smoothstep(0.0, edge, 1.0 - radius); }
    }
    let alpha = input.tint.a * shape;
    var light = input.tint.rgb * (alpha * registers[HOOKS + 20u].w);
    if (flags & SOFT_ADDITIVE) != 0u { light = clamp(light, vec3f(0.0), vec3f(1.0)); }
    return vec4f(light, alpha);
}
