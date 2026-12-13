// Optional D3D11 pass telemetry. Every camera observes the same last simulation
// update. Count birth and expiry flags once per advancing pool, never per view.
RWStructuredBuffer<uint> populationCounts : register(u1);
groupshared uint groupCounts;

bool visibleCenter(Particle p) {
    int mode = (int)max(-camera.w, 0.0);
    if (mode >= 6) return false;
    bool editorView = mode == 0 && cameraUp.w < 0.0;
    float3 eye, right, up, forward;
    cameraBasis(mode, editorView, eye, right, up, forward);
    float3 view = p.position - eye;
    float depth = mode == 0 ? dot(view, forward) : length(view);
    if (mode == 0 && depth <= 0.05) return false;
    float age;
    float4 tint;
    if (!particleColor(p, mode, editorView, false, depth, age, tint)) return false;
    if (meshShape.x > 0.0) tint.a *= meshBasis[0].w;
    if (!(tint.a > 0.0 && appearance.x * sizeAt(age, (uint)look.w) > 0.0)) return false;
    float2 viewport = editorView ? float2(-cameraUp.w, cameraForward.w) : frame.xy;
    float2 viewPlane;
    float3 center = projectedCenter(mode, view, depth, right, up, viewport, viewPlane);
    if (mode == 3 || mode == 4) return center.z > 0.0 && dot(center.xy, center.xy) <= 1.0;
    return center.z > 0.0 && all(abs(center.xy) <= 1.0);
}

[numthreads(64, 1, 1)]
void countPopulation(uint3 invocation : SV_DispatchThreadID, uint lane : SV_GroupIndex) {
    if (lane == 0) groupCounts = 0;
    GroupMemoryBarrierWithGroupSync();
    uint slot = invocation.x;
    if (slot >= POOL_HEADER && slot < (uint)work.x) {
        Particle p = particles[slot];
        // At most 64 lanes contribute to each byte. No carry between fields.
        uint bits = ((p.claims & 1u) << 16) | ((p.claims & 2u) << 23);
        if (p.lifetime > 0.0) {
            bits |= 1u;
            if (visibleCenter(p)) bits |= 256u;
        }
        InterlockedAdd(groupCounts, bits);
    }
    GroupMemoryBarrierWithGroupSync();
    if (lane < 4) {
        uint count = (groupCounts >> (8 * lane)) & 255u;
        if (count != 0) InterlockedAdd(populationCounts[lane], count);
    }
}
