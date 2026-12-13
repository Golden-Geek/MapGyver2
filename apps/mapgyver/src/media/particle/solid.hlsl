// Native counterpart of solid.wgsl. All geometry is derived from the vertex ID.


struct SurfaceVertex { float3 position; float3 normal; };

SurfaceVertex sphereVertex(uint id, uint subdivisions) {
    uint triangleIndex = id / 3;
    uint face = triangleIndex / (subdivisions * subdivisions);
    uint cell = triangleIndex % (subdivisions * subdivisions);
    uint row = 0;
    [loop] for (uint width = 2 * subdivisions - 1; cell >= width; width -= 2) {
        row++;
        cell -= width;
    }
    uint corner = id % 3;
    uint x = cell / 2 + (cell % 2 != 0 ? uint(corner != 2) : uint(corner == 1));
    uint y = row + (cell % 2 != 0 ? uint(corner != 0) : uint(corner == 2));
    float2 uv = float2(x, y) / subdivisions;
    float3 signs = float3(uint3(face, face >> 1, face >> 2) & 1u) * 2.0 - 1.0;
    float3 normal = normalize(float3(1.0 - uv.x - uv.y, uv.y, uv.x) * signs);
    SurfaceVertex vertex = { normal, normal };
    return vertex;
}

SurfaceVertex cubeVertex(uint id, float roundness) {
    uint subdivisions = roundness > 0.0 ? 3 : 1;
    static const uint2 corners[6] = {
        uint2(0, 0), uint2(1, 0), uint2(0, 1),
        uint2(0, 1), uint2(1, 0), uint2(1, 1)
    };
    uint cell = id / 6;
    uint face = cell / (subdivisions * subdivisions);
    uint2 uv = uint2(cell % subdivisions, (cell / subdivisions) % subdivisions) + corners[id % 6];
    float inner = 1.0 - roundness;
    float stops[4] = { -1.0, -inner, inner, 1.0 };
    float3 position = float3(face % 2 != 0 ? 1.0 : -1.0, float2(uv) * 2.0 - 1.0);
    float3 normal = float3(position.x, 0.0, 0.0);
    if (roundness > 0.0) {
        position.yz = float2(stops[uv.x], stops[uv.y]);
        float3 core = clamp(position, -inner, inner);
        normal = normalize((position - core) / max(roundness, 0.000001));
        position = core + normal * roundness;
    }
    SurfaceVertex vertex = { position, normal };
    if (face / 2 == 1) {
        vertex.position = position.zxy;
        vertex.normal = normal.zxy;
    } else if (face / 2 == 2) {
        vertex.position = position.yzx;
        vertex.normal = normal.yzx;
    }
    return vertex;
}

float3 meshRotation(float3 v) {
    return v.x * meshBasis[0].xyz + v.y * meshBasis[1].xyz + v.z * meshBasis[2].xyz;
}

void solidVertex(inout Raster result, uint id, int mode, bool wrapping, bool editorView, float3 center,
                   float3 eye, float3 right, float3 up, float3 forward, float size) {
    bool sphere = ((uint)meshShape.x & 3u) == 1u;
    uint subdivisions = (uint)meshShape.y;
    uint vertices = sphere ? 24 * subdivisions * subdivisions : (meshShape.z > 0.0 ? 324 : 36);
    float radius = appearance.x * size * (2.67 / 450.0);
    if (radius <= 0.0 || result.tint.a <= 0.0 || (id >= vertices && !wrapping)) return;
    float3 view = center - eye;
    float bound = sphere ? radius : 1.733 * radius;
    float centerDepth = dot(view, forward);
    if (mode == 0 && centerDepth + bound <= 0.05) return;
    if (mode >= 7) {
        if (centerDepth + bound <= 0.0 || centerDepth - bound >= cameraUp.w) return;
        float edge = cameraRight.w * (mode == 7 ? 1.0 : centerDepth + bound) + bound;
        if (max(abs(dot(view, right)), abs(dot(view, up))) > edge) return;
    }
    SurfaceVertex vertex = (SurfaceVertex)0;
    if (sphere) vertex = sphereVertex(id % vertices, subdivisions);
    else vertex = cubeVertex(id % vertices, meshShape.z);
    float3 world = center + meshRotation(vertex.position) * radius;
    float3 relative = world - eye;
    if (mode == 0) {
        float distance = dot(relative, forward);
        float ortho = cameraRight.w;
        float lens = camera.w;
        float2 viewport = editorView ? float2(-cameraUp.w, cameraForward.w) : frame.xy;
        float2 xy = float2(dot(relative, right) * viewport.y / viewport.x, dot(relative, up));
        if (ortho > 0.0) {
            result.position = float4(xy, ortho * (1.0 - 1.0 / max(distance + 0.95, 0.001)), ortho);
        } else {
            float w = distance * lens - ortho;
            result.position = float4(xy, w - (0.05 * lens - ortho), w);
        }
    } else if (mode == 1) {
        float3 face = projectionView(relative);
        if (cameraUp.w <= 0.0001) return;
        float2 xy = face.xy * cameraRight.xy * cameraUp.w + cameraRight.zw * face.z;
        result.position = float4(xy, face.z - 0.0001, face.z);
    } else if (mode >= 7) {
        float distance = dot(relative, forward);
        float2 xy = float2(dot(relative, right), dot(relative, up));
        float lens = cameraRight.w;
        result.position = mode == 7
            ? float4(xy, distance / cameraUp.w * lens, lens)
            : float4(xy, (distance - 0.005) * lens, distance * lens);
    } else {
        float3 projected = immersiveClip(mode, relative);
        if (projected.z <= 0.0) return;
        float2 xy = projected.xy;
        if (wrapping) {
            float anchor = immersiveClip(mode, view).x;
            xy.x -= 2.0 * round(0.5 * (xy.x - anchor));
            if (id >= vertices) xy.x += anchor >= 0.0 ? -2.0 : 2.0;
        }
        result.position = float4(xy, 1.0 - 1.0 / (1.0 + length(relative)), 1.0);
    }
    result.normal = meshRotation(vertex.normal);
    result.world = world;
    result.viewEye = eye;
    result.defocus.z = mode == 0 ? centerDepth : length(view);
}

// Center the residual in [-0.5, 0.5] to bound error even if FP16 writes truncate.
static const float SHADOW_STEPS = 2048.0;
float4 shadowPixel(float depth, float opacity) {
    if (depth <= 0.0 || depth >= 1.0) discard;
    float scaled = depth * SHADOW_STEPS;
    float coarse = round(scaled);
    return float4(coarse / SHADOW_STEPS, scaled - coarse, 0.0, opacity);
}

// Clamp every comparison to its own light face, including the filter footprint.
float shadowCompare(int2 tile, int side, int2 at, float depth) {
    float4 tap = opticalImage0.Load(int3(tile + clamp(at, 0, side - 1), 0));
    // A one-ULP change in receiver depth can flip an entire filter tap.
    // Preserve the evaluation order feeding this comparison across draws.
    precise float separation = depth - (tap.r + tap.g / SHADOW_STEPS);
    return separation <= 0.0 ? 1.0 : 1.0 - tap.a;
}

float shadowBilinear(int2 tile, int side, float2 position, float depth, float2 slope) {
    int2 at = int2(floor(position));
    float2 f = frac(position);
    float base = depth - dot(f, slope);
    float a = lerp(shadowCompare(tile, side, at, base), shadowCompare(tile, side, at + int2(1, 0), base + slope.x), f.x);
    float b = lerp(shadowCompare(tile, side, at + int2(0, 1), base + slope.y), shadowCompare(tile, side, at + int2(1, 1), base + slope.x + slope.y), f.x);
    return lerp(a, b, f.y);
}

// Two adjacent bilinear footprints share their middle sample. The weighted
// sum of the three texels is (1-f, 1, f) before averaging the two footprints.
float shadowRow(int2 tile, int side, int2 center, float depth, float slope, float f) {
    float left = shadowCompare(tile, side, center - int2(1, 0), depth - slope);
    float right = shadowCompare(tile, side, center + int2(1, 0), depth + slope);
    return shadowCompare(tile, side, center, depth) + lerp(left, right, f);
}

float2 shadowTexelOverlap(float2 offset, float radius) {
    return max(0.0, min(radius, offset + 0.5) - max(-radius, offset - 0.5));
}

float contactShadow(int2 tile, int side, float2 position, float comparison, float2 slope,
                    uint kind, float maximum) {
    // At the authored maximum of four texels, the filter overlaps at most
    // six cells per axis. Reuse those depth comparisons after fitting the width.
    int2 first = int2(floor(position)) - 2;
    float2 offset = float2(first) - position;
    float2 footprint[6];
    float blocked[36];
    float radius = 0.5 + 0.5 * maximum;
    [unroll] for (int i = 0; i < 6; ++i)
        footprint[i] = shadowTexelOverlap(offset + i, radius);

    float3 blockers = 0.0;
    [unroll] for (int y = 0; y < 6; ++y) {
        [unroll] for (int x = 0; x < 6; ++x) {
            int2 at = first + int2(x, y);
            float4 tap = opticalImage0.Load(int3(tile + clamp(at, 0, side - 1), 0));
            float depth = tap.r + tap.g / SHADOW_STEPS;
            precise float separation = (comparison + dot(offset + float2(x, y), slope)) - depth;
            float opacity = separation > 0.0 ? tap.a : 0.0;
            blocked[y * 6 + x] = opacity;
            float weight = opacity * footprint[x].x * footprint[y].y;
            blockers += weight * float3(1.0, depth, max(0.0, separation));
        }
    }
    if (blockers.x == 0.0) return 1.0;
    // Directional depth spans the orthographic light volume. Local lights
    // use the blocker depth for perspective penumbra growth.
    float scale = kind == 0 ? blockers.x : blockers.y;
    float growth = saturate(4.0 * blockers.z / max(scale, 0.00001));
    float width = 1.0 + lerp(min(maximum, 0.25), maximum, growth);
    [unroll] for (int j = 0; j < 6; ++j)
        footprint[j] = shadowTexelOverlap(offset + j, 0.5 * width);
    float obscured = 0.0;
    [unroll] for (int row = 0; row < 6; ++row) {
        float covered = 0.0;
        [unroll] for (int column = 0; column < 6; ++column)
            covered += blocked[row * 6 + column] * footprint[column].x;
        obscured += covered * footprint[row].y;
    }
    return saturate(1.0 - obscured / (width * width));
}

float solidShadow(float3 world, float3 normal, float cosine, float4 origin, float4 direction, float cone, float softness) {
    uint kind = (uint)direction.w & 3u;
    uint settings = (uint)abs(meshShape.w);
    int side = (int)(settings & 4095u);
    uint columns = (settings >> 12u) & 15u;
    float3 offset = world - origin.xyz;
    float3 forward = direction.xyz;
    uint face = 0;
    if (kind == 1) {
        float3 a = abs(offset);
        if (a.x >= max(a.y, a.z)) {
            forward = float3(offset.x >= 0.0 ? 1.0 : -1.0, 0.0, 0.0);
            face = offset.x >= 0.0 ? 0 : 1;
        } else if (a.y >= a.z) {
            forward = float3(0.0, offset.y >= 0.0 ? 1.0 : -1.0, 0.0);
            face = offset.y >= 0.0 ? 2 : 3;
        } else {
            forward = float3(0.0, 0.0, offset.z >= 0.0 ? 1.0 : -1.0);
            face = offset.z >= 0.0 ? 4 : 5;
        }
    }
    float3 upAxis = abs(forward.y) < 0.99 ? float3(0, 1, 0) : float3(0, 0, 1);
    if (kind == 1 && forward.y != 0.0) upAxis.z = -forward.y;
    float3 right = normalize(cross(upAxis, forward));
    float3 up = cross(forward, right);
    if (kind == 0) offset += forward * (0.5 * origin.w);
    float depth = dot(offset, forward);
    if (depth <= 0.005 || depth >= origin.w) return 1.0;
    float size = depth;
    if (kind == 0) size = 0.5 * origin.w;
    if (kind == 2) size *= sqrt(1.0 - cone * cone) / cone;
    float texel = 2.0 * size / side;
    float3 biased = offset + normal * (texel * (0.65 + 0.55 * (1.0 - cosine)));
    float biasedDepth = dot(biased, forward);
    float projectionSize = kind == 0 ? size : size * max(biasedDepth / depth, 0.001);
    float2 xy = float2(dot(biased, right), -dot(biased, up)) / projectionSize;
    if (kind != 1 && any(abs(xy) > 1.0)) return 1.0;
    uint index = ((uint)direction.w >> 2u) - 1u + face;
    int2 tile = int2(index % columns, index / columns) * side;
    float2 position = (xy * 0.5 + 0.5) * side - 0.5;
    float comparison = (biasedDepth - texel * (work.w == -3.0 ? 0.0 : 0.75)) / origin.w;
    if (softness == 0.0) return shadowCompare(tile, side, int2(floor(position + 0.5)), comparison);
    // Project the receiver plane into shadow texels. Each comparison then
    // follows the same surface even at wide radii. Limit grazing corrections.
    float rayScale = kind == 0 ? 1.0 : depth / length(offset);
    float2 slope = float2(dot(normal, right), -dot(normal, up))
        * (texel * rayScale / (origin.w * max(cosine, 0.2)));
    [branch] if (meshShape.w < 0.0 && work.w != -3.0) {
        return contactShadow(tile, side, position, comparison, slope, kind, softness);
    }
    [branch] if (softness == 1.0) {
        int2 center = int2(floor(position + 0.5));
        float2 offsetToCenter = center - position;
        float2 f = 0.5 - offsetToCenter;
        float z = comparison + dot(offsetToCenter, slope);
        float top = shadowRow(tile, side, center - int2(0, 1), z - slope.y, slope.x, f.x);
        float mid = shadowRow(tile, side, center, z, slope.x, f.x);
        float bottom = shadowRow(tile, side, center + int2(0, 1), z + slope.y, slope.x, f.x);
        return 0.25 * (mid + lerp(top, bottom, f.y));
    }
    float2 delta = float2(0.5, 0.5) * softness;
    float2 diagonal = float2(delta.x, -delta.y);
    return 0.25 * (shadowBilinear(tile, side, position - delta, comparison - dot(slope, delta), slope)
                 + shadowBilinear(tile, side, position + delta, comparison + dot(slope, delta), slope)
                 + shadowBilinear(tile, side, position - diagonal, comparison - dot(slope, diagonal), slope)
                 + shadowBilinear(tile, side, position + diagonal, comparison + dot(slope, diagonal), slope));
}

float surfaceDensity(float alpha) {
    // Sum optical depths to preserve the product of transmittances. Keep
    // depth preference out of this sum so it never changes the layer alpha.
    return work.w > 0.0 ? -log2(max(1.0 - alpha, 5.96046448e-8)) : 0.0;
}

float4 weightedSurface(float4 color, float density, float distance) {
    float weight = density / min(64.0, 1.0 + 0.0625 * distance * distance);
    return work.w > 0.0 ? float4(min(color.rgb * weight, 65504.0), weight) : color;
}

uint axisMask(float4 packed, uint bin) {
    uint2 halves = (uint2)((bin & 1u) == 0 ? packed.xy : packed.zw);
    return halves.x | (halves.y << 16u);
}

uint lightCandidates(float3 world) {
    float count = materialSurface.w;
    [branch] if (count >= 0.0) {
        return count == 0.0 ? 0u : (0xffffffffu >> (32u - max(1u, (uint)count)));
    }
    // The raster copy of the compute force block holds pairs of axis masks.
    uint3 bin = (uint3)clamp(1.0 + (world - forceExtras[0].xyz) * forceExtras[1].xyz, 0.0, 15.0);
    return axisMask(forces[bin.x >> 1u].centerRadius, bin.x)
         & axisMask(forces[bin.y >> 1u].axisStrength, bin.y)
         & axisMask(forces[bin.z >> 1u].targetKind, bin.z);
}

// Octahedral directions use two signed 15-bit coordinates. The exponent
// offset keeps every bit pattern finite and normal in an RGBA32F target.
float2 unfoldDirection(float2 p) {
    return (1.0 - abs(p.yx)) * float2(p.x < 0.0 ? -1.0 : 1.0, p.y < 0.0 ? -1.0 : 1.0);
}

float packDirection(float3 v) {
    float length1 = dot(abs(v), float3(1,1,1));
    if (length1 == 0.0) return 0.0;
    float2 p = v.xy / length1;
    if (v.z < 0.0) p = unfoldDirection(p);
    uint2 bits = (uint2)(round(p * 16383.0) + 16383.0);
    return asfloat(0x00800000u + bits.x + (bits.y << 15u));
}

float3 unpackDirection(float value) {
    if (value == 0.0) return 0.0;
    uint bits = asuint(value) - 0x00800000u;
    float2 p = (float2(bits & 32767u, bits >> 15u) - 16383.0) / 16383.0;
    float z = 1.0 - abs(p.x) - abs(p.y);
    if (z < 0.0) p = unfoldDirection(p);
    return normalize(float3(p, z));
}

static const float MAX_SPECULAR_VARIANCE = 0.25;

float sphereSpecularVariance(float3 normal) {
    float3 dx = ddx_fine(normal), dy = ddy_fine(normal);
    return min(MAX_SPECULAR_VARIANCE, (dot(dx, dx) + dot(dy, dy)) * (1.0 / 6.0));
}

// Preserve the existing two deferred attachments. The lowest blue mantissa
// bits carry perceptually quantized variance with less than 2^-15 relative
// tint error. Use a normal float even for zero-blue materials.
float packSurfaceBlue(float blue, float variance) {
    uint bits = asuint(abs(blue) < 1.17549435e-38 ? 1.17549435e-38 : blue);
    uint code = (uint)round(255.0 * sqrt(sqrt(saturate(variance / MAX_SPECULAR_VARIANCE))));
    return asfloat((bits & ~255u) | code);
}

float surfaceSpecularVariance(uint packed) {
    float root = (float)(packed & 255u) * (1.0 / 255.0);
    float square = root * root;
    return MAX_SPECULAR_VARIANCE * square * square;
}

float4 storeSurface(Raster input, float variance, out float4 attributes) {
    float3 eye = input.viewEye - input.world;
    attributes = float4(input.tint.rg, packSurfaceBlue(input.tint.b, variance),
                        dot(eye, eye) > 1e-8 ? packDirection(eye) : 0.0);
    return float4(input.world, packDirection(input.normal));
}

float4 incidentLight(float3 world, float4 origin, float4 direction, float4 radiance) {
    float3 ray = -direction.xyz;
    float attenuation = 1.0;
    uint kind = (uint)direction.w & 3u;
    if (kind > 0u) {
        float3 delta = origin.xyz - world;
        float distance2 = dot(delta, delta);
        float falloff = max(0.0, 1.0 - distance2 / (origin.w * origin.w));
        ray = delta * rsqrt(max(distance2, 0.000001));
        attenuation = falloff * falloff / (1.0 + 0.25 * distance2);
        if (kind == 2u) {
            attenuation *= smoothstep(radiance.w, lerp(radiance.w, 1.0, 0.2), dot(-ray, direction.xyz));
        }
    }
    return float4(ray, attenuation);
}

// Linear HDR studio radiance in the constant, linear and quadratic bands.
float3 studioRadiance(float3 direction, float2 bands) {
    float key = dot(direction, float3(-0.6, 0.8, 0.0));
    return float3(0.59, 0.62, 0.68)
         + float3(0.35, 0.28, 0.20) * (bands.x * direction.y)
         + float3(0.60, 0.55, 0.44) * (bands.y * (key * key - 1.0 / 3.0));
}

float2 studioReflectionBands(float r) {
    // Fits to the first two moments of the normalized, cosine-weighted GGX lobe
    // with the view and normal aligned to the reflection direction.
    float2 curve = float2(0.596369, 1.482401) + r * (float2(-3.492328, -10.509773)
                 + r * (float2(3.599752, 12.686819) + r * float2(-1.142829, -4.770850)));
    return 1.0 + r * r * (float2(-1.0 / 3.0, -0.75) + (1.0 - r) * curve);
}

float2 studioBrdf(float r, float nv) {
    // Integrals for F0=1 and F0=0 from GGX, correlated Smith visibility and
    // Schlick Fresnel. Schlick is linear in F0, so the two endpoints suffice.
    nv = clamp(nv, 0.025, 1.0);
    float grazing = 1.0 - nv;
    float smoothness = 1.0 - r;
    float r2 = r * r;
    float normalView = 1.027279 + r * (-3.453709 + r * (1.265207 + 0.462396 * r));
    float offNormal = -3.279792 + r * (6.562548 - 2.952044 * r);
    float grazingView = 2.346819 + r * (-3.898174 + 1.389766 * r);
    float white = saturate(1.0 + r2 * (normalView
                + grazing / (nv + 0.2775) * (offNormal + grazing * grazingView)));
    float dielectric = min(smoothness * smoothness, exp2(-8.11516 * nv))
                     * smoothness * (1.150914 - 0.763266 * r)
                     + (r2 * grazing * grazing * grazing) * (0.324236 * smoothness + 0.022838);
    return float2(white, clamp(dielectric, 0.0, white));
}

float3 studioLight(float3 normal, float3 eye, float nv, float r, float3 diffuse, float3 f0) {
    float2 brdf = studioBrdf(r, nv);
    float3 specular = lerp(brdf.yyy, brdf.xxx, f0);
    float3 irradiance = studioRadiance(normal, float2(2.0 / 3.0, 0.25));
    float3 reflection = studioRadiance(reflect(-eye, normal), studioReflectionBands(r));
    return (1.0 - specular) * diffuse * irradiance + specular * reflection;
}

float lensFlareLine(float along, float across, float length, float width) {
    float2 fade = saturate(1.0 - abs(float2(along, across)) / float2(length, width));
    return fade.x * fade.x * fade.y * fade.y;
}

float lensVisibilityAt(int2 at, float3 eye, float3 forward, int mode, float depth, bool directional) {
    float4 surface = opticalImage1.Load(int3(at, 0));
    if (surface.w == 0.0) return 1.0;
    float3 offset = surface.xyz - eye;
    float surfaceDepth = mode == 0 ? dot(offset, forward) : length(offset);
    return !directional && surfaceDepth + 0.005 >= depth ? 1.0 : 0.0;
}

float3 cameraLensFlares(float2 pixelAt, int mode, bool sceneDepth) {
    [branch] if (((uint)look.w & (1u << 21)) == 0u || mode >= 6) return 0.0;
    float3 eye, right, up, forward;
    cameraBasis(mode, mode == 0 && cameraUp.w < 0.0, eye, right, up, forward);
    float2 aspect = float2(frame.x / frame.y, 1.0);
    float2 pixel = (pixelAt / frame.xy - 0.5) * aspect;
    float3 result = 0.0;
    [loop] for (uint i = 0; i < (uint)emitters[0].identity.y; ++i) {
        // The raster copy of each emitter holds one flare's optical controls.
        float4 streak = emitters[i].positionRate;
        float4 axis = emitters[i].upLifetime;
        float4 ghost = emitters[i].forwardSpeed;
        float4 pattern = emitters[i].halfExtentGroup;
        float spread = emitters[i].tint.x;
        uint index = (uint)streak.w;
        float4 direction = meshLights[3 * index + 1];
        bool directional = ((uint)direction.w & 3u) == 0u;
        float3 view = directional ? -direction.xyz : meshLights[3 * index].xyz - eye;
        float depth = mode == 0 ? dot(view, forward) : length(view);
        if (depth <= 0.0001) continue;
        float2 clip;
        if (mode == 0) {
            float scale = directional ? depth * max(camera.w, 0.001)
                : cameraRight.w > 0.0 ? cameraRight.w : depth * camera.w - cameraRight.w;
            clip = float2(dot(view, right), dot(view, up)) / (aspect * max(0.0001, scale));
        } else {
            float3 projected = immersiveClip(mode, view);
            if (projected.z <= 0.0) continue;
            clip = projected.xy;
        }
        float edge = 1.0 - smoothstep(0.94, 1.28, max(abs(clip.x), abs(clip.y)));
        if (edge <= 0.0) continue;
        float2 source = clip * float2(0.5, -0.5) * aspect;
        float2 offset = pixel - source;
        float x = dot(offset, axis.xy);
        float y = dot(offset, float2(-axis.y, axis.x));
        float3 flare = 0.0;
        if (abs(x) < axis.z && abs(y) < axis.w * (1.0 + 2.0 * pattern.z) + spread) {
            float glitch = 1.0;
            if (pattern.z > 0.0) {
                uint timeCell = (uint)floor(work.y * pattern.w);
                uint seed = timeCell * 7919u + index * 137u;
                y += (random(seed + 11u) - 0.5) * (4.0 * axis.w * pattern.z);
                uint band = (uint)floor(saturate(0.5 + 0.5 * x / axis.z) * 24.0);
                glitch = 1.0 - pattern.z * 0.9 * step(0.65, random(seed + band * 31u));
            }
            flare += streak.rgb * glitch * float3(lensFlareLine(x, y - spread, axis.z, axis.w),
                lensFlareLine(x, y, axis.z, axis.w), lensFlareLine(x, y + spread, axis.z, axis.w));
        }
        float2 first = source * (1.0 - pattern.y);
        float2 last = source * (1.0 - pattern.x * pattern.y);
        float reach = 1.04 * ghost.w * (0.65 + 0.15 * pattern.x);
        if (pattern.x > 0.0 && all(pixel >= min(first, last) - reach) && all(pixel <= max(first, last) + reach)) {
            [loop] for (uint j = 0; j < (uint)pattern.x; ++j) {
                float order = j + 1.0;
                float2 center = source * (1.0 - order * pattern.y);
                float radius = ghost.w * (0.65 + 0.15 * order);
                float2 delta = (pixel - center) / radius;
                float distanceSquared = dot(delta, delta);
                if (distanceSquared >= 1.0816) continue;
                float d = sqrt(distanceSquared);
                float rim = smoothstep(0.76, 0.92, d) * (1.0 - smoothstep(0.92, 1.04, d));
                flare += ghost.rgb * (0.35 * saturate(1.0 - d) + 0.7 * rim) / order;
            }
        }
        if (!any(flare > 0.0)) continue;
        float visibility = 1.0;
        [branch] if (sceneDepth && all(abs(clip) <= 1.0)) {
            float2 sampleAt = clamp((clip * float2(0.5, -0.5) + 0.5) * frame.xy - 0.5, 0.0, frame.xy - 1.0);
            int2 lo = int2(sampleAt);
            int2 hi = min(lo + 1, int2(frame.xy) - 1);
            float2 f = frac(sampleAt);
            float a = lerp(lensVisibilityAt(lo, eye, forward, mode, depth, directional),
                lensVisibilityAt(int2(hi.x, lo.y), eye, forward, mode, depth, directional), f.x);
            float b = lerp(lensVisibilityAt(int2(lo.x, hi.y), eye, forward, mode, depth, directional),
                lensVisibilityAt(hi, eye, forward, mode, depth, directional), f.x);
            visibility = lerp(a, b, f.y);
        }
        float3 light = meshLights[3 * index + 2].rgb;
        float peak = max(light.x, max(light.y, light.z));
        result += flare * lerp(1.0, light / max(peak, 0.00001), 0.35) * (edge * visibility * peak / (1.0 + peak));
    }
    return result;
}

void addLensFlares(inout float4 color, float3 flare) {
    float opacity = saturate(max(flare.x, max(flare.y, flare.z)));
    color.rgb = min(color.rgb + flare, 65504.0);
    color.a += (1.0 - color.a) * opacity;
}

float4 solidPixel(Raster input, int mode, float variance) {
    if (mode >= 7) {
        float depth = dot(input.world - input.viewEye, cameraForward.xyz) / cameraUp.w;
        return shadowPixel(depth, input.tint.a);
    }
    float3 normal, eye;
    float3 flare = 0.0;
    [branch] if (work.w == -2.0) {
        flare = cameraLensFlares(input.position.xy, mode, true);
        int3 pixelAt = int3(input.position.xy, 0);
        float4 surface = opticalImage1.Load(pixelAt);
        if (surface.w == 0.0) {
            if (meshShape.x < 4.0 && !any(flare > 0.0)) discard;
            float4 background = forceExtras[5];
            if (meshShape.x >= 4.0) background = applyVolume(input.position.xy, mode, 0.0, background, true);
            addLensFlares(background, flare);
            return background;
        }
        float4 attributes = opticalImage2.Load(pixelAt);
        input.world = surface.xyz;
        uint blue = asuint(attributes.b);
        input.tint = float4(attributes.rg, asfloat(blue & ~255u), 1.0);
        variance = surfaceSpecularVariance(blue);
        normal = unpackDirection(surface.w);
        eye = unpackDirection(attributes.w);
    } else {
        normal = normalize(input.normal);
        eye = unitOrZero(input.viewEye - input.world);
    }
    float3 base = input.tint.rgb * materialColor.rgb;
    float3 diffuse = base * (1.0 - materialSurface.x);
    float3 f0 = lerp(0.04, base, materialSurface.x);
    float nv = max(dot(normal, eye), 0.001);
    float r = materialColor.w;
    float r2 = r * r;
    float rough4 = min(1.0, r2 * r2 + variance);
    if (variance > 0.0) r = sqrt(sqrt(rough4));
    float3 light = base * materialSurface.y;
    [branch] if (materialSurface.z > 0.0) {
        light += materialSurface.z * studioLight(normal, eye, nv, r, diffuse, f0);
    }
    float k = (r + 1.0) * (r + 1.0) * 0.125;
    [loop] for (uint mask = lightCandidates(input.world); mask != 0u; mask &= mask - 1u) {
        uint i = firstbitlow(mask);
        float4 origin = meshLights[3 * i];
        float4 direction = meshLights[3 * i + 1];
        float4 radiance = meshLights[3 * i + 2];
        float4 incident = incidentLight(input.world, origin, direction, radiance);
        float3 ray = incident.xyz;
        float attenuation = incident.w;
        float nl = dot(normal, ray);
        if (nl <= 0.0 || attenuation <= 0.0) continue;
        [branch] if ((uint)direction.w >= 4u) {
            attenuation *= solidShadow(input.world, normal, nl, origin, direction, radiance.w,
                                       ((uint)abs(meshShape.w) >> 16u) * (1.0 / 32.0));
        }
        float3 h = unitOrZero(eye + ray);
        float nh = saturate(dot(normal, h));
        float vh = 1.0 - saturate(dot(eye, h));
        float vh2 = vh * vh;
        float3 fresnel = f0 + (1.0 - f0) * (vh2 * vh2 * vh);
        float denominator = 1.0 + nh * nh * (rough4 - 1.0);
        float distribution = rough4 / max(denominator * denominator, 0.000000001);
        float visibility = 0.25 / ((nv * (1.0 - k) + k) * (nl * (1.0 - k) + k));
        light += (diffuse * (1.0 - fresnel) + fresnel * (distribution * visibility)) * (0.318309886 * nl * attenuation) * radiance.rgb;
    }
    float4 color = float4(clamp(light * hooks[4].configuration.w, 0.0, 65504.0), 1.0);
    [branch] if (meshShape.x >= 4.0) color = applyVolume(input.position.xy, mode, input.world, color, false);
    [branch] if (work.w == -2.0 && any(flare > 0.0)) addLensFlares(color, flare);
    return color;
}
