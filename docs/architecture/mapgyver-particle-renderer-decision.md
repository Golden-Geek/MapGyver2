# MapGyver particle renderer decision

12 December 2026 · engineering recommendation · Windows GPU experiments

**Keep Golden's GPU and presentation backends. Rebuild how MapGyver draws particles.**
The strongest evidence is a working comparison on the same laptop. With a basic update,
two lights and one directional shadow, a million small spheres took **24.92 ms** using
the current mesh shaders and **4.39 ms** using a quad that computes the sphere surface,
normal and depth at each pixel. This recovered about 20.5 ms without changing engines.

Keep a fast path for sprites. Five million 2 px alpha quads used **6.21 ms** in the
prototype. At 16 px they used **26.10 ms**. At 60 fps the **whole frame** has 16.67 ms.
Treat projected size, overlap, forces, lighting and number of cameras as part of the target.

These are isolated **GPU timings**. Delivered frame rates remain unmeasured. MapGyver still admits
two million particles. No other engine was benchmarked. The reasons to stay are the
measured gains available here and the work the alternatives would still require.

## What was measured

NVIDIA GeForce RTX 5080 Laptop GPU, driver 616.56, Windows x64, D3D11, 1920 × 1080,
one orthographic camera, linear RGBA16F, one sample per pixel. All particles were live
and in view. The probe compiled the checkout's HLSL, seeded GPU buffers, ran a basic
motion update with no births, forces or custom hooks, then drew to a single offscreen
target. Camera and shadow draws used the same state. The sphere prototype uses the
same material and lighting calculation as the mesh. Its vertex path assumes a fixed
camera basis, constant size and opaque particles. It does less work than a general
implementation would.

| Work per sample | Median | p95 |
| --- | ---: | ---: |
| 5M particles, update only | 1.23 ms | 1.26 ms |
| 5M additive, 2 px, current six vertices on a shared target | 7.97 ms | 8.49 ms |
| 5M additive, 2 px, four-vertex triangle strip | 5.97 ms | 6.45 ms |
| 5M additive, 8 px, four-vertex triangle strip | 10.44 ms | 11.61 ms |
| 5M alpha, 2 px, four-vertex triangle strip | 6.21 ms | 7.19 ms |
| 5M alpha, 8 px, four-vertex triangle strip | 10.61 ms | 12.59 ms |
| 5M alpha, 16 px, four-vertex triangle strip | 26.10 ms | 39.32 ms |
| 1M spheres, 4.8 px, LOD 1 | 5.29 ms | 6.17 ms |
| 1M spheres, 4.8 px, default LOD 2 | 17.91 ms | 24.05 ms |
| 1M spheres, 4.8 px, analytic quad | 2.83 ms | 3.81 ms |
| 1M spheres, 4.8 px, LOD 2 with shadow | 24.92 ms | 28.93 ms |
| 1M spheres, 4.8 px, analytic quad with shadow | 4.39 ms | 5.04 ms |

Each draw row includes the update. Shadow rows include one 512 × 512 caster pass
and the shadowed camera draw. Alpha means premultiplied source-over in submission
order. It excludes depth sorting. The sprite test bypasses per-pool image composition.
It uses twenty independent batches of 250,000 particles at 5M, without using the app's
pool numbering for emission. That isolates the cost of the proposed shared target.

The test excludes Golden scheduling, the editor, Screen mapping, video, recording,
presentation, and volumetrics. Background GPU work was uncontrolled. A single-sphere test checked
camera and shadow coverage and depth against the sphere equation. Two single-sprite
fixtures produced identical RGBA16F pixels with four and six vertices. These checks
do not establish parity for animated scenes, arbitrary projections, fades or materials.

### When larger particles change the result

At 24 px, the first analytic sphere implementation took **26.01 ms** versus
**17.99 ms** for the LOD 2 mesh. It ran the pixel shader roughly 576 million times.
Giving the GPU a conservative front depth and writing
[SV_DepthGreaterEqual](https://learn.microsoft.com/en-us/windows/win32/direct3dhlsl/dx-graphics-hlsl-semantics)
let it reject hidden pixels earlier. The count dropped to **38.6 million**. The GPU
was already busy during this follow-up, so use the counts for this comparison.
Test the technique separately on each backend and retain an indexed mesh fallback.

Transparent quads must still blend visible layers. Increasing diameter from 2 to 16 px
changes five million square footprints from 20 million to 1.28 billion pixel visits.
Extra lighting per fragment becomes expensive quickly. Apply the volumetric lighting
once per region of space and sample it cheaply where possible.

[Raw samples, shader hashes, method and validation](https://github.com/Golden-Geek/MapGyver2/blob/f06e4f924fd7b0d2c8809232fac5d9ca897cc8fc/docs/progress/evidence/mapgyver-particle-renderer-study-2026-12-12.json)
cover 90 cycles for the main run, 40 for the size and alpha tests and 50 for the
conservative depth experiment. Existing [Windows app measurements](https://github.com/Golden-Geek/MapGyver2/blob/f06e4f924fd7b0d2c8809232fac5d9ca897cc8fc/docs/progress/evidence/mapgyver-particle-phase7-windows-2026-12-10.json)
tested up to 65,536 particles. The [2M scale fixture](../../apps/mapgyver/tests/headless/particle-scale.mjs)
checks functionality. Sustained 5M output is open.

## Why keep the renderer

[Golden owns the GPU device and presentation](mapgyver-native-rendering.md).
[MapGyver owns particle authoring, behavior and cameras](mapgyver-particle-media.md).
Editor and output can share one simulation, including custom GLSL and Room, Cylinder
and Dome views. An engine swap would have to preserve that state, timing, linear
premultiplied output, adapter choice, recovery and sharing with Preview, Screen,
Spout and Recorder. Moving millions of transforms through a CPU scene graph each
frame is a poor fit. A useful integration must keep particle state on the GPU.

| Candidate | What it offers | Decision for this workload |
| --- | --- | --- |
| Golden with specialized MapGyver passes | Existing integration and measurable improvements in the paths above | Choose this. We take on the cost of implementing lighting, transparency and backend parity. Limit the scope to the particle renderer. |
| Bevy | Rust, [externally initialized render resources](https://docs.rs/bevy/latest/bevy/render/settings/enum.RenderCreation.html), [volumetric lights](https://bevy.org/examples/3d-rendering/volumetric-fog/) and [order-independent transparency](https://docs.rs/bevy/latest/bevy/core_pipeline/oit/index.html) with extra memory cost | Best alternative to prototype for a broader 3D scene product. Test shared wgpu device and textures first. Windows native D3D11 still needs a bridge or a backend change. Custom particle draws and projections remain. |
| Filament | An embeddable [physically based renderer with environment lighting, soft shadows and specular AA](https://google.github.io/filament/dup/intro.html) | Strong material reference. Its [transparent-shadow option uses dithering](https://google.github.io/filament/main/materials.html). We would still need specialized particle shadow and density passes. |
| Wicked Engine | [GPU particles, soft shadows, light shafts and volumetric scattering](https://github.com/turanszkij/WickedEngine/blob/master/features.txt) | Attractive feature set. Its [DX12, Vulkan and Metal renderers](https://github.com/turanszkij/WickedEngine/blob/master/README.md) introduce another rendering stack and a device integration project. |
| Unreal with Niagara | Mature effects authoring, [GPU simulation and scalability tools](https://dev.epicgames.com/documentation/unreal-engine/scalability-and-best-practices-for-niagara) | Good visual reference. Epic's [standard EULA](https://www.unrealengine.com/eula/unreal) explicitly lists GPL as incompatible, a blocker for combining Unreal into this [GPL-3.0-only product](../../Cargo.toml) under those terms. Its [volumetric fog](https://dev.epicgames.com/documentation/en-us/unreal-engine/volumetric-fog-in-unreal-engine) also documents trails on fast-changing lights, important for live shows. |

Revisit Bevy if importing and animating general 3D scenes, materials, environments
and cameras becomes a primary product goal. Require a working comparison with the
same show, same adapter, same outputs and no CPU readback before adopting it.

## Implementation order

1. **Make the 5M sprite path real.** Keep simulation on the GPU. Draw four vertices
   per sprite directly into one HDR target per view, preserving blend semantics.
   [The current plan](../../apps/mapgyver/src/media/rendering/plan.rs) allocates full-size
   sprite images per pool and composites them. Five million 64-byte slots alone cost
   about 305 MiB. Twenty extra RGBA16F targets would total about 316 MiB at 1080p or
   1.24 GiB at 4K. Address the [two-million/eight-pool limits](../../apps/mapgyver/src/media/particle.rs),
   [packed pool fields](../../apps/mapgyver/src/media/particle/gpu.rs),
   [262,144 elements per dispatch layout](../../golden/crates/golden_video/src/procedure/mod.rs)
   and [16 sources per solid batch](../../golden/crates/golden_video/src/plan/procedure_raster.rs)
   together. Preserve stable particle indices and resource admission. Verify alpha
   ordering, additive and soft additive against the old renderer.

2. **Choose geometry by projected size.** At default LOD 2 the [sphere draw](../../apps/mapgyver/src/media/particle/solid.rs)
   uses 96 vertices per slot. One million slots mean 32 million submitted triangles
   per view, 64 million with a directional shadow, 224 million with an Omni shadow
   before adding an editor view. [D3D11](../../golden/crates/golden_video/src/native/pipeline/procedure.rs)
   and [wgpu](../../golden/crates/golden_video/src/wgpu_backend/procedure.rs) submit
   capacity, including inactive slots. Build visible lists independently for each
   camera and light, so off-camera casters survive. Use [D3D11](https://learn.microsoft.com/en-us/windows/win32/api/d3d11/nf-d3d11-id3d11devicecontext-drawinstancedindirect)
   and [wgpu](https://docs.rs/wgpu/latest/wgpu/struct.RenderPass.html#method.draw_indirect)
   indirect draws where supported. Skip compaction when nearly everything is visible
   and the extra work outweighs the savings. Test analytic sphere depth for perspective
   and immersive lenses. Use cached indexed geometry for detailed shapes and measure
   the crossover for each backend. Keep the user's explicit faceted look available.

3. **Remove the visible grid.** Both [HLSL](../../apps/mapgyver/src/media/particle/solid.hlsl)
   and [WGSL](../../apps/mapgyver/src/media/particle/solid.wgsl) discard partial alpha
   against a repeating 4 × 4 threshold in color and shadow passes. Split opaque depth
   writes from smooth fades. For dense fading particles, test
   [weighted blended transparency](https://jcgt.org/published/0002/02/09/) against a
   sorted reference. It approximates layer colors and can fail for nearly opaque
   overlaps. Keep a sorted option for distinct translucent layers. Give opaque edges
   explicit antialiasing. Preserve linear FP16 through composition, add environment
   reflections and specular filtering, and apply exposure and highlight roll-off once
   at the chosen output transform. Inspect final output precision separately. Without
   dithering, 8-bit delivery can still band on dark gradients.

4. **Share shadow data with god rays.** Start with one directional or spot light.
   Replace the fixed 512 map for opaque surfaces with a stable, tightly fitted depth
   map and filtered comparisons. Choose caster detail in shadow texels. For dense
   translucent clouds, accumulate light transmission through depth using a
   [particle opacity map](https://developer.download.nvidia.com/assets/gamedev/files/sdk/11/OpacityMappingSDKWhitePaper.pdf).
   Feed both into a [camera-aligned 3D grid of fog density and lighting](https://advances.realtimerendering.com/s2015/index.html).
   Integrate scattering and extinction along each view ray, respecting opaque depth
   and the depth of transparent layers. Use a deterministic sampling mode, depth-aware
   upsampling and reset any history on cuts, resets and strobes. Budget shadowed
   Omni lights separately because each uses six faces. Group local lights by region
   so pixels only evaluate nearby lights.

Golden should expose reusable buffer, draw, depth, timing and attachment capabilities.
MapGyver should select particle representations, light budgets, projections and quality
controls using typed Golden parameters. Keep one simulation tick across all consumers.

## What would count as success

Use the RTX 5080 Laptop GPU and one 1080p output as the first target. Through normal
startup and automation, run a release build for ten minutes after warm-up with
**5M live, in-view 2 px quads**. Measure alpha and additive separately. Record
delivered frames, repeats, missed deadlines, per-pass GPU times, CPU time, memory,
p95 and p99. Require sustained 60 fps at the Screen with no missed deadlines, then
measure uncapped headroom. Repeat with the editor open, 8 px quads, clustered
particles, representative forces, 4K and a second output as separate workloads.

Qualify **1M lit spheres with shadows** independently at small and large projected
sizes. Then combine particles, shadows and god rays and publish the resulting budget.
Review moving silhouettes, fading overlapping colors, low-light ramps, a moving
spotlight, rapid blackouts and projection seams. Check for visible grids, shimmer,
ghosts, light leaks and changes in brightness across quality transitions. A pass in
the simple sprite scene cannot certify all effects at once.
