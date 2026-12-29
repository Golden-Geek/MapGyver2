// Keep this layout in step with particle/gpu.rs.
#define MAX_EMITTERS 8
#define MAX_FORCES 8
#define MAX_HOOKS 8
#define POOL_HEADER (1 + MAX_EMITTERS)
#define GLOBAL_FORCE (1u << 14)
#define FORCE_FADE_CURVE (1u << 15)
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
    float4 targetKind; // packed target/fade, packed kind/weights, noise settings or vortex pull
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
    float4 work;                  // slots, show time, elapsed, raster phase (-3 fullscreen, -2 lighting, -1 surfaces, 0 direct, 1 fades, 2 density)
    float4 camera;                // position and tan(vertical fov/2)
    float4 cameraRight;           // right axis; positive fixed ortho half height, negative editor offset
    float4 cameraUp;              // initial pan magnitude, negative editor width, or immersive geometry
    float4 cameraForward;         // initial tilt, editor height, or immersive distance bounds
    float4 colorOverride;         // straight linear RGBA
    float4 appearance;            // reference diameter in pixels, age fade, blur brightness, scene seed
    float4 look;                  // packed counts, capacity, focus half-range, flags
    Emitter emitters[MAX_EMITTERS];
    Force forces[MAX_FORCES];
    Hook hooks[MAX_HOOKS];
    float4 routes;                // emitter routes, force routes, orbit clock anchor and signed fade
    float4 gradients[8];          // life stops then speed stops, two stops per register
    float4 emitterInputs[MAX_EMITTERS]; // texture slot and shape-specific sampling settings
    float4 forceExtras[2 * MAX_FORCES]; // optical basis or packed distance-fade samples
    float4 cameraRoll;            // base angle, speed or return offset, initial speed, extended-force texel offset
    float4 focusAnchor;           // world position, W is 1 for a target or element anchor
    float4 meshShape;             // shape, sphere subdivision, cube roundness, packed shadow size/columns/softness
    float4 materialColor;        // RGB and roughness
    float4 materialSurface;      // metallic, emissive, ambient, light count (negative for clustered views)
    float4 meshBasis[3];          // W lanes: material opacity, pool count, pool index
    float4 meshLights[96];        // position/range, direction/(type | (first tile + 1) << 2), irradiance/cone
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
    uint claims;                  // header ticket atomic, per-slot birth and expiry bits otherwise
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

float4 particleDataTexel(uint texel) {
    return opticalImage15.Load(int3(texel % 256, texel / 256, 0));
}

uint forceTexel(uint index) { return (uint)cameraRoll.w + 5 * index; }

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

float maskWeight(float4 color, uint channel) {
    if (channel == 1) return saturate(color.a);
    if (color.a <= 0.0) return 0.0;
    float3 rgb = max(color.rgb / color.a, 0.0);
    float weight = dot(rgb, float3(0.2126, 0.7152, 0.0722));
    switch (channel) {
        case 2: {
            float high = max(rgb.r, max(rgb.g, rgb.b));
            float low = min(rgb.r, min(rgb.g, rgb.b));
            weight = high > 0.0 ? (high - low) / high : 0.0;
            break;
        }
        case 3: weight = rgb.r; break;
        case 4: weight = rgb.g; break;
        case 5: weight = rgb.b; break;
    }
    return saturate(weight);
}

uint3 meshBytes(uint source, uint offset) {
    uint2 at = uint2(offset & 1023, offset >> 10);
    float3 value = 0.0;
    switch (source) {
        case 1: value = opticalImage0.Load(int3(at, 0)).rgb; break;
        case 2: value = opticalImage1.Load(int3(at, 0)).rgb; break;
        case 3: value = opticalImage2.Load(int3(at, 0)).rgb; break;
        case 4: value = opticalImage3.Load(int3(at, 0)).rgb; break;
        case 5: value = opticalImage4.Load(int3(at, 0)).rgb; break;
        case 6: value = opticalImage5.Load(int3(at, 0)).rgb; break;
        case 7: value = opticalImage6.Load(int3(at, 0)).rgb; break;
        case 8: value = opticalImage7.Load(int3(at, 0)).rgb; break;
        case 9: value = opticalImage8.Load(int3(at, 0)).rgb; break;
        case 10: value = opticalImage9.Load(int3(at, 0)).rgb; break;
        case 11: value = opticalImage10.Load(int3(at, 0)).rgb; break;
        case 12: value = opticalImage11.Load(int3(at, 0)).rgb; break;
        case 13: value = opticalImage12.Load(int3(at, 0)).rgb; break;
        case 14: value = opticalImage13.Load(int3(at, 0)).rgb; break;
        case 15: value = opticalImage14.Load(int3(at, 0)).rgb; break;
        case 16: value = opticalImage15.Load(int3(at, 0)).rgb; break;
    }
    // D3D11 compute sees the image stream's raw UNORM view.
    return (uint3)round(value * 255.0);
}

float opticalDepth(float4 field) { return saturate(2.0 * field.w - 1.0); }

float3 opticalAcceleration(Force force, uint index, bool extended, float3 offset, float sensitivity) {
    uint source = (uint)force.targetKind.z;
    if (source == 0) return 0.0;
    float3 right = force.axisStrength.xyz;
    float4 up;
    float4 forward;
    if (extended) {
        uint texel = forceTexel(index);
        up = particleDataTexel(texel + 3);
        forward = particleDataTexel(texel + 4);
    } else {
        up = forceExtras[index * 2];
        forward = forceExtras[index * 2 + 1];
    }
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
uint inlineForceCount() { return ((uint)look.x >> 4) & 15; }
uint extendedForceCount() { return (uint)look.x >> 8; }
uint poolCount() { return (uint)meshBasis[1].w; }
uint poolIndex() { return (uint)meshBasis[2].w; }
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

float patternNoiseAxis(float time, uint salt) {
    float cycle = frac(frac(time) + random(salt)) * 8.0;
    uint cell = (uint)cycle;
    float t = frac(cycle);
    float ga = random(salt + 1u + (cell % 8u) * 137u) >= 0.5 ? 1.0 : -1.0;
    float gb = random(salt + 1u + ((cell + 1u) % 8u) * 137u) >= 0.5 ? 1.0 : -1.0;
    float fade = t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    return clamp(2.0 * lerp(t * ga, (t - 1.0) * gb, fade), -1.0, 1.0);
}
float3 patternNoise(float time, uint member, float4 volume, float3 angles, bool sphere) {
    uint salt = (uint)volume.w + member * 31337u;
    float3 offset = float3(patternNoiseAxis(time, salt), patternNoiseAxis(time, salt + 2719u), patternNoiseAxis(time, salt + 5438u));
    if (sphere) offset /= max(length(offset), 1.0);
    offset *= volume.xyz;
    float3 s = sin(angles), c = cos(angles);
    float3 right = float3(c.y * c.z, c.y * s.z, -s.y);
    float3 up = float3(s.x * s.y * c.z - c.x * s.z, s.x * s.y * s.z + c.x * c.z, s.x * c.y);
    return right * offset.x + up * offset.y + cross(right, up) * offset.z;
}
float patternTime(float fade, float4 settings) {
    float2 weights = trajectoryWeights(max(0.0, work.y - settings.w), fade, abs(settings.z));
    return 2.0 * frac(abs(settings.x)) + dot(settings.yz, weights);
}
float3 patternOffset(float4 rightSize, float4 upFade, float4 settings, uint member) {
    float count = floor(abs(settings.x));
    float time = patternTime(upFade.w, settings);
    float3 offset;
    if (count >= 64.0) {
        offset = patternNoise(time, member, rightSize, upFade.xyz, count == 65.0);
    } else if (settings.x < 0.0) {
        float phase = frac(time + 0.5 * (float)member / (count - 1.0));
        float linePosition = 0.5 - abs(2.0 * phase - 1.0);
        offset = rightSize.xyz * (rightSize.w * linePosition);
    } else {
        float angle = 6.2831853 * frac(time + (float)member / count);
        offset = rightSize.w * (cos(angle) * rightSize.xyz + sin(angle) * upFade.xyz);
    }
    return offset;
}

float3 patternLayersOffset(uint first, uint count, uint member) {
    float3 offset = 0.0;
    for (uint layer = 0; layer < count; ++layer) {
        uint texel = first + layer * 3;
        offset += patternOffset(particleDataTexel(texel), particleDataTexel(texel + 1), particleDataTexel(texel + 2), member);
    }
    return offset;
}

float3 patternStackOffset(float4 rightSize, float4 upFade, float4 settings, uint member) {
    float3 offset = 0.0;
    if (settings.x != 0.0) {
        offset = patternOffset(rightSize, upFade, settings, member);
    } else {
        offset = patternLayersOffset((uint)settings.y, (uint)settings.z, member);
    }
    return offset;
}

Emitter emitterAt(uint index, bool positioned) {
    uint route = routeAt(index, 0);
    uint base = route & 7;
    Emitter emitter = emitters[base];
    if (route >= 8) {
        uint member = index - base;
        if (positioned) emitter.positionRate.xyz += pool[1 + index].position;
        emitter.identity.x += (float)(member * 104729);
    }
    return emitter;
}

Force inlineForceAt(uint index) {
    uint route = routeAt(index, 1);
    uint base = route & 7;
    Force force = forces[base];
    if (route >= 8 && ((uint)force.targetKind.x & GLOBAL_FORCE) == 0) {
        force.centerRadius.xyz += pool[1 + index].velocity;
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

float3 meshPoint(float4 settings, uint seed) {
    uint mode = (uint)settings.y;
    uint count = (uint)settings.z;
    uint slot = min((uint)(random(seed + 87) * settings.z), count - 1);
    uint stride = mode == 0 ? 2 : mode == 2 ? 8 : 6;
    uint header = mode == 0 ? 0 : 2;
    uint offset = stride * slot;
    float u = random(seed + 5011);
    float3 weights = mode == 0 ? float3(1, 0, 0) : float3(1.0 - u, u, 0);
    if (mode == 2) {
        float v = random(seed + 6947);
        float r = sqrt(u);
        weights = float3(1.0 - r, r * (1.0 - v), r * v);
    }
    float3 sampledPosition = 0.0;
    uint alias = slot;
    uint3 low = 0;
    // Keep one texture switch in the DXBC instead of inlining it at every load.
    [loop] for (uint word = 0; word < stride; ++word) {
        uint3 bytes = meshBytes((uint)settings.x, offset + word);
        if (word < header) {
            uint value = bytes.x | (bytes.y << 8) | (bytes.z << 16);
            if (word == 0) alias = value;
            else if (random(seed + 911) >= (float)value / 16777215.0) offset = stride * alias;
        } else if ((word & 1) == 0) {
            low = bytes;
        } else {
            float3 position = ((float3)(low | (bytes << 8)) - 32768.0) / 32767.0;
            sampledPosition += weights[(word - header) / 2] * position;
        }
    }
    return sampledPosition;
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
    uint shape = shapeGroup >> 4;
    if (shape == 2) {
        float4 settings = emitterInputs[index];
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
    else if (shape == 1) jitter = torusPoint(emitter.halfExtentGroup.xy, seed);
    else if (shape == 3 || shape == 4) {
        float4 settings = emitterInputs[routeAt(index, 0) & 7];
        Particle empty = (Particle)0;
        empty.generation = generation;
        if (settings.x == 0.0) return empty;
        if (shape == 3) {
            float2 uv = float2(random(seed + 87), random(seed + 911));
            if (maskWeight(opticalAt((uint)settings.x, uv), (uint)settings.y) <= random(seed + 2459))
                return empty;
            jitter = float3(2.0 * uv.x - 1.0, 1.0 - 2.0 * uv.y, 0.0) * emitter.halfExtentGroup.xyz;
        } else {
            jitter = meshPoint(settings, seed) * emitter.halfExtentGroup.xyz;
        }
    }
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
    uint capacity = (uint)work.x - POOL_HEADER;
    uint previousClaims = 0;
    uint first = 0;
    if (frame.w == 0.0 && count > 0) {
        Particle previous = pool[0];
        previousClaims = previous.claims;
        // Rotate after emitters had to share free slots. Rotating on empty or
        // single-emitter steps can lock fractional rates out of the rotation.
        uint rotate = previous.claims > 0 && previous.lifetime > 1.0 ? 1 : 0;
        first = (previous.generation + rotate) % count;
    }
    for (uint rank = 0; rank < count; ++rank) {
        uint index = (first + rank) % count;
        Emitter emitter = emitterAt(index, false);
        Particle counters = (Particle)0;
        uint route = routeAt(index, 0);
        if (route >= 8) {
            uint base = route & 7;
            Emitter pattern = emitters[base + 1];
            counters.position = patternStackOffset(pattern.positionRate, pattern.upLifetime, pattern.forwardSpeed, index - base);
        }
        counters.generation = (uint)emitter.identity.x;
        counters.group = total.group; // start of this emitter's remaining tickets
        counters.age = (float)poolIndex() / poolCount();
        if (frame.w == 0.0 && emitter.positionRate.w > 0.0) {
            Particle previous = pool[1 + index];
            bool sameEmitter = previous.generation == counters.generation;
            // Stagger the fractional rates so synchronized pools do not emit in batches.
            float pending = emitter.positionRate.w * frame.z / poolCount();
            pending += sameEmitter ? previous.age : counters.age;
            float whole = floor(pending);
            counters.age = pending - whole;
            // Hold one request if no free slot reached this emitter's first ticket.
            bool waiting = sameEmitter && (uint)previous.lifetime > previousClaims;
            if (whole >= 1.0 || waiting) {
                // Use the header's lifetime field for the first ticket of each
                // eligible emitter, ahead of any emitter's remaining demand.
                total.lifetime += 1.0;
                counters.lifetime = total.lifetime;
                // Bound the ticket count before converting an unrestricted authored rate.
                total.group += (uint)min(max(0.0, whole - 1.0), (float)(capacity - total.group));
            }
        }
        counters.emitterSeed = total.group; // end of range
        pool[1 + index] = counters;
    }
    for (uint unused = count; unused < MAX_EMITTERS; ++unused) pool[1 + unused] = (Particle)0;
    // The emitter counter's spare velocity stores the inline force offset.
    for (uint index = 0; index < inlineForceCount(); ++index) {
        uint route = routeAt(index, 1);
        uint base = route & 7;
        if (route >= 8 && ((uint)forces[base].targetKind.x & GLOBAL_FORCE) == 0) {
            Force pattern = forces[base + 1];
            pool[1 + index].velocity = patternStackOffset(pattern.centerRadius, pattern.axisStrength, pattern.targetKind, index - base);
        }
    }
    total.group = min(capacity, total.group + (uint)total.lifetime);
    total.generation = first;
    pool[0] = total;
}

uint prewarm(uint slot, out float age) {
    age = 0.0;
    float population = 0.0;
    for (uint i = 0; i < emitterCount(); ++i) {
        Emitter emitter = emitterAt(i, true);
        if (((uint)emitter.halfExtentGroup.w >> 4) == 2) continue;
        population += emitter.positionRate.w * emitter.upLifetime.w;
    }
    float sample = ((float)sceneIndex(slot) + 0.5) * max(1.0, population / look.y);
    for (uint index = 0; index < emitterCount(); ++index) {
        Emitter emitter = emitterAt(index, true);
        if (((uint)emitter.halfExtentGroup.w >> 4) == 2) continue;
        float count = emitter.positionRate.w * emitter.upLifetime.w;
        if (sample < count) {
            age = sample / emitter.positionRate.w;
            return index;
        }
        sample -= count;
    }
    return MAX_EMITTERS;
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
    if (kind == 0) return axis;
    if (kind == 1 || kind == 3) {
        float3 tangent = unitOrZero(cross(offset, axis));
        if (kind == 1) {
            float3 inward = cross(tangent, axis);
            return tangent + inward * (force.targetKind.z * sign(force.axisStrength.w));
        }
        return tangent;
    }
    if (kind == 2) return unitOrZero(offset);
    if (kind == 5) return unitOrZero(offset - axis * dot(axis, offset));
    const float3 reflectZ = float3(1.0, 1.0, -1.0);
    float4 at = float4(offset * reflectZ * force.targetKind.z, work.z * force.targetKind.w);
    return reflectZ * layeredNoise(at, axis, kind == 7);
}

float forceFadeSample(uint index, bool extended, uint sampleIndex) {
    uint word = sampleIndex / 3;
    float4 samples;
    if (extended) {
        samples = particleDataTexel(forceTexel(index) + 3 + word / 4);
    } else {
        uint base = routeAt(index, 1) & 7;
        samples = forceExtras[2 * base + word / 4];
    }
    return (((uint)samples[word % 4] >> (8 * (sampleIndex % 3))) & 255) / 255.0;
}

float forceWeight(uint index, bool extended, uint targetFade, uint kindFactors, float3 offset, float radius) {
    if ((targetFade & GLOBAL_FORCE) != 0) return 1.0;
    uint fade = (targetFade >> 4) & 1023;
    uint inside = (kindFactors >> 4) & 1023;
    uint outside = kindFactors >> 14;
    if (radius == 0.0) return outside / 1023.0;
    if (fade == 0 && inside == outside) return inside / 1023.0;
    float distance = length(offset) / radius;
    bool inSphere = distance <= 1.0;
    float factor = (inSphere ? inside : outside) / 1023.0;
    if (factor == 0.0 || fade == 0) return factor;
    float progress = inSphere ? distance : 2.0 - distance;
    float amount;
    [branch]
    if ((targetFade & FORCE_FADE_CURVE) != 0) {
        float samplePosition = saturate(progress) * 23.0;
        uint lower = (uint)samplePosition;
        amount = lerp(forceFadeSample(index, extended, lower),
            forceFadeSample(index, extended, min(lower + 1, 23)), frac(samplePosition));
    } else {
        amount = smoothstep(0.0, 1.0, progress);
    }
    return factor * (1.0 - (fade / 1023.0) * amount);
}

// XYZ is acceleration and W is the sum of local linear drag rates.
float4 forcesAt(Particle p, uint slot) {
    float3 sum = 0.0;
    float damping = 0.0;
    uint extendedCount = extendedForceCount();
    uint count = extendedCount | inlineForceCount();
    [loop]
    for (uint i = 0; i < count; ++i) {
        Force force;
        [branch]
        if (extendedCount != 0) {
            uint texel = forceTexel(i);
            force.targetKind = particleDataTexel(texel + 2);
            uint extendedTarget = (uint)force.targetKind.x & 15;
            if (extendedTarget != 0 && extendedTarget != p.group) continue;
            force.centerRadius = particleDataTexel(texel);
            force.axisStrength = particleDataTexel(texel + 1);
        } else {
            force = inlineForceAt(i);
            uint inlineTarget = (uint)force.targetKind.x & 15;
            if (inlineTarget != 0 && inlineTarget != p.group) continue;
        }
        uint targetFade = (uint)force.targetKind.x;
        float strength = force.axisStrength.w;
        if (strength == 0.0) continue;
        if (extendedCount != 0 && force.targetKind.y < 0.0) {
            force.centerRadius = meshLights[2 * i];
            force.axisStrength = meshLights[2 * i + 1];
            force.targetKind.y = -force.targetKind.y - 1.0;
        }
        float3 offset = p.position - force.centerRadius.xyz;
        uint kindFactors = (uint)force.targetKind.y;
        uint kind = kindFactors & 15;
        if (kind == 10) {
            sum += opticalAcceleration(force, i, extendedCount != 0, offset, (float)(targetFade >> 4) / 1023.0);
            continue;
        }
        float weighted = strength * forceWeight(i, extendedCount != 0, targetFade, kindFactors, offset, force.centerRadius.w);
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

// One global reservation per nonempty workgroup. Two 32-bit masks give each
// free slot its exclusive prefix without relying on the device's wave size.
groupshared uint freeMasks[2];
groupshared uint firstTicket;

uint birthTicket(uint lane, bool available) {
    uint halfIndex = lane >> 5;
    uint bit = 1u << (lane & 31u);
    if (lane < 2) freeMasks[lane] = 0;
    GroupMemoryBarrierWithGroupSync();
    if (available) InterlockedOr(freeMasks[halfIndex], bit);
    GroupMemoryBarrierWithGroupSync();
    if (lane == 0) {
        uint count = countbits(freeMasks[0]) + countbits(freeMasks[1]);
        uint first = 0;
        if (count != 0) InterlockedAdd(pool[0].claims, count, first);
        firstTicket = first;
    }
    GroupMemoryBarrierWithGroupSync();
    uint prefix = countbits(freeMasks[halfIndex] & (bit - 1u));
    if (halfIndex != 0) prefix += countbits(freeMasks[0]);
    return firstTicket + prefix;
}

[numthreads(64, 1, 1)]
void advance(uint3 invocation : SV_DispatchThreadID, uint lane : SV_GroupIndex) {
    uint slot = invocation.x;
    bool valid = slot >= POOL_HEADER && slot < (uint)work.x;
    Particle p = (Particle)0;
    uint spawnIndex = MAX_EMITTERS;
    uint changes = 0;
    uint generation = 0;
    float spawnAge = 0.0;
    if (frame.w != 0.0) {
        if (!valid) return;
        spawnIndex = prewarm(slot, spawnAge);
    } else {
        if (valid) p = pool[slot];
        if (p.lifetime > 0.0) {
            p.age += frame.z;
            if (p.age >= p.lifetime) {
                p.lifetime = 0.0;
                changes = 2;
            }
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
        bool available = valid && p.lifetime == 0.0 && births != 0;
        uint ticket = birthTicket(lane, available);
        if (!valid) return;
        if (available && ticket < births) {
            uint firstTickets = (uint)pool[0].lifetime;
            uint remaining = ticket - firstTickets;
            for (uint i = 0; i < emitterCount(); ++i) {
                Particle counters = pool[1 + i];
                bool matches = ticket < firstTickets ? (uint)counters.lifetime == ticket + 1
                    : remaining >= counters.group && remaining < counters.emitterSeed;
                if (matches) {
                    spawnIndex = i;
                    generation = p.generation + 1;
                    // A saturated pool may accept only the first tickets. Use
                    // instance identity to spread births across the whole step.
                    spawnAge = frame.z * random(sceneIndex(slot) ^ (generation * 0x9e3779b9u));
                    break;
                }
            }
        }
    }
    // Share one spawn call so FXC only inlines the emission paths once.
    if (spawnIndex < MAX_EMITTERS) {
        p = spawn(emitterAt(spawnIndex, true), spawnIndex, slot, generation, spawnAge);
        if (p.lifetime > 0.0 && frame.w == 0.0) changes |= 1;
    }
    p.claims = changes;
    pool[slot] = p;
}

struct Raster {
    noperspective centroid float4 position : SV_Position;
    float2 local : TEXCOORD0;
    nointerpolation float4 tint : TEXCOORD1;
    nointerpolation float3 defocus : TEXCOORD2; // sharp half size XY and blur radius, in pixels
    float3 normal : TEXCOORD3;
    float3 world : TEXCOORD4;
    nointerpolation float3 viewEye : TEXCOORD5;
};

void solidVertex(inout Raster result, uint id, int mode, bool wrapping, bool editorView, float3 center,
                   float3 eye, float3 right, float3 up, float3 forward, float size);
float4 solidPixel(Raster input, int mode, float variance);
float4 volumePixel(float2 pixelAt, int mode);
void densityQuad(inout Raster result, uint id, int mode, bool editorView, float3 view,
                 float3 right, float3 up, float depth, float size);
float4 densityPixel(Raster input);
float4 applyVolume(float2 pixelAt, int mode, float3 world, float4 behind, bool background);
float4 storeSurface(Raster input, float variance, out float4 attributes);
float surfaceDensity(float alpha);
float4 weightedSurface(float4 color, float density, float distance);
float4 resolveDefocus(float2 pixelAt, int mode);
static const uint DEFOCUS_DEPTH = 1u << 22;
static const uint DEFOCUS_RESOLVE = 1u << 23;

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

// The CPU stores the quaternion with W >= 0.
float3 projectionView(float3 worldView) {
    float3 q = -cameraUp.xyz;
    float qw = sqrt(saturate(1.0 - dot(q, q)));
    float3 t = 2.0 * cross(q, worldView);
    return worldView + qw * t + cross(q, t);
}

float3 immersiveClip(int mode, float3 worldView) {
    float3 view = projectionView(worldView);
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

void analyticQuad(inout Raster result, bool cube, uint id, int mode, bool wrapping, bool editorView, float3 center,
                float3 eye, float3 right, float3 up, float3 forward, float size);

void cameraBasis(int mode, bool editorView, out float3 eye, out float3 right, out float3 up, out float3 forward) {
    eye = camera.xyz;
    right = cameraRight.xyz;
    up = cameraUp.xyz;
    forward = cameraForward.xyz;
    if (mode == 0 && !editorView) {
        right.y = 0.0;
        up = cross(forward, right);
    }
    float3 speed = float3(hooks[5].configuration.w, hooks[6].configuration.w, cameraRoll.y);
    // The editor replaces the camera registers and must never inherit output orbit.
    float3 initialSpeed = float3(((uint)look.w & NEGATIVE_INITIAL_PAN) != 0 ? -cameraUp.w : cameraUp.w, cameraForward.w, cameraRoll.z);
    float roll = cameraRoll.x;
    if (mode == 0 && !editorView && (any(speed != 0.0) || any(initialSpeed != 0.0))) {
        float elapsed = max(0.0, work.y - routes.z);
        float3 limits = abs(initialSpeed);
        float2 weights = trajectoryWeights(elapsed, routes.w, max(max(limits.x, limits.y), limits.z));
        float3 phase = speed * weights.x + initialSpeed * weights.y;
        float2 s, c;
        sincos(frac(phase.xy) * 6.28318530718, s, c);
        right = orbitYaw(right, s.x, c.x);
        up = orbitYaw(up, s.x, c.x);
        forward = orbitYaw(forward, s.x, c.x);
        float3 pitched = c.y * forward + s.y * up;
        up = c.y * up - s.y * forward;
        eye += (cameraForward.xyz - pitched) * hooks[7].configuration.w;
        forward = pitched;
        roll += phase.z;
    }
    if (mode == 0 && !editorView && roll != 0.0) {
        float s, c;
        sincos(frac(roll) * 6.28318530718, s, c);
        float3 rolledRight = c * right + s * up;
        up = c * up - s * right;
        right = rolledRight;
    }
}

// Shared by the vertex and diagnostic compute stages. Keep alpha and distance
// decisions identical, including gradients and animated depth limits.
bool particleColor(Particle p, int mode, bool editorView, bool analytic, float depth, out float age, out float4 tint) {
    age = 0.0;
    tint = 0.0;
    float distanceAlpha = 1.0;
    if (!editorView && mode < 7) {
        float4 limits = mode == 0 ? float4(cameraUp.xyz, cameraRight.y) : cameraForward;
        if (((!analytic || limits.x > 0.0) && depth < limits.x) || (limits.z >= 0.0 && depth > limits.z)) return false;
        if (limits.y > 0.0) distanceAlpha *= smoothstep(0.0, limits.y, depth - limits.x);
        if (limits.w > 0.0) distanceAlpha *= smoothstep(0.0, limits.w, limits.z - depth);
    }
    uint flags = (uint)look.w;
    age = saturate(p.age / max(p.lifetime, 0.0001));
    tint = (flags & 1) != 0 ? colorOverride : p.tint;
    uint lifeStops = (flags >> 2) & 31;
    uint speedStops = (flags >> 7) & 31;
    if (lifeStops > 0) tint *= gradientAt(0, lifeStops, age);
    if (speedStops > 0) {
        float speed = saturate(length(p.velocity) / emitters[0].identity.z);
        tint *= gradientAt((lifeStops + 1) / 2, speedStops, speed);
    }
    if (appearance.y > 0.0) tint.a *= saturate((1.0 - age) / appearance.y);
    tint.a *= distanceAlpha;
    return true;
}

float3 projectedCenter(int mode, float3 view, float depth, float3 right, float3 up, float2 viewport, out float2 viewPlane) {
    viewPlane = 0.0;
    if (mode != 0) return immersiveClip(mode, view);
    float denominator = cameraRight.w > 0.0 ? cameraRight.w : depth * camera.w - cameraRight.w;
    viewPlane = float2(dot(view, right), dot(view, up)) / denominator;
    return float3(viewPlane * float2(viewport.y / viewport.x, 1.0), denominator);
}

float blurRadius(float depth, int mode, float3 eye, float3 forward) {
    float focus = hooks[2].configuration.w;
    if (focusAnchor.w > 0.0) {
        float3 anchorView = focusAnchor.xyz - eye;
        focus += mode == 0 ? dot(anchorView, forward) : length(anchorView);
    }
    focus = max(focus, mode == 0 ? 0.05 : 0.0);
    float defocus = max(abs(depth - focus) - look.z, 0.0);
    return hooks[3].configuration.w * saturate(defocus / (mode == 0 && cameraRight.w > 0.0 ? focus : max(depth, 0.0001)));
}

Raster projectInstance(uint id, uint slot, bool analytic, bool cube, bool spritesOnly) {
    Raster result = (Raster)0;
    if (!spritesOnly && work.w <= -2.0) {
        result.position = float4(id == 1 ? 3.0 : -1.0, id == 2 ? 3.0 : -1.0, 0.0, 1.0);
        return result;
    }
    Particle p = particles[slot];
    result.tint = 0.0;
    result.defocus = 0.0;
    result.position = float4(2.0, 2.0, 0.5, 1.0);
    if (slot < POOL_HEADER || p.lifetime <= 0.0) return result;
    int mode = (int)max(-camera.w, 0.0);
    bool wrapping = mode == 5 || (mode == 2 && cameraRight.w >= 3.1415925);
    bool solid = !spritesOnly && meshShape.x > 0.0;
    if (mode == 6) return result;
    bool editorView = mode == 0 && cameraUp.w < 0.0;
    float3 eye, right, up, forward;
    cameraBasis(mode, editorView, eye, right, up, forward);
    float3 view = p.position - eye;
    float depth = mode == 0 ? dot(view, forward) : length(view);
    if (mode == 0 && depth <= 0.05 && !solid) return result;
    float age;
    if (!particleColor(p, mode, editorView, analytic, depth, age, result.tint)) return result;
    uint flags = (uint)look.w;
    [branch] if (!spritesOnly && work.w == 2.0) {
        densityQuad(result, id, mode, editorView, view, right, up, depth, sizeAt(age, flags));
        return result;
    }
    if (solid) {
        bool depthPass = (flags & DEFOCUS_DEPTH) != 0;
        result.tint.a = saturate(result.tint.a * meshBasis[0].w);
        if (result.tint.a <= 0.0 || (!depthPass && mode < 7 && (result.tint.a < 1.0) != (work.w > 0.0))) return result;
        if (analytic) analyticQuad(result, cube, id, mode, wrapping, editorView, p.position, eye, right, up, forward, sizeAt(age, flags));
        else solidVertex(result, id, mode, wrapping, editorView, p.position, eye, right, up, forward, sizeAt(age, flags));
        if (depthPass) result.tint.rg = float2(log2(1.0 + max(depth, 0.0)), blurRadius(depth, mode, eye, forward));
        return result;
    }
    float2 viewport = editorView ? float2(-cameraUp.w, cameraForward.w) : frame.xy;
    float2 viewPlane;
    float3 projected = projectedCenter(mode, view, depth, right, up, viewport, viewPlane);
    if (projected.z <= 0.0) return result;
    float2 clip = projected.xy;
    float denominator = mode == 0 ? projected.z : max(projected.z, 0.0001);
    // Closed panoramas repeat the last and first vertices to join two strips
    // without covering the pixels between the seam copies.
    uint corner = id < 5 ? min(id, 3u) : max(id, 6u) - 6u;
    result.local = float2(corner >= 2 ? 1 : -1, (corner & 1u) != 0 ? 1 : -1);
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
    if (id >= 5) clip.x += clip.x >= 0.0 ? -2.0 : 2.0;
    clip += offset * diameter / viewport;
    float maxBlur = hooks[3].configuration.w;
    // The negative viewport-width marker selects the unblurred editor camera.
    if (!editorView && maxBlur > 0.0 && diameter > 0.0) {
        float blur = blurRadius(depth, mode, eye, forward);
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

Raster projectParticle(uint id, uint slot, bool analytic, bool cube) {
    return projectInstance(id, slot, analytic, cube, false);
}

Raster vertex(uint id : SV_VertexID, uint slot : SV_InstanceID) {
    return projectParticle(id, slot, false, false);
}

// Sprites never need the mesh basis, surface attributes, shadow or volume stages.
// Keep their varyings small even on hardware that retains unused vertex outputs.
struct SpriteRaster {
    noperspective centroid float4 position : SV_Position;
    float2 local : TEXCOORD0;
    nointerpolation float4 tint : TEXCOORD1;
    nointerpolation float3 defocus : TEXCOORD2;
};

SpriteRaster spriteVertex(uint id : SV_VertexID, uint slot : SV_InstanceID) {
    Raster value = projectInstance(id, slot, false, false, true);
    SpriteRaster output = {value.position, value.local, value.tint, value.defocus};
    return output;
}

float4 spriteColor(float2 local, float4 tint, float3 defocus) {
    float2 uv = abs(local);
    uint flags = (uint)look.w;
    bool square = (flags & (1u << 12)) != 0;
    float edge = hooks[1].configuration.w;
    float shape;
    [branch] if (defocus.z > 0.0) {
        shape = defocusShape(uv, defocus.xy, defocus.z, edge, square, (flags >> 13) & 3u);
    } else {
        float radius = square ? max(uv.x, uv.y) : length(uv);
        shape = edge > 0.0 ? smoothstep(0.0, edge, 1.0 - radius) : step(radius, 1.0);
    }
    float alpha = tint.a * shape;
    float3 light = tint.rgb * (alpha * hooks[4].configuration.w);
    if ((flags & SOFT_ADDITIVE) != 0) light = saturate(light);
    return float4(light, alpha);
}

float4 spritePixel(SpriteRaster input) : SV_Target {
    int mode = (int)max(-camera.w, 0.0);
    if (mode == 3 || mode == 4) {
        float2 circle = input.position.xy * 2.0 / frame.xy - 1.0;
        if (dot(circle, circle) > 1.0) discard;
    }
    return spriteColor(input.local, input.tint, input.defocus);
}

float4 pixel(Raster input, out float4 attributes : SV_Target1) : SV_Target0 {
    attributes = 0.0;
    int mode = (int)max(-camera.w, 0.0);
    [branch] if (work.w == -3.0) {
        if (((uint)look.w & DEFOCUS_RESOLVE) != 0) return resolveDefocus(input.position.xy, mode);
        return volumePixel(input.position.xy, mode);
    }
    [branch] if (work.w == 2.0) return densityPixel(input);
    if (mode == 3 || mode == 4) {
        float2 circle = input.position.xy * 2.0 / frame.xy - 1.0;
        if (dot(circle, circle) > 1.0) discard;
    }
    [branch] if (meshShape.x > 0.0) {
        bool depthPass = ((uint)look.w & DEFOCUS_DEPTH) != 0;
        [branch] if (work.w == -1.0) return storeSurface(input, 0.0, attributes);
        // A closed mesh contributes once, even when its faces have mixed winding.
        if ((work.w > 0.0 || (depthPass && input.tint.a < 1.0)) &&
            dot(cross(ddx(input.world), ddy(input.world)), input.normal) <= 0.0) discard;
        if (depthPass) return float4(input.tint.rg, 0.0, 1.0);
        float4 color = solidPixel(input, mode, 0.0);
        float density = surfaceDensity(input.tint.a);
        attributes.x = density;
        return weightedSurface(color, density, input.defocus.z);
    }
    return spriteColor(input.local, input.tint, input.defocus);
}
