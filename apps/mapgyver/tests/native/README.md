# Native qualification ownership

Golden owns D3D11 completion, device generations and native source/output resources.
MapGyver's fixtures exercise the real app engine, File workers and renderer with public
Golden APIs. Browser fixtures separately exercise the ordinary bundled Tauri host.
Finite Spout readback is an independent test observer. Production Video stays
GPU-resident where supported. Functional pixel checks do not establish sustained performance.

## Particle sphere depth and timing

Run the [sphere check](particle_sphere.cpp) from the repository root in an x64
MSVC developer prompt. It compiles the particle shaders and Golden's weighted
resolve directly from the working tree. The first argument sets the number
of measured pairs. Zero runs the pixel checks without measuring draw times.
The optional second argument selects a DXGI adapter by index.
The default is the first hardware adapter. Check the printed GPU name.

```bat
cl /nologo /O2 /std:c++17 /EHsc /Fotarget\particle_sphere.obj /Fetarget\particle_sphere.exe apps\mapgyver\tests\native\particle_sphere.cpp d3d11.lib dxgi.lib d3dcompiler.lib
target\particle_sphere.exe 90 > target\particle_sphere.csv
target\particle_sphere.exe 90 1 mixed > target\particle_fades.csv
target\particle_sphere.exe 90 1 spots > target\particle_spots.csv
target\particle_sphere.exe 90 1 sprites > target\particle_sprites.csv
```

The `sprites` comparison draws the same five million fixed 2 px sprites
with the dedicated and general programs. It compares all four half-float
channels before measuring additive and alpha camera times in alternating
order. It also checks Screen blending, square edges, velocity stretch,
defocus and a panorama seam.

The solid test compares every pixel against independent ray intersections and fails
on coverage changes or absolute depth error above 0.00001. For Directional,
Spot and a distant Omni face, it compares the decoded RGBA16F atlas with
the ray and the D32 depth buffer. The allowed packing error is 2⁻²³ of
the light range. Run the same tests with `cube` and `bevel` as the third
argument to check all three analytic shapes. It reads raw FP16
camera and shadow pixels at eight opacity levels and repeats the camera check
at 64× brightness. The timing run draws one million fixed particles from a
shadow camera and an orthographic output camera. The `mixed` run selects
adapter 1 and puts 40% of the particles into their end-of-life fade. Its camera
time includes the transparent draw and resolve. The `spots` run uses opaque
spheres, two moving 90° beams and an unshadowed directional fill. The shadow
time covers both 1024 px tiles in a shared 2048 × 1024 atlas. Each measured
pair uses the same light transforms for both geometries. Use the
[application workloads](https://github.com/Golden-Geek/MapGyver2/blob/f06e4f924fd7b0d2c8809232fac5d9ca897cc8fc/docs/plan/mapgyver-particle-renderer.md)
to measure delivery with simulation and recording.

## Moving Omni shadows

```bat
target\particle_sphere.exe 40 1 omni-motion 1024 > target\particle_omni_1024.csv
```

The fixture pairs each shadowed pose with the same unshadowed pose at 1080p.
One Omni travels through a fixed field of one million opaque spheres. It
uses six faces, a two-unit range, one texel of soft filtering and an
unshadowed Directional fill. The last argument selects 512, 1024 or 2048
texels per face. Four camera poses must change with shadows and restore
exactly with shadows disabled.

The first CSV section records total camera and atlas time and per-face GPU
time. The second section records conservative caster bounds, vertex shader
invocations, clipper output triangles and pixel shader invocations for each
face. Counters are collected separately from the timing pairs.

## Sharp and rounded particle cubes

Build the sphere fixture above. Run both camera checks on each application
build. Add `--portable` on wgpu for the independent editor check in the solid
fixture.

```bat
node apps/mapgyver/tests/headless/particle-solid.mjs --boxes --deferred
node apps/mapgyver/tests/headless/particle-solid.mjs --atlas --light-groups --deferred
target\particle_sphere.exe 90 1 cube > target\particle_cube.csv
target\particle_sphere.exe 90 1 bevel > target\particle_bevel.csv
target\particle_sphere.exe 90 1 specialization > target\particle_specialization.csv
```

The first application check rotates a cube through 90° at four bevel radii.
It compares projected area against a rectangle with round corners and checks
the octagonal profile of a fully beveled Faceted Cube. It also checks
the shadow of a moving and fading rounded cube on a second cube. The native fixture
checks coverage and D32 depth, then reads world position and octahedral
normals from the deferred surface attachment. The [CPU reference](particle_box.hpp)
bisects the distance to the inner cube in double precision. It checks every
pixel in 13 camera views, two shadow views and eight moving poses per shape.

The timing run compares 4-vertex analytic strips with indexed meshes of
24 vertices and 36 indices for sharp edges or 96 vertices and 324 indices
for faceted bevels. Both paths use the same particle buffer, material,
deferred lighting and one directional shadow. The faceted bevel approximates
the curve. The single-particle reference measures the analytic surface.

The `specialization` run compares a shared shader to the dedicated sphere
entry points. It draws spheres with two moving shadowed Spots,
directional fill and deferred lighting. Eight image comparisons precede the
timings. Use paired differences to check the cost of the new branches.

## Clustered particle lights

Build the sphere test above. Export the three light arrangements with the
[application's grid builder](../../src/media/particle/tests/clusters.rs).
Use the same developer prompt from the repository root.

```bat
set "MAPGYVER_TEST_LIGHTS=%CD%\target\particle_lights.bin"
cargo test --locked -p MapGyver --lib --no-default-features --features wgpu-preview particle_export_light_registers -- --ignored
target\particle_sphere.exe 90 1 clusters "%MAPGYVER_TEST_LIGHTS%" > target\particle_lights.csv
```

The [comparison](particle_lights.hpp) evaluates all 32 lights, then uses the grid
to select candidates in the same shader. It checks every FP16 channel at 1080p,
rejects nonfinite or empty images and alternates draw order in each timing pair.
Cases cover 31 local lights with a directional fill, 32 narrow Spots and 32
overlapping Omnis. The timings cover the camera draw with shadows off.

Run `node apps/mapgyver/tests/headless/particle-solid.mjs --atlas --light-groups`
against the native application. Add `--portable` with a wgpu build. The startup
test compares a single red Spot with the same Spot in slot 32, checks that
moving it out of range darkens the scene, and exercises four animated Omnis.

## Studio materials

Run the GPU comparison with the same executable used for the sphere tests.

```powershell
target\particle_sphere.exe 0 1 materials
node apps/mapgyver/tests/headless/particle-solid.mjs --studio-materials
node apps/mapgyver/tests/headless/particle-solid.mjs --studio-materials --deferred
```

The native probe samples 13 roughness values and 13 viewing angles in
the shader. It compares the half-float filter coefficients and integrated
BRDF with double-precision GGX integration. The app checks polished
metal, rough metal, diffuse fill, zero ambient and exact restoration
from normal Material edits. Use both Windows D3D11 and wgpu builds for
the app checks.

## Deferred particle lighting

Use the same executable and light parameters. The first comparison keeps the
grid active in both paths. The second sweeps two shadowed Spots through eight
positions before measuring the moving lights. An optional final argument to
`deferred-spots` selects the sphere count up to one million.

```bat
target\particle_sphere.exe 90 1 deferred "%MAPGYVER_TEST_LIGHTS%" > target\particle_deferred.csv
target\particle_sphere.exe 90 1 deferred-spots > target\particle_deferred_spots.csv
target\particle_sphere.exe 30 1 deferred-spots 131072 > target\particle_deferred_131072.csv
```

The test rejects nonfinite color or any change in alpha. For each pixel it
divides each absolute RGB difference by the larger of one and the forward
channel, then takes the maximum. Mean error must stay at or below 0.0002
and at most one pixel in 10,000 may exceed 0.005. Each comparison precedes
six warmup pairs. Timings exclude CPU readbacks.

Run `node apps/mapgyver/tests/headless/particle-solid.mjs --atlas --light-groups --deferred`
with each build, adding `--portable` for wgpu. This raises capacity and keeps a
light active during the depth checks. Repeat without `--deferred` to check the
same scenes with forward lighting.

## Shadow comparison and filter

Run these checks with the same sphere executable and adapter. Each pair
draws the same million spheres, two moving Spot shadows and a fill light.
Both sides use deferred lighting and the image thresholds above.

```bat
target\particle_sphere.exe 90 1 shadow-order > target\particle_shadow_order.csv
target\particle_sphere.exe 90 1 shadow-filter > target\particle_shadow_filter.csv
```

`shadow-order` compares the current HLSL depth comparison with an
unconstrained comparison. `shadow-filter` compares the nine shared taps
at softness one against four bilinear comparisons with sixteen taps.
Use the [application timing fixture](../../../../docs/architecture/mapgyver-particle-media.md#native-gpu-pass-timing)
with `spheres cloud --repeat-shadows` to check exact restores while paused.

## Volumetric particle lighting

Build the sphere test above. Run the application checks on both development
builds, adding `--portable` on wgpu. The fixture looks across a red Spot
and checks the beam before and after a black particle blocks the light.
It also tests partial transmission, falloff, range, beam controls, blackouts,
undo, redo and reload.

```bat
node apps/mapgyver/tests/headless/particle-solid.mjs --volume
target\particle_sphere.exe 90 1 volume > target\particle_volume.csv
```

The [native fixture](particle_volume.hpp) reads every linear FP16 pixel
for uniform scattering, blackout, recovery, absorption, anisotropy and
two surface opacities. It compares with the analytic transmission through
a uniform medium and independent sphere intersections. A blacked-out
beam must produce zero RGB. Recovery must reproduce the lit image exactly.

The timing run alternates clear air and haze with one million fixed spheres,
two moving shadowed Spots and one directional fill. The default 8 px grid has
64 depth slices. GPU timestamps separate both shadow maps, scattering,
integration and the camera draw. The camera includes the final volume lookup.

To test density from the particles themselves, use the same two builds.
Add `--portable` on wgpu to include the editor view.

```bat
node apps/mapgyver/tests/headless/particle-solid.mjs --cloud
target\particle_sphere.exe 90 1 cloud > target\particle_cloud.csv
```

The application check uses green particles and red illumination. It checks
overlap, fade, changes in radius and position, blackout, surface visibility,
history and project reload. The native test moves a single particle through
seven grid positions including the first and last slices and an atlas row
boundary. It reconstructs optical depth from the scattering pass and checks
the individual weights, the sum and every empty cell. The timing pairs keep
height haze enabled and switch particle density off and on. The extra
`density_ms` column measures just the additive draw including its clear.

## Device removal

`invoke-device-removal.ps1` controls a fresh owned test process. It requires an exact live-PID
readiness marker, retains process handles/exit codes and records its result directory under
`target/m034-removal-*`. The historical directory prefix is shared by both source fixtures.
`-SourceKind SharedTexture` selects the original Golden test; `-SourceKind Video` selects
MapGyver's eight-source, both-GPU Video fixture. The default action performs no reset.

The Video test executable requires default features plus `native-qualification`. Build through
the [pinned SDK helper](../../../../tools/mapgyver/ffmpeg/README.md), then stage the compiled
test executable and exact pinned DLLs in an isolated directory. The current prepared executable
and its hash/checks are recorded in the [owning receipt](https://github.com/Golden-Geek/MapGyver2/blob/f06e4f924fd7b0d2c8809232fac5d9ca897cc8fc/docs/progress/evidence/mapgyver-m10-device-preflight-2026-11-09.json).

From the repository root, the prepared no-reset preflight is:

```powershell
./apps/mapgyver/tests/native/invoke-device-removal.ps1 -TestExecutable ./target/mapgyver-m10-device-ready/MapGyverTests.exe -SourceKind Video
```

After software/strict checks and that preflight succeed, the already-authorized genuine test
can run from an elevated Windows PowerShell:

```powershell
./apps/mapgyver/tests/native/invoke-device-removal.ps1 -TestExecutable ./target/mapgyver-m10-device-ready/MapGyverTests.exe -SourceKind Video -AllowDriverReset -UseCurrentToken
```

`-UseCurrentToken` invokes installed DXCap with the caller's token and redirected logs. It
requests no elevation prompt; a standard Windows token is rejected by DXCap. Without this
switch, the controller's existing interactive mode uses `RunAs`. Driver reset reaches other
GPU apps and may briefly blank displays; save their work before running it.

The fixture preserves Playing/Loop settings and exact authored JSON/history across recovery,
then explicitly Pauses before comparing static seek images. Seek itself preserves playback.
A genuine pass requires a changed renderer device generation, restored native hardware/BC
routes, fresh output pixels and complete retirement within the existing five-second shutdown
target. An unaffected adapter supplies healthy-control evidence only. A denied trigger or a
Running label alone cannot qualify recovery.
