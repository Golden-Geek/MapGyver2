// One self-contained patch per cell. Each lane reads only its own previous patch.
// RGB = signed normalized U, V, depth motion per second. A = 0.5 + 0.5 * current depth.
struct Cell {
    luma: array<f32, 25>,
    depth: array<f32, 9>,
    padding: vec2f,
    result: vec4f,
}
@group(0) @binding(0) var<uniform> registers: array<vec4f, 3>;
@group(0) @binding(1) var<storage, read_write> history: array<Cell>;
@group(0) @binding(2) var<storage, read> field: array<Cell>;
@group(0) @binding(3) var motion_image: texture_2d<f32>;
@group(0) @binding(4) var depth_image: texture_2d<f32>;

fn image_at(image: texture_2d<f32>, uv: vec2f) -> f32 {
    let size = textureDimensions(image);
    let at = min(vec2u(clamp(uv, vec2f(0.0), vec2f(1.0)) * vec2f(size)), size - 1u);
    let value = dot(textureLoad(image, vec2i(at), 0).rgb, vec3f(0.2126, 0.7152, 0.0722));
    return select(0.0, clamp(value, 0.0, 1.0), (bitcast<u32>(value) & 0x7f800000u) < 0x7f800000u);
}

fn luma_at(uv: vec2f, cell: vec2f) -> f32 {
    let d = cell * 0.25;
    return 0.25 * (image_at(motion_image, uv + d) + image_at(motion_image, uv - d)
        + image_at(motion_image, uv + vec2f(d.x, -d.y)) + image_at(motion_image, uv + vec2f(-d.x, d.y)));
}

// Mean-subtracted patch error discounts exposure offsets. The extra centered
// penalty favors zero displacement when nearby matches are ambiguous.
fn match_cost(current: Cell, previous: Cell, shift: vec2i) -> f32 {
    var sum = 0.0;
    var squares = 0.0;
    for (var y = 1; y <= 3; y++) {
        for (var x = 1; x <= 3; x++) {
            let d = current.luma[y * 5 + x] - previous.luma[(y - shift.y) * 5 + x - shift.x];
            sum += d;
            squares += d * d;
        }
    }
    return max(0.0, (squares - sum * sum / 9.0) / 9.0) + 0.000005 * dot(vec2f(shift), vec2f(shift));
}

fn subpixel(lo: f32, middle: f32, hi: f32) -> f32 {
    return clamp(0.5 * (lo - hi) / max(lo + hi - 2.0 * middle, 0.00001), -0.5, 0.5);
}

@compute @workgroup_size(64)
fn advance(@builtin(global_invocation_id) id: vec3u) {
    if id.x >= u32(registers[1].x) { return; }
    let size = registers[0].xy;
    let width = u32(size.x);
    let center = vec2f(vec2u(id.x % width, id.x / width)) + 0.5;
    let cell = 1.0 / size;
    let uv = center * cell;
    let has_depth = registers[2].x != 0.0;
    var current = Cell();
    for (var y = 0; y < 5; y++) {
        for (var x = 0; x < 5; x++) {
            current.luma[y * 5 + x] = luma_at(uv + vec2f(f32(x - 2), f32(y - 2)) * (2.0 * cell), cell);
        }
    }
    if has_depth {
        for (var y = 0; y < 3; y++) {
            for (var x = 0; x < 3; x++) {
                current.depth[y * 3 + x] = image_at(depth_image, uv + vec2f(f32(x - 1), f32(y - 1)) * (2.0 * cell));
            }
        }
    }
    var velocity = vec3f(0.0);
    if registers[0].w == 0.0 {
        let previous = history[id.x];
        let before = match_cost(current, previous, vec2i(0));
        var best = vec2i(0);
        var error = before;
        var motion = vec2f(0.0);
        if before > 0.000004 {
            var cost: array<f32, 9>;
            for (var y = -1; y <= 1; y++) {
                for (var x = -1; x <= 1; x++) {
                    let candidate = vec2i(x, y);
                    let value = match_cost(current, previous, candidate);
                    cost[(y + 1) * 3 + x + 1] = value;
                    if value < error { error = value; best = candidate; }
                }
            }
            let index = (best.y + 1) * 3 + best.x + 1;
            var refined = vec2f(best);
            if best.x == 0 { refined.x += subpixel(cost[index - 1], error, cost[index + 1]); }
            if best.y == 0 { refined.y += subpixel(cost[index - 3], error, cost[index + 3]); }
            let improvement = (before - error) / before;
            let confidence = max(smoothstep(0.08, 0.50, improvement),
                (1.0 - smoothstep(0.0, 0.003, error)) * smoothstep(0.12, 0.55, length(refined)) * 0.65);
            let previous_uv = uv - refined * (2.0 * cell);
            if all(previous_uv >= vec2f(0.0)) && all(previous_uv <= vec2f(1.0)) {
                motion = refined * confidence * (2.0 * cell);
            }
        }
        var depth_motion = 0.0;
        if has_depth {
            if dot(motion, motion) == 0.0 { best = vec2i(0); }
            let delta = current.depth[4] - previous.depth[(1 - best.y) * 3 + 1 - best.x];
            depth_motion = sign(delta) * max(0.0, abs(delta) - 0.002);
        }
        velocity = vec3f(motion, depth_motion) / clamp(registers[0].z, 1.0 / 120.0, 1.0 / 15.0);
    }
    current.result = vec4f(velocity, 0.5 + 0.5 * current.depth[4]);
    history[id.x] = current;
}

struct Vertex {
    @builtin(position) position: vec4f,
    @location(0) @interpolate(flat) value: vec4f,
}

@vertex
fn vertex(@builtin(vertex_index) vertex_id: u32, @builtin(instance_index) index: u32) -> Vertex {
    let corners = array<vec2f, 6>(vec2f(0, 0), vec2f(1, 0), vec2f(0, 1), vec2f(0, 1), vec2f(1, 0), vec2f(1, 1));
    let size = registers[0].xy;
    let width = u32(size.x);
    let uv = (vec2f(vec2u(index % width, index / width)) + corners[vertex_id]) / size;
    return Vertex(vec4f(2.0 * uv.x - 1.0, 1.0 - 2.0 * uv.y, 0.0, 1.0), field[index].result);
}

@fragment
fn pixel(input: Vertex) -> @location(0) vec4f { return input.value; }
