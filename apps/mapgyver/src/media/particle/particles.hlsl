// Built-in point emitter and camera. Each compute lane owns one structured slot.
cbuffer ParticleFrame : register(b0) {
    float4 frame;                 // output width, height, dt, reset
    float4 work;                  // slot count, show time, reserved, reserved
    float4 emitter;               // position and rate
    float4 motion;                // lifetime, speed, cone half-angle, size in px
    float4 camera;                // position and tan(vertical fov/2)
    float4 tint;                  // straight linear RGBA
};

struct Particle {
    float3 position;
    float age;
    float3 velocity;
    uint generation;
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

Particle spawn(uint slot, uint generation, float age) {
    uint seed = slot + 0x9e3779b9 * (generation + 1);
    float phi = 6.2831853 * random(seed);
    float cosine = lerp(cos(motion.z), 1.0, random(seed + 1747));
    float radial = sqrt(saturate(1.0 - cosine * cosine));
    float3 direction = float3(radial * cos(phi), cosine, radial * sin(phi));
    Particle p;
    p.velocity = direction * (motion.y * lerp(0.65, 1.15, random(seed + 3559)));
    p.position = emitter.xyz + max(age, 0.0) * p.velocity;
    p.age = age;
    p.generation = generation;
    return p;
}

[numthreads(64, 1, 1)]
void advance(uint3 invocation : SV_DispatchThreadID) {
    uint slot = invocation.x;
    if (slot >= (uint)work.x) return;
    float lifetime = motion.x;
    float rate = emitter.w;
    float period = max(lifetime, work.x / max(rate, 0.01));
    if (frame.w != 0.0) {
        // Start with a visible steady-state distribution rather than a blank first frame.
        float birth = rate > 0.0 ? lifetime - (slot + 0.5) * period / work.x : -1.0;
        pool[slot] = spawn(slot, 0, birth);
        return;
    }
    Particle p = pool[slot];
    float before = p.age;
    p.age += frame.z;
    if (before < 0.0 && p.age >= 0.0) {
        if (rate > 0.0) p = spawn(slot, p.generation + 1, p.age);
        else p.age = -0.5;
    } else if (p.age >= lifetime) {
        float next = p.age - period;
        if (rate > 0.0 && next >= 0.0) p = spawn(slot, p.generation + 1, next);
        else p.age = min(next, -0.0001);
    } else if (before >= 0.0) {
        p.position += p.velocity * frame.z;
    }
    pool[slot] = p;
}

struct Raster {
    float4 position : SV_Position;
    float2 local : TEXCOORD0;
    float opacity : TEXCOORD1;
};

Raster vertex(uint id : SV_VertexID, uint slot : SV_InstanceID) {
    static const float2 quad[6] = {
        float2(-1, -1), float2(-1, 1), float2(1, -1),
        float2(1, -1), float2(-1, 1), float2(1, 1)
    };
    Particle p = particles[slot];
    float3 view = p.position - camera.xyz;
    float depth = -view.z;
    Raster result;
    result.local = quad[id];
    result.opacity = saturate((1.0 - p.age / motion.x) * 2.5);
    if (p.age < 0.0 || p.age >= motion.x || depth <= 0.05) {
        result.position = float4(2.0, 2.0, 0.5, 1.0);
        return result;
    }
    float2 clip = view.xy / (depth * camera.w);
    clip.x *= frame.y / frame.x;
    clip += result.local * motion.w / frame.xy;
    result.position = float4(clip, 0.5, 1.0);
    return result;
}

float4 pixel(Raster input) : SV_Target {
    float shape = smoothstep(0.0, 0.5, 1.0 - length(input.local));
    float alpha = tint.a * input.opacity * shape;
    return float4(tint.rgb * alpha, alpha);
}
