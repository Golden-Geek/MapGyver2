// Wider rings keep the aperture gather bounded while sampling adjacent
// pixels for small radii.
const DEFOCUS_RING_EDGES = array<f32, 9>(0.5, 1.7, 3.6, 6.8, 12.0, 20.0, 32.0, 47.0, 64.0);
const DEFOCUS_DIRECTIONS = array<vec2f, 8>(
    vec2f(1, 0), vec2f(0.707107, 0.707107), vec2f(0, 1), vec2f(-0.707107, 0.707107),
    vec2f(-1, 0), vec2f(-0.707107, -0.707107), vec2f(0, -1), vec2f(0.707107, -0.707107)
);

fn aperture_weight(offset: vec2f, radius: f32, style: u32) -> f32 {
    if radius <= 0.5 { return f32(all(offset == vec2f(0.0))); }
    let uv = abs(offset) / radius;
    let r2 = dot(uv, uv);
    var weight: f32;
    if style == 1u {
        weight = 0.63662 * clamp(1.0 - r2, 0.0, 1.0);
    } else if style == 2u {
        weight = 1.15635 * max(0.0, exp2(-4.0 * r2) - 0.0625);
    } else if style == 3u {
        let hex = max(uv.y * 1.15470054, uv.x + uv.y * 0.57735027);
        weight = 0.46430 * (1.0 - smoothstep(0.82, 1.0, hex));
    } else {
        weight = 1.06103 * (1.0 - smoothstep(0.0, 1.0, sqrt(r2)));
    }
    return min(weight / (radius * radius), 1.0);
}

fn blur_light(color: vec4f, radius: f32) -> vec4f {
    let gain = mix(1.0, registers[7].z, smoothstep(0.5, 4.0, radius));
    return vec4f(min(color.rgb * gain, vec3f(65504.0)), color.a);
}

fn resolve_defocus(pixel_at: vec2f, mode: i32) -> vec4f {
    let frame_size = registers[0].xy;
    let size = vec2i(frame_size);
    let at = vec2i(pixel_at);
    let sharp = textureLoad(surface_position, at, 0);
    let center = textureLoad(surface_color, at, 0);
    var background = registers[FORCE_EXTRAS + 5u];
    if mode == 3 || mode == 4 {
        let circle = pixel_at * 2.0 / frame_size - vec2f(1.0);
        if dot(circle, circle) > 1.0 { return sharp + (1.0 - sharp.a) * background; }
    }
    let wrapping = mode == 5 || (mode == 2 && registers[3].w >= 3.1415925);
    let style = (u32(registers[LOOK].w) >> 13u) & 3u;
    let max_blur = registers[HOOKS + 15u].w;
    var mass = aperture_weight(vec2f(0.0), center.g, style);
    var base = vec4f(0.0);
    var foreground = vec4f(0.0);
    if center.a > 0.0 { base = blur_light(sharp, center.g) * mass; }
    else { background = sharp + (1.0 - sharp.a) * background; }

    for (var ring = 0u; ring < 8u; ring++) {
        let inner = DEFOCUS_RING_EDGES[ring];
        if inner >= max_blur { break; }
        let outer = min(DEFOCUS_RING_EDGES[ring + 1u], max_blur);
        let distance = sqrt(0.5 * (inner * inner + outer * outer));
        let area = (3.14159265 / 8.0) * (outer * outer - inner * inner);
        for (var tap = 0u; tap < 8u; tap++) {
            var dir = DEFOCUS_DIRECTIONS[tap];
            if (ring & 1u) != 0u {
                dir = vec2f(0.923880 * dir.x - 0.382683 * dir.y, 0.382683 * dir.x + 0.923880 * dir.y);
            }
            let offset = vec2i(round(distance * dir));
            if all(offset == vec2i(0)) { continue; }
            mass += area * aperture_weight(vec2f(offset), center.g, style);
            var sample_at = at + offset;
            if wrapping { sample_at.x = ((sample_at.x % size.x) + size.x) % size.x; }
            if any(sample_at < vec2i(0)) || any(sample_at >= size) { continue; }
            let sample_depth = textureLoad(surface_color, sample_at, 0);
            if sample_depth.a == 0.0 || sample_depth.g <= 0.5 { continue; }
            let weight = area * aperture_weight(vec2f(offset), sample_depth.g, style);
            if weight <= 0.0 { continue; }
            var sample_color = blur_light(textureLoad(surface_position, sample_at, 0), sample_depth.g) * weight;
            let separation = sample_depth.r - center.r;
            if center.a > 0.0 && separation < -0.03 {
                foreground += sample_color;
            } else {
                if center.a > 0.0 && separation > 0.03 {
                    sample_color *= 1.0 - sharp.a * (1.0 - smoothstep(0.5, 2.0, center.g));
                }
                base += sample_color;
            }
        }
    }
    base /= max(base.a, max(0.75, mass));
    foreground /= max(1.0, foreground.a);
    base += (1.0 - base.a) * background;
    return min(foreground + (1.0 - foreground.a) * base, vec4f(65504.0));
}
