// Keep this layout in step with particle/gpu.rs.
#define MAX_EMITTERS 8
#define MAX_FORCES 8
#define MAX_HOOKS 8
#define POOL_HEADER (1 + MAX_EMITTERS)
#define GLOBAL_FORCE (1u << 14)
#define SOFT_ADDITIVE (1u << 15)
#define NEGATIVE_INITIAL_PAN (1u << 20)

struct Emitter {
    float4 positionRate;
    float4 upLifetime;
    float4 forwardSpeed;
    float4 halfExtentGroup; // XYZ dimensions, W packed shape and group
    float4 tint;
    float4 identity; // seed, cosine of spread, two shared appearance lanes
};

struct Force {
    float4 centerRadius;
    float4 axisStrength;
    float4 targetKind; // packed target/fade, packed kind/inside/outside, noise frequency/evolution
};

struct Hook {
    float4 configuration; // function ID, target group, mode (0 spawn, 1 force), shared raster setting
    float4 a;
    float4 b;
    float4 c;
    float4 d;
};

cbuffer ParticleFrame : register(b0) {
    float4 frame;                 // output width, height, dt, reset
    float4 work;                  // slot count including counters, show time, elapsed, reserved
    float4 camera;                // position and tan(vertical fov/2)
    float4 cameraRight;           // right axis; positive fixed ortho half height, negative editor offset
    float4 cameraUp;              // initial pan magnitude, negative editor width, or immersive geometry
    float4 cameraForward;         // initial tilt, editor height, or immersive distance bounds
    float4 colorOverride;         // straight linear RGBA
    float4 appearance;            // reference diameter in pixels, age fade, blur brightness, scene seed
    float4 look;                  // packed counts/pool, capacity, focus half-range, flags
    Emitter emitters[MAX_EMITTERS];
    Force forces[MAX_FORCES];
    Hook hooks[MAX_HOOKS];
    float4 routes;                // emitter routes, force routes, orbit clock anchor and signed fade
    float4 gradients[8];          // life stops then speed stops, two stops per register
    float4 opticalEmitters[MAX_EMITTERS]; // source, sensitivity, motion strength, depth factor
    float4 opticalForces[2 * MAX_FORCES]; // up + width, forward + height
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
Texture2D<float4> opticalImage0 : register(t1);
Texture2D<float4> opticalImage1 : register(t2);
Texture2D<float4> opticalImage2 : register(t3);
Texture2D<float4> opticalImage3 : register(t4);
Texture2D<float4> opticalImage4 : register(t5);
Texture2D<float4> opticalImage5 : register(t6);
Texture2D<float4> opticalImage6 : register(t7);
Texture2D<float4> opticalImage7 : register(t8);
Texture2D<float4> opticalImage8 : register(t9);
Texture2D<float4> opticalImage9 : register(t10);
Texture2D<float4> opticalImage10 : register(t11);
Texture2D<float4> opticalImage11 : register(t12);
Texture2D<float4> opticalImage12 : register(t13);
Texture2D<float4> opticalImage13 : register(t14);
Texture2D<float4> opticalImage14 : register(t15);
Texture2D<float4> opticalImage15 : register(t16);

float4 opticalTexel(Texture2D<float4> image, float2 uv) {
    uint2 size;
    image.GetDimensions(size.x, size.y);
    float2 position = clamp(uv * size - 0.5, 0.0, (float2)(size - 1));
    int2 low = (int2)position;
    int2 high = min(low + 1, (int2)size - 1);
    float2 f = frac(position);
    float4 a = lerp(image.Load(int3(low, 0)), image.Load(int3(high.x, low.y, 0)), f.x);
    float4 b = lerp(image.Load(int3(low.x, high.y, 0)), image.Load(int3(high, 0)), f.x);
    return lerp(a, b, f.y);
}

float4 opticalAt(uint source, float2 uv) {
    switch (source) {
        case 1: return opticalTexel(opticalImage0, uv);
        case 2: return opticalTexel(opticalImage1, uv);
        case 3: return opticalTexel(opticalImage2, uv);
        case 4: return opticalTexel(opticalImage3, uv);
        case 5: return opticalTexel(opticalImage4, uv);
        case 6: return opticalTexel(opticalImage5, uv);
        case 7: return opticalTexel(opticalImage6, uv);
        case 8: return opticalTexel(opticalImage7, uv);
        case 9: return opticalTexel(opticalImage8, uv);
        case 10: return opticalTexel(opticalImage9, uv);
        case 11: return opticalTexel(opticalImage10, uv);
        case 12: return opticalTexel(opticalImage11, uv);
        case 13: return opticalTexel(opticalImage12, uv);
        case 14: return opticalTexel(opticalImage13, uv);
        case 15: return opticalTexel(opticalImage14, uv);
        case 16: return opticalTexel(opticalImage15, uv);
        default: return 0.0;
    }
}

float opticalWeight(float3 velocity, float sensitivity) {
    float floorValue = lerp(0.005, 0.35, (1.0 - sensitivity) * (1.0 - sensitivity));
    return smoothstep(floorValue, 1.8 * floorValue, length(velocity));
}

float opticalDepth(float4 field) { return saturate(2.0 * field.w - 1.0); }

float3 opticalAcceleration(Force force, uint index, float3 offset, float sensitivity) {
    uint source = (uint)force.targetKind.z;
    if (source == 0) return 0.0;
    float3 right = force.axisStrength.xyz;
    float4 up = opticalForces[index * 2];
    float4 forward = opticalForces[index * 2 + 1];
    float2 uv = float2(dot(offset, right) / up.w, -dot(offset, up.xyz) / forward.w) + 0.5;
    if (any(uv < 0.0) || any(uv > 1.0)) return 0.0;
    float4 field = opticalAt(source, uv);
    float depth = force.targetKind.w;
    float weight = opticalWeight(float3(field.xy, depth != 0.0 ? field.z : 0.0), sensitivity);
    float fade = force.centerRadius.w;
    if (fade > 0.0) {
        float distanceFromSurface = abs(dot(offset, forward.xyz) - opticalDepth(field) * depth);
        weight *= 1.0 - smoothstep(0.0, fade, distanceFromSurface);
    }
    return force.axisStrength.w * weight
        * (right * (field.x * up.w) - up.xyz * (field.y * forward.w) + forward.xyz * (field.z * depth));
}

float random(uint seed) {
    seed ^= seed >> 16;
    seed *= 0x7feb352d;
    seed ^= seed >> 15;
    seed *= 0x846ca68b;
    seed ^= seed >> 16;
    return (seed & 0x00ffffff) / 16777216.0;
}

// MG_HOOK_LIBRARY

uint emitterCount() { return (uint)look.x & 15; }
uint forceCount() { return ((uint)look.x >> 4) & 15; }
uint poolCount() { return (uint)look.x >> 11; }
uint poolIndex() { return ((uint)look.x >> 8) & 7; }
uint sceneIndex(uint slot) { return (slot - POOL_HEADER) * poolCount() + poolIndex(); }
uint hookCount() { return ((uint)look.w >> 16) & 15u; }

uint routeAt(uint index, uint category) {
    uint packed = asuint(routes[category]);
    if (index == 0) return (packed & 1) << 3;
    return (packed >> (4 * index - 3)) & 15;
}

// Match the cyclic trajectory in trajectory.rs: position/rate and initial momentum weights.
float2 trajectoryWeights(float elapsed, float fade, float fastest) {
    if (fade < 0.0) {
        float u = saturate(elapsed / -fade);
        float duration = fastest > 0.0 ? min(-fade, 0.25 / fastest) : -fade;
        float rest = 1.0 - saturate(elapsed / duration);
        return float2((1.0 - u) * (1.0 - u) * (1.0 + 2.0 * u), min(elapsed, duration) * rest * rest);
    }
    if (fade > 0.0) {
        float t = min(elapsed, fade), u = t / fade;
        float ramp = t * u * u * (1.0 - 0.5 * u);
        return float2(ramp + (elapsed - t), t - ramp);
    }
    return float2(elapsed, 0.0);
}

float3 patternOffset(float4 rightSize, float4 upFade, float4 settings, uint member) {
    float layout = abs(settings.x);
    float count = floor(layout);
    float2 weights = trajectoryWeights(max(0.0, work.y - settings.w), upFade.w, abs(settings.z));
    float time = 2.0 * frac(layout) + dot(settings.yz, weights);
    if (settings.x < 0.0) {
        float phase = frac(time + 0.5 * (float)member / (count - 1.0));
        float linePosition = 0.5 - abs(2.0 * phase - 1.0);
        return rightSize.xyz * (rightSize.w * linePosition);
    }
    float angle = 6.2831853 * frac(time + (float)member / count);
    return rightSize.w * (cos(angle) * rightSize.xyz + sin(angle) * upFade.xyz);
}

Emitter emitterAt(uint index) {
    uint route = routeAt(index, 0);
    uint base = route & 7;
    Emitter emitter = emitters[base];
    if (route >= 8) {
        Emitter pattern = emitters[base + 1];
        uint member = index - base;
        emitter.positionRate.xyz += patternOffset(pattern.positionRate, pattern.upLifetime, pattern.forwardSpeed, member);
        emitter.identity.x += (float)(member * 104729);
    }
    return emitter;
}

Force forceAt(uint index) {
    uint route = routeAt(index, 1);
    uint base = route & 7;
    Force force = forces[base];
    if (route >= 8 && ((uint)force.targetKind.x & GLOBAL_FORCE) == 0) {
        Force pattern = forces[base + 1];
        force.centerRadius.xyz += patternOffset(pattern.centerRadius, pattern.axisStrength, pattern.targetKind, index - base);
    }
    return force;
}

bool applies(Hook hook, Particle p, uint mode) {
    uint group = (uint)hook.configuration.y;
    return (uint)hook.configuration.z == mode && (group == 0 || p.group == group);
}

float3 torusPoint(float2 dimensions, uint seed) {
    float tube = dimensions.y;
    float major = dimensions.x + tube;
    float azimuth = 6.2831853 * random(seed + 87);
    // Surface area is proportional to major + tube * cos(angle). Invert its CDF.
    float sampleAngle = 6.2831853 * random(seed + 911);
    float angle = sampleAngle;
    if (tube > 0.0) {
        float low = 0.0;
        float high = 6.2831853;
        float ratio = tube / major;
        for (uint i = 0; i < 12; ++i) {
            angle = 0.5 * (low + high);
            if (angle + ratio * sin(angle) < sampleAngle) low = angle;
            else high = angle;
        }
    }
    float ring = major + tube * cos(angle);
    return float3(ring * cos(azimuth), ring * sin(azimuth), tube * sin(angle));
}

Particle spawn(Emitter emitter, uint index, uint slot, uint generation, float age) {
    uint seed = (uint)appearance.w ^ ((uint)emitter.identity.x * 0x85ebca6b)
        ^ (sceneIndex(slot) + POOL_HEADER + 0x9e3779b9 * (generation + 1));
    float phi = 6.2831853 * random(seed);
    float cosine = lerp(emitter.identity.y, 1.0, random(seed + 1747));
    float radial = sqrt(saturate(1.0 - cosine * cosine));
    float3 up = emitter.upLifetime.xyz;
    float3 forward = emitter.forwardSpeed.xyz;
    float3 right = cross(up, forward);
    float3 direction = right * (radial * cos(phi)) + up * (radial * sin(phi)) + forward * cosine;
    uint shapeGroup = (uint)emitter.halfExtentGroup.w;
    float3 jitter = 0.0;
    float3 velocity = direction * (emitter.forwardSpeed.w * lerp(0.65, 1.15, random(seed + 3559)));
    if ((shapeGroup >> 4) == 2) {
        float4 settings = opticalEmitters[index];
        Particle empty = (Particle)0;
        empty.generation = generation;
        if (settings.x == 0.0) return empty;
        bool accepted = false;
        for (uint attempt = 0; attempt < 4; ++attempt) {
            uint draw = seed + attempt * 12979u;
            float2 uv = float2(random(draw + 87), random(draw + 911));
            float4 field = opticalAt((uint)settings.x, uv);
            float weight = opticalWeight(float3(field.xy, settings.w != 0.0 ? field.z : 0.0), settings.y);
            if (weight <= random(draw + 2459)) continue;
            float2 size = emitter.halfExtentGroup.xy;
            jitter = float3((uv.x - 0.5) * size.x, (0.5 - uv.y) * size.y, opticalDepth(field) * settings.w);
            velocity = settings.z * weight * (right * (field.x * size.x) - up * (field.y * size.y)
                + forward * (field.z * settings.w));
            accepted = true;
            break;
        }
        if (!accepted) return empty;
    }
    else if ((shapeGroup >> 4) == 1) jitter = torusPoint(emitter.halfExtentGroup.xy, seed);
    else jitter = (float3(random(seed + 87), random(seed + 911), random(seed + 2459)) * 2.0 - 1.0)
        * emitter.halfExtentGroup.xyz;
    Particle p = (Particle)0;
    p.velocity = velocity;
    p.position = emitter.positionRate.xyz + jitter.x * right + jitter.y * up + jitter.z * forward;
    p.age = age;
    p.lifetime = emitter.upLifetime.w;
    p.tint = emitter.tint;
    p.generation = generation;
    p.group = shapeGroup & 15;
    p.emitterSeed = (uint)emitter.identity.x;
#ifdef MG_HAS_SPAWN
    for (uint hookIndex = 0; hookIndex < hookCount(); ++hookIndex) {
        Hook hook = hooks[hookIndex];
        if (!applies(hook, p, 0)) continue;
        Particle edited = p;
        mgSpawn(edited, hook, seed, sceneIndex(slot), emitter.positionRate.xyz);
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
    uint count = emitterCount();
    uint first = 0;
    if (frame.w == 0.0 && count > 0) first = pool[0].generation % count;
    for (uint rank = 0; rank < count; ++rank) {
        // Rotate priority when the pool saturates so one emitter cannot monopolize births.
        uint index = (first + rank) % count;
        Emitter emitter = emitterAt(index);
        Particle counters = (Particle)0;
        counters.generation = (uint)emitter.identity.x;
        counters.group = total.group; // exclusive start of this emitter's ticket range
        counters.age = (float)poolIndex() / poolCount();
        if (frame.w == 0.0 && emitter.positionRate.w > 0.0) {
            Particle previous = pool[1 + index];
            // Stagger the fractional rates so synchronized pools do not emit in batches.
            float pending = emitter.positionRate.w * frame.z / poolCount();
            pending += previous.generation == counters.generation ? previous.age : counters.age;
            float whole = floor(pending);
            counters.age = pending - whole;
            // Bound the ticket count before converting an unrestricted authored rate.
            total.group += (uint)min(whole, (float)((uint)work.x - POOL_HEADER - total.group));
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
    for (uint i = 0; i < emitterCount(); ++i) {
        Emitter emitter = emitterAt(i);
        if (((uint)emitter.halfExtentGroup.w >> 4) == 2) continue;
        population += emitter.positionRate.w * emitter.upLifetime.w;
    }
    float sample = ((float)sceneIndex(slot) + 0.5) * max(1.0, population / look.y);
    for (uint index = 0; index < emitterCount(); ++index) {
        Emitter emitter = emitterAt(index);
        if (((uint)emitter.halfExtentGroup.w >> 4) == 2) continue;
        float count = emitter.positionRate.w * emitter.upLifetime.w;
        if (sample < count) return spawn(emitter, index, slot, 0, sample / emitter.positionRate.w);
        sample -= count;
    }
    return (Particle)0;
}

float4 latticeGradient(uint4 cell) {
    uint seed = cell.x * 0x8da6b343u ^ cell.y * 0xd8163841u ^ cell.z * 0xcb1ab31fu ^ cell.w * 0x165667b1u;
    uint gradient = (uint)(random(seed) * 64.0);
    uint4 axes = uint4(0, 1, 2, 3);
    float4 signs = 1.0 - 2.0 * (float4)((gradient >> axes) & 1u);
    return signs * (float4)(axes != (gradient >> 4));
}

// 4D gradient noise. xyz are analytic spatial derivatives, w is the scalar field.
float4 perlin(float4 p) {
    float4 cell = floor(p);
    uint4 lattice = (uint4)(cell - 256.0 * floor(cell / 256.0));
    float4 fraction = p - cell;
    float4 fade = fraction * fraction * fraction * (fraction * (fraction * 6.0 - 15.0) + 10.0);
    float3 spatial = fraction.xyz;
    float3 slope = 30.0 * spatial * spatial * (spatial - 1.0) * (spatial - 1.0);
    float4 result = 0.0;
    [unroll] for (uint index = 0; index < 16; ++index) {
        uint4 corner = (index >> uint4(0, 1, 2, 3)) & 1u;
        float4 cornerOffset = (float4)corner;
        float4 gradient = latticeGradient((lattice + corner) & 255u);
        float4 weight = lerp(1.0 - fade, fade, cornerOffset);
        float3 derivative = slope * (2.0 * cornerOffset.xyz - 1.0);
        float product = weight.x * weight.y * weight.z * weight.w;
        float value = dot(gradient, fraction - cornerOffset);
        result += float4(gradient.xyz * product + value * derivative * weight.yzx * weight.zxy * weight.w, value * product);
    }
    return result;
}

float3 unitOrZero(float3 v) {
    float square = dot(v, v);
    return square > 1e-8 ? v * rsqrt(square) : float3(0, 0, 0);
}

float3 noiseVector(float4 at, bool curl) {
    float4 a = perlin(at);
    float4 b = perlin(at + float4(19.1, 33.4, 47.2, 0.0));
    float4 c = perlin(at + float4(53.8, 11.7, 29.5, 0.0));
    if (!curl) return float3(a.w, b.w, c.w);
    return 0.5 * float3(c.y - b.z, a.z - c.x, b.x - a.y);
}

float3 layeredNoise(float4 at, float3 settings, bool curl) {
    float3 sum = noiseVector(at, curl);
    float total = 1.0;
    float amp = settings.y;
    // Roughness weights the velocity field directly, including each Curl octave.
    [loop]
    for (uint i = 1; i < (uint)settings.x && amp > 0.0; ++i) {
        at *= settings.z;
        sum += amp * noiseVector(at, curl);
        total += amp;
        amp *= settings.y;
    }
    return sum / total;
}

float3 fieldVector(Force force, uint kind, float3 offset) {
    float3 axis = force.axisStrength.xyz;
    if (kind == 0 || kind == 4 || kind == 8) return axis;
    if (kind == 1 || kind == 3) return unitOrZero(cross(offset, axis));
    if (kind == 2) return unitOrZero(offset);
    if (kind == 5) return unitOrZero(offset - axis * dot(axis, offset));
    const float3 reflectZ = float3(1.0, 1.0, -1.0);
    float4 at = float4(offset * reflectZ * force.targetKind.z, work.z * force.targetKind.w);
    return reflectZ * layeredNoise(at, axis, kind == 7);
}

float forceWeight(uint targetFade, uint kindFactors, float3 offset, float radius) {
    if ((targetFade & GLOBAL_FORCE) != 0) return 1.0;
    uint fade = targetFade >> 4;
    uint inside = (kindFactors >> 4) & 1023;
    uint outside = kindFactors >> 14;
    if (fade == 0 && inside == outside) return inside / 1023.0;
    float distance = length(offset) / radius;
    bool inSphere = distance <= 1.0;
    float factor = (inSphere ? inside : outside) / 1023.0;
    if (factor == 0.0 || fade == 0) return factor;
    float progress = inSphere ? distance : 2.0 - distance;
    return factor * (1.0 - (fade / 1023.0) * smoothstep(0.0, 1.0, progress));
}

// XYZ is acceleration and W is the sum of local linear drag rates.
float4 forcesAt(Particle p, uint slot) {
    float3 sum = 0.0;
    float damping = 0.0;
    for (uint i = 0; i < forceCount(); ++i) {
        Force force = forceAt(i);
        uint targetFade = (uint)force.targetKind.x;
        uint target = targetFade & 15;
        if (target != 0 && target != p.group) continue;
        float strength = force.axisStrength.w;
        if (strength == 0.0) continue;
        float3 offset = p.position - force.centerRadius.xyz;
        uint kindFactors = (uint)force.targetKind.y;
        uint kind = kindFactors & 15;
        if (kind == 10) {
            sum += opticalAcceleration(force, i, offset, (float)(targetFade >> 4) / 1023.0);
            continue;
        }
        float weighted = strength * forceWeight(targetFade, kindFactors, offset, force.centerRadius.w);
        if (weighted == 0.0) continue;
        if (kind == 9) {
            damping += weighted;
        } else {
            sum += weighted * fieldVector(force, kind, offset);
        }
    }
#ifdef MG_HAS_FORCE
    uint seed = (uint)appearance.w ^ (p.emitterSeed * 0x85ebca6b)
        ^ (sceneIndex(slot) + POOL_HEADER + 0x9e3779b9 * (p.generation + 1));
    for (uint hookIndex = 0; hookIndex < hookCount(); ++hookIndex) {
        Hook hook = hooks[hookIndex];
        if (!applies(hook, p, 1)) continue;
        float3 extra = mgForce(p, hook, seed, sceneIndex(slot));
        if (all(isfinite(extra))) sum += clamp(extra, -4096.0, 4096.0);
    }
#endif
    return float4(sum, damping);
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
            float4 force = forcesAt(p, slot);
            float drag = force.w * frame.z;
            if (drag == 0.0) {
                p.velocity += force.xyz * frame.z;
            } else {
                float decay = exp(-drag);
                // Fixed-step solution, with a small-argument limit to avoid cancellation.
                float response = drag > 0.001 ? (1.0 - decay) / drag : 1.0 - 0.5 * drag;
                p.velocity = decay * p.velocity + force.xyz * (frame.z * response);
            }
            p.position += p.velocity * frame.z;
        }
    }
    uint births = pool[0].group;
    if (p.lifetime == 0.0 && births != 0) {
        uint ticket;
        InterlockedAdd(pool[0].claims, 1, ticket);
        if (ticket < births) {
            for (uint i = 0; i < emitterCount(); ++i) {
                Particle counters = pool[1 + i];
                if (ticket >= counters.group && ticket < counters.emitterSeed) {
                    p = spawn(emitterAt(i), i, slot, p.generation + 1, frame.z * (ticket + 0.5) / births);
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
    nointerpolation float3 defocus : TEXCOORD2; // sharp half size XY and blur radius, in pixels
};

float sizeSample(uint i) {
    uint lane = 1 + i / 2;
    uint packed = (uint)emitters[lane / 2].identity[2 + lane % 2];
    return ((packed >> (12 * (i % 2))) & 4095) * (1.0 / 4095.0);
}

float sizeAt(float age, uint flags) {
    if ((flags & 2) == 0) return 1.0;
    float sample = saturate(age) * 29.0;
    uint a = (uint)sample;
    uint b = min(a + 1, 29);
    return lerp(sizeSample(a), sizeSample(b), frac(sample));
}

float2 gradientStop(uint start, uint i) {
    float4 pair = gradients[start + i / 2];
    return i % 2 == 0 ? pair.xy : pair.zw;
}

float4 stopColor(float packed) {
    uint bits = asuint(packed);
    uint rgba = (((bits & 0x7fffffffu) << 1) - 0x01000000u) | (bits >> 31);
    return float4(rgba & 255, (rgba >> 8) & 255, (rgba >> 16) & 255, rgba >> 24)
        / float4(255, 255, 255, 127);
}

float4 gradientAt(uint start, uint count, float position) {
    float2 left = gradientStop(start, 0);
    for (uint i = 1; i < count; ++i) {
        float2 right = gradientStop(start, i);
        float end = right.x % 2.0;
        if (position < end) {
            float begin = left.x % 2.0;
            if (position <= begin || left.x >= 2.0 && left.x < 4.0) return stopColor(left.y);
            float mixAmount = saturate((position - begin) / (end - begin));
            if (left.x >= 4.0) mixAmount = mixAmount * mixAmount * (3.0 - 2.0 * mixAmount);
            return lerp(stopColor(left.y), stopColor(right.y), mixAmount);
        }
        left = right;
    }
    return stopColor(left.y);
}

float3 orbitYaw(float3 v, float s, float c) {
    return float3(c * v.x + s * v.z, v.y, c * v.z - s * v.x);
}

// Mirror immersive_clip in particles.wgsl. The CPU stores the quaternion with W >= 0.
float3 immersiveClip(int mode, float3 worldView) {
    float3 q = -cameraUp.xyz;
    float qw = sqrt(saturate(1.0 - dot(q, q)));
    float3 t = 2.0 * cross(q, worldView);
    float3 view = worldView + qw * t + cross(q, t);
    float4 geometry = cameraRight;
    if (mode == 1) {
        if (view.z <= 0.0001 || cameraUp.w <= 0.0001) return 0.0;
        float scale = cameraUp.w / view.z;
        return float3(view.xy * geometry.xy * scale + geometry.zw, 1.0 / (scale * geometry.y));
    }
    float distance = length(view);
    if (distance <= 0.0001) return 0.0;
    const float pi = 3.14159265359;
    if (mode == 2) {
        float3 eye = float3(hooks[5].configuration.w, hooks[6].configuration.w, hooks[7].configuration.w);
        float3 ray = view / distance;
        float a = dot(ray.xz, ray.xz);
        float b = dot(eye.xz, ray.xz);
        float c = dot(eye.xz, eye.xz) - geometry.x * geometry.x;
        float discriminant = b * b - a * c;
        if (a <= 0.00000001 || discriminant < 0.0) return 0.0;
        float root = sqrt(discriminant);
        float hit = (-b - root) / a;
        if (hit <= 0.00001) hit = (-b + root) / a;
        if (hit <= 0.00001) return 0.0;
        float3 surfaceHit = eye + hit * ray;
        float angle = atan2(surfaceHit.x, surfaceHit.z) - geometry.z;
        float wrapped = (frac(angle / (2.0 * pi) + 0.5) - 0.5) * (2.0 * pi);
        return float3(wrapped / geometry.w, 2.0 * surfaceHit.y / geometry.y - 1.0,
                      (0.5 * geometry.y) * (distance / hit));
    }
    float horizontal = length(view.xz);
    float vertical = view.y * geometry.x;
    float theta = atan2(horizontal, vertical);
    if (mode == 5) {
        float azimuth = horizontal > 0.000001 ? atan2(view.x, view.z) : 0.0;
        return float3(azimuth / pi, 1.0 - 2.0 * theta / pi, distance * (pi * 0.5));
    }
    float halfFov = mode == 4 ? 7.0 * pi / 12.0 : pi * 0.5;
    if (horizontal <= 0.000001 && vertical < 0.0) return 0.0;
    return float3(float2(view.x, -view.z) * ((theta / halfFov) / max(horizontal, 0.000001)), distance * halfFov);
}

Raster vertex(uint id : SV_VertexID, uint slot : SV_InstanceID) {
    static const float2 quad[6] = {
        float2(-1, -1), float2(-1, 1), float2(1, -1),
        float2(1, -1), float2(-1, 1), float2(1, 1)
    };
    Particle p = particles[slot];
    Raster result;
    result.local = quad[id % 6];
    result.tint = 0.0;
    result.defocus = 0.0;
    result.position = float4(2.0, 2.0, 0.5, 1.0);
    if (slot < POOL_HEADER || p.lifetime <= 0.0) return result;
    int mode = (int)max(-camera.w, 0.0);
    bool wrapping = mode == 5 || (mode == 2 && cameraRight.w >= 3.1415925);
    if (mode == 6 || (id >= 6 && !wrapping)) return result;
    bool editorView = mode == 0 && cameraUp.w < 0.0;
    float3 eye = camera.xyz, right = cameraRight.xyz, up = cameraUp.xyz, forward = cameraForward.xyz;
    if (mode == 0 && !editorView) {
        right.y = 0.0;
        up = cross(forward, right);
    }
    float2 speed = float2(hooks[5].configuration.w, hooks[6].configuration.w);
    // The editor replaces the camera registers and must never inherit output orbit.
    float2 initialSpeed = float2(((uint)look.w & NEGATIVE_INITIAL_PAN) != 0 ? -cameraUp.w : cameraUp.w, cameraForward.w);
    if (mode == 0 && !editorView && (any(speed != 0.0) || any(initialSpeed != 0.0))) {
        float elapsed = max(0.0, work.y - routes.z);
        float2 weights = trajectoryWeights(elapsed, routes.w, max(abs(initialSpeed.x), abs(initialSpeed.y)));
        float2 s, c;
        sincos(frac(speed * weights.x + initialSpeed * weights.y) * 6.28318530718, s, c);
        right = orbitYaw(right, s.x, c.x);
        up = orbitYaw(up, s.x, c.x);
        forward = orbitYaw(forward, s.x, c.x);
        float3 pitched = c.y * forward + s.y * up;
        up = c.y * up - s.y * forward;
        eye += (cameraForward.xyz - pitched) * hooks[7].configuration.w;
        forward = pitched;
    }
    float3 view = p.position - eye;
    float depth = mode == 0 ? dot(view, forward) : length(view);
    if (mode == 0 && depth <= 0.05) return result;
    float distanceAlpha = 1.0;
    if (!editorView) {
        float4 limits = mode == 0 ? float4(cameraUp.xyz, cameraRight.y) : cameraForward;
        if (depth < limits.x || (limits.z >= 0.0 && depth > limits.z)) return result;
        if (limits.y > 0.0) distanceAlpha *= smoothstep(0.0, limits.y, depth - limits.x);
        if (limits.w > 0.0) distanceAlpha *= smoothstep(0.0, limits.w, limits.z - depth);
    }
    uint flags = (uint)look.w;
    float age = saturate(p.age / max(p.lifetime, 0.0001));
    result.tint = (flags & 1) != 0 ? colorOverride : p.tint;
    uint lifeStops = (flags >> 2) & 31;
    uint speedStops = (flags >> 7) & 31;
    if (lifeStops > 0) result.tint *= gradientAt(0, lifeStops, age);
    if (speedStops > 0) {
        float speed = saturate(length(p.velocity) / emitters[0].identity.z);
        result.tint *= gradientAt((lifeStops + 1) / 2, speedStops, speed);
    }
    if (appearance.y > 0.0) result.tint.a *= saturate((1.0 - age) / appearance.y);
    result.tint.a *= distanceAlpha;
    float denominator = cameraRight.w > 0.0 ? cameraRight.w : depth * camera.w - cameraRight.w;
    float2 viewport = editorView ? float2(-cameraUp.w, cameraForward.w) : frame.xy;
    float2 viewPlane = 0.0, clip = 0.0;
    if (mode == 0) {
        viewPlane = float2(dot(view, right), dot(view, up)) / denominator;
        clip = viewPlane * float2(viewport.y / viewport.x, 1.0);
    } else {
        float3 projected = immersiveClip(mode, view);
        if (projected.z <= 0.0) return result;
        clip = projected.xy;
        denominator = max(projected.z, 0.0001);
    }
    float2 offset = result.local;
    float2 along = float2(1.0, 0.0);
    float aspect = 1.0;
    float stretch = hooks[0].configuration.w;
    if (stretch > 0.0) {
        float2 motion = float2(dot(p.velocity, right), dot(p.velocity, up));
        if (mode > 0) {
            float3 nextView = view + p.velocity * (max(length(view), 0.01) * 0.001 / max(length(p.velocity), 0.0001));
            float3 next = immersiveClip(mode, nextView);
            motion = next.z > 0.0 ? next.xy - clip : 0.0;
            if (wrapping) motion.x -= 2.0 * round(0.5 * motion.x);
            motion.x *= viewport.x / viewport.y;
        } else if (cameraRight.w <= 0.0) {
            // Differentiate the projected position up to a common positive scale.
            motion -= viewPlane * (dot(p.velocity, forward) * camera.w);
        }
        float speed = length(motion);
        if (speed > 0.00001) {
            along = motion / speed;
            aspect = stretch;
            offset = along * (offset.x * aspect) + float2(-along.y, along.x) * offset.y;
        }
    }
    // At the default framing the visible half-height is about 2.67 world units.
    // Use the center's projection for the quad too, including the editor's blended lens.
    float diameter = appearance.x * sizeAt(age, flags) * (2.67 / denominator);
    if (id >= 6) clip.x += clip.x >= 0.0 ? -2.0 : 2.0;
    clip += offset * diameter / viewport;
    float maxBlur = hooks[3].configuration.w;
    // The negative viewport-width marker selects the unblurred editor camera.
    if (!editorView && maxBlur > 0.0 && diameter > 0.0) {
        float focus = hooks[2].configuration.w;
        float defocus = max(abs(depth - focus) - look.z, 0.0);
        float blur = maxBlur * saturate(defocus / (mode == 0 && cameraRight.w > 0.0 ? focus : max(depth, 0.0001)));
        if (blur > 0.0) {
            float2 halfSize = max((0.5 * diameter) * float2(aspect, 1.0), 0.0001);
            float2 halo = along * result.local.x + float2(-along.y, along.x) * result.local.y;
            clip += halo * (2.0 * blur) / viewport;
            float2 coverage = halfSize / (halfSize + blur);
            float opacityScale = coverage.x * coverage.y;
            // Increase emitted light if requested, without increasing the particle's coverage.
            result.tint.rgb *= lerp(1.0, appearance.z, 1.0 - opacityScale);
            result.tint.a *= opacityScale;
            result.defocus = float3(halfSize, blur);
        }
    }
    result.position = float4(clip, 0.5, 1.0);
    return result;
}

float defocusShape(float2 uv, float2 halfSize, float blur, float edge, bool square, uint style) {
    float transition = saturate(blur / max(min(halfSize.x, halfSize.y), 1.0));
    float shape = 0.0;
    [branch] if (style == 1) {
        // Fast path: polynomial falloff in squared space, with no length or exponential.
        float extent = max(uv.x, uv.y);
        float radius2 = square ? extent * extent : dot(uv, uv);
        float inner = (1.0 - transition) * (1.0 - edge);
        shape = saturate((1.0 - radius2) / max(1.0 - inner * inner, 0.0001));
    } else {
        float aperture = 0.0;
        [branch] if (style == 2) {
            // Elliptical Gaussian with a continuous cutoff at the expanded quad's edge.
            aperture = saturate((exp2(-4.0 * dot(uv, uv)) - 0.0625) * (16.0 / 15.0));
        } else if (style == 3) {
            // Six-bladed aperture with a short feather along its rim.
            float hex = max(uv.y * 1.15470054, uv.x + uv.y * 0.57735027);
            aperture = 1.0 - smoothstep(0.82, 1.0, hex);
        }
        shape = aperture;
        if (style == 0 || transition < 1.0) {
            // Keep the original edge near focus, including for the alternative aperture shapes.
            float2 local = uv * (1.0 + blur / halfSize);
            float radius = square ? max(local.x, local.y) : length(local);
            float pixelScale = radius > 0.0001 ? length(local * halfSize) / radius : min(halfSize.x, halfSize.y);
            float soft = smoothstep(-blur, blur + edge * pixelScale, (1.0 - radius) * pixelScale);
            shape = style == 0 ? soft : lerp(soft, aperture, transition);
        }
    }
    return shape;
}

float4 pixel(Raster input) : SV_Target {
    int mode = (int)max(-camera.w, 0.0);
    if (mode == 3 || mode == 4) {
        float2 circle = input.position.xy * 2.0 / frame.xy - 1.0;
        if (dot(circle, circle) > 1.0) discard;
    }
    float2 uv = abs(input.local);
    uint flags = (uint)look.w;
    bool square = (flags & (1u << 12)) != 0;
    float edge = hooks[1].configuration.w;
    float shape;
    [branch] if (input.defocus.z > 0.0) {
        shape = defocusShape(uv, input.defocus.xy, input.defocus.z, edge, square, (flags >> 13) & 3u);
    } else {
        float radius = square ? max(uv.x, uv.y) : length(uv);
        shape = edge > 0.0 ? smoothstep(0.0, edge, 1.0 - radius) : step(radius, 1.0);
    }
    float alpha = input.tint.a * shape;
    float3 light = input.tint.rgb * (alpha * hooks[4].configuration.w);
    if ((flags & SOFT_ADDITIVE) != 0) light = saturate(light);
    return float4(light, alpha);
}
