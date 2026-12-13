# Particle rendering

Keep the GPU simulation, cameras and authoring in MapGyver. Extend Golden Video's
public render plan for work that other media can reuse. Replace the old paths
directly. There is no project converter, compatibility mode or second engine.
The [decision and GPU measurements](../architecture/mapgyver-particle-renderer-decision.md)
explain why projected size, overlap and mesh cost matter.

Each milestone has one acceptance gate. Track accepted gates in the
[ledger](../progress/mapgyver-ledger.md#m21m29-particle-rendering) and current work
in [status](../progress/mapgyver-status.md#particle-rendering). Develop independent
parts in parallel, including the Golden extension SDK and Screen delivery changes.
Use a published, verified Golden revision for integration.

## What has to run live

Use the release application on Windows D3D11 with the RTX 5080 Laptop GPU as the
first reference. Run each workload separately with a 1920 × 1080 mapped Screen,
Preview, an independent 1280 × 720 particle camera at 30 fps and real-time H.264
recording of the same Screen at 1080p60. Lock output quality throughout.

| Scene | Workload |
| --- | --- |
| Starfield | 5,000,000 live visible 2 px additive quads, continuous births and retirement |
| Dust | Same population and motion, premultiplied alpha with controlled overlap |
| Concert | 1,000,000 visible smooth spheres about 5 px across, two moving shadowed spots, unshadowed fill, haze, shafts and abrupt blackouts |

Use the normal startup and automation routes. Record versions, device, power
profile, resolution, projection, size distribution, overlap, emitters, forces,
lights and recording settings. Warm up for 30 seconds, then capture ten minutes
per workload. Require at least 60 fps, GPU frame time below 15 ms at p95 and
16.67 ms at p99, and no missing or repeated delivered frames. Verify frame IDs
on the physical output and in an independently decoded recording. Count live,
visible and submitted particles separately. Check simulation identity across
cameras and outputs. A reduced count, lower resolution or dropped effect fails
the run. Report editor cadence and the uncapped result separately.

Use these initial GPU budgets in milliseconds to guide profiling. Measure costs
on editor frames as well as across the run.

| Workload | Simulation | Visibility | Shadows | Main draw | Volumes | Composition and capture | Editor, amortized | Total |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Sprites | 2 | 0.8 | 0 | 5.2 | 0 | 2 | 3 | 13 |
| Spheres | 1 | 0.8 | 2.5 | 3.5 | 2.5 | 2 | 2 | 14.3 |

## M21 · Measure the frame

Add asynchronous GPU timestamps around simulation, visibility, shadows, geometry,
transparency, volumes, composition and recording. Associate completed samples with
the originating project, frame, view and output. Bound query storage and report
missing samples. Keep CPU submission and present timings separate. Show counts,
triangles, casters, memory, frame percentiles and missed deadlines in a collapsible
editor overlay and export the same data for tests.

Verify one simulation step per content tick across all consumers. Reuse the
completed Screen for real-time recording through the shared bounded delivery
queue. Keep offline rendering on its own clock. Validate editor-only demand,
pause, reset, seek and recovery when the recorder falls behind.

## M22 · Extend Golden Video

Provide bounded storage and transient targets, compute-to-indirect draws,
indexed geometry, triangle strips, blend, cull and depth state, multiple color
attachments, sampleable depth and volume storage. Validate resource hazards,
memory, dependencies and lifetime through GPU completion. Derive admission from
the actual plan and device limits, including extra views and shadow faces.
Prepare pipelines asynchronously. Share the extension SDK's existing contracts.

Exercise D3D11 and wgpu with identical plan fixtures. Start with WGSL and keep
measured native specializations where useful. Check resource reuse, exhaustion,
retirement, failed preparation and device replacement on both paths.

## M23 · Draw five million quads

Use up to five pools of a million 64-byte slots each. Include control entries in
the 64 MiB limit per pool. Preserve unique interleaved indices in the uneven last
row. Batch birth claims using group prefix sums. Compare a dense direct draw with
stable GPU compaction and indirect counts per camera and light. Keep the faster
path for each density without reading counts back synchronously.

Batch all pools into one color attachment per camera. Check four-vertex strips,
closed panorama seams, alpha order, additive and Screen blending, velocity
alignment, depth of field, custom shader indices, reset and sustained births.
Demonstrate the two live sprite workloads with matching pixel witnesses.

## M24 · Make small solids affordable

Default smooth spheres to analytic intersections on tight quads. Reconstruct
the actual surface position, normal, silhouette and depth in the camera and
light passes. Test conservative early depth against a reference intersection
before enabling it. Check near-plane crossings, camera-inside cases, extreme
scales, perspective, orthographic, Room, Cylinder and Dome.

Benchmark analytic boxes and rounded boxes against indexed meshes. Keep explicit
faceted shapes and mesh fallback. Select detail separately for cameras and lights
using projected coverage and hysteresis. Compare moving silhouettes, depth,
contacts and shadow edges to high-detail references.

## M25 · Remove dither and improve materials

Remove ordered coverage discard from camera and shadow shaders. Use depth for
opaque surfaces and weighted blended transparency for fading solids. Offer
sorted rendering for demanding overlaps. Keep inexpensive graphic sprite blends.
Test soft intersections, analytic edges and multisampling during motion.

Keep linear premultiplied FP16 through composition. Add energy-conserving GGX,
filtered environment lighting, metallic, roughness, emission, ambient and
specular antialiasing. Apply optional exposure, white balance and filmic highlight
rolloff once at output. Check clear alpha, gradients and fades including the
limits of 8-bit delivery. Require stable images without temporal accumulation.

## M26 · Light and shadow dense scenes

Cluster up to 32 lights. Share a shadow atlas across cameras with independent
caster visibility, two moving spot shadows, fitted directional shadows and six
faces per shadowed Omni. Bound allocation and disclose overflow. Filter with a
deterministic kernel, slope and footprint bias, adjustable softness and optional
contact hardening. Accumulate depth-dependent colored transmission in light
space for soft particle self-shadowing. Test moving casters outside the camera,
light overlap, seams, penumbrae, acne and detached contacts.

Measure the Particle Test scene with one Omni shadow enabled and
with the same light unshadowed. Record per-face caster counts and GPU
time, then compare against a Spot and Directional at the same population.
Use conservative light-range and face culling to avoid processing
unrelated casters. Preserve occluders that straddle a cube face and
validate moving Omni lights, inside-range casters and cross-face seams.

## M27 · Add volumetric light

Inject particle density and height haze into a camera-aligned 3D grid. Evaluate
clustered lights, shadow transmission and anisotropic scattering. Integrate
extinction and in-scattering, then upsample against depth and composite with
opaque and transparent layers. Support a slice atlas where needed. Keep unlit
sprites inexpensive and cloud lighting optional.

Use Spot and Omni lights for volumetric scattering. Give Density and
Scattering useful slider ranges of 0–2 and 0–1. Scale particle injection
for dense scenes and keep Cloud Radius a smooth, measurable control for
the footprint. Compare a sparse cloud and a dense moving cloud with
both light types. Make forward scattering clear in the Inspector and
verify the difference from a side view and opposing camera views.

Test Base Height and Height Falloff under a local light with samples
above and below the same plane. Cover active local lights automatically
when the distance limit is off. When enabled, fade the volume across an
authored distance range instead of cutting it off at a plane. Check
steady shafts, camera motion, thin occluders, immediate blackouts and
recovery without noise or history trails.

## M28 · Make quality editable

Use typed Golden parameters and real folders for the Inspector, automation,
history and persistence. Apply a preset in one undoable edit. Preserve artistic
switches and display Custom after a manual quality edit. Test undo, redo,
automation, save and reopen from startup. Check actual device sample support.

| Setting | Performance | Live (default) | Cinematic |
| --- | --- | --- | --- |
| Spot shadow size | 512 | 1024 | 2048 |
| Shadowed lights | 1 | 2 | 4 |
| Filter | Basic | Soft | Contact hardening |
| Volume tile in pixels | 12 | 8 | 4 |
| Depth slices | 32 | 64 | 96 |
| Edge treatment | Analytic | Analytic + 2× MSAA | Analytic + 4× MSAA |
| Transparency | Weighted | Weighted | Sorted |
| Geometry | Auto | Auto | High |

Add 3D lens flares from projected scene lights. Use the same camera,
light transforms and scene depth as the solid renderer. Keep streaks
and ghosts independently editable with typed controls for size, strength,
color and placement. Give streaks their own direction, spread and optional
glitch controls. Test multiple lights, occlusion, offscreen fade, camera
motion, blackouts, undo and reload. Composite flares before output tone
mapping so Preview, Screen and Recorder receive the same image.

## M29 · Qualify delivery and recovery

Prioritize the live Screen and recording. Under pressure step the editor from
30 to 20 to 15 fps, report the change and recover gradually. Prewarm pipelines,
reuse allocations on live edits, warn before memory exhaustion and test device
loss. Verify that changing a light, material or camera preserves simulation.

Run Starfield, Dust and Concert against the full delivery criteria. Add Aluminium
for reflections, Smoke for self-shadowing, Overdraw for larger footprints,
Geometry for complex meshes, Immersive for projections and Stress for forces,
Omni shadows, extra outputs and 4K. Record the latter cases separately. Review
moving footage for temporal stability and contact quality. After software checks,
document Windows Intel, macOS Metal and Linux Vulkan behavior, including limits,
with physical output and recording evidence for each qualified platform.
