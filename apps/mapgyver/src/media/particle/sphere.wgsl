// Match sphere.hlsl. The center-plane offset and ray vary linearly across a
// flat quad. Subtract the closest point before squaring to retain tiny spheres.
const SPHERE_PI = 3.14159265359;

fn projection_world(v: vec3f) -> vec3f {
    let q = registers[4].xyz;
    let t = 2.0 * cross(q, v);
    return v + sqrt(clamp(1.0 - dot(q, q), 0.0, 1.0)) * t + cross(q, t);
}

fn sphere_near(mode: i32) -> f32 {
    if mode == 0 { return 0.05; }
    if mode == 7 { return 0.0; }
    if mode == 8 { return 0.005; }
    return 0.0001;
}

fn sphere_depth(mode: i32, z: f32) -> f32 {
    if mode == 0 {
        let ortho = registers[3].w;
        let lens = registers[2].w;
        if ortho > 0.0 || lens == 0.0 { return 1.0 - 1.0 / (z + 0.95); }
        return 1.0 - (0.05 * lens - ortho) / (z * lens - ortho);
    }
    if mode == 1 { return 1.0 - 0.0001 / z; }
    // Keep the full linear light range for nearest-caster selection.
    if mode >= 7 { return z / registers[4].w; }
    return 1.0 - 1.0 / (1.0 + z);
}

fn cylinder_eye() -> vec3f {
    return vec3f(registers[HOOKS + 25u].w, registers[HOOKS + 30u].w, registers[HOOKS + 35u].w);
}

struct SphereBounds { anchor: vec2f, extent: vec2f }

fn angular_bounds(mode: i32, view: vec3f, r: f32) -> SphereBounds {
    let g = registers[3];
    var v = projection_view(view);
    let h = length(v.xz);
    var bounds = SphereBounds(vec2f(0.0), vec2f(1.0));
    if mode == 2 {
        let e = length(cylinder_eye().xz);
        if h <= r || e >= g.x { return bounds; }
        let projected = immersive_clip(mode, view);
        if projected.z <= 0.0 { return bounds; }
        let angle = asin(clamp(r / h, 0.0, 1.0)) * (1.0 + e / g.x);
        let slope = abs(v.y) / h;
        let height = (g.x + e) * r * (1.0 + slope) / (h - r) + slope * g.x * angle;
        bounds.anchor = projected.xy;
        bounds.extent = vec2f(angle / g.w, 2.0 * height / g.y);
        if g.w < 3.1415925 && abs(bounds.anchor.x) + bounds.extent.x >= SPHERE_PI / g.w {
            bounds.anchor.x = 0.0;
            bounds.extent.x = 1.0;
        }
        return bounds;
    }
    v.y *= g.x;
    let radius = r * max(1.0, g.x);
    let distance = length(v);
    if distance <= radius { return bounds; }
    let cap = asin(clamp(radius / distance, 0.0, 1.0));
    let theta = atan2(h, v.y);
    if mode == 5 {
        bounds.anchor.y = 1.0 - 2.0 * theta / SPHERE_PI;
        bounds.extent.y = 2.0 * cap / SPHERE_PI;
        if h > radius {
            bounds.anchor.x = atan2(v.x, v.z) / SPHERE_PI;
            bounds.extent.x = asin(clamp(radius / h, 0.0, 1.0)) / SPHERE_PI;
        }
        return bounds;
    }
    let fov = select(SPHERE_PI * 0.5, 7.0 * SPHERE_PI / 12.0, mode == 4);
    if theta - cap > fov { return SphereBounds(vec2f(3.0), vec2f(1.0)); }
    let end = theta + cap;
    if end > 2.9 { return bounds; }
    bounds.anchor = vec2f(v.x, -v.z) * (theta / (fov * max(h, 0.000001)));
    bounds.extent = vec2f(cap * max(1.0, end / max(sin(end), 0.000001)) / fov);
    return bounds;
}

fn angular_ray(mode: i32, clip: vec2f) -> vec3f {
    let g = registers[3];
    if mode == 2 {
        let a = g.z + clip.x * g.w;
        let eye = cylinder_eye();
        let wall = vec3f(g.x * sin(a), 0.5 * (1.0 + clip.y) * g.y, g.x * cos(a));
        if dot(wall.xz, eye.xz - wall.xz) < 0.0 && length(eye.xz) > g.x { discard; }
        return normalize(projection_world(wall - eye));
    }
    var theta: f32;
    var radial: vec2f;
    if mode == 5 {
        theta = (1.0 - clip.y) * (0.5 * SPHERE_PI);
        radial = vec2f(sin(clip.x * SPHERE_PI), cos(clip.x * SPHERE_PI));
    } else {
        let d = length(clip);
        if d > 1.0 { discard; }
        theta = d * select(SPHERE_PI * 0.5, 7.0 * SPHERE_PI / 12.0, mode == 4);
        radial = vec2f(clip.x, -clip.y) / max(d, 0.000001);
    }
    let xz = sin(theta) * radial;
    return normalize(projection_world(vec3f(xz.x, cos(theta) / g.x, xz.y)));
}

fn sphere_quad(hidden: Raster, id: u32, mode: i32, wrapping: bool, editor_view: bool,
               center: vec3f, tint: vec4f, eye: vec3f, axis_x: vec3f, axis_y: vec3f, axis_z: vec3f, size: f32) -> Raster {
    let r = registers[7].x * size * (2.67 / 450.0);
    if r <= 0.0 || tint.a <= 0.0 { return hidden; }
    let bevel = registers[SOLID].z;
    let cube = (u32(registers[SOLID].x) & 3u) == 2u && bevel < 1.0;
    let enclosing_radius = select(r, r * mix(1.732051, 1.0, bevel), cube);
    var bound = enclosing_radius;
    let view = center - eye;
    let signs = hidden.local;
    var clip: vec2f;
    var z: f32;
    var offset: vec3f;
    var ray: vec3f;
    var center_plane: vec2f;
    if mode >= 2 && mode <= 5 {
        z = length(view);
        var bounds = angular_bounds(mode, view, bound);
        if bounds.extent.x >= 1.0 && wrapping {
            bounds.anchor.x = 0.0;
            bounds.extent.x = 1.0;
        }
        if id >= 5u {
            if abs(bounds.anchor.x) + bounds.extent.x <= 1.0 { return hidden; }
            bounds.anchor.x += select(2.0, -2.0, bounds.anchor.x >= 0.0);
        }
        clip = clamp(bounds.anchor + signs * (bounds.extent + 0.02 / registers[0].xy), vec2f(-1.0), vec2f(1.0));
        offset = -view;
    } else {
        var right = axis_x;
        var up = axis_y;
        var forward = axis_z;
        var scale = vec2f(1.0);
        var shift = vec2f(0.0);
        var slope = 1.0;
        var bias = 0.0;
        if mode == 1 {
            if registers[4].w <= 0.0001 { return hidden; }
            scale = registers[3].xy * registers[4].w;
            shift = registers[3].zw;
            right = projection_world(vec3f(1,0,0));
            up = projection_world(vec3f(0,1,0));
            forward = projection_world(vec3f(0,0,1));
        } else if mode == 0 {
            let viewport = select(registers[0].xy, vec2f(-registers[4].w, registers[5].w), editor_view);
            scale.x = viewport.y / viewport.x;
            slope = select(registers[2].w, 0.0, registers[3].w > 0.0);
            bias = abs(registers[3].w);
        } else {
            slope = select(registers[3].w, 0.0, mode == 7);
            bias = select(0.0, registers[3].w, mode == 7);
        }
        z = dot(view, forward);
        if cube { bound = r * box_support(forward, bevel); }
        if z + bound <= sphere_near(mode) || (mode >= 7 && z - bound >= registers[4].w) { return hidden; }
        let xy = vec2f(dot(view, right), dot(view, up));
        if mode == 8 {
            // Reject casters beyond the light range or outside this face before
            // a near-plane crossing can expand their draw to the whole face.
            let range = registers[4].w + enclosing_radius;
            let side = slope * z + enclosing_radius * sqrt(1.0 + slope * slope);
            if dot(view, view) > range * range || any(abs(xy) > vec2f(side)) { return hidden; }
        }
        let w = slope * z + bias;
        clip = signs;
        if w > bound * slope {
            let projected = xy / w;
            let tilt = slope * projected;
            var support = sqrt(vec2f(1.0) + tilt * tilt);
            if cube {
                support = vec2f(box_support(right - tilt.x * forward, bevel), box_support(up - tilt.y * forward, bevel));
            }
            let extent = scale * r * support / (w - slope * bound);
            clip = clamp(shift + scale * projected + signs * (extent + 0.02 / registers[0].xy), vec2f(-1.0), vec2f(1.0));
        }
        clip = round(clip * (registers[0].xy * 128.0)) / (registers[0].xy * 128.0);
        let plane = (clip - shift) / scale;
        let delta = plane * w - xy;
        offset = right * delta.x + up * delta.y;
        ray = forward + slope * (right * plane.x + up * plane.y);
        if cube && mode == 0 && !editor_view {
            center_plane = xy;
            offset = right;
            ray = up;
        }
    }
    let front = clamp(sphere_depth(mode, max(sphere_near(mode), z - bound)), 0.0, 1.0);
    return Raster(vec4f(clip, front, 1.0), center_plane, tint, vec3f(z, r, 0.0), ray, offset, center);
}

struct SpherePixel { @location(0) color: vec4f, @location(1) attributes: vec4f, @builtin(frag_depth) depth: f32 }

fn shade_sphere(input: Raster) -> SpherePixel {
    if registers[1].w == 2.0 { return SpherePixel(density_pixel(input), vec4f(0.0), 0.0); }
    let mode = i32(max(-registers[2].w, 0.0));
    if registers[1].w == -3.0 {
        if (u32(registers[LOOK].w) & DEFOCUS_RESOLVE) != 0u {
            return SpherePixel(resolve_defocus(input.position.xy, mode), vec4f(0.0), 0.0);
        }
        return SpherePixel(volume_pixel(input.position.xy, mode), vec4f(0.0), 0.0);
    }
    if registers[1].w == -2.0 { return SpherePixel(solid_pixel(input, mode, 0.0), vec4f(0.0), 0.0); }
    let angular = mode >= 2 && mode <= 5;
    let z = select(input.defocus.x, 0.0, angular);
    let radius = input.defocus.y;
    var ray = input.normal;
    if angular { ray = angular_ray(mode, input.position.xy * vec2f(2.0, -2.0) / registers[0].xy + vec2f(-1, 1)); }
    var fragment = input;
    var hit: f32;
    var variance = 0.0;
    let bevel = registers[SOLID].z;
    if (u32(registers[SOLID].x) & 3u) == 2u && bevel < 1.0 {
        let center_z = input.defocus.x;
        var offset = input.world + select(vec3f(0.0), center_z * ray, angular);
        if mode == 0 && registers[4].w >= 0.0 {
            let plane = (input.position.xy - registers[0].xy * 0.5) * vec2f(2,-2) / registers[0].y;
            let slope = select(registers[2].w, 0.0, registers[3].w > 0.0);
            let delta = plane * (slope * center_z + abs(registers[3].w)) - input.local;
            let right = input.world;
            let up = input.normal;
            offset = right * delta.x + up * delta.y;
            ray = cross(right, up) + slope * (right * plane.x + up * plane.y);
        }
        let result = box_intersection(offset / radius, ray, (sphere_near(mode) - center_z) / radius, bevel);
        hit = center_z + result.w * radius;
        fragment.normal = result.xyz;
        fragment.world = input.view_eye + (offset + ray * (result.w * radius));
    } else {
        let inv = 1.0 / dot(ray, ray);
        let closest = -dot(input.world, ray) * inv;
        let perpendicular = input.world + closest * ray;
        let square = radius * radius - dot(perpendicular, perpendicular);
        let dz = sqrt(max(0.0, square) * inv);
        let side = select(-dz, dz, z + closest - dz < sphere_near(mode));
        hit = z + closest + side;
        let surface = perpendicular + side * ray;
        if mode < 7 && registers[SOLID + 1u].w < 1.0 {
            variance = sphere_specular_variance(unit_or_zero(surface / radius));
        }
        if square < 0.0 { discard; }
        fragment.normal = surface;
        fragment.world = input.view_eye + surface;
    }
    if hit < sphere_near(mode) * (1.0 - 4.0e-7) { discard; }
    hit = max(hit, sphere_near(mode));
    fragment.view_eye = select(fragment.world - ray, registers[2].xyz, mode >= 7);
    let depth = max(input.position.z, clamp(sphere_depth(mode, hit), 0.0, 1.0));
    if mode >= 7 {
        return SpherePixel(shadow_pixel(depth, input.tint.a), vec4f(0.0), depth);
    }
    if (u32(registers[LOOK].w) & DEFOCUS_DEPTH) != 0u {
        return SpherePixel(vec4f(input.tint.rg, 0.0, 1.0), vec4f(0.0), depth);
    }
    if registers[1].w == -1.0 {
        let surface_data = store_surface(fragment, variance);
        return SpherePixel(surface_data.color, surface_data.attributes, depth);
    }
    let output = weighted_surface(solid_pixel(fragment, mode, variance), input.tint.a, hit);
    return SpherePixel(output.color, output.attributes, depth);
}
