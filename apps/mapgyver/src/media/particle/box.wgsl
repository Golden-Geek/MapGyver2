// Match box.hlsl. The support function adds the contributions of a
// rotated inner cube and a ball, including foreshortening in perspective.
fn box_local(v: vec3f) -> vec3f {
    return vec3f(dot(v, registers[SOLID + 3u].xyz), dot(v, registers[SOLID + 4u].xyz), dot(v, registers[SOLID + 5u].xyz));
}

fn box_support(axis: vec3f, bevel: f32) -> f32 {
    return mix(dot(abs(box_local(axis)), vec3f(1.0)), length(axis), bevel);
}

fn box_min(v: vec3f) -> f32 { return min(v.x, min(v.y, v.z)); }
fn box_max(v: vec3f) -> f32 { return max(v.x, max(v.y, v.z)); }

// The six inner planes split the ray into at most seven quadratic
// intervals. Each axis is reflected to make travel positive.
fn box_bevel(p: vec3f, speed: vec3f, inv: vec3f, bevel: f32, limit: f32) -> f32 {
    let core = vec3f(1.0 - bevel);
    let begin = (-core - p) * inv;
    let end = (core - p) * inv;
    var t = 0.0;
    for (var i = 0; i < 7; i++) {
        let x = p + speed * t;
        let q = x - clamp(x, -core, core);
        let c = dot(q, q) - bevel * bevel;
        if c <= 0.0 { return t; }
        let before = vec3f(t) < begin;
        let after = vec3f(t) >= end;
        let v = select(vec3f(0.0), speed, before | after);
        let b = -dot(q, v);
        if b <= 0.0 { break; }
        let next = select(select(end, vec3f(limit), after), begin, before);
        let stop = min(limit, box_min(next));
        let square = b*b - dot(v, v) * c;
        if square >= 0.0 {
            let root = t + c / (b + sqrt(square));
            if root <= stop { return root; }
        }
        if stop >= limit { break; }
        t = stop;
    }
    // FXC requires a return on every path of the translated HLSL.
    return -1.0;
}

fn box_intersection(origin: vec3f, ray: vec3f, cut: f32, bevel: f32) -> vec4f {
    let o = box_local(origin);
    let d = box_local(ray);
    let direction = select(vec3f(1.0), vec3f(-1.0), d < vec3f(0.0));
    let speed = abs(d);
    let inv = vec3f(1.0) / max(speed, vec3f(1.0e-20));
    let entry = (-vec3f(1.0) - direction * o) * inv;
    let exit = (vec3f(1.0) - direction * o) * inv;
    let lo = box_max(entry);
    let hi = box_min(exit);
    if hi < max(lo, cut) { discard; }
    var inside = lo < cut;
    let core = vec3f(1.0 - bevel);
    if inside && bevel > 0.0 {
        let q = max(abs(o + cut * d) - core, vec3f(0.0));
        inside = dot(q, q) < bevel * bevel;
    }
    var t = select(lo, hi, inside);
    let times = select(entry, exit, inside);
    let face = select(select(vec3f(0,0,1), vec3f(0,1,0), times.y == t), vec3f(1,0,0), times.x == t);
    let step_dir = select(direction, -direction, inside);
    var n = -step_dir * face;
    if bevel > 0.0 {
        let start = o + t * d;
        if box_max(abs(start) * (vec3f(1.0) - face)) > core.x {
            let travel = box_bevel(step_dir * start, speed, inv, bevel, hi - lo);
            if travel < 0.0 { discard; }
            t += select(travel, -travel, inside);
            let p = start + step_dir * speed * travel;
            n = p - clamp(p, -core, core);
        }
    }
    return vec4f(mesh_rotation(n), t);
}
