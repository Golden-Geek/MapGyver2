// The particle procedure uses the same simulated storage for sprites and mesh views.
const SOLID = FOCUS_ANCHOR + 1u;
@group(0) @binding(19) var shadow_atlas: texture_2d<f32>;
@group(0) @binding(20) var surface_position: texture_2d<f32>;
@group(0) @binding(21) var surface_color: texture_2d<f32>;

struct SurfaceVertex { position: vec3f, normal: vec3f }

fn sphere_vertex(id: u32, subdivisions: u32) -> SurfaceVertex {
    let triangle_index = id / 3u;
    let face = triangle_index / (subdivisions * subdivisions);
    var cell = triangle_index % (subdivisions * subdivisions);
    var row = 0u;
    for (var width = 2u * subdivisions - 1u; cell >= width; width -= 2u) {
        row += 1u;
        cell -= width;
    }
    let corner = id % 3u;
    let x = cell / 2u + select(u32(corner == 1u), u32(corner != 2u), cell % 2u != 0u);
    let y = row + select(u32(corner == 2u), u32(corner != 0u), cell % 2u != 0u);
    let uv = vec2f(f32(x), f32(y)) / f32(subdivisions);
    let signs = vec3f(vec3u(face, face >> 1u, face >> 2u) & vec3u(1u)) * 2.0 - 1.0;
    let normal = normalize(vec3f(1.0 - uv.x - uv.y, uv.y, uv.x) * signs);
    return SurfaceVertex(normal, normal);
}

fn cube_vertex(id: u32, roundness: f32) -> SurfaceVertex {
    let subdivisions = select(1u, 3u, roundness > 0.0);
    let corners = array<vec2u, 6>(vec2u(0, 0), vec2u(1, 0), vec2u(0, 1),
                                 vec2u(0, 1), vec2u(1, 0), vec2u(1, 1));
    let cell = id / 6u;
    let face = cell / (subdivisions * subdivisions);
    let uv = vec2u(cell % subdivisions, (cell / subdivisions) % subdivisions) + corners[id % 6u];
    let inner = 1.0 - roundness;
    let stops = array<f32, 4>(-1.0, -inner, inner, 1.0);
    var position = vec3f(select(-1.0, 1.0, face % 2u != 0u), vec2f(uv) * 2.0 - 1.0);
    var normal = vec3f(position.x, 0.0, 0.0);
    if roundness > 0.0 {
        position = vec3f(position.x, stops[uv.x], stops[uv.y]);
        let core = clamp(position, vec3f(-inner), vec3f(inner));
        normal = normalize((position - core) / max(roundness, 0.000001));
        position = core + normal * roundness;
    }
    if face / 2u == 1u { return SurfaceVertex(position.zxy, normal.zxy); }
    if face / 2u == 2u { return SurfaceVertex(position.yzx, normal.yzx); }
    return SurfaceVertex(position, normal);
}

fn mesh_rotation(v: vec3f) -> vec3f {
    return v.x * registers[SOLID + 3u].xyz + v.y * registers[SOLID + 4u].xyz + v.z * registers[SOLID + 5u].xyz;
}

fn solid_vertex(hidden: Raster, id: u32, mode: i32, wrapping: bool, editor_view: bool,
                center: vec3f, tint: vec4f, eye: vec3f, right: vec3f, up: vec3f, forward: vec3f, size: f32) -> Raster {
    let settings = registers[SOLID];
    let sphere = (u32(settings.x) & 3u) == 1u;
    let subdivisions = u32(settings.y);
    let vertices = select(select(36u, 324u, settings.z > 0.0), 24u * subdivisions * subdivisions, sphere);
    // Keep world size independent of the output, editor, and shadow map resolutions.
    let radius = registers[7].x * size * (2.67 / 450.0);
    if radius <= 0.0 || tint.a <= 0.0 || (id >= vertices && !wrapping) { return hidden; }
    let view = center - eye;
    let bound = select(1.733 * radius, radius, sphere);
    let center_depth = dot(view, forward);
    if mode == 0 && center_depth + bound <= 0.05 { return hidden; }
    if mode >= 7 {
        if center_depth + bound <= 0.0 || center_depth - bound >= registers[4].w { return hidden; }
        let edge = registers[3].w * select(center_depth + bound, 1.0, mode == 7) + bound;
        if max(abs(dot(view, right)), abs(dot(view, up))) > edge { return hidden; }
    }
    var vertex: SurfaceVertex;
    if sphere {
        vertex = sphere_vertex(id % vertices, subdivisions);
    } else {
        vertex = cube_vertex(id % vertices, settings.z);
    }
    let world = center + mesh_rotation(vertex.position) * radius;
    let relative = world - eye;
    var clip: vec4f;
    if mode == 0 {
        let distance = dot(relative, forward);
        let ortho = registers[3].w;
        let lens = registers[2].w;
        let viewport = select(registers[0].xy, vec2f(-registers[4].w, registers[5].w), editor_view);
        let xy = vec2f(dot(relative, right) * viewport.y / viewport.x, dot(relative, up));
        if ortho > 0.0 {
            clip = vec4f(xy, ortho * (1.0 - 1.0 / max(distance + 0.95, 0.001)), ortho);
        } else {
            let w = distance * lens - ortho;
            clip = vec4f(xy, w - (0.05 * lens - ortho), w);
        }
    } else if mode == 1 {
        let face = projection_view(relative);
        let distance = registers[4].w;
        if distance <= 0.0001 { return hidden; }
        let geometry = registers[3];
        let xy = face.xy * geometry.xy * distance + geometry.zw * face.z;
        // Clip triangles against the camera plane before the perspective divide.
        clip = vec4f(xy, face.z - 0.0001, face.z);
    } else if mode >= 7 {
        let distance = dot(relative, forward);
        let xy = vec2f(dot(relative, right), dot(relative, up));
        let lens = registers[3].w;
        if mode == 7 {
            clip = vec4f(xy, distance / registers[4].w * lens, lens);
        } else {
            clip = vec4f(xy, (distance - 0.005) * lens, distance * lens);
        }
    } else {
        let projected = immersive_clip(mode, relative);
        if projected.z <= 0.0 { return hidden; }
        var xy = projected.xy;
        if wrapping {
            let anchor = immersive_clip(mode, view).x;
            xy.x -= 2.0 * round(0.5 * (xy.x - anchor));
            if id >= vertices { xy.x += select(2.0, -2.0, anchor >= 0.0); }
        }
        clip = vec4f(xy, 1.0 - 1.0 / (1.0 + length(relative)), 1.0);
    }
    let distance = select(length(view), dot(view, forward), mode == 0);
    return Raster(clip, vec2f(0.0), tint, vec3f(0.0, 0.0, distance), mesh_rotation(vertex.normal), world, eye);
}

// Center the residual in [-0.5, 0.5] to bound error even if FP16 writes truncate.
const SHADOW_STEPS = 2048.0;
fn shadow_pixel(depth: f32, opacity: f32) -> vec4f {
    if depth <= 0.0 || depth >= 1.0 { discard; }
    let scaled = depth * SHADOW_STEPS;
    let coarse = round(scaled);
    return vec4f(coarse / SHADOW_STEPS, scaled - coarse, 0.0, opacity);
}

fn shadow_compare(tile: vec2i, side: i32, at: vec2i, depth: f32) -> f32 {
    let texel = tile + clamp(at, vec2i(0), vec2i(side - 1));
    let sample = textureLoad(shadow_atlas, texel, 0);
    return select(1.0 - sample.a, 1.0, depth <= sample.r + sample.g / SHADOW_STEPS);
}

fn shadow_bilinear(tile: vec2i, side: i32, position: vec2f, depth: f32, slope: vec2f) -> f32 {
    let at = vec2i(floor(position));
    let f = fract(position);
    let base = depth - dot(f, slope);
    let a = mix(shadow_compare(tile, side, at, base), shadow_compare(tile, side, at + vec2i(1, 0), base + slope.x), f.x);
    let b = mix(shadow_compare(tile, side, at + vec2i(0, 1), base + slope.y), shadow_compare(tile, side, at + vec2i(1, 1), base + slope.x + slope.y), f.x);
    return mix(a, b, f.y);
}

// Two adjacent bilinear footprints share their middle sample. The weighted
// sum of the three texels is (1-f, 1, f) before averaging the two footprints.
fn shadow_row(tile: vec2i, side: i32, center: vec2i, depth: f32, slope: f32, f: f32) -> f32 {
    let left = shadow_compare(tile, side, center - vec2i(1, 0), depth - slope);
    let right = shadow_compare(tile, side, center + vec2i(1, 0), depth + slope);
    return shadow_compare(tile, side, center, depth) + mix(left, right, f);
}

fn shadow_texel_overlap(offset: vec2f, radius: f32) -> vec2f {
    return max(vec2f(0.0), min(vec2f(radius), offset + 0.5) - max(vec2f(-radius), offset - 0.5));
}

fn contact_shadow(tile: vec2i, side: i32, position: vec2f, comparison: f32, slope: vec2f,
                  kind: u32, maximum: f32) -> f32 {
    let first = vec2i(floor(position)) - 2;
    let offset = vec2f(first) - position;
    var footprint: array<vec2f, 6>;
    var blocked: array<f32, 36>;
    let radius = 0.5 + 0.5 * maximum;
    for (var i = 0; i < 6; i += 1) {
        footprint[i] = shadow_texel_overlap(offset + f32(i), radius);
    }

    var blockers = vec3f(0.0);
    for (var y = 0; y < 6; y += 1) {
        for (var x = 0; x < 6; x += 1) {
            let at = first + vec2i(x, y);
            let tap = textureLoad(shadow_atlas, tile + clamp(at, vec2i(0), vec2i(side - 1)), 0);
            let depth = tap.r + tap.g / SHADOW_STEPS;
            let separation = comparison + dot(offset + vec2f(f32(x), f32(y)), slope) - depth;
            let opacity = select(0.0, tap.a, separation > 0.0);
            blocked[y * 6 + x] = opacity;
            let weight = opacity * footprint[x].x * footprint[y].y;
            blockers += weight * vec3f(1.0, depth, max(0.0, separation));
        }
    }
    if blockers.x == 0.0 { return 1.0; }
    let scale = select(blockers.y, blockers.x, kind == 0u);
    let growth = clamp(4.0 * blockers.z / max(scale, 0.00001), 0.0, 1.0);
    let width = 1.0 + mix(min(maximum, 0.25), maximum, growth);
    for (var i = 0; i < 6; i += 1) {
        footprint[i] = shadow_texel_overlap(offset + f32(i), 0.5 * width);
    }
    var obscured = 0.0;
    for (var y = 0; y < 6; y += 1) {
        var covered = 0.0;
        for (var x = 0; x < 6; x += 1) {
            covered += blocked[y * 6 + x] * footprint[x].x;
        }
        obscured += covered * footprint[y].y;
    }
    return clamp(1.0 - obscured / (width * width), 0.0, 1.0);
}

fn solid_shadow(world: vec3f, normal: vec3f, cosine: f32, origin: vec4f, direction: vec4f, cone: f32, width: f32) -> f32 {
    let kind = u32(direction.w) & 3u;
    let settings = u32(abs(registers[SOLID].w));
    let side = i32(settings & 4095u);
    let columns = (settings >> 12u) & 15u;
    var offset = world - origin.xyz;
    var forward = direction.xyz;
    var face = 0u;
    if kind == 1u {
        let a = abs(offset);
        if a.x >= max(a.y, a.z) {
            forward = vec3f(select(-1.0, 1.0, offset.x >= 0.0), 0.0, 0.0);
            face = select(1u, 0u, offset.x >= 0.0);
        } else if a.y >= a.z {
            forward = vec3f(0.0, select(-1.0, 1.0, offset.y >= 0.0), 0.0);
            face = select(3u, 2u, offset.y >= 0.0);
        } else {
            forward = vec3f(0.0, 0.0, select(-1.0, 1.0, offset.z >= 0.0));
            face = select(5u, 4u, offset.z >= 0.0);
        }
    }
    var up_axis = select(vec3f(0, 1, 0), vec3f(0, 0, 1), abs(forward.y) >= 0.99);
    if kind == 1u && forward.y != 0.0 { up_axis.z = -forward.y; }
    let right = normalize(cross(up_axis, forward));
    let up = cross(forward, right);
    if kind == 0u { offset += forward * (0.5 * origin.w); }
    let depth = dot(offset, forward);
    if depth <= 0.005 || depth >= origin.w { return 1.0; }
    var size = depth;
    if kind == 0u { size = origin.w * 0.5; }
    if kind == 2u { size *= sqrt(1.0 - cone * cone) / cone; }
    let texel = 2.0 * size / f32(side);
    let biased = offset + normal * (texel * (0.65 + 0.55 * (1.0 - cosine)));
    let biased_depth = dot(biased, forward);
    let projection_size = select(size * max(biased_depth / depth, 0.001), size, kind == 0u);
    let xy = vec2f(dot(biased, right), -dot(biased, up)) / projection_size;
    if kind != 1u && any(abs(xy) > vec2f(1.0)) { return 1.0; }
    let index = (u32(direction.w) >> 2u) - 1u + face;
    let tile = vec2i(vec2u(index % columns, index / columns)) * side;
    let position = (xy * 0.5 + 0.5) * f32(side) - 0.5;
    let comparison = (biased_depth - texel * select(0.75, 0.0, registers[1].w == -3.0)) / origin.w;
    if width == 0.0 { return shadow_compare(tile, side, vec2i(floor(position + 0.5)), comparison); }
    // Project the receiver plane into shadow texels. Each comparison then
    // follows the same surface even at wide radii. Limit grazing corrections.
    let ray_scale = select(depth / length(offset), 1.0, kind == 0u);
    let slope = vec2f(dot(normal, right), -dot(normal, up))
        * (texel * ray_scale / (origin.w * max(cosine, 0.2)));
    if registers[SOLID].w < 0.0 && registers[1].w != -3.0 {
        return contact_shadow(tile, side, position, comparison, slope, kind, width);
    }
    let softness = width;
    if softness == 1.0 {
        let center = vec2i(floor(position + 0.5));
        let offset_to_center = vec2f(center) - position;
        let f = vec2f(0.5) - offset_to_center;
        let z = comparison + dot(offset_to_center, slope);
        let top = shadow_row(tile, side, center - vec2i(0, 1), z - slope.y, slope.x, f.x);
        let mid = shadow_row(tile, side, center, z, slope.x, f.x);
        let bottom = shadow_row(tile, side, center + vec2i(0, 1), z + slope.y, slope.x, f.x);
        return 0.25 * (mid + mix(top, bottom, f.y));
    }
    let delta = vec2f(0.5) * softness;
    let diagonal = vec2f(delta.x, -delta.y);
    return 0.25 * (shadow_bilinear(tile, side, position - delta, comparison - dot(slope, delta), slope)
                 + shadow_bilinear(tile, side, position + delta, comparison + dot(slope, delta), slope)
                 + shadow_bilinear(tile, side, position - diagonal, comparison - dot(slope, diagonal), slope)
                 + shadow_bilinear(tile, side, position + diagonal, comparison + dot(slope, diagonal), slope));
}

struct ParticlePixel { @location(0) color: vec4f, @location(1) attributes: vec4f }

fn weighted_surface(color: vec4f, alpha: f32, distance: f32) -> ParticlePixel {
    if registers[1].w <= 0.0 { return ParticlePixel(color, vec4f(0.0)); }
    let density = -log2(max(1.0 - alpha, 5.96046448e-8));
    let weight = density / min(64.0, 1.0 + 0.0625 * distance * distance);
    return ParticlePixel(vec4f(min(color.rgb * weight, vec3f(65504.0)), weight), vec4f(density, 0.0, 0.0, 0.0));
}

// Octahedral directions use two signed 15-bit coordinates. Keep the
// exponent away from subnormal and nonfinite values in RGBA32F storage.
fn unfold_direction(p: vec2f) -> vec2f {
    return (1.0 - abs(p.yx)) * select(vec2f(1.0), vec2f(-1.0), p < vec2f(0.0));
}

fn pack_direction(v: vec3f) -> f32 {
    let length1 = dot(abs(v), vec3f(1.0));
    if length1 == 0.0 { return 0.0; }
    var p = v.xy / length1;
    if v.z < 0.0 { p = unfold_direction(p); }
    let bits = vec2u(round(p * 16383.0) + 16383.0);
    return bitcast<f32>(0x00800000u + bits.x + (bits.y << 15u));
}

fn unpack_direction(value: f32) -> vec3f {
    if value == 0.0 { return vec3f(0.0); }
    let bits = bitcast<u32>(value) - 0x00800000u;
    var p = (vec2f(f32(bits & 32767u), f32(bits >> 15u)) - 16383.0) / 16383.0;
    let z = 1.0 - abs(p.x) - abs(p.y);
    if z < 0.0 { p = unfold_direction(p); }
    return normalize(vec3f(p, z));
}

const MAX_SPECULAR_VARIANCE: f32 = 0.25;

fn sphere_specular_variance(normal: vec3f) -> f32 {
    let dx = dpdxFine(normal);
    let dy = dpdyFine(normal);
    return min(MAX_SPECULAR_VARIANCE, (dot(dx, dx) + dot(dy, dy)) / 6.0);
}

// Match the floating-point surface attachment used by the native path.
fn pack_surface_blue(blue: f32, variance: f32) -> f32 {
    let bits = bitcast<u32>(select(blue, 1.17549435e-38, abs(blue) < 1.17549435e-38));
    let code = u32(round(255.0 * sqrt(sqrt(clamp(variance / MAX_SPECULAR_VARIANCE, 0.0, 1.0)))));
    return bitcast<f32>((bits & ~255u) | code);
}

fn surface_specular_variance(packed: u32) -> f32 {
    let root = f32(packed & 255u) * (1.0 / 255.0);
    let square = root * root;
    return MAX_SPECULAR_VARIANCE * square * square;
}

fn store_surface(input: Raster, variance: f32) -> ParticlePixel {
    let eye = input.view_eye - input.world;
    return ParticlePixel(vec4f(input.world, pack_direction(input.normal)),
        vec4f(input.tint.rg, pack_surface_blue(input.tint.b, variance),
              select(0.0, pack_direction(eye), dot(eye, eye) > 1e-8)));
}

fn incident_light(world: vec3f, origin: vec4f, direction: vec4f, radiance: vec4f) -> vec4f {
    var ray = -direction.xyz;
    var attenuation = 1.0;
    let kind = u32(direction.w) & 3u;
    if kind > 0u {
        let delta = origin.xyz - world;
        let distance2 = dot(delta, delta);
        let falloff = max(0.0, 1.0 - distance2 / (origin.w * origin.w));
        ray = delta * inverseSqrt(max(distance2, 0.000001));
        attenuation = falloff * falloff / (1.0 + 0.25 * distance2);
        if kind == 2u {
            attenuation *= smoothstep(radiance.w, mix(radiance.w, 1.0, 0.2), dot(-ray, direction.xyz));
        }
    }
    return vec4f(ray, attenuation);
}

// Linear HDR studio radiance in the constant, linear and quadratic bands.
fn studio_radiance(direction: vec3f, bands: vec2f) -> vec3f {
    let key = dot(direction, vec3f(-0.6, 0.8, 0.0));
    return vec3f(0.59, 0.62, 0.68)
         + vec3f(0.35, 0.28, 0.20) * (bands.x * direction.y)
         + vec3f(0.60, 0.55, 0.44) * (bands.y * (key * key - 1.0 / 3.0));
}

fn studio_reflection_bands(r: f32) -> vec2f {
    // Fits to the first two moments of the normalized, cosine-weighted GGX lobe
    // with the view and normal aligned to the reflection direction.
    let curve = vec2f(0.596369, 1.482401) + r * (vec2f(-3.492328, -10.509773)
              + r * (vec2f(3.599752, 12.686819) + r * vec2f(-1.142829, -4.770850)));
    return vec2f(1.0) + r * r * (vec2f(-1.0 / 3.0, -0.75) + (1.0 - r) * curve);
}

fn studio_brdf(r: f32, view_cosine: f32) -> vec2f {
    // Integrals for F0=1 and F0=0 from GGX, correlated Smith visibility and
    // Schlick Fresnel. Schlick is linear in F0, so the two endpoints suffice.
    let nv = clamp(view_cosine, 0.025, 1.0);
    let grazing = 1.0 - nv;
    let smoothness = 1.0 - r;
    let r2 = r * r;
    let normal_view = 1.027279 + r * (-3.453709 + r * (1.265207 + 0.462396 * r));
    let off_normal = -3.279792 + r * (6.562548 - 2.952044 * r);
    let grazing_view = 2.346819 + r * (-3.898174 + 1.389766 * r);
    let white = clamp(1.0 + r2 * (normal_view
              + grazing / (nv + 0.2775) * (off_normal + grazing * grazing_view)), 0.0, 1.0);
    let dielectric = min(smoothness * smoothness, exp2(-8.11516 * nv))
                   * smoothness * (1.150914 - 0.763266 * r)
                   + (r2 * grazing * grazing * grazing) * (0.324236 * smoothness + 0.022838);
    return vec2f(white, clamp(dielectric, 0.0, white));
}

fn studio_light(normal: vec3f, eye: vec3f, nv: f32, r: f32, diffuse: vec3f, f0: vec3f) -> vec3f {
    let brdf = studio_brdf(r, nv);
    let specular = mix(vec3f(brdf.y), vec3f(brdf.x), f0);
    let irradiance = studio_radiance(normal, vec2f(2.0 / 3.0, 0.25));
    let reflection = studio_radiance(reflect(-eye, normal), studio_reflection_bands(r));
    return (1.0 - specular) * diffuse * irradiance + specular * reflection;
}

fn lens_flare_line(along: f32, across: f32, span: f32, width: f32) -> f32 {
    let fade = clamp(1.0 - abs(vec2f(along, across)) / vec2f(span, width), vec2f(0.0), vec2f(1.0));
    return fade.x * fade.x * fade.y * fade.y;
}

fn lens_visibility_at(at: vec2i, basis: CameraBasis, mode: i32, depth: f32, directional: bool) -> f32 {
    let surface = textureLoad(surface_position, at, 0);
    if surface.w == 0.0 { return 1.0; }
    let offset = surface.xyz - basis.eye;
    let surface_depth = select(dot(offset, basis.forward), length(offset), mode != 0);
    return select(0.0, 1.0, !directional && surface_depth + 0.005 >= depth);
}

fn camera_lens_flares(pixel_at: vec2f, mode: i32, scene_depth: bool) -> vec3f {
    if (u32(registers[LOOK].w) & (1u << 21u)) == 0u || mode >= 6 { return vec3f(0.0); }
    let basis = camera_basis(mode);
    let viewport = registers[0].xy;
    let aspect = vec2f(viewport.x / viewport.y, 1.0);
    let pixel = (pixel_at / viewport - 0.5) * aspect;
    var result = vec3f(0.0);
    let count = u32(registers[EMITTERS + 5u].y);
    for (var i = 0u; i < count; i++) {
        // The raster copy of each emitter holds one flare's optical controls.
        let control = EMITTERS + 6u * i;
        let streak = registers[control];
        let axis = registers[control + 1u];
        let ghost = registers[control + 2u];
        let pattern = registers[control + 3u];
        let spread = registers[control + 4u].x;
        let index = u32(streak.w);
        let light_slot = SOLID + 6u + 3u * index;
        let direction = registers[light_slot + 1u];
        let directional = (u32(direction.w) & 3u) == 0u;
        let view = select(registers[light_slot].xyz - basis.eye, -direction.xyz, directional);
        let depth = select(dot(view, basis.forward), length(view), mode != 0);
        if depth <= 0.0001 { continue; }
        var clip: vec2f;
        if mode == 0 {
            let lens = registers[2].w;
            let ortho = registers[3].w;
            let scale = select(select(depth * lens - ortho, ortho, ortho > 0.0),
                               depth * max(lens, 0.001), directional);
            clip = vec2f(dot(view, basis.right), dot(view, basis.up)) / (aspect * max(0.0001, scale));
        } else {
            let projected = immersive_clip(mode, view);
            if projected.z <= 0.0 { continue; }
            clip = projected.xy;
        }
        let edge = 1.0 - smoothstep(0.94, 1.28, max(abs(clip.x), abs(clip.y)));
        if edge <= 0.0 { continue; }
        let source = clip * vec2f(0.5, -0.5) * aspect;
        let offset = pixel - source;
        let x = dot(offset, axis.xy);
        var y = dot(offset, vec2f(-axis.y, axis.x));
        var flare = vec3f(0.0);
        if abs(x) < axis.z && abs(y) < axis.w * (1.0 + 2.0 * pattern.z) + spread {
            var glitch = 1.0;
            if pattern.z > 0.0 {
                let time_cell = u32(floor(registers[1].y * pattern.w));
                let seed = time_cell * 7919u + index * 137u;
                y += (random(seed + 11u) - 0.5) * (4.0 * axis.w * pattern.z);
                let band = u32(floor(saturate(0.5 + 0.5 * x / axis.z) * 24.0));
                glitch = 1.0 - pattern.z * 0.9 * step(0.65, random(seed + band * 31u));
            }
            flare += streak.rgb * glitch * vec3f(lens_flare_line(x, y - spread, axis.z, axis.w),
                lens_flare_line(x, y, axis.z, axis.w), lens_flare_line(x, y + spread, axis.z, axis.w));
        }
        let first = source * (1.0 - pattern.y);
        let last = source * (1.0 - pattern.x * pattern.y);
        let reach = 1.04 * ghost.w * (0.65 + 0.15 * pattern.x);
        if pattern.x > 0.0 && all(pixel >= min(first, last) - reach) && all(pixel <= max(first, last) + reach) {
            for (var j = 0u; j < u32(pattern.x); j++) {
                let order = f32(j) + 1.0;
                let center = source * (1.0 - order * pattern.y);
                let radius = ghost.w * (0.65 + 0.15 * order);
                let delta = (pixel - center) / radius;
                let distance_squared = dot(delta, delta);
                if distance_squared >= 1.0816 { continue; }
                let d = sqrt(distance_squared);
                let rim = smoothstep(0.76, 0.92, d) * (1.0 - smoothstep(0.92, 1.04, d));
                flare += ghost.rgb * (0.35 * saturate(1.0 - d) + 0.7 * rim) / order;
            }
        }
        if !any(flare > vec3f(0.0)) { continue; }
        var visibility = 1.0;
        if scene_depth && all(abs(clip) <= vec2f(1.0)) {
            let at = clamp((clip * vec2f(0.5, -0.5) + 0.5) * viewport - 0.5, vec2f(0.0), viewport - 1.0);
            let lo = vec2i(at);
            let hi = min(lo + 1, vec2i(viewport) - 1);
            let f = fract(at);
            let a = mix(lens_visibility_at(lo, basis, mode, depth, directional),
                lens_visibility_at(vec2i(hi.x, lo.y), basis, mode, depth, directional), f.x);
            let b = mix(lens_visibility_at(vec2i(lo.x, hi.y), basis, mode, depth, directional),
                lens_visibility_at(hi, basis, mode, depth, directional), f.x);
            visibility = mix(a, b, f.y);
        }
        let light = registers[light_slot + 2u].rgb;
        let peak = max(light.x, max(light.y, light.z));
        result += flare * mix(vec3f(1.0), light / max(peak, 0.00001), 0.35) * (edge * visibility * peak / (1.0 + peak));
    }
    return result;
}

fn with_lens_flares(color: vec4f, flare: vec3f) -> vec4f {
    let opacity = saturate(max(flare.x, max(flare.y, flare.z)));
    return vec4f(min(color.rgb + flare, vec3f(65504.0)), color.a + (1.0 - color.a) * opacity);
}

fn solid_pixel(fragment: Raster, mode: i32, normal_variance: f32) -> vec4f {
    var input = fragment;
    var variance = normal_variance;
    if mode >= 7 {
        let depth = dot(input.world - input.view_eye, registers[5].xyz) / registers[4].w;
        return shadow_pixel(depth, input.tint.a);
    }
    var normal: vec3f;
    var eye: vec3f;
    var flare = vec3f(0.0);
    if registers[1].w == -2.0 {
        flare = camera_lens_flares(input.position.xy, mode, true);
        let at = vec2i(input.position.xy);
        let position = textureLoad(surface_position, at, 0);
        if position.w == 0.0 {
            if registers[SOLID].x >= 4.0 {
                return with_lens_flares(apply_volume(input.position.xy, mode, vec3f(0.0),
                    registers[FORCE_EXTRAS + 5u], true), flare);
            }
            if any(flare > vec3f(0.0)) { return with_lens_flares(registers[FORCE_EXTRAS + 5u], flare); }
            discard;
        }
        let attributes = textureLoad(surface_color, at, 0);
        input.world = position.xyz;
        let blue = bitcast<u32>(attributes.b);
        input.tint = vec4f(attributes.rg, bitcast<f32>(blue & ~255u), 1.0);
        variance = surface_specular_variance(blue);
        normal = unpack_direction(position.w);
        eye = unpack_direction(attributes.w);
    } else {
        normal = normalize(input.normal);
        eye = unit_or_zero(input.view_eye - input.world);
    }
    let material = registers[SOLID + 1u];
    let surface = registers[SOLID + 2u];
    let base = input.tint.rgb * material.rgb;
    let diffuse = base * (1.0 - surface.x);
    let f0 = mix(vec3f(0.04), base, surface.x);
    let nv = max(dot(normal, eye), 0.001);
    var roughness = material.w;
    let r2 = roughness * roughness;
    let rough4 = min(1.0, r2 * r2 + variance);
    if variance > 0.0 { roughness = sqrt(sqrt(rough4)); }
    var light = base * surface.y;
    if surface.z > 0.0 {
        light += surface.z * studio_light(normal, eye, nv, roughness, diffuse, f0);
    }
    let k = (roughness + 1.0) * (roughness + 1.0) * 0.125;
    for (var mask = light_candidates(input.world); mask != 0u; mask &= mask - 1u) {
        let i = firstTrailingBit(mask);
        let offset = SOLID + 6u + 3u * i;
        let origin = registers[offset];
        let direction = registers[offset + 1u];
        let radiance = registers[offset + 2u];
        let incident = incident_light(input.world, origin, direction, radiance);
        let ray = incident.xyz;
        var attenuation = incident.w;
        let nl = dot(normal, ray);
        if nl <= 0.0 || attenuation <= 0.0 { continue; }
        if u32(direction.w) >= 4u {
            attenuation *= solid_shadow(input.world, normal, nl, origin, direction, radiance.w,
                                        f32(u32(abs(registers[SOLID].w)) >> 16u) / 32.0);
        }
        let h = unit_or_zero(eye + ray);
        let nh = clamp(dot(normal, h), 0.0, 1.0);
        let vh = 1.0 - clamp(dot(eye, h), 0.0, 1.0);
        let vh2 = vh * vh;
        let fresnel = f0 + (1.0 - f0) * (vh2 * vh2 * vh);
        let denominator = 1.0 + nh * nh * (rough4 - 1.0);
        let distribution = rough4 / max(denominator * denominator, 0.000000001);
        let visibility = 0.25 / ((nv * (1.0 - k) + k) * (nl * (1.0 - k) + k));
        light += (diffuse * (1.0 - fresnel) + fresnel * (distribution * visibility)) * (0.318309886 * nl * attenuation) * radiance.rgb;
    }
    var color = vec4f(clamp(light * registers[HOOKS + 20u].w, vec3f(0.0), vec3f(65504.0)), 1.0);
    if registers[SOLID].x >= 4.0 { color = apply_volume(input.position.xy, mode, input.world, color, false); }
    if registers[1].w == -2.0 && any(flare > vec3f(0.0)) { return with_lens_flares(color, flare); }
    return color;
}

fn axis_mask(packed: vec4f, bin: u32) -> u32 {
    let halves = vec2u(select(packed.xy, packed.zw, (bin & 1u) != 0u));
    return halves.x | (halves.y << 16u);
}

fn light_candidates(world: vec3f) -> u32 {
    let count = registers[SOLID + 2u].w;
    if count == 0.0 { return 0u; }
    if count > 0.0 { return 0xffffffffu >> (32u - u32(count)); }
    // The raster copy of the compute force block holds pairs of axis masks.
    let origin = registers[FORCE_EXTRAS].xyz;
    let scale = registers[FORCE_EXTRAS + 1u].xyz;
    let bin = vec3u(clamp(1.0 + (world - origin) * scale, vec3f(0.0), vec3f(15.0)));
    return axis_mask(registers[FORCES + (bin.x >> 1u) * 3u], bin.x)
         & axis_mask(registers[FORCES + (bin.y >> 1u) * 3u + 1u], bin.y)
         & axis_mask(registers[FORCES + (bin.z >> 1u) * 3u + 2u], bin.z);
}
