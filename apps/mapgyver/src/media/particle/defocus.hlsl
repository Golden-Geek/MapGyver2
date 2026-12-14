// Integrate the visible mesh color over the aperture. Rings get farther apart
// with distance so small radii still sample the pixels beside the silhouette.
static const float DEFOCUS_RING_EDGES[9] = {0.5, 1.7, 3.6, 6.8, 12.0, 20.0, 32.0, 47.0, 64.0};
static const float2 DEFOCUS_DIRECTIONS[8] = {
    float2(1, 0), float2(0.707107, 0.707107), float2(0, 1), float2(-0.707107, 0.707107),
    float2(-1, 0), float2(-0.707107, -0.707107), float2(0, -1), float2(0.707107, -0.707107)
};

float apertureWeight(float2 offset, float radius, uint style) {
    if (radius <= 0.5) return all(offset == 0.0) ? 1.0 : 0.0;
    float2 uv = abs(offset) / radius;
    float r2 = dot(uv, uv);
    float weight;
    if (style == 1) {
        weight = 0.63662 * saturate(1.0 - r2);
    } else if (style == 2) {
        weight = 1.15635 * max(0.0, exp2(-4.0 * r2) - 0.0625);
    } else if (style == 3) {
        float hex = max(uv.y * 1.15470054, uv.x + uv.y * 0.57735027);
        weight = 0.46430 * (1.0 - smoothstep(0.82, 1.0, hex));
    } else {
        weight = 1.06103 * (1.0 - smoothstep(0.0, 1.0, sqrt(r2)));
    }
    return min(weight / (radius * radius), 1.0);
}

float4 blurLight(float4 color, float radius) {
    color.rgb = min(color.rgb * lerp(1.0, appearance.z, smoothstep(0.5, 4.0, radius)), 65504.0);
    return color;
}

float4 resolveDefocus(float2 pixelAt, int mode) {
    int2 size = int2(frame.xy);
    int2 at = int2(pixelAt);
    float4 sharp = opticalImage1.Load(int3(at, 0));
    float4 center = opticalImage2.Load(int3(at, 0));
    float4 background = forceExtras[5];
    if (mode == 3 || mode == 4) {
        float2 circle = pixelAt * 2.0 / frame.xy - 1.0;
        if (dot(circle, circle) > 1.0) return sharp + (1.0 - sharp.a) * background;
    }
    bool wrapping = mode == 5 || (mode == 2 && cameraRight.w >= 3.1415925);
    uint style = ((uint)look.w >> 13) & 3u;
    float maxBlur = hooks[3].configuration.w;
    float mass = apertureWeight(0.0, center.g, style);
    float4 base = 0.0, foreground = 0.0;
    if (center.a > 0.0) base = blurLight(sharp, center.g) * mass;
    else background = sharp + (1.0 - sharp.a) * background;

    [loop] for (uint ring = 0; ring < 8; ++ring) {
        float inner = DEFOCUS_RING_EDGES[ring];
        if (inner >= maxBlur) break;
        float outer = min(DEFOCUS_RING_EDGES[ring + 1], maxBlur);
        float inner2 = inner * inner, outer2 = outer * outer;
        float distance = sqrt(0.5 * (inner2 + outer2));
        float area = (3.14159265 / 8.0) * (outer2 - inner2);
        [unroll] for (uint tap = 0; tap < 8; ++tap) {
            float2 dir = DEFOCUS_DIRECTIONS[tap];
            if ((ring & 1u) != 0u) dir = float2(0.923880 * dir.x - 0.382683 * dir.y,
                                               0.382683 * dir.x + 0.923880 * dir.y);
            int2 offset = int2(round(distance * dir));
            if (all(offset == 0)) continue;
            mass += area * apertureWeight(float2(offset), center.g, style);
            int2 sampleAt = at + offset;
            if (wrapping) sampleAt.x = ((sampleAt.x % size.x) + size.x) % size.x;
            if (any(sampleAt < 0) || any(sampleAt >= size)) continue;
            float4 sampleDepth = opticalImage2.Load(int3(sampleAt, 0));
            if (sampleDepth.a == 0.0 || sampleDepth.g <= 0.5) continue;
            float weight = area * apertureWeight(float2(offset), sampleDepth.g, style);
            if (weight <= 0.0) continue;
            float4 sampleColor = blurLight(opticalImage1.Load(int3(sampleAt, 0)), sampleDepth.g) * weight;
            // A sharp covered pixel occludes farther blur. Nearer particles
            // can still spread over it, in front of the base layer.
            float separation = sampleDepth.r - center.r;
            if (center.a > 0.0 && separation < -0.03) foreground += sampleColor;
            else {
                if (center.a > 0.0 && separation > 0.03)
                    sampleColor *= 1.0 - sharp.a * (1.0 - smoothstep(0.5, 2.0, center.g));
                base += sampleColor;
            }
        }
    }
    base /= max(base.a, max(0.75, mass));
    foreground /= max(1.0, foreground.a);
    base += (1.0 - base.a) * background;
    return min(foreground + (1.0 - foreground.a) * base, 65504.0);
}
