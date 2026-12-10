// Keep this layout in step with particle/gpu.rs.
#define MAX_EMITTERS 8
#define MAX_FORCES 8
#define MAX_HOOKS 8
#define POOL_HEADER (1 + MAX_EMITTERS)

struct Emitter {
    float4 positionRate;
    float4 rightLifetime;
    float4 upSpeed;
    float4 forwardCosSpread;
    float4 halfExtentGroup;
    float4 tint;
    float4 identity;
};

struct Force {
    float4 centerRadius;
    float4 axisStrength;
    float4 targetKind;
};

struct Hook {
    float4 configuration; // compiled function id, target group, mode (0 spawn, 1 force), reserved
    float4 a;
    float4 b;
    float4 c;
    float4 d;
};

cbuffer ParticleFrame : register(b0) {
    float4 frame;                 // output width, height, dt, reset
    float4 work;                  // slot count including counters, show time, elapsed, reserved
    float4 camera;                // position and tan(vertical fov/2)
    float4 cameraRight;           // right axis and orthographic half height (0 for perspective)
    float4 cameraUp;
    float4 cameraForward;
    float4 tint;                  // straight linear RGBA
    float4 appearance;            // diameter in output pixels, age fade, shape, scene seed
    float4 counts;                // emitter count, force count and GLSL instance count
    Emitter emitters[MAX_EMITTERS];
    Force forces[MAX_FORCES];
    Hook hooks[MAX_HOOKS];
};

struct Particle {
    float3 position;
    float age;
    float3 velocity;
    float lifetime;               // zero means a free slot, otherwise captured at birth
    float4 tint;
    uint generation;
    uint group;
    uint emitterSeed;
    uint claims;                  // atomics use this field only in the global header
};

RWStructuredBuffer<Particle> pool : register(u0);
StructuredBuffer<Particle> particles : register(t0);

float random(uint seed) {
    seed ^= seed >> 16;
    seed *= 0x7feb352d;
    seed ^= seed >> 15;
    seed *= 0x846ca68b;
    seed ^= seed >> 16;
    return (seed & 0x00ffffff) / 16777216.0;
}

// MG_HOOK_LIBRARY

bool applies(Hook hook, Particle p, uint mode) {
    uint group = (uint)hook.configuration.y;
    return (uint)hook.configuration.z == mode && (group == 0 || p.group == group);
}

Particle spawn(Emitter emitter, uint slot, uint generation, float age) {
    uint seed = (uint)appearance.w ^ ((uint)emitter.identity.x * 0x85ebca6b)
        ^ (slot + 0x9e3779b9 * (generation + 1));
    float phi = 6.2831853 * random(seed);
    float cosine = lerp(emitter.forwardCosSpread.w, 1.0, random(seed + 1747));
    float radial = sqrt(saturate(1.0 - cosine * cosine));
    float3 right = emitter.rightLifetime.xyz;
    float3 up = emitter.upSpeed.xyz;
    float3 forward = emitter.forwardCosSpread.xyz;
    float3 direction = right * (radial * cos(phi)) + up * (radial * sin(phi)) + forward * cosine;
    float3 jitter = (float3(random(seed + 87), random(seed + 911), random(seed + 2459)) * 2.0 - 1.0)
        * emitter.halfExtentGroup.xyz;
    Particle p = (Particle)0;
    p.velocity = direction * (emitter.upSpeed.w * lerp(0.65, 1.15, random(seed + 3559)));
    p.position = emitter.positionRate.xyz + jitter.x * right + jitter.y * up + jitter.z * forward;
    p.age = age;
    p.lifetime = emitter.rightLifetime.w;
    p.tint = emitter.tint;
    p.generation = generation;
    p.group = (uint)emitter.halfExtentGroup.w;
    p.emitterSeed = (uint)emitter.identity.x;
#ifdef MG_HAS_SPAWN
    for (uint hookIndex = 0; hookIndex < (uint)counts.z; ++hookIndex) {
        Hook hook = hooks[hookIndex];
        if (!applies(hook, p, 0)) continue;
        Particle edited = p;
        mgSpawn(edited, hook, seed, slot - POOL_HEADER, emitter.positionRate.xyz);
        if (all(isfinite(edited.position))) p.position = clamp(edited.position, -32768.0, 32768.0);
        if (all(isfinite(edited.velocity))) p.velocity = clamp(edited.velocity, -4096.0, 4096.0);
        if (isfinite(edited.lifetime)) p.lifetime = clamp(edited.lifetime, 0.05, 30.0);
        if (all(isfinite(edited.tint))) p.tint = saturate(edited.tint);
    }
    p.age = min(p.age, 0.999 * p.lifetime);
#endif
    p.position += max(p.age, 0.0) * p.velocity;
    return p;
}

[numthreads(1, 1, 1)]
void setup() {
    Particle total = (Particle)0;
    uint count = (uint)counts.x;
    uint first = 0;
    if (frame.w == 0.0 && count > 0) first = pool[0].generation % count;
    for (uint rank = 0; rank < count; ++rank) {
        // Rotate priority when the pool saturates so one emitter cannot monopolize births.
        uint index = (first + rank) % count;
        Emitter emitter = emitters[index];
        Particle counters = (Particle)0;
        counters.generation = (uint)emitter.identity.x;
        counters.group = total.group; // exclusive start of this emitter's ticket range
        if (frame.w == 0.0 && emitter.positionRate.w > 0.0) {
            Particle previous = pool[1 + index];
            float pending = emitter.positionRate.w * frame.z;
            if (previous.generation == counters.generation) pending += previous.age;
            float whole = floor(pending);
            counters.age = pending - whole;
            total.group += min((uint)whole, (uint)work.x - POOL_HEADER - total.group);
        }
        counters.emitterSeed = total.group; // end of range
        pool[1 + index] = counters;
    }
    for (uint unused = count; unused < MAX_EMITTERS; ++unused) pool[1 + unused] = (Particle)0;
    total.generation = first + 1;
    pool[0] = total;
}

Particle prewarm(uint slot) {
    float population = 0.0;
    for (uint i = 0; i < (uint)counts.x; ++i) population += emitters[i].positionRate.w * emitters[i].rightLifetime.w;
    float sample = ((float)(slot - POOL_HEADER) + 0.5) * max(1.0, population / (work.x - POOL_HEADER));
    for (uint index = 0; index < (uint)counts.x; ++index) {
        Emitter emitter = emitters[index];
        float count = emitter.positionRate.w * emitter.rightLifetime.w;
        if (sample < count) return spawn(emitter, slot, 0, sample / emitter.positionRate.w);
        sample -= count;
    }
    return (Particle)0;
}

float3 acceleration(Particle p, uint slot) {
    float3 sum = 0.0;
    for (uint i = 0; i < (uint)counts.y; ++i) {
        Force force = forces[i];
        uint target = (uint)force.targetKind.x;
        if (target != 0 && target != p.group) continue;
        float3 axis = force.axisStrength.xyz;
        float strength = force.axisStrength.w;
        if (force.targetKind.y == 0.0) {
            sum += axis * strength;
        } else {
            float3 offset = p.position - force.centerRadius.xyz;
            float3 tangent = cross(axis, offset);
            float lengthSquared = dot(tangent, tangent);
            float falloff = saturate(1.0 - length(offset) / force.centerRadius.w);
            if (lengthSquared > 1e-8) sum += tangent * (rsqrt(lengthSquared) * strength * falloff);
        }
    }
#ifdef MG_HAS_FORCE
    uint seed = (uint)appearance.w ^ (p.emitterSeed * 0x85ebca6b)
        ^ (slot + 0x9e3779b9 * (p.generation + 1));
    for (uint hookIndex = 0; hookIndex < (uint)counts.z; ++hookIndex) {
        Hook hook = hooks[hookIndex];
        if (!applies(hook, p, 1)) continue;
        float3 extra = mgForce(p, hook, seed, slot - POOL_HEADER);
        if (all(isfinite(extra))) sum += clamp(extra, -4096.0, 4096.0);
    }
#endif
    return sum;
}

[numthreads(64, 1, 1)]
void advance(uint3 invocation : SV_DispatchThreadID) {
    uint slot = invocation.x;
    if (slot < POOL_HEADER || slot >= (uint)work.x) return;
    if (frame.w != 0.0) {
        pool[slot] = prewarm(slot);
        return;
    }
    Particle p = pool[slot];
    if (p.lifetime > 0.0) {
        p.age += frame.z;
        if (p.age >= p.lifetime) p.lifetime = 0.0;
        else {
            p.velocity += acceleration(p, slot) * frame.z;
            p.position += p.velocity * frame.z;
        }
    }
    uint births = pool[0].group;
    if (p.lifetime == 0.0 && births != 0) {
        uint ticket;
        InterlockedAdd(pool[0].claims, 1, ticket);
        if (ticket < births) {
            for (uint i = 0; i < (uint)counts.x; ++i) {
                Particle counters = pool[1 + i];
                if (ticket >= counters.group && ticket < counters.emitterSeed) {
                    p = spawn(emitters[i], slot, p.generation + 1, frame.z * (ticket + 0.5) / births);
                    break;
                }
            }
        }
    }
    pool[slot] = p;
}

struct Raster {
    float4 position : SV_Position;
    float2 local : TEXCOORD0;
    float4 tint : TEXCOORD1;
};

Raster vertex(uint id : SV_VertexID, uint slot : SV_InstanceID) {
    static const float2 quad[6] = {
        float2(-1, -1), float2(-1, 1), float2(1, -1),
        float2(1, -1), float2(-1, 1), float2(1, 1)
    };
    Particle p = particles[slot];
    float3 view = p.position - camera.xyz;
    float depth = dot(view, cameraForward.xyz);
    Raster result;
    result.local = quad[id];
    result.tint = tint * p.tint;
    if (appearance.y > 0.0) result.tint.a *= saturate((1.0 - p.age / max(p.lifetime, 0.0001)) / appearance.y);
    if (slot < POOL_HEADER || p.lifetime <= 0.0 || depth <= 0.05) {
        result.position = float4(2.0, 2.0, 0.5, 1.0);
        return result;
    }
    float denominator = cameraRight.w > 0.0 ? cameraRight.w : depth * camera.w;
    float2 clip = float2(dot(view, cameraRight.xyz), dot(view, cameraUp.xyz)) / denominator;
    clip.x *= frame.y / frame.x;
    clip += result.local * appearance.x / frame.xy;
    result.position = float4(clip, 0.5, 1.0);
    return result;
}

float4 pixel(Raster input) : SV_Target {
    float radius = length(input.local);
    float shape = appearance.z == 2.0 ? 1.0 : (appearance.z == 1.0 ? step(radius, 1.0) : smoothstep(0.0, 0.5, 1.0 - radius));
    float alpha = input.tint.a * shape;
    return float4(input.tint.rgb * alpha, alpha);
}
