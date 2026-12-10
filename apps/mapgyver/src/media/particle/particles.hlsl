// Keep this layout in step with particle/gpu.rs.
#define MAX_EMITTERS 8
#define MAX_FORCES 8
#define MAX_HOOKS 8
#define POOL_HEADER (1 + MAX_EMITTERS)
#define GLOBAL_FORCE (1u << 14)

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
    float4 cameraUp;              // .w = scene capacity in simulation, negative width in editor raster
    float4 cameraForward;         // .w = packed pool info in simulation, height in editor raster
    float4 colorOverride;         // straight linear RGBA
    float4 appearance;            // reference diameter in pixels, age fade, blur brightness, scene seed
    float4 counts;                // emitter, force and GLSL instance counts, packed appearance flags
    Emitter emitters[MAX_EMITTERS];
    Force forces[MAX_FORCES];
    Hook hooks[MAX_HOOKS];
    float4 routes;
    float4 gradients[8];          // life stops then speed stops, two stops per register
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

uint poolCount() { return (uint)cameraForward.w >> 3; }
uint poolIndex() { return (uint)cameraForward.w & 7; }
uint sceneIndex(uint slot) { return (slot - POOL_HEADER) * poolCount() + poolIndex(); }

uint routeAt(uint index, uint category) {
    uint packed = (uint)routes[2 * category + index / 4];
    return (packed >> (4 * (index % 4))) & 15;
}

float3 patternOffset(float4 rightSize, float4 upShape, float4 settings, uint member) {
    float time = work.z * settings.y + settings.z;
    if (upShape.w == 1.0) {
        float phase = frac(time + 0.5 * (float)member / (settings.x - 1.0));
        float linePosition = 0.5 - abs(2.0 * phase - 1.0);
        return rightSize.xyz * (rightSize.w * linePosition);
    }
    float angle = 6.2831853 * frac(time + (float)member / settings.x);
    return rightSize.w * (cos(angle) * rightSize.xyz + sin(angle) * upShape.xyz);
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

Particle spawn(Emitter emitter, uint slot, uint generation, float age) {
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
    float3 jitter;
    if ((shapeGroup >> 4) == 1) jitter = torusPoint(emitter.halfExtentGroup.xy, seed);
    else jitter = (float3(random(seed + 87), random(seed + 911), random(seed + 2459)) * 2.0 - 1.0)
        * emitter.halfExtentGroup.xyz;
    Particle p = (Particle)0;
    p.velocity = direction * (emitter.forwardSpeed.w * lerp(0.65, 1.15, random(seed + 3559)));
    p.position = emitter.positionRate.xyz + jitter.x * right + jitter.y * up + jitter.z * forward;
    p.age = age;
    p.lifetime = emitter.upLifetime.w;
    p.tint = emitter.tint;
    p.generation = generation;
    p.group = shapeGroup & 15;
    p.emitterSeed = (uint)emitter.identity.x;
#ifdef MG_HAS_SPAWN
    for (uint hookIndex = 0; hookIndex < (uint)counts.z; ++hookIndex) {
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
    uint count = (uint)counts.x;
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
    for (uint i = 0; i < (uint)counts.x; ++i) {
        Emitter emitter = emitterAt(i);
        population += emitter.positionRate.w * emitter.upLifetime.w;
    }
    float sample = ((float)sceneIndex(slot) + 0.5) * max(1.0, population / cameraUp.w);
    for (uint index = 0; index < (uint)counts.x; ++index) {
        Emitter emitter = emitterAt(index);
        float count = emitter.positionRate.w * emitter.upLifetime.w;
        if (sample < count) return spawn(emitter, slot, 0, sample / emitter.positionRate.w);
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
    float progress = inSphere ? distance : distance - 1.0;
    return factor * (1.0 - (fade / 1023.0) * smoothstep(0.0, 1.0, progress));
}

// XYZ is acceleration and W is the sum of local linear drag rates.
float4 forcesAt(Particle p, uint slot) {
    float3 sum = 0.0;
    float damping = 0.0;
    for (uint i = 0; i < (uint)counts.y; ++i) {
        Force force = forceAt(i);
        uint targetFade = (uint)force.targetKind.x;
        uint target = targetFade & 15;
        if (target != 0 && target != p.group) continue;
        float strength = force.axisStrength.w;
        if (strength == 0.0) continue;
        float3 offset = p.position - force.centerRadius.xyz;
        uint kindFactors = (uint)force.targetKind.y;
        uint kind = kindFactors & 15;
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
    for (uint hookIndex = 0; hookIndex < (uint)counts.z; ++hookIndex) {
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
            for (uint i = 0; i < (uint)counts.x; ++i) {
                Particle counters = pool[1 + i];
                if (ticket >= counters.group && ticket < counters.emitterSeed) {
                    p = spawn(emitterAt(i), slot, p.generation + 1, frame.z * (ticket + 0.5) / births);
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

Raster vertex(uint id : SV_VertexID, uint slot : SV_InstanceID) {
    static const float2 quad[6] = {
        float2(-1, -1), float2(-1, 1), float2(1, -1),
        float2(1, -1), float2(-1, 1), float2(1, 1)
    };
    Particle p = particles[slot];
    Raster result;
    result.local = quad[id];
    result.tint = 0.0;
    result.defocus = 0.0;
    result.position = float4(2.0, 2.0, 0.5, 1.0);
    if (slot < POOL_HEADER || p.lifetime <= 0.0) return result;
    float3 eye = camera.xyz, right = cameraRight.xyz, up = cameraUp.xyz, forward = cameraForward.xyz;
    float2 speed = float2(hooks[5].configuration.w, hooks[6].configuration.w);
    // The editor replaces the camera registers and must never inherit output orbit.
    if (cameraUp.w >= 0.0 && any(speed != 0.0)) {
        float2 s, c;
        sincos(frac(speed * work.y) * 6.28318530718, s, c);
        right = orbitYaw(right, s.x, c.x);
        up = orbitYaw(up, s.x, c.x);
        forward = orbitYaw(forward, s.x, c.x);
        float3 pitched = c.y * forward + s.y * up;
        up = c.y * up - s.y * forward;
        eye += (cameraForward.xyz - pitched) * hooks[7].configuration.w;
        forward = pitched;
    }
    float3 view = p.position - eye;
    float depth = dot(view, forward);
    if (depth <= 0.05) return result;
    uint flags = (uint)counts.w;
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
    float denominator = cameraRight.w > 0.0 ? cameraRight.w : depth * camera.w - cameraRight.w;
    float2 viewPlane = float2(dot(view, right), dot(view, up)) / denominator;
    float2 viewport = cameraUp.w < 0.0 ? float2(-cameraUp.w, cameraForward.w) : frame.xy;
    float2 clip = viewPlane * float2(viewport.y / viewport.x, 1.0);
    float2 offset = result.local;
    float2 along = float2(1.0, 0.0);
    float aspect = 1.0;
    float stretch = hooks[0].configuration.w;
    if (stretch > 0.0) {
        float2 motion = float2(dot(p.velocity, right), dot(p.velocity, up));
        // Differentiate the projected position, omitting the common positive
        // scale. Fixed orthographic output has no depth term.
        if (cameraRight.w <= 0.0) motion -= viewPlane * (dot(p.velocity, forward) * camera.w);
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
    clip += offset * diameter / viewport;
    float maxBlur = hooks[3].configuration.w;
    // The negative viewport-width marker selects the unblurred editor camera.
    if (cameraUp.w >= 0.0 && maxBlur > 0.0 && diameter > 0.0) {
        float focus = hooks[2].configuration.w;
        float blur = maxBlur * saturate(abs(depth - focus) / (cameraRight.w > 0.0 ? focus : depth));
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
    float2 uv = abs(input.local);
    uint flags = (uint)counts.w;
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
    return float4(input.tint.rgb * (alpha * hooks[4].configuration.w), alpha);
}
