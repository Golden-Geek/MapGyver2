// A rounded cube is the sum of an inner cube and a ball. Support along
// an arbitrary axis bounds the projection even on a slanted perspective ray.
float3 boxLocal(float3 v) {
    return float3(dot(v, meshBasis[0].xyz), dot(v, meshBasis[1].xyz), dot(v, meshBasis[2].xyz));
}

float boxSupport(float3 axis, float bevel) {
    return lerp(dot(abs(boxLocal(axis)), 1.0), length(axis), bevel);
}

float boxMin(float3 v) { return min(v.x, min(v.y, v.z)); }
float boxMax(float3 v) { return max(v.x, max(v.y, v.z)); }

// Starting at an outer face, reflect each axis so travel is positive.
// Crossing the six inner planes partitions the ray into at most seven
// intervals. On each, squared distance to the core is quadratic. Stop
// at its first root. This includes the cylindrical edges and corner caps.
float boxBevel(float3 p, float3 speed, float3 inv, float bevel, float limit) {
    float core = 1.0 - bevel;
    float3 begin = (-core - p) * inv;
    float3 end = (core - p) * inv;
    float t = 0.0;
    [loop] for (int i = 0; i < 7; ++i) {
        float3 x = p + speed * t;
        float3 q = x - clamp(x, -core, core);
        float c = dot(q, q) - bevel * bevel;
        if (c <= 0.0) return t;
        float3 v = (t < begin || t >= end) ? speed : 0.0;
        float b = -dot(q, v);
        if (b <= 0.0) break;
        float3 next = t < begin ? begin : (t < end ? end : limit);
        float stop = min(limit, boxMin(next));
        float square = b*b - dot(v, v) * c;
        if (square >= 0.0) {
            float root = t + c / (b + sqrt(square));
            if (root <= stop) return root;
        }
        if (stop >= limit) break;
        t = stop;
    }
    return -1.0;
}

// Return the world normal and ray parameter in half-width units. For
// a camera or near plane inside the shape trace from the exit face.
float4 boxIntersection(float3 o, float3 d, float cut, float bevel) {
    float3 direction = d < 0.0 ? -1.0 : 1.0;
    float3 speed = abs(d);
    float3 inv = rcp(max(speed, 1.0e-20));
    float3 entry = (-1.0 - direction * o) * inv;
    float3 exit = (1.0 - direction * o) * inv;
    float lo = boxMax(entry);
    float hi = boxMin(exit);
    if (hi < max(lo, cut)) discard;
    bool inside = lo < cut;
    float core = 1.0 - bevel;
    if (inside && bevel > 0.0) {
        float3 q = max(abs(o + cut * d) - core, 0.0);
        inside = dot(q, q) < bevel * bevel;
    }
    float t = inside ? hi : lo;
    float3 times = inside ? exit : entry;
    float3 face = times.x == t ? float3(1,0,0) : times.y == t ? float3(0,1,0) : float3(0,0,1);
    float3 stepDir = inside ? -direction : direction;
    float3 n = -stepDir * face;
    [branch] if (bevel > 0.0) {
        float3 start = o + t * d;
        [branch] if (boxMax(abs(start) * (1.0 - face)) > core) {
            float travel = boxBevel(stepDir * start, speed, inv, bevel, hi - lo);
            if (travel < 0.0) discard;
            t += inside ? -travel : travel;
            float3 p = start + stepDir * speed * travel;
            n = p - clamp(p, -core, core);
        }
    }
    return float4(meshRotation(n), t);
}
