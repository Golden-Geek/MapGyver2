// Built-in point emitter and camera. Each compute lane owns one structured slot.
cbuffer ParticleFrame : register(b0) {
    float4 frame;                 // output width, height, dt, reset
    float4 work;                  // slot count including counters, show time, elapsed, reserved
    float4 emitter;               // position and rate
    float4 motion;                // lifetime, speed, cone half-angle, size in px
    float4 camera;                // position and tan(vertical fov/2)
    float4 tint;                  // straight linear RGBA
    float4 scene;                 // exact 24-bit seed, reserved
};

struct Particle {
    float3 position;
    float age;
    float3 velocity;
    float lifetime;               // zero means a free slot, otherwise captured at birth
    uint generation;
    uint births;                  // counters are used only by the header in slot zero
    uint claims;
    uint reserved;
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
    uint seed = (uint)scene.x ^ (slot + 0x9e3779b9 * (generation + 1));
    float phi = 6.2831853 * random(seed);
    float cosine = lerp(cos(motion.z), 1.0, random(seed + 1747));
    float radial = sqrt(saturate(1.0 - cosine * cosine));
    float3 direction = float3(radial * cos(phi), cosine, radial * sin(phi));
    Particle p = (Particle)0;
    p.velocity = direction * (motion.y * lerp(0.65, 1.15, random(seed + 3559)));
    p.position = emitter.xyz + max(age, 0.0) * p.velocity;
    p.age = age;
    p.lifetime = motion.x;
    p.generation = generation;
    return p;
}

[numthreads(1, 1, 1)]
void setup() {
    Particle counters = (Particle)0;
    if (frame.w == 0.0 && emitter.w > 0.0) {
        float pending = pool[0].age + emitter.w * frame.z;
        float whole = floor(pending);
        counters.age = pending - whole;
        // Drop excess instead of accumulating an unbounded burst after saturation.
        counters.births = min((uint)whole, (uint)work.x - 1);
    }
    pool[0] = counters;
}

[numthreads(64, 1, 1)]
void advance(uint3 invocation : SV_DispatchThreadID) {
    uint slot = invocation.x;
    if (slot == 0 || slot >= (uint)work.x) return;
    if (frame.w != 0.0) {
        // Deterministic steady-state start and reset. Do not read uninitialized slot contents.
        float age = (slot - 0.5) / max(emitter.w, 0.0001);
        Particle initial = (Particle)0;
        if (emitter.w > 0.0 && age < motion.x) initial = spawn(slot, 0, age);
        pool[slot] = initial;
        return;
    }
    Particle p = pool[slot];
    if (p.lifetime > 0.0) {
        p.age += frame.z;
        if (p.age >= p.lifetime) p.lifetime = 0.0;
        else p.position += p.velocity * frame.z;
    }
    uint births = pool[0].births;
    if (p.lifetime == 0.0 && births != 0) {
        uint ticket;
        InterlockedAdd(pool[0].claims, 1, ticket);
        if (ticket < births) {
            p = spawn(slot, p.generation + 1, frame.z * (ticket + 0.5) / births);
        }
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
    result.opacity = saturate((1.0 - p.age / max(p.lifetime, 0.0001)) * 2.5);
    if (slot == 0 || p.lifetime <= 0.0 || depth <= 0.05) {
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
