/*{
    "INPUTS": [
        {"NAME":"image","TYPE":"image"},
        {"NAME":"style","TYPE":"long","DEFAULT":0},
        {"NAME":"threshold","TYPE":"float","DEFAULT":0.72},
        {"NAME":"intensity","TYPE":"float","DEFAULT":0.8},
        {"NAME":"size","TYPE":"float","DEFAULT":1.0}
    ],
    "PASSES": [
        {"TARGET":"highlights","FLOAT":true,"WIDTH":"($WIDTH+3)/4","HEIGHT":"($HEIGHT+3)/4"},
        {"TARGET":"soft_highlights","FLOAT":true,"WIDTH":128,"HEIGHT":"($HEIGHT+3)/4"},
        {"TARGET":"flare","FLOAT":true,"WIDTH":128,"HEIGHT":"($HEIGHT+3)/4"},
        {}
    ]
}*/
float peak(vec3 color) {
    return max(color.r, max(color.g, color.b));
}

vec2 texel_position(vec2 uv, ivec2 extent) {
    // ISF coordinates start at the bottom, while texel loads start at the top.
    return vec2(uv.x, 1.0 - uv.y) * vec2(extent) - 0.5;
}

float tent(float offset, float radius) {
    return max(1.0 - abs(offset) / radius, 0.0);
}

vec3 extract_highlights(vec2 uv) {
    ivec2 extent = textureSize(image, 0);
    vec2 center = texel_position(uv, extent);
    vec2 radius = vec2(extent) / RENDERSIZE;
    ivec2 first = ivec2(floor(center - radius)) + 1;
    ivec2 last = ivec2(ceil(center + radius)) - 1;
    vec4 sum = vec4(0.0);
    float weights = 0.0;
    // Overlapping footprints conserve the light as it moves between downsampled pixels.
    for (int y = first.y; y <= last.y; ++y) {
        float wy = tent(float(y) - center.y, radius.y);
        for (int x = first.x; x <= last.x; ++x) {
            ivec2 pixel = ivec2(x, y);
            float w = tent(float(x) - center.x, radius.x) * wy;
            weights += w;
            if (any(lessThan(pixel, ivec2(0))) || any(greaterThanEqual(pixel, extent))) continue;
            vec4 source = texelFetch(image, pixel, 0);
            vec3 light = max(source.rgb, vec3(0.0));
            float brightness = peak(light) / max(source.a, 0.000001);
            light *= smoothstep(threshold, threshold + 0.18, brightness);
            sum.rgb += light * w;
            sum.a += min(peak(light), 1.0) * min(4.0 * w, 1.0);
        }
    }
    // Measure nearby support over the overlapping footprint so a hot pixel cannot seed a streak.
    // The wider support weighting also keeps small lights visible between downsampled pixels.
    return sum.rgb / weights * smoothstep(1.0, 2.5, sum.a);
}

vec3 filtered_highlights(vec2 uv, vec2 scale) {
    ivec2 extent = textureSize(highlights, 0);
    vec2 center = texel_position(uv, extent);
    vec2 radius = max(vec2(1.0), vec2(extent) / RENDERSIZE);
    if (style == 1) {
        float short_side = min(IMG_SIZE(image).x, IMG_SIZE(image).y);
        radius.y = clamp(0.0025 * short_side, 2.0, 7.0);
    } else {
        radius = max(radius, min(vec2(10.0), scale * 0.026 * vec2(extent)));
    }
    float narrow = max(1.0, radius.y * 0.34);
    ivec2 first = ivec2(floor(center - radius)) + 1;
    ivec2 last = ivec2(ceil(center + radius)) - 1;
    vec3 sum = vec3(0.0);
    vec2 weights = vec2(0.0);
    for (int y = first.y; y <= last.y; ++y) {
        vec3 row = vec3(0.0);
        float row_weights = 0.0;
        for (int x = first.x; x <= last.x; ++x) {
            ivec2 pixel = ivec2(x, y);
            float w = tent(float(x) - center.x, radius.x);
            row_weights += w;
            if (any(lessThan(pixel, ivec2(0))) || any(greaterThanEqual(pixel, extent))) continue;
            row += texelFetch(highlights, pixel, 0).rgb * w;
        }
        row /= row_weights;
        vec2 wy = vec2(tent(float(y) - center.y, narrow), tent(float(y) - center.y, radius.y));
        if (style == 1) {
            sum.xy += peak(row) * wy;
        } else {
            sum += row * wy.y;
        }
        weights += wy;
    }
    return style == 1 ? vec3(sum.xy / weights, 0.0) : sum / weights.y;
}

vec3 anamorphic_streak(vec2 uv) {
    ivec2 extent = textureSize(soft_highlights, 0);
    ivec2 pixel = ivec2(texel_position(uv, extent) + 0.5);
    float inverse_length = 1.0 / (float(extent.x) * size);
    int reach = int(ceil(0.72 / inverse_length));
    int first = max(0, pixel.x - reach);
    int last = min(extent.x - 1, pixel.x + reach);
    vec3 energy = vec3(0.0);
    // Integrate every texel inside the streak. A wider streak never places its taps farther apart.
    for (int x = first; x <= last; ++x) {
        float distance = float(abs(pixel.x - x)) * inverse_length;
        vec2 light = texelFetch(soft_highlights, ivec2(x, pixel.y), 0).rg;
        float tail = exp2(-3.25 * distance) * (1.0 - smoothstep(0.30, 0.72, distance));
        float core = 1.0 - smoothstep(0.0, 0.19, distance);
        energy += vec3(light.x * tail, light.y * tail, light.x * core);
    }
    // A bright core and a softer blue spread, with smooth compression when several lights overlap.
    energy = vec3(1.0) - exp(-energy * vec3(0.52, 0.32, 0.24));
    return energy.x * vec3(0.075, 0.27, 0.83)
         + energy.y * vec3(0.028, 0.11, 0.34)
         + energy.z * vec3(0.45, 0.62, 0.83);
}

vec3 light_at(vec2 uv) {
    // Fade outside the image so reflected or streaked highlights never smear along the edges.
    vec2 edge = min(uv, 1.0 - uv) * IMG_SIZE(soft_highlights);
    return IMG_NORM_PIXEL(soft_highlights, uv).rgb * smoothstep(-0.5, 0.5, min(edge.x, edge.y));
}

vec3 ghost(vec2 uv, float magnification, vec3 tint) {
    vec2 axis = (uv - 0.5) / magnification;
    return vec3(light_at(0.5 + axis * 0.98).r,
                light_at(0.5 + axis).g,
                light_at(0.5 + axis * 1.02).b) * tint;
}

vec3 streak(vec2 uv, vec2 axis) {
    vec3 sum = vec3(0.0);
    int taps = int(clamp(ceil(length(axis * IMG_SIZE(soft_highlights))), 8.0, 48.0));
    for (int i = 1; i <= taps; ++i) {
        float tap = float(i) / float(taps + 1);
        vec2 shift = axis * tap;
        sum += (light_at(uv + shift) + light_at(uv - shift)) * (1.0 - tap);
    }
    return sum * (1.76 / float(taps));
}

vec3 flare_light(vec2 uv, vec2 scale) {
    if (style == 1) {
        return anamorphic_streak(uv);
    }
    vec3 light = light_at(uv);
    if (style == 2) {
        vec3 rays = streak(uv, scale * vec2(0.16, 0.0))
                  + streak(uv, scale * vec2(0.08, 0.13856))
                  + streak(uv, scale * vec2(0.08, -0.13856));
        return light * 0.32 + rays * vec3(1.0, 0.87, 0.68);
    }
    return light * vec3(0.65, 0.48, 0.30)
         + ghost(uv, -0.45, vec3(0.32, 0.15, 0.09))
         + ghost(uv, -1.0, vec3(0.19, 0.40, 0.55))
         + ghost(uv, -1.45, vec3(0.36, 0.17, 0.29));
}

vec4 composite(vec2 uv) {
    vec4 source = IMG_NORM_PIXEL(image, uv);
    if (intensity <= 0.0) return source;
    vec3 added = IMG_NORM_PIXEL(flare, uv).rgb * intensity;
    float flare_coverage = clamp(peak(added), 0.0, 1.0);
    if (flare_coverage <= 0.0) return source;
    float coverage = source.a + (1.0 - source.a) * flare_coverage;
    return vec4((source.rgb * source.a + added) / coverage, coverage);
}

void main() {
    vec2 uv = isf_FragNormCoord;
    if (PASSINDEX == 3) {
        gl_FragColor = composite(uv);
        return;
    }
    if (intensity <= 0.0) {
        gl_FragColor = vec4(0.0);
        return;
    }
    vec2 extent = IMG_SIZE(image);
    vec2 scale = size * min(extent.x, extent.y) / extent;
    if (PASSINDEX == 0) {
        gl_FragColor = vec4(extract_highlights(uv), 1.0);
    } else if (PASSINDEX == 1) {
        gl_FragColor = vec4(filtered_highlights(uv, scale), 1.0);
    } else {
        gl_FragColor = vec4(flare_light(uv, scale), 1.0);
    }
}
