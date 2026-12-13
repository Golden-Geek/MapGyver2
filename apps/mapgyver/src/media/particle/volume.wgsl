// Match volume.hlsl. Each tile in this texture holds one camera-aligned depth slice.
@group(0) @binding(22) var volume_atlas: texture_2d<f32>;
@group(0) @binding(23) var density_atlas: texture_2d<f32>;

struct VolumeRay { origin: vec3f, direction: vec3f }

fn volume_ray(uv: vec2f, mode: i32) -> VolumeRay {
    let clip = uv * vec2f(2, -2) + vec2f(-1, 1);
    let geometry = registers[3];
    let up = registers[4];
    if mode == 0 {
        let basis = camera_basis(mode);
        let viewport = select(registers[FORCE_EXTRAS + 6u].xy, vec2f(-up.w, registers[5].w), up.w < 0.0);
        let plane = basis.right * (clip.x * viewport.x / viewport.y) + basis.up * clip.y;
        let origin = basis.eye + abs(geometry.w) * plane;
        let ray = normalize(basis.forward + select(registers[2].w, 0.0, geometry.w > 0.0) * plane);
        return VolumeRay(origin, ray);
    }
    if mode == 1 {
        if up.w <= 0.0001 { discard; }
        let ray = normalize(projection_world(vec3f((clip - geometry.zw) / (geometry.xy * up.w), 1.0)));
        return VolumeRay(registers[2].xyz, ray);
    }
    if mode > 5 { discard; }
    return VolumeRay(registers[2].xyz, angular_ray(mode, clip));
}

fn scattered_light(world: vec3f, view_ray: vec3f, g: f32) -> vec3f {
    var light = vec3f(0.0);
    for (var mask = light_candidates(world); mask != 0u; mask &= mask - 1u) {
        let i = firstTrailingBit(mask);
        let settings = u32(registers[FORCE_EXTRAS + 8u + (i >> 2u)][i & 3u]);
        let intensity = f32(settings & 8191u) / 256.0;
        if intensity == 0.0 { continue; }
        let offset = SOLID + 6u + i * 3u;
        let origin = registers[offset];
        let direction = registers[offset + 1u];
        let radiance = registers[offset + 2u];
        var incident = incident_light(world, origin, direction, radiance);
        if incident.w <= 0.0 { continue; }
        if u32(direction.w) >= 4u {
            incident.w *= solid_shadow(world, vec3f(0.0), 1.0, origin, direction, radiance.w, f32(settings >> 13u) / 256.0);
        }
        let d = max(0.01, 1.0 + g*g - 2.0*g*dot(incident.xyz, view_ray));
        let phase = (1.0 - g*g) * 0.07957747155 * inverseSqrt(d) / d;
        light += radiance.rgb * (phase * intensity * incident.w);
    }
    return light;
}

fn slice_origin(layer: i32, size: vec2i) -> vec2i {
    return vec2i(layer & 7, layer >> 3u) * size;
}

fn volume_depth_fraction(distance: f32, range: f32, log_span: f32) -> f32 {
    if log_span > 0.0 { return log2(1.0 + max(0.0, distance) * 0.25) / log_span; }
    return distance / range;
}

fn volume_depth(fraction: f32, range: f32, log_span: f32) -> f32 {
    if log_span > 0.0 { return 4.0 * (exp2(fraction * log_span) - 1.0); }
    return fraction * range;
}

fn volume_fade_integral(distance: f32, range: f32, fade: f32) -> f32 {
    let x = saturate(1.0 - (range - distance) / fade);
    return fade * x * x * x * (1.0 - 0.5 * x);
}

// Match densityQuad. RG carry optical thickness and BA carry overlap
// weights for this slice and the next.
fn density_quad(hidden: Raster, id: u32, mode: i32, editor: bool, view: vec3f,
                right: vec3f, up: vec3f, depth: f32, size: f32, alpha: f32) -> Raster {
    let cloud = registers[FORCE_EXTRAS + 7u].xy;
    let radius = registers[7].x * size * (2.67 / 450.0) * cloud.y;
    if radius <= 0.0 || alpha <= 0.0 || depth <= select(0.0001, 0.05, mode == 0) { return hidden; }
    let grid = registers[FORCE_EXTRAS + 6u];
    let geometry = registers[3];
    var clip: vec2f;
    var extent: vec2f;
    var distance = depth;
    if mode == 0 {
        let viewport = select(grid.xy, vec2f(-registers[4].w, registers[5].w), editor);
        let slope = select(registers[2].w, 0.0, geometry.w > 0.0);
        let width = slope * depth + abs(geometry.w);
        let plane = vec2f(dot(view, right), dot(view, up)) / width;
        let aspect = vec2f(viewport.y / viewport.x, 1.0);
        clip = plane * aspect;
        extent = radius * aspect / width;
        distance *= sqrt(1.0 + slope * slope * dot(plane, plane));
    } else {
        let projected = immersive_clip(mode, view);
        if projected.z <= 0.0 { return hidden; }
        clip = projected.xy;
        extent = vec2f(radius / projected.z);
        if mode == 1 { extent.x *= geometry.x / geometry.y; }
        if mode == 2 { extent.x *= geometry.y / (2.0 * geometry.x * geometry.w); }
        if mode == 5 { extent.x = radius / max(0.0001, SPHERE_PI * length(projection_view(view).xz)); }
    }
    let range = registers[FORCE_EXTRAS + 2u].w;
    if distance >= range + radius { return hidden; }
    let layers = registers[FORCE_EXTRAS + 4u].z;
    let log_span = registers[FORCE_EXTRAS + 7u].w;
    let z = clamp(volume_depth_fraction(distance, range, log_span) * layers - 0.5, 0.0, layers - 1.0);
    let projected_radius = min(extent * 0.5, vec2f(0.5)) * grid.zw;
    let footprint = max(vec2f(1.0), projected_radius);
    var center = (clip * vec2f(0.5, -0.5) + 0.5) * grid.zw;
    if id >= 5u { center.x += select(-grid.z, grid.z, clip.x < 0.0); }
    let corner = select(max(id, 6u) - 6u, min(id, 3u), id < 5u);
    let signs = vec2f(select(-1.0, 1.0, corner >= 2u), select(-1.0, 1.0, (corner & 1u) != 0u));
    let offset = vec2f(slice_origin(i32(z), vec2i(grid.zw)));
    let pixel_at = offset + clamp(center + signs * footprint, vec2f(0.0), grid.zw);
    var result = hidden;
    result.position = vec4f(pixel_at / registers[0].xy * vec2f(2, -2) + vec2f(-1, 1), 0.0, 1.0);
    let coverage = projected_radius / footprint;
    let path = min(radius, distance) + min(radius, range - distance);
    let overlap = alpha * coverage.x * coverage.y;
    result.tint = vec4f(center + offset, 1.0 / footprint);
    result.normal.x = max(0.0, path);
    result.defocus = vec3f(overlap, fract(z), saturate(min(footprint.x, footprint.y) - 1.0));
    return result;
}

fn density_pixel(input: Raster) -> vec4f {
    let p = abs(input.position.xy - input.tint.xy) * input.tint.zw;
    let tent = saturate(1.0 - p);
    let disc = saturate(1.0 - dot(p, p));
    let weight = input.defocus.x * mix(tent.x * tent.y, disc * disc * (3.0 / SPHERE_PI), input.defocus.z);
    let overlap = weight * vec2f(1.0 - input.defocus.y, input.defocus.y);
    return vec4f(min(vec2f(65504.0), overlap * input.normal.x), overlap);
}

fn cloud_sample(layer: i32, cell: vec2i, size: vec2i) -> vec2f {
    let at = clamp(cell, vec2i(0), size - 1);
    var density = textureLoad(density_atlas, slice_origin(layer, size) + at, 0).rb;
    if layer > 0 { density += textureLoad(density_atlas, slice_origin(layer - 1, size) + at, 0).ga; }
    return min(density, vec2f(65504.0));
}

fn cloud_thickness(layer: i32, cell: vec2i, size: vec2i, layers: i32, wrap: bool, step_size: f32) -> f32 {
    var density = cloud_sample(layer, cell, size);
    let smoothing = 0.5 * smoothstep(2.0, 8.0, density.y);
    if smoothing > 0.0 {
        let left = select(cell.x - 1, size.x - 1, wrap && cell.x == 0);
        let right = select(cell.x + 1, 0, wrap && cell.x == size.x - 1);
        let neighbors = cloud_sample(layer, vec2i(left, cell.y), size)
            + cloud_sample(layer, vec2i(right, cell.y), size)
            + cloud_sample(layer, cell - vec2i(0, 1), size)
            + cloud_sample(layer, cell + vec2i(0, 1), size)
            + cloud_sample(max(0, layer - 1), cell, size)
            + cloud_sample(min(layers - 1, layer + 1), cell, size);
        density = mix(density, neighbors * (1.0 / 6.0), smoothing);
    }
    let crowding = smoothstep(1.0, 4.0, density.y);
    let overlap = max(density.y, crowding * density.x / step_size);
    return registers[FORCE_EXTRAS + 7u].x * density.x / (1.0 + 0.25 * overlap);
}

fn volume_pixel(pixel_at: vec2f, mode: i32) -> vec4f {
    if registers[FORCE_EXTRAS + 4u].w == 2.0 {
        return with_lens_flares(apply_volume(pixel_at, mode, vec3f(0.0), registers[FORCE_EXTRAS + 5u], true),
            camera_lens_flares(pixel_at, mode, false));
    }
    let size = vec2i(registers[FORCE_EXTRAS + 6u].zw);
    let tile = vec2i(pixel_at) / size;
    let layer = tile.x + 8 * tile.y;
    let cell = vec2i(pixel_at) - tile * size;
    let settings = registers[FORCE_EXTRAS + 4u];
    if settings.w > 0.0 {
        var sum = vec4f(0.0);
        for (var z = 0; z <= layer; z++) {
            let value = textureLoad(volume_atlas, slice_origin(z, size) + cell, 0);
            sum += (1.0 - sum.a) * value;
        }
        return min(sum, vec4f(65504.0));
    }
    let ray = volume_ray((vec2f(cell) + 0.5) / vec2f(size), mode);
    let medium = registers[FORCE_EXTRAS + 2u];
    let cloud = registers[FORCE_EXTRAS + 7u];
    let inv_layers = 1.0 / settings.z;
    let start = volume_depth(f32(layer) * inv_layers, medium.w, cloud.w);
    let end = volume_depth(f32(layer + 1) * inv_layers, medium.w, cloud.w);
    let step_size = end - start;
    let world = ray.origin + ray.direction * (0.5 * (start + end));
    let height = max(0.0, world.y - settings.x);
    let density = medium.x * exp2(-height * settings.y);
    var thickness = step_size * density;
    if cloud.x > 0.0 {
        let wrap = mode == 5 || (mode == 2 && registers[3].w >= 3.1415925);
        thickness += cloud_thickness(layer, cell, size, i32(settings.z), wrap, step_size);
    }
    if cloud.z > 0.0 {
        let removed = volume_fade_integral(end, medium.w, cloud.z) - volume_fade_integral(start, medium.w, cloud.z);
        thickness *= saturate(1.0 - removed / step_size);
    }
    if thickness <= 0.0 { return vec4f(0.0); }
    let opacity = 1.0 - exp(-min(80.0, thickness));
    let light = scattered_light(world, ray.direction, medium.z);
    return vec4f(min(light * registers[FORCE_EXTRAS + 3u].rgb * (opacity * medium.y), vec3f(65504.0)), opacity);
}

fn volume_layer(layer: i32, uv: vec2f, size: vec2i) -> vec4f {
    if layer < 0 { return vec4f(0.0); }
    let xy = clamp(uv * vec2f(size) - 0.5, vec2f(0.0), vec2f(size - 1));
    let offset = slice_origin(layer, size);
    let lo = vec2i(xy) + offset;
    let hi = min(lo + 1, offset + size - 1);
    let f = fract(xy);
    let top = mix(textureLoad(volume_atlas, lo, 0), textureLoad(volume_atlas, vec2i(hi.x, lo.y), 0), f.x);
    let bottom = mix(textureLoad(volume_atlas, vec2i(lo.x, hi.y), 0), textureLoad(volume_atlas, hi, 0), f.x);
    return mix(top, bottom, f.y);
}

fn apply_volume(pixel_at: vec2f, mode: i32, world: vec3f, behind: vec4f, background: bool) -> vec4f {
    let uv = pixel_at / registers[0].xy;
    let ray = volume_ray(uv, mode);
    let range = registers[FORCE_EXTRAS + 2u].w;
    let distance = dot(world - ray.origin, ray.direction);
    let log_span = registers[FORCE_EXTRAS + 7u].w;
    let t = select(saturate(volume_depth_fraction(distance, range, log_span)), 1.0, background);
    let layers = i32(registers[FORCE_EXTRAS + 4u].z);
    let size = vec2i(registers[FORCE_EXTRAS + 6u].zw);
    let z = t * f32(layers);
    let index = min(i32(z), layers - 1);
    var result = volume_layer(index, uv, size);
    if !background {
        let prev = volume_layer(index - 1, uv, size);
        result = mix(prev, result, z - f32(index));
    }
    return min(result + (1.0 - result.a) * behind, vec4f(65504.0));
}
