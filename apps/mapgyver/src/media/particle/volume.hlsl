// Camera-aligned volume. Eight slices per atlas row, each with a one-to-one
// mapping between pixels and haze cells. No frame history or random offsets.
void volumeRay(float2 uv, int mode, out float3 origin, out float3 ray) {
    float2 clip = uv * float2(2, -2) + float2(-1, 1);
    origin = camera.xyz;
    if (mode == 0) {
        bool editor = cameraUp.w < 0.0;
        float3 right, up, forward;
        cameraBasis(mode, editor, origin, right, up, forward);
        float2 viewport = editor ? float2(-cameraUp.w, cameraForward.w) : forceExtras[6].xy;
        float3 plane = right * (clip.x * viewport.x / viewport.y) + up * clip.y;
        origin += abs(cameraRight.w) * plane;
        ray = normalize(forward + (cameraRight.w > 0.0 ? 0.0 : camera.w) * plane);
    } else if (mode == 1) {
        if (cameraUp.w <= 0.0001) discard;
        ray = normalize(projectionWorld(float3((clip - cameraRight.zw) / (cameraRight.xy * cameraUp.w), 1.0)));
    } else {
        if (mode > 5) discard;
        ray = angularRay(mode, clip);
    }
}

float3 scatteredLight(float3 world, float3 viewRay, float g) {
    float3 light = 0.0;
    [loop] for (uint mask = lightCandidates(world); mask != 0u; mask &= mask - 1u) {
        uint i = firstbitlow(mask);
        uint settings = (uint)forceExtras[8u + (i >> 2u)][i & 3u];
        float intensity = (settings & 8191u) / 256.0;
        if (intensity == 0.0) continue;
        float4 origin = meshLights[3 * i];
        float4 direction = meshLights[3 * i + 1];
        float4 radiance = meshLights[3 * i + 2];
        float4 incident = incidentLight(world, origin, direction, radiance);
        if (incident.w <= 0.0) continue;
        [branch] if ((uint)direction.w >= 4u) {
            incident.w *= solidShadow(world, 0.0, 1.0, origin, direction, radiance.w, (settings >> 13u) / 256.0);
        }
        // Henyey-Greenstein. Both vectors point away from the scattering point
        // after reversing the direction of light travel and the view ray.
        float d = max(0.01, 1.0 + g*g - 2.0*g*dot(incident.xyz, viewRay));
        float phase = (1.0 - g*g) * 0.07957747155 * rsqrt(d) / d;
        light += radiance.rgb * (phase * intensity * incident.w);
    }
    return light;
}

int2 sliceOrigin(int layer, int2 size) {
    return int2(layer & 7, layer >> 3) * size;
}

float volumeDepthFraction(float distance, float range, float logSpan) {
    return logSpan > 0.0 ? log2(1.0 + max(0.0, distance) * 0.25) / logSpan : distance / range;
}

float volumeDepth(float fraction, float range, float logSpan) {
    return logSpan > 0.0 ? 4.0 * (exp2(fraction * logSpan) - 1.0) : fraction * range;
}

float volumeFadeIntegral(float distance, float range, float fade) {
    float x = saturate(1.0 - (range - distance) / fade);
    return fade * x * x * x * (1.0 - 0.5 * x);
}

// Deposit the whole column with one strip. RG carry optical thickness and
// BA carry overlap weights for this slice and the next.
void densityQuad(inout Raster result, uint id, int mode, bool editorView, float3 view,
                 float3 right, float3 up, float depth, float size) {
    float2 cloud = forceExtras[7].xy;
    float radius = appearance.x * size * (2.67 / 450.0) * cloud.y;
    if (radius <= 0.0 || result.tint.a <= 0.0 || depth <= (mode == 0 ? 0.05 : 0.0001)) return;
    float4 grid = forceExtras[6];
    float2 clip;
    float2 extent;
    float distance = depth;
    if (mode == 0) {
        float2 viewport = editorView ? float2(-cameraUp.w, cameraForward.w) : grid.xy;
        float slope = cameraRight.w > 0.0 ? 0.0 : camera.w;
        float width = slope * depth + abs(cameraRight.w);
        float2 plane = float2(dot(view, right), dot(view, up)) / width;
        float2 aspect = float2(viewport.y / viewport.x, 1.0);
        clip = plane * aspect;
        extent = radius * aspect / width;
        distance *= sqrt(1.0 + slope * slope * dot(plane, plane));
    } else {
        float3 projected = immersiveClip(mode, view);
        if (projected.z <= 0.0) return;
        clip = projected.xy;
        extent = radius / projected.z;
        if (mode == 1) extent.x *= cameraRight.x / cameraRight.y;
        if (mode == 2) extent.x *= cameraRight.y / (2.0 * cameraRight.x * cameraRight.w);
        if (mode == 5) extent.x = radius / max(0.0001, SPHERE_PI * length(projectionView(view).xz));
    }
    float range = forceExtras[2].w;
    if (distance >= range + radius) return;
    float layers = forceExtras[4].z;
    float z = clamp(volumeDepthFraction(distance, range, forceExtras[7].w) * layers - 0.5, 0.0, layers - 1.0);
    float2 projectedRadius = min(extent * 0.5, 0.5) * grid.zw;
    float2 footprint = max(1.0, projectedRadius);
    float2 center = (clip * float2(0.5, -0.5) + 0.5) * grid.zw;
    if (id >= 5u) center.x += clip.x < 0.0 ? grid.z : -grid.z;
    // Clip corners to the slice itself, so a near-edge cloud never
    // writes to another slice. Repeated corners join panorama strips.
    uint corner = id < 5u ? min(id, 3u) : max(id, 6u) - 6u;
    float2 signs = float2(corner >= 2u ? 1 : -1, (corner & 1u) != 0 ? 1 : -1);
    float2 offset = float2(sliceOrigin((int)z, int2(grid.zw)));
    float2 pixel = offset + clamp(center + signs * footprint, 0.0, grid.zw);
    result.position = float4(pixel / frame.xy * float2(2, -2) + float2(-1, 1), 0.0, 1.0);
    // Keep the integrated contribution as a small footprint crosses cell
    // boundaries. A resolved footprint transitions to a smooth radial kernel.
    float2 coverage = projectedRadius / footprint;
    float path = min(radius, distance) + min(radius, range - distance);
    float overlap = result.tint.a * coverage.x * coverage.y;
    result.tint = float4(center + offset, 1.0 / footprint);
    result.normal.x = max(0.0, path);
    result.defocus = float3(overlap, frac(z), saturate(min(footprint.x, footprint.y) - 1.0));
}

float4 densityPixel(Raster input) {
    float2 p = abs(input.position.xy - input.tint.xy) * input.tint.zw;
    float2 tent = saturate(1.0 - p);
    float disc = saturate(1.0 - dot(p, p));
    float weight = input.defocus.x * lerp(tent.x * tent.y, disc * disc * (3.0 / SPHERE_PI), input.defocus.z);
    float2 overlap = weight * float2(1.0 - input.defocus.y, input.defocus.y);
    return float4(min(65504.0, overlap * input.normal.x), overlap);
}

float2 cloudSample(int layer, int2 cell, int2 size) {
    cell = clamp(cell, 0, size - 1);
    float2 density = opticalImage4.Load(int3(sliceOrigin(layer, size) + cell, 0)).rb;
    if (layer > 0) density += opticalImage4.Load(int3(sliceOrigin(layer - 1, size) + cell, 0)).ga;
    return min(density, 65504.0);
}

float cloudThickness(int layer, int2 cell, int2 size, int layers, bool wrap, float stepSize) {
    float2 density = cloudSample(layer, cell, size);
    float smoothing = 0.5 * smoothstep(2.0, 8.0, density.y);
    [branch] if (smoothing > 0.0) {
        int left = wrap && cell.x == 0 ? size.x - 1 : cell.x - 1;
        int right = wrap && cell.x == size.x - 1 ? 0 : cell.x + 1;
        float2 neighbors = cloudSample(layer, int2(left, cell.y), size)
            + cloudSample(layer, int2(right, cell.y), size)
            + cloudSample(layer, cell - int2(0, 1), size)
            + cloudSample(layer, cell + int2(0, 1), size)
            + cloudSample(max(0, layer - 1), cell, size)
            + cloudSample(min(layers - 1, layer + 1), cell, size);
        density = lerp(density, neighbors * (1.0 / 6.0), smoothing);
    }
    // In crowded cells, bound the density per world unit as well as the
    // overlap so finer depth slices do not make the cloud more opaque.
    float crowding = smoothstep(1.0, 4.0, density.y);
    float overlap = max(density.y, crowding * density.x / stepSize);
    return forceExtras[7].x * density.x / (1.0 + 0.25 * overlap);
}

float4 volumePixel(float2 pixelAt, int mode) {
    [branch] if (forceExtras[4].w == 2.0) {
        float4 color = applyVolume(pixelAt, mode, 0.0, forceExtras[5], true);
        addLensFlares(color, cameraLensFlares(pixelAt, mode, false));
        return color;
    }
    int2 size = int2(forceExtras[6].zw);
    int2 tile = int2(pixelAt) / size;
    int layer = tile.x + 8 * tile.y;
    int2 cell = int2(pixelAt) - tile * size;
    [branch] if (forceExtras[4].w > 0.0) {
        // Accumulate premultiplied scatter and coverage up to each boundary.
        float4 sum = 0.0;
        [loop] for (int z = 0; z <= layer; ++z) {
            float4 sample = opticalImage3.Load(int3(sliceOrigin(z, size) + cell, 0));
            sum += (1.0 - sum.a) * sample;
        }
        return min(sum, 65504.0);
    }
    float3 origin, ray;
    volumeRay((float2(cell) + 0.5) / size, mode, origin, ray);
    float4 medium = forceExtras[2];
    float invLayers = rcp(forceExtras[4].z);
    float logSpan = forceExtras[7].w;
    float start = volumeDepth(layer * invLayers, medium.w, logSpan);
    float end = volumeDepth((layer + 1) * invLayers, medium.w, logSpan);
    float stepSize = end - start;
    float3 world = origin + ray * (0.5 * (start + end));
    float height = max(0.0, world.y - forceExtras[4].x);
    float density = medium.x * exp2(-height * forceExtras[4].y);
    float thickness = stepSize * density;
    [branch] if (forceExtras[7].x > 0.0) {
        bool wrap = mode == 5 || (mode == 2 && cameraRight.w >= 3.1415925);
        thickness += cloudThickness(layer, cell, size, (int)forceExtras[4].z, wrap, stepSize);
    }
    float fade = forceExtras[7].z;
    if (fade > 0.0) {
        // Integrate the smooth distance mask across the entire slice.
        float removed = volumeFadeIntegral(end, medium.w, fade) - volumeFadeIntegral(start, medium.w, fade);
        thickness *= saturate(1.0 - removed / stepSize);
    }
    if (thickness <= 0.0) return 0.0;
    float opacity = 1.0 - exp(-min(80.0, thickness));
    float3 light = scatteredLight(world, ray, medium.z);
    return float4(min(light * forceExtras[3].rgb * (opacity * medium.y), 65504.0), opacity);
}

float4 volumeLayer(int layer, float2 uv, int2 size) {
    if (layer < 0) return 0.0;
    float2 xy = clamp(uv * size - 0.5, 0.0, float2(size - 1));
    int2 offset = sliceOrigin(layer, size);
    int2 lo = int2(xy) + offset;
    int2 hi = min(lo + 1, offset + size - 1);
    float2 f = frac(xy);
    float4 top = lerp(opticalImage3.Load(int3(lo, 0)), opticalImage3.Load(int3(hi.x, lo.y, 0)), f.x);
    float4 bottom = lerp(opticalImage3.Load(int3(lo.x, hi.y, 0)), opticalImage3.Load(int3(hi, 0)), f.x);
    return lerp(top, bottom, f.y);
}

float4 applyVolume(float2 pixelAt, int mode, float3 world, float4 behind, bool background) {
    float2 uv = pixelAt / frame.xy;
    float3 origin, ray;
    volumeRay(uv, mode, origin, ray);
    float distance = dot(world - origin, ray);
    float t = background ? 1.0 : saturate(volumeDepthFraction(distance, forceExtras[2].w, forceExtras[7].w));
    int layers = (int)forceExtras[4].z;
    int2 size = int2(forceExtras[6].zw);
    float z = t * layers;
    int index = min((int)z, layers - 1);
    float4 result = volumeLayer(index, uv, size);
    if (!background) {
        float4 prev = volumeLayer(index - 1, uv, size);
        result = lerp(prev, result, z - index);
    }
    return min(result + (1.0 - result.a) * behind, 65504.0);
}
