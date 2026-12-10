// Same float4 constants, slot layout, and update order as particles.hlsl.
const MAX_EMITTERS = 8u;
const POOL_HEADER = 9u;
const EMITTERS = 9u;
const FORCES = 65u;
const HOOKS = 89u;

struct Emitter {
    position_rate: vec4f,
    right_lifetime: vec4f,
    up_speed: vec4f,
    forward_spread: vec4f,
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

@group(0) @binding(0) var<uniform> registers: array<vec4f, 129>;
@group(0) @binding(1) var<storage, read_write> pool: array<ComputeSlot>;
@group(0) @binding(2) var<storage, read> particles: array<RasterSlot>;

fn emitter_at(index: u32) -> Emitter {
    let b = EMITTERS + index * 7u;
    return Emitter(registers[b], registers[b+1u], registers[b+2u], registers[b+3u], registers[b+4u], registers[b+5u], registers[b+6u]);
}
fn force_at(index: u32) -> Force {
    let b = FORCES + index * 3u;
    return Force(registers[b], registers[b+1u], registers[b+2u]);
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

fn spawn(emitter: Emitter, slot: u32, generation: u32, age: f32) -> Particle {
    let seed = u32(registers[7].w) ^ (u32(emitter.identity.x) * 0x85ebca6bu)
        ^ (slot + 0x9e3779b9u * (generation + 1u));
    let phi = 6.2831853 * random(seed);
    let cosine = mix(emitter.forward_spread.w, 1.0, random(seed + 1747u));
    let radial = sqrt(clamp(1.0 - cosine * cosine, 0.0, 1.0));
    let right = emitter.right_lifetime.xyz;
    let up = emitter.up_speed.xyz;
    let forward = emitter.forward_spread.xyz;
    let direction = right * (radial * cos(phi)) + up * (radial * sin(phi)) + forward * cosine;
    let jitter = (vec3f(random(seed + 87u), random(seed + 911u), random(seed + 2459u)) * 2.0 - 1.0)
        * emitter.extent_group.xyz;
    var p = Particle(Motion(
        emitter.position_rate.xyz + jitter.x * right + jitter.y * up + jitter.z * forward,
        age, direction * (emitter.up_speed.w * mix(0.65, 1.15, random(seed + 3559u))),
        emitter.right_lifetime.w, emitter.tint), vec3u(generation, u32(emitter.extent_group.w), u32(emitter.identity.x)));
    if HAS_SPAWN {
        for (var i = 0u; i < u32(registers[8].z); i++) {
            let hook = hook_at(i);
            if !applies(hook, p, 0u) { continue; }
            let edited = mg_spawn(p, hook, seed, slot - POOL_HEADER, emitter.position_rate.xyz).motion;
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
    let count = u32(registers[8].x);
    var total = Particle();
    var first = 0u;
    if frame.w == 0.0 && count > 0u { first = pool[0].ids.x % count; }
    for (var rank = 0u; rank < count; rank++) {
        let index = (first + rank) % count;
        let emitter = emitter_at(index);
        var counters = Particle();
        counters.ids.x = u32(emitter.identity.x);
        counters.ids.y = total.ids.y;
        if frame.w == 0.0 && emitter.position_rate.w > 0.0 {
            let previous = load_particle(1u + index);
            var pending = emitter.position_rate.w * frame.z;
            if previous.ids.x == counters.ids.x { pending += previous.motion.age; }
            let whole = floor(pending);
            counters.motion.age = pending - whole;
            total.ids.y += min(u32(whole), u32(registers[1].x) - POOL_HEADER - total.ids.y);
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
    let emitters = u32(registers[8].x);
    for (var i = 0u; i < emitters; i++) {
        let emitter = emitter_at(i);
        population += emitter.position_rate.w * emitter.right_lifetime.w;
    }
    var ticket = (f32(slot - POOL_HEADER) + 0.5) * max(1.0, population / (registers[1].x - f32(POOL_HEADER)));
    for (var i = 0u; i < emitters; i++) {
        let emitter = emitter_at(i);
        let count = emitter.position_rate.w * emitter.right_lifetime.w;
        if ticket < count { return spawn(emitter, slot, 0u, ticket / emitter.position_rate.w); }
        ticket -= count;
    }
    return Particle();
}

fn acceleration(p: Particle, slot: u32) -> vec3f {
    var sum = vec3f(0.0);
    for (var i = 0u; i < u32(registers[8].y); i++) {
        let force = force_at(i);
        let group = u32(force.target_kind.x);
        if group != 0u && group != p.ids.y { continue; }
        let axis = force.axis_strength.xyz;
        if force.target_kind.y == 0.0 { sum += axis * force.axis_strength.w; }
        else {
            let offset = p.motion.position - force.center_radius.xyz;
            let tangent = cross(axis, offset);
            let square = dot(tangent, tangent);
            let falloff = clamp(1.0 - length(offset) / force.center_radius.w, 0.0, 1.0);
            if square > 1e-8 { sum += tangent * (inverseSqrt(square) * force.axis_strength.w * falloff); }
        }
    }
    if HAS_FORCE {
        let seed = u32(registers[7].w) ^ (p.ids.z * 0x85ebca6bu) ^ (slot + 0x9e3779b9u * (p.ids.x + 1u));
        for (var i = 0u; i < u32(registers[8].z); i++) {
            let hook = hook_at(i);
            if !applies(hook, p, 1u) { continue; }
            let extra = mg_force(p, hook, seed, slot - POOL_HEADER);
            if finite(vec4f(extra, 0.0)) { sum += clamp(extra, vec3f(-4096.0), vec3f(4096.0)); }
        }
    }
    return sum;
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
            p.motion.velocity += acceleration(p, slot) * frame.z;
            p.motion.position += p.motion.velocity * frame.z;
        }
    }
    let births = pool[0].ids.y;
    if p.motion.lifetime == 0.0 && births != 0u {
        let ticket = atomicAdd(&pool[0].claims, 1u);
        if ticket < births {
            for (var i = 0u; i < u32(registers[8].x); i++) {
                let counters = pool[1u + i].ids;
                if ticket >= counters.y && ticket < counters.z {
                    p = spawn(emitter_at(i), slot, p.ids.x + 1u, frame.z * (f32(ticket) + 0.5) / f32(births));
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
}

@vertex
fn vertex(@builtin(vertex_index) id: u32, @builtin(instance_index) slot: u32) -> Raster {
    let quad = array<vec2f, 6>(vec2f(-1, -1), vec2f(-1, 1), vec2f(1, -1), vec2f(1, -1), vec2f(-1, 1), vec2f(1, 1));
    let p = particles[slot].motion;
    let view = p.position - registers[2].xyz;
    let depth = dot(view, registers[5].xyz);
    let appearance = registers[7];
    let local = quad[id];
    var tint = registers[6] * p.tint;
    if appearance.y > 0.0 { tint.a *= clamp((1.0 - p.age / max(p.lifetime, 0.0001)) / appearance.y, 0.0, 1.0); }
    if slot < POOL_HEADER || p.lifetime <= 0.0 || depth <= 0.05 { return Raster(vec4f(2.0, 2.0, 0.5, 1.0), local, tint); }
    let right = registers[3];
    let denominator = select(depth * registers[2].w, right.w, right.w > 0.0);
    let frame = registers[0];
    var clip = vec2f(dot(view, right.xyz), dot(view, registers[4].xyz)) / denominator;
    clip.x *= frame.y / frame.x;
    clip += local * appearance.x / frame.xy;
    return Raster(vec4f(clip, 0.5, 1.0), local, tint);
}

@fragment
fn pixel(input: Raster) -> @location(0) vec4f {
    let radius = length(input.local);
    let appearance = registers[7].z;
    var shape = smoothstep(0.0, 0.5, 1.0 - radius);
    if appearance == 1.0 { shape = step(radius, 1.0); }
    if appearance == 2.0 { shape = 1.0; }
    let alpha = input.tint.a * shape;
    return vec4f(input.tint.rgb * alpha, alpha);
}
