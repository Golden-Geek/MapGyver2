// Same patch, state layout and signed output as analysis.wgsl.
struct Cell {
    float luma[25];
    float depth[9];
    float2 padding;
    float4 result;
};
cbuffer Registers : register(b0) { float4 frame, work, options; };
RWStructuredBuffer<Cell> history : register(u0);
StructuredBuffer<Cell> field : register(t0);
Texture2D<float4> motionImage : register(t1);
Texture2D<float4> depthImage : register(t2);

float imageAt(Texture2D<float4> image, float2 uv) {
    uint2 size;
    image.GetDimensions(size.x, size.y);
    uint2 at = min((uint2)(saturate(uv) * size), size - 1);
    float value = dot(image.Load(int3(at, 0)).rgb, float3(0.2126, 0.7152, 0.0722));
    return isfinite(value) ? saturate(value) : 0.0;
}

float lumaAt(float2 uv, float2 cell) {
    float2 d = cell * 0.25;
    return 0.25 * (imageAt(motionImage, uv + d) + imageAt(motionImage, uv - d)
        + imageAt(motionImage, uv + float2(d.x, -d.y)) + imageAt(motionImage, uv + float2(-d.x, d.y)));
}

float matchCost(Cell current, Cell previous, int2 shift) {
    float sum = 0.0, squares = 0.0;
    for (int y = 1; y <= 3; ++y) {
        for (int x = 1; x <= 3; ++x) {
            float d = current.luma[y * 5 + x] - previous.luma[(y - shift.y) * 5 + x - shift.x];
            sum += d;
            squares += d * d;
        }
    }
    return max(0.0, (squares - sum * sum / 9.0) / 9.0) + 0.000005 * dot(float2(shift), float2(shift));
}

float subpixel(float lo, float middle, float hi) {
    return clamp(0.5 * (lo - hi) / max(lo + hi - 2.0 * middle, 0.00001), -0.5, 0.5);
}

[numthreads(64, 1, 1)]
void advance(uint3 id : SV_DispatchThreadID) {
    if (id.x >= (uint)work.x) return;
    uint width = (uint)frame.x;
    float2 center = float2(id.x % width, id.x / width) + 0.5;
    float2 cell = 1.0 / frame.xy;
    float2 uv = center * cell;
    bool hasDepth = options.x != 0.0;
    Cell current = (Cell)0;
    [unroll] for (int y = 0; y < 5; ++y)
        [unroll] for (int x = 0; x < 5; ++x)
            current.luma[y * 5 + x] = lumaAt(uv + float2(x - 2, y - 2) * (2.0 * cell), cell);
    if (hasDepth) {
        [unroll] for (int dy = 0; dy < 3; ++dy)
            [unroll] for (int dx = 0; dx < 3; ++dx)
                current.depth[dy * 3 + dx] = imageAt(depthImage, uv + float2(dx - 1, dy - 1) * (2.0 * cell));
    }
    float3 velocity = 0.0;
    if (frame.w == 0.0) {
        Cell previous = history[id.x];
        float before = matchCost(current, previous, int2(0, 0));
        int2 best = 0;
        float error = before;
        float2 motion = 0.0;
        if (before > 0.000004) {
            float cost[9];
            for (int y = -1; y <= 1; ++y) {
                for (int x = -1; x <= 1; ++x) {
                    int2 candidate = int2(x, y);
                    float value = matchCost(current, previous, candidate);
                    cost[(y + 1) * 3 + x + 1] = value;
                    if (value < error) { error = value; best = candidate; }
                }
            }
            int index = (best.y + 1) * 3 + best.x + 1;
            float2 refined = (float2)best;
            if (best.x == 0) refined.x += subpixel(cost[index - 1], error, cost[index + 1]);
            if (best.y == 0) refined.y += subpixel(cost[index - 3], error, cost[index + 3]);
            float improvement = (before - error) / before;
            float confidence = max(smoothstep(0.08, 0.50, improvement),
                (1.0 - smoothstep(0.0, 0.003, error)) * smoothstep(0.12, 0.55, length(refined)) * 0.65);
            float2 previousUV = uv - refined * (2.0 * cell);
            if (all(previousUV >= 0.0) && all(previousUV <= 1.0))
                motion = refined * confidence * (2.0 * cell);
        }
        float depthMotion = 0.0;
        if (hasDepth) {
            if (dot(motion, motion) == 0.0) best = 0;
            float delta = current.depth[4] - previous.depth[(1 - best.y) * 3 + 1 - best.x];
            depthMotion = sign(delta) * max(0.0, abs(delta) - 0.002);
        }
        velocity = float3(motion, depthMotion) / clamp(frame.z, 1.0 / 120.0, 1.0 / 15.0);
    }
    current.result = float4(velocity, 0.5 + 0.5 * current.depth[4]);
    history[id.x] = current;
}

struct Vertex {
    float4 position : SV_Position;
    nointerpolation float4 value : TEXCOORD0;
};

Vertex vertex(uint vertexId : SV_VertexID, uint index : SV_InstanceID) {
    const float2 corners[6] = { float2(0, 0), float2(1, 0), float2(0, 1), float2(0, 1), float2(1, 0), float2(1, 1) };
    uint width = (uint)frame.x;
    float2 uv = (float2(index % width, index / width) + corners[vertexId]) / frame.xy;
    Vertex output;
    output.position = float4(2.0 * uv.x - 1.0, 1.0 - 2.0 * uv.y, 0.0, 1.0);
    output.value = field[index].result;
    return output;
}

float4 pixel(Vertex input) : SV_Target { return input.value; }
