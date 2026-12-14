// Analytic spheres and boxes share the same camera rays and depth encoding.
// Raster.world is the ray offset at the center plane, normal its slope,
// viewEye the particle center, and defocus holds depth and half-width.
static const float SPHERE_PI = 3.14159265359;

float3 projectionWorld(float3 v) {
    float3 q = cameraUp.xyz;
    float3 t = 2.0 * cross(q, v);
    return v + sqrt(saturate(1.0 - dot(q, q))) * t + cross(q, t);
}

float sphereNear(int mode) {
    return mode == 0 ? 0.05 : mode == 7 ? 0.0 : mode == 8 ? 0.005 : 0.0001;
}

float sphereDepth(int mode, float z) {
    if (mode == 0) {
        if (cameraRight.w > 0.0 || camera.w == 0.0) return 1.0 - rcp(z + 0.95);
        return 1.0 - (0.05 * camera.w - cameraRight.w) / (z * camera.w - cameraRight.w);
    }
    if (mode == 1) return 1.0 - 0.0001 / z;
    // Keep the full linear light range for nearest-caster selection.
    if (mode >= 7) return z / cameraUp.w;
    return 1.0 - rcp(1.0 + z);
}

float3 cylinderEye() {
    return float3(hooks[5].configuration.w, hooks[6].configuration.w, hooks[7].configuration.w);
}

// Bound the cap of directions subtended by the sphere. The second strip is
// needed only if a closed panorama crosses its horizontal seam.
void angularBounds(int mode, float3 view, float r, out float2 anchor, out float2 extent) {
    float4 g = cameraRight;
    float3 v = projectionView(view);
    float h = length(v.xz);
    anchor = 0.0;
    extent = 1.0;
    if (mode == 2) {
        float e = length(cylinderEye().xz);
        if (h <= r || e >= g.x) return;
        float3 projected = immersiveClip(mode, view);
        if (projected.z <= 0.0) return;
        // An interior eye maps azimuth to cylinder angle with slope at most two.
        float angle = asin(saturate(r / h)) * (1.0 + e / g.x);
        float slope = abs(v.y) / h;
        float height = (g.x + e) * r * (1.0 + slope) / (h - r) + slope * g.x * angle;
        anchor = projected.xy;
        extent = float2(angle / g.w, 2.0 * height / g.y);
        if (g.w < 3.1415925 && abs(anchor.x) + extent.x >= SPHERE_PI / g.w) {
            anchor.x = 0.0;
            extent.x = 1.0;
        }
        return;
    }
    v.y *= g.x;
    float radius = r * max(1.0, g.x);
    float distance = length(v);
    if (distance <= radius) return;
    float cap = asin(saturate(radius / distance));
    float theta = atan2(h, v.y);
    if (mode == 5) {
        anchor.y = 1.0 - 2.0 * theta / SPHERE_PI;
        extent.y = 2.0 * cap / SPHERE_PI;
        if (h > radius) {
            anchor.x = atan2(v.x, v.z) / SPHERE_PI;
            extent.x = asin(saturate(radius / h)) / SPHERE_PI;
        }
        return;
    }
    float fov = mode == 4 ? 7.0 * SPHERE_PI / 12.0 : SPHERE_PI * 0.5;
    if (theta - cap > fov) { anchor = 3.0; return; }
    float end = theta + cap;
    if (end > 2.9) return;
    anchor = float2(v.x, -v.z) * (theta / (fov * max(h, 0.000001)));
    extent = cap * max(1.0, end / max(sin(end), 0.000001)) / fov;
}

float3 angularRay(int mode, float2 clip) {
    float4 g = cameraRight;
    if (mode == 2) {
        float a = g.z + clip.x * g.w;
        float3 eye = cylinderEye();
        float3 wall = float3(g.x * sin(a), 0.5 * (1.0 + clip.y) * g.y, g.x * cos(a));
        if (dot(wall.xz, eye.xz - wall.xz) < 0.0 && length(eye.xz) > g.x) discard;
        return normalize(projectionWorld(wall - eye));
    }
    float theta;
    float2 radial;
    if (mode == 5) {
        theta = (1.0 - clip.y) * (0.5 * SPHERE_PI);
        radial = float2(sin(clip.x * SPHERE_PI), cos(clip.x * SPHERE_PI));
    } else {
        float d = length(clip);
        if (d > 1.0) discard;
        theta = d * (mode == 4 ? 7.0 * SPHERE_PI / 12.0 : SPHERE_PI * 0.5);
        radial = float2(clip.x, -clip.y) / max(d, 0.000001);
    }
    float2 xz = sin(theta) * radial;
    return normalize(projectionWorld(float3(xz.x, cos(theta) / g.x, xz.y)));
}

void analyticQuad(inout Raster result, bool cube, uint id, int mode, bool wrapping, bool editorView, float3 center,
                float3 eye, float3 right, float3 up, float3 forward, float size) {
    float r = appearance.x * size * (2.67 / 450.0);
    if (r <= 0.0 || result.tint.a <= 0.0) return;
    float enclosingRadius = cube ? r * lerp(1.732051, 1.0, meshShape.z) : r;
    float bound = enclosingRadius;
    float3 view = center - eye;
    uint corner = id < 5 ? min(id, 3u) : max(id, 6u) - 6u;
    float2 signs = float2(corner >= 2 ? 1 : -1, (corner & 1u) != 0 ? 1 : -1);
    float2 clip;
    float2 centerPlane = 0.0;
    float z;
    if (mode >= 2 && mode <= 5) {
        z = length(view);
        float2 anchor, extent;
        angularBounds(mode, view, bound, anchor, extent);
        if (extent.x >= 1.0 && wrapping) { anchor.x = 0.0; extent.x = 1.0; }
        if (id >= 5) {
            if (abs(anchor.x) + extent.x <= 1.0) return;
            anchor.x += anchor.x >= 0.0 ? -2.0 : 2.0;
        }
        clip = clamp(anchor + signs * (extent + 0.02 / frame.xy), -1.0, 1.0);
        result.world = -view;
        result.normal = 0.0;
    } else {
        float2 scale = 1.0, shift = 0.0;
        float slope = 1.0, bias = 0.0;
        if (mode == 1) {
            if (cameraUp.w <= 0.0001) return;
            scale = cameraRight.xy * cameraUp.w;
            shift = cameraRight.zw;
            right = projectionWorld(float3(1,0,0));
            up = projectionWorld(float3(0,1,0));
            forward = projectionWorld(float3(0,0,1));
        } else if (mode == 0) {
            float2 viewport = editorView ? float2(-cameraUp.w, cameraForward.w) : frame.xy;
            scale.x = viewport.y / viewport.x;
            slope = cameraRight.w > 0.0 ? 0.0 : camera.w;
            bias = abs(cameraRight.w);
        } else {
            slope = mode == 7 ? 0.0 : cameraRight.w;
            bias = mode == 7 ? cameraRight.w : 0.0;
        }
        z = dot(view, forward);
        if (cube) bound = r * boxSupport(forward, meshShape.z);
        if (z + bound <= sphereNear(mode) || (mode >= 7 && z - bound >= cameraUp.w)) return;
        float2 xy = float2(dot(view, right), dot(view, up));
        if (mode == 8) {
            // Casters outside the light's range or a face's side planes cannot
            // shadow that light. Reject them before the near-plane fallback.
            float range = cameraUp.w + enclosingRadius;
            float side = slope * z + enclosingRadius * sqrt(1.0 + slope * slope);
            if (dot(view, view) > range * range || any(abs(xy) > side)) return;
        }
        float w = slope * z + bias;
        clip = signs;
        if (w > bound * slope) {
            float2 projected = xy / w;
            float2 tilt = slope * projected;
            float2 support = sqrt(1.0 + tilt * tilt);
            if (cube) support = float2(boxSupport(right - tilt.x * forward, meshShape.z),
                                       boxSupport(up - tilt.y * forward, meshShape.z));
            float2 extent = scale * r * support / (w - slope * bound);
            clip = clamp(shift + scale * projected + signs * (extent + 0.02 / frame.xy), -1.0, 1.0);
        }
        // Use the same subpixel position for ray interpolation and rasterization.
        clip = round(clip * (frame.xy * 128.0)) / (frame.xy * 128.0);
        float2 plane = (clip - shift) / scale;
        float2 delta = plane * w - xy;
        result.world = right * delta.x + up * delta.y;
        result.normal = forward + slope * (right * plane.x + up * plane.y);
        // A wide perspective quad can lose a fraction of a pixel through
        // interpolation. Pass the constant basis for an exact pixel-center ray.
        if (cube && mode == 0 && !editorView) {
            centerPlane = xy;
            result.world = right;
            result.normal = up;
        }
    }
    result.local = centerPlane;
    result.defocus = float3(z, r, 0.0);
    result.viewEye = center;
    result.position = float4(clip, saturate(sphereDepth(mode, max(sphereNear(mode), z - bound))), 1.0);
}

Raster sphereRaster(uint id : SV_VertexID, uint slot : SV_InstanceID) {
    return projectParticle(id, slot, true, false);
}

Raster cubeRaster(uint id : SV_VertexID, uint slot : SV_InstanceID) {
    return projectParticle(id, slot, true, true);
}

struct AnalyticPixel {
    float4 color : SV_Target0;
    float4 attributes : SV_Target1;
    float depth : SV_DepthGreaterEqual;
};

float analyticHit(inout Raster input, int mode, bool cube, out float variance) {
    variance = 0.0;
    bool angular = mode >= 2 && mode <= 5;
    float z = angular ? 0.0 : input.defocus.x;
    float radius = input.defocus.y;
    float3 ray = input.normal;
    if (angular) ray = angularRay(mode, input.position.xy * float2(2.0, -2.0) / frame.xy + float2(-1, 1));
    [branch] if (cube) {
        // Center the angular ray too, keeping the slab test close to the
        // particle at extreme ratios of camera distance to particle size.
        z = input.defocus.x;
        float3 offset = input.world;
        if (angular) offset += z * ray;
        if (mode == 0 && cameraUp.w >= 0.0) {
            float2 plane = (input.position.xy - frame.xy * 0.5) * float2(2,-2) / frame.y;
            float slope = cameraRight.w > 0.0 ? 0.0 : camera.w;
            float2 delta = plane * (slope * z + abs(cameraRight.w)) - input.local;
            float3 right = input.world, up = input.normal;
            offset = right * delta.x + up * delta.y;
            ray = cross(right, up) + slope * (right * plane.x + up * plane.y);
        }
        float4 result = boxIntersection(boxLocal(offset) / radius, boxLocal(ray), (sphereNear(mode) - z) / radius, meshShape.z);
        float hit = z + result.w * radius;
        if (hit < sphereNear(mode) * (1.0 - 4.0e-7)) discard;
        input.normal = result.xyz;
        input.world = input.viewEye + (offset + ray * (result.w * radius));
        input.viewEye = mode >= 7 ? camera.xyz : input.world - ray;
        return max(hit, sphereNear(mode));
    }
    float inv = rcp(dot(ray, ray));
    float closest = -dot(input.world, ray) * inv;
    float3 perpendicular = input.world + closest * ray;
    float square = radius * radius - dot(perpendicular, perpendicular);
    float dz = sqrt(max(0.0, square) * inv);
    float side = z + closest - dz < sphereNear(mode) ? dz : -dz;
    float hit = z + closest + side;
    float3 surface = perpendicular + side * ray;
    [branch] if (mode < 7 && materialColor.w < 1.0) {
        // Evaluate across the pixel quad before killing helper lanes outside
        // the silhouette. Use their tangent direction for the normal footprint.
        variance = sphereSpecularVariance(unitOrZero(surface / radius));
    }
    // At the clip plane the exit root can round a few float ULPs below near.
    if (square < 0.0 || hit < sphereNear(mode) * (1.0 - 4.0e-7)) discard;
    hit = max(hit, sphereNear(mode));
    input.normal = surface;
    input.world = input.viewEye + surface;
    input.viewEye = mode >= 7 ? camera.xyz : input.world - ray;
    return hit;
}

AnalyticPixel shadeAnalytic(Raster input, bool cube) {
    int mode = (int)max(-camera.w, 0.0);
    AnalyticPixel output = (AnalyticPixel)0;
    [branch] if (work.w == 2.0) {
        output.color = densityPixel(input);
        return output;
    }
    [branch] if (work.w == -3.0) {
        if (((uint)look.w & DEFOCUS_RESOLVE) != 0) output.color = resolveDefocus(input.position.xy, mode);
        else output.color = volumePixel(input.position.xy, mode);
        return output;
    }
    float hit = 0.0;
    float variance = 0.0;
    [branch] if (work.w != -2.0) {
        hit = analyticHit(input, mode, cube, variance);
        output.depth = max(input.position.z, saturate(sphereDepth(mode, hit)));
        if (mode >= 7) {
            output.color = shadowPixel(output.depth, input.tint.a);
            return output;
        }
        [branch] if (((uint)look.w & DEFOCUS_DEPTH) != 0) {
            output.color = float4(input.tint.rg, 0.0, 1.0);
            return output;
        }
        [branch] if (work.w == -1.0) {
            output.color = storeSurface(input, variance, output.attributes);
            return output;
        }
    }
    // Keep shading and weighting as separate statements. FXC loses one
    // branch of the MRT output when it inlines solidPixel as an argument.
    float4 color = solidPixel(input, mode, variance);
    float density = surfaceDensity(input.tint.a);
    output.color = weightedSurface(color, density, hit);
    output.attributes.x = density;
    return output;
}

AnalyticPixel spherePixel(Raster input) { return shadeAnalytic(input, false); }
AnalyticPixel cubePixel(Raster input) { return shadeAnalytic(input, true); }
