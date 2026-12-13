# Particle renderer status

Updated 13 December 2026. The checks below track implementation progress.
Only accepted milestones count toward [MapGyver delivery](mapgyver-status.md).

| Scope | Progress | Accepted |
| --- | --- | --- |
| Particle rendering · M21–M29 | `░░░░░░░░░░` **0%** | 0 / 9 gates |
| Windows startup checks | `██████████` **100%** | 5 / 5 checks |
| Dedicated sprite shader · D3D11 | `██████████` **100%** | 14 / 14 exact image checks |
| Live particle counts · D3D11 | `██████████` **100%** | 4 / 4 short scenes and 5 / 5 controls |
| GPU timing · Windows app | `██████████` **100%** | 4 / 4 short captures |
| Editor rate under load · D3D11 | `██████████` **100%** | 4 / 4 rate transitions in both final runs |
| Particle editor · 720p30 | `██████████` **100%** | 4 / 4 cadence checks |
| Paused Screen · Windows | `██████████` **100%** | 6 / 6 held images matched |
| Restore shadows · Windows | `██████████` **100%** | 6 / 6 restored images matched |
| Shadow depth · D3D11 | `██████████` **100%** | 9 / 9 atlas views |
| Sphere depth · D3D11 | `██████████` **100%** | 16 / 16 views |
| Cube surfaces · D3D11 | `██████████` **100%** | 48 / 48 views |
| Cube silhouettes · Windows | `██████████` **100%** | 30 / 30 views on both backends |
| Sphere specular antialiasing · D3D11 | `██████████` **100%** | 8 / 8 subpixel positions on NVIDIA and Intel |
| Studio materials · Windows | `██████████` **100%** | 4 / 4 authored image runs and two numerical GPU checks |
| Solid fades · D3D11 | `██████████` **100%** | 17 / 17 pixel checks |
| Shadow atlas · Windows | `██████████` **100%** | 30 / 30 lighting states on both backends |
| Contact-hardening shadows · D3D11 | `██████████` **100%** | 4 / 4 near-to-far comparisons on Intel and NVIDIA |
| Thin-caster shadow stability · D3D11 | `██████████` **100%** | 4 / 4 subpixel sweeps on Intel and NVIDIA |
| Omni shadows · Particle Test | `██████████` **100%** | 2 / 2 short 1080p shadowed runs held 60 ticks per second |
| Moving Omni shadows · D3D11 | `██████████` **100%** | 12 / 12 exact lighting restores across three shadow resolutions |
| Clustered lights · D3D11 | `██████████` **100%** | 3 / 3 full-frame comparisons |
| Deferred lighting · D3D11 | `██████████` **100%** | 11 / 11 frames within tolerance |
| Concert · D3D11 | `██████████` **100%** | 3 / 3 short runs with exact blackout recovery |
| Volumetric light · Windows | `██████████` **100%** | 23 / 23 beam checks on both backends |
| Volumetric distance · Windows | `██████████` **100%** | 2 / 2 authored range, fade and reload checks |
| 3D lens flares · Windows | `██████████` **100%** | 25 / 25 authored states on both backends |
| Haze reference · D3D11 | `██████████` **100%** | 7 / 7 full-frame comparisons |
| Particle density · Windows | `██████████` **100%** | 17 / 17 cloud checks on both backends |
| Dense particle haze · Windows | `██████████` **100%** | 10 / 10 authored states on both backends |
| Density reference · D3D11 | `██████████` **100%** | 7 / 7 camera positions |
| Starfield at 1080p60 · ten-minute Windows delivery | `████████░░` **79%** | 28,607 / 36,001 advancing frames reported displayed |
| Dust at 1080p60 · ten-minute Windows delivery | `██████████` **100%** | 36,007 / 36,007 shared and displayed frames with the 30 fps editor |
| Dust at 1080p60 · full acceptance gate | `░░░░░░░░░░` **0%** | 0 / 1 gates |
| Fullscreen Dust · one-minute Windows display check | `██████████` **100%** | 3,601 / 3,601 advancing frames displayed |
| Dust at 1080p60 · one minute | `██████████` **100%** | 3,611 / 3,611 shared frames after 30 seconds of warmup |
| Shared Recorder submissions · Windows | `██████████` **100%** | 2,421 / 2,421 advancing frames in eight short captures |
| Shared 1080p60 delivery · Windows | `█████████░` **88%** | 7 / 8 short takes met cadence and GPU targets |
| Recorder frame ordering | `██████████` **100%** | 2 / 2 clock and queue checks |
| Latest separate-renderer recordings · 1080p60 | `██████████` **100%** | 6 / 6 short takes |
| Latest separate-renderer cadence · 1080p60 | `██░░░░░░░░` **17%** | 1 / 6 short takes met cadence and GPU targets |
| Earlier decoded recordings · 1080p60 | `██████████` **100%** | 6 / 6 short takes decoded |
| Earlier combined delivery · 1080p60 | `██░░░░░░░░` **17%** | 1 / 6 short takes within budget with zero reported repeats and full Preview and Spout submission |
| Sustained 1080p60 | `░░░░░░░░░░` **0%** | 0 / 3 scenes |

## Past

The [GPU study](../architecture/mapgyver-particle-renderer-decision.md) supported
keeping Golden Video. The prototype showed that the cost of small spheres
depended heavily on how many triangles the GPU processed per particle.

## Current

### Desktop rendering feedback

Density now spans **0–2** and Scattering **0–1**. The **Forward
Scattering** label describes when a shaft brightens. Directional
lights skip the haze pass's lighting calculation and their volumetric
controls are disabled. The cloud fixture now checks a one-particle
footprint with Omni lighting and an unlit cloud under Directional light.

The paired Windows checks lit **1,066–1,068** pixels under an Omni
and **4,454** after doubling Cloud Radius. Under a Spot, Height Falloff
reduced the upper sample from **50 to 15** on an 8-bit scale. Raising
Base Height restored it to **50**. Forward Scattering at 0.75 reduced
the side-lit sample from **59 to 26**. The first final wgpu Spot run
lost its preview after reload. The repeat passed all 26 checks.
[Volumetric control evidence](evidence/mapgyver-particle-volume-controls-2026-12-13.json)

The D3D11 reference measured a maximum linear pixel error of
**0.00029** with a distance fade and **0.00042** over an 84-unit
logarithmic grid on Intel and NVIDIA. The cloud dose matched its
reference at four logarithmic slice positions. Both WGSL geometry
variants validated.

D3D11 and wgpu rendered a green Spot **42 units** from the camera
in automatic mode. A **3-unit** limit extinguished the same beam.
A **4-unit fade** reduced the center sample from **56 to 42** on an
8-bit scale. Distance and fade values persisted through manual mode,
automatic mode, save and reload. The Spot fixture passed **29 D3D11**
and **30 wgpu** states. Omni cloud rendering passed **18 D3D11** and
**19 wgpu** states.
[Volumetric distance evidence](evidence/mapgyver-particle-volume-distance-2026-12-13.json)

- [x] Improve dense particle haze and verify height controls in a dense Omni scene.
- [x] Verify automatic distance coverage and an optional fade through ordinary D3D11 and wgpu startup.
- [ ] Measure Omni shadow cost at one million spheres with a moving light.
- [x] Verify scene-light streaks, ghosts and streak glitch controls through ordinary Windows app startup.

[Particle renderer plan](../plan/mapgyver-particle-renderer.md)

In Particle Test at **300,000 sphere slots**, the shadow pass rose
from **0.14–0.30 ms** to **44.56–48.59 ms** when one Omni began
casting shadows. The same light as a Spot took **2.95 ms**, and as
a Directional took **0.51 ms**. Other authored lights stayed active.
The shader now rejects out-of-range and off-face analytic casters
before it can draw a full-face quad for a sphere crossing the near plane.
The sphere depth reference matched both neighboring cube faces, the
near-plane crossing, and the empty off-face case pixel for pixel.

In the matched scene, reauthored through ordinary startup, the shadow
pass fell from **30.32–34.90 ms** to **1.05–1.89 ms** median. Both short
1080p repeats held **60 simulation ticks per second** with zero skipped
slots, and total renderer GPU p95 was **2.49–7.34 ms**. The isolated
one-face probe showed why the cull matters. Its pixel shader invocations
fell from **1.43 billion** to **394,783** at the median of 20 pairs.
[Particle Test Omni evidence](evidence/mapgyver-particle-test-omni-2026-12-13.json)

### Moving Omni shadows

The 1080p D3D11 reference moves one Omni through **one million opaque
spheres**. Each pair uses the same camera and light position with
shadows enabled and disabled. At the default **1024 texels per face**,
the atlas took **3.55 ms** median. The shadowed camera and atlas together
took **5.50 ms** median and **5.72 ms** p95. At **2048 texels per face**,
total GPU p95 was **6.51 ms**. An earlier 512-texel run had spikes in
both arms. The repeat measured **6.47 ms** p95 with shadows enabled.

The fixture records all six face timings and caster bounds. At the
default resolution, each face invokes the vertex shader about
**four million** times before caster rejection. A tighter near-plane
bound produced the same images at 12 sampled poses and no repeatable
GPU gain across the three resolutions. The reference measures camera
and atlas work in isolation.
[Moving Omni evidence](evidence/mapgyver-particle-moving-omni-2026-12-13.json)

All eight Omni ray checks agreed on depth and coverage on Intel and
NVIDIA. Both Windows application backends also passed 30 authored
shadow-atlas states. The separate offset-cylinder depth check exceeded
its tolerance on Intel.
[Ray checks](evidence/mapgyver-particle-moving-omni-2026-12-13.json)

### 3D lens flares

Solid Mesh uses authored light positions and directions to render streaks
and ghosts in the shared HDR camera output. Opaque depth at each source
controls its flare visibility. Streak angle, color spread and glitch are
separate from ghost count, size and spacing. The camera accepts the
first eight active flares in Outliner and Light Group member order.

D3D11 and wgpu each passed **25** authored states. The checks covered
front and rear occluders, ghost placement, blackout, project reload,
two lights in the same frame and a ghost in the Volume Only view. A
separate D3D11 check held the glitch within a show-time phase and
changed it at the next phase.

In an isolated 1080p camera with **one million analytic spheres**, the
D3D11 median was **1.77 ms** with zero flares, **1.82 ms** with one,
and **1.99 ms** with eight across 20 rounds. The paired median cost of
eight flares was **0.22 ms**. Sustained Screen and Recorder delivery with
flares remains open.
[3D lens flare evidence](evidence/mapgyver-particle-lens-flares-2026-12-13.json) ·
[Particle camera architecture](../architecture/mapgyver-particle-media.md#3d-lens-flares)

### Dense particle haze

The density atlas now records how much the particles overlap in each
cell. Scattering smooths crowded cells and limits their optical density
per world unit. **Particle Contribution** scales the result on a **0–1**
slider. The pass uses the existing atlas allocation and skips particle
density work at zero.

In a 1080p reference with **300,000 particles**, **90.3%** of the sampled
central region was above 95% opacity at a contribution of **0.30**. The
new response kept every central sample below that opacity, with a median
of **62.6%**. Median GPU time for density, scattering and camera resolve
was **0.89 ms** in both runs.

D3D11 and wgpu each passed **10** states on a held **300,000-slot**
Box lit by an Omni. The blue background stayed visible at **32, 64 and
96** depth slices. Restoring the original slice count and contribution
restored exact image pixels. Height Falloff cleared the upper sample
while the lower sample stayed dark. The sparse cloud checks and all
11 numerical footprint checks passed.
[Dense haze evidence](evidence/mapgyver-particle-dense-haze-2026-12-13.json)

### Dedicated sprite shader

D3D11 sprite cameras use a dedicated vertex and pixel shader. The
simulation and particle state are shared with the solid modes. The
sprite draw carries position, local coordinates, color and defocus.
MapGyver selects the program when it builds the scene.

| GPU | Blend | General shader median | Dedicated shader median | Timing pairs |
| --- | --- | ---: | ---: | ---: |
| RTX 5080 Laptop GPU | Additive | 3.73 ms | 2.84 ms | 90 |
| RTX 5080 Laptop GPU | Alpha | 3.95 ms | 2.98 ms | 90 |
| Intel Graphics | Additive | 41.76 ms | 41.38 ms | 45 |
| Intel Graphics | Alpha | 43.06 ms | 42.41 ms | 45 |

Each pair drew the same five million fixed 2 px particles into one 1080p
camera. Raw half-float values matched in all seven images on each GPU.
The checks covered additive, alpha, Screen, square particles, velocity
stretch, defocus and panorama seams.

The native app repeated the four short population runs with the dedicated
path. The median main camera draw took **2.91 ms** for additive and
**2.55 ms** for alpha. Total frame time at p95 was **9.09 ms** and **8.05 ms**,
respectively. These app runs used independent seeds and include the
counting passes. Preview and Spout accepted all 1,209 advancing ticks.
Both solid scenes restored their paused shadows exactly.
[Image checks, paired timings and app traces](evidence/mapgyver-particle-sprite-stages-2026-12-12.json)

### Live particle counts

The D3D11 timing trace now measures submitted slots, live particles,
centers in view, births and expirations per pool. Both cameras observe
the same update. Every scene replaced expired particles on each measured
tick. The main view stayed at full population.
[Trace and image results](evidence/mapgyver-particle-population-2026-12-12.json)

| 1080p scene | Advancing ticks | Live and in view | Births and expirations per tick, each | GPU frame p95 | GPU frame p99 |
| --- | ---: | ---: | ---: | ---: | ---: |
| 2 px additive sprites | 305 | 5,000,000 | 38,888–44,087 | 9.07 ms | 9.21 ms |
| 2 px alpha sprites | 301 | 5,000,000 | 39,236–43,967 | 9.09 ms | 9.30 ms |
| 5 px opaque spheres | 301 | 1,000,000 | 7,703–8,845 | 5.55 ms | 5.62 ms |
| 5 px fading spheres with density | 301 | 1,000,000 | 7,726–8,861 | 10.62 ms | 10.64 ms |

- [x] Match five paused resets to independent Screen captures. The empty
  case stayed clear. The partial reset drew 26 particles. Off-screen and
  transparent particles remained alive with no visible pixels. The
  1,000,001-slot reset split 321 live particles across two unequal pools.
- [x] Replay 24,770 GPU intervals. Preview and Spout accepted all 1,208
  advancing ticks. No scheduler slots or sender frame numbers were missing.
  The editor drew 604 times and saw about 3.46 million sprites or 693,000
  spheres when it redrew.
- [x] Check readback after GPU completion. The native test reused bounded
  query slots and associated results with their own dispatches after
  simulated diagnostic failures.

Projected centers require positive size and opacity. Overlap, occlusion
and final pixel coverage are checked separately. Timings include the
diagnostic passes. A five-million-particle count cost 0.53 ms per main-view
draw at the median. Each run covered about five seconds in a development
build with the independent 720p30 editor, fixed light positions and recording
off. Sustained delivery with recording remains open.

### Screen recording under load

The normal Recorder wrote six 1080p60 H.264 takes from the mapped Screen
with Preview, Spout and the independent particle editor active. All
3,228 frames decoded with particle content. Five takes repeated source
frames, including the second Starfield run.
[Short recording trials and trace replay](evidence/mapgyver-particle-recording-2026-12-12.json)

| Scene | Decoded frames | Recorder repeats | Shared Preview and Spout ticks | GPU frame p95 | GPU frame p99 |
| --- | ---: | ---: | ---: | ---: | ---: |
| Starfield, first run | 534 | 0 | 301 / 301 | 13.77 ms | 13.98 ms |
| Starfield, second run | 546 | 70 | 191 / 302 | 18.42 ms | 18.69 ms |
| Dust, first run | 537 | 111 | 296 / 303 | 16.30 ms | 16.55 ms |
| Dust, second run | 541 | 40 | 175 / 288 | 19.91 ms | 24.77 ms |
| Opaque spheres | 535 | 29 | 293 / 301 | 14.79 ms | 16.69 ms |
| Fading spheres with density | 535 | 272 | 75 / 151 | 34.75 ms | 35.74 ms |

The app used the CPU H.264 encoder on Windows. The trace covers five
seconds of the take and includes the count passes. It identifies the
simulation, Preview and Spout submissions. The tested Recorder has a
separate render path. A shared Screen frame and matching Recorder
identity still need verification. The count and shadow checks stay at
the authored quality throughout. Both solid scenes restored shadows
exactly after the take.

### Shared Windows Recorder

The live Recorder carries the output ID, plan and GPU submission of each
readback through the encoder queue. When native diagnostics are enabled,
the take manifest records this source against each encoder input ordinal.
The qualification script joins the timeline to Preview and Spout
submissions and checks every decoded frame timestamp.

Preview, Spout and Recorder shared all **2,421** measured advancing
submissions across two runs of each scene. The eight takes decoded
4,528 frames. Concert's first take repeated its final frame. The
repeat run passed all four scenes. The Recorder submitted each
measured advancing tick once. The counted population and the 720p30
editor held throughout the measured windows.
[Shared delivery evidence](evidence/mapgyver-particle-shared-delivery-2026-12-13.json)

| 1080p60 scene | Shared advancing frames | Repeats across both takes | GPU frame p95 | GPU frame p99 |
| --- | ---: | ---: | ---: | ---: |
| Starfield, five million additive quads | 605 / 605 | 0 | 8.56–8.65 ms | 8.70–8.75 ms |
| Dust, five million alpha quads | 606 / 606 | 0 | 8.57–8.66 ms | 8.77–8.81 ms |
| Concert, one million lit spheres | 604 / 604 | 1 | 5.91–6.42 ms | 6.11–6.59 ms |
| Fading spheres with particle density | 606 / 606 | 0 | 11.40–12.74 ms | 11.55–13.14 ms |

After a 30-second warmup, Dust held five million live centers in view
across a 60.17-second interval at 60 fps. Preview, Spout and Recorder
shared all **3,611** advancing frames. The editor drew 1,806 times.
The full take decoded **5,476 frames** with no repeats. The GPU measured
**8.51 ms p95** and **9.61 ms p99**. Physical scanout and the full
ten-minute workloads remain open.

The sustained verifier indexes the raw trace by ranges of 1,024
submissions and checks the same passes, timings, population and
delivery for every frame. It reads the live trace tail for interval
markers and streams the independent pixel decode. The stock release
opens Preview and the Particle Editor through Windows accessibility.
The stock release completed a **600.10-second** Dust measurement after
30 seconds of warmup. It held five million live centers in view on every
advancing frame. Its cadence averaged **57.25 fps** and skipped **1,652**
scheduled slots. Preview, Spout and Recorder shared 34,207 of the
34,355 advancing frames. The whole take decoded 37,875 frames and
repeated **1,788**. The Recorder queue discarded no frames.
[Ten-minute Dust evidence](evidence/mapgyver-particle-sustained-dust-2026-12-13.json)

GPU frame time met both percentile budgets at **14.71 ms p95** and
**15.66 ms p99**. The worst frame took **574.96 ms**. The slowest
submissions spent most of that time between sprite and counting
markers. Preview reported 79 busy attempts and Recorder readback
reported 136. The trace locates these stalls in time. Their cause
and physical scanout remain open.

### Fullscreen Windows delivery

The release fixture can send the authored Screen to the connected
1920 × 1080 display on the rendering adapter. It checks the owned
fullscreen window's bounds and samples desktop pixels. For frame
timing, it joins the pinned PresentMon collector's display events to
native Present calls by process, swap-chain interface and QPC interval.
The GPU trace links each Screen conversion to the composition write
that supplied its pixels. The same link identifies fresh content when
a busy Screen is serviced by a later retry.
[PresentMon 2.6.0 CSV fields](https://github.com/GameTechDev/PresentMon/blob/v2.6.0/README-ConsoleApplication.md)

After a 30-second warmup, fullscreen Dust shared all **3,601** advancing
frames across Preview, Screen and Recorder over one minute at **60 fps**.
All frames held five million live centers in view. Windows reported
hardware independent flip for every Screen frame. **2,647** arrived
via a Screen retry that used the texture written by the original batch.
There were no dropped, duplicate or reordered Screen frames in the
trace. Display intervals reached **16.73 ms p99**. The editor drew
1,801 times at 720p. Including the Screen retries, the renderer used
**8.30 ms p95** and **8.50 ms p99** of GPU time.

The H.264 take decoded all **5,466** frames at the expected timestamps
with zero repeats. The Recorder manifest matched every measured frame
to the same renderer submission. Independent capture of individual
frames at the display output and the ten-minute tests remain open.
[Fullscreen Dust evidence](evidence/mapgyver-particle-fullscreen-dust-2026-12-13.json)

### Ten-minute fullscreen Dust

With the desktop reference taken before warmup, the release held
**five million visible 2 px Dust quads at 60 fps for 600.10 seconds**.
Windows reported all **36,007** advancing frames displayed in order.
Preview and Recorder matched every frame. The 720p editor drew
**18,003** frames, with two live ticks between every editor draw.
The H.264 take decoded all **37,826** frames with zero repeats.
Including Screen retries, the renderer used **8.37 ms p95** and
**8.61 ms p99** of GPU time. All Windows fixture checks passed.
Independent display-output capture remains open.
[Corrected ten-minute evidence](evidence/mapgyver-particle-fullscreen-dust-qualified-windows-2026-12-13.json)

The earlier release run held **five million visible 2 px Dust quads** for
**600.08 seconds** after warmup. Preview, the fullscreen Screen and
Recorder shared all **36,006** advancing frames. Windows reported
hardware independent flip for every Screen frame, with zero dropped
or duplicate frame identities. Each Screen Present reused the exact
composition written for its tick. The H.264 take decoded all **37,873**
frames at the expected timestamps, with zero repeats and no Recorder
queue drops. Including Screen retries, renderer GPU time was
**8.93 ms p95**, **9.23 ms p99** and **10.03 ms maximum**.

The editor drew **17,943 of 18,003** expected frames at 720p. Two
Screen presentation gaps coincided with the desktop reference
capture just before the measured window. The editor stepped down
to 20 fps and returned to 30 fps about six seconds later. The
fixture now takes the desktop reference before warmup. A one-minute
repeat then drew the editor every second tick and displayed all
3,601 advancing frames. The take decoded 5,421 frames with zero
repeats. Exact 30 fps for the full measurement and independent
display-output capture remain open.
[Ten-minute fullscreen evidence](evidence/mapgyver-particle-fullscreen-dust-sustained-2026-12-13.json)

### Ten-minute fullscreen Starfield

The release held **five million visible 2 px additive quads** for
**600 seconds** with live renewal. All **36,001** simulation frames
had valid GPU timing and there were zero skipped simulation slots.
Including Screen retries, the renderer used **9.53 ms p95** and
**10.01 ms p99** of GPU time. The 720p editor drew **17,752** frames.
The H.264 take decoded all **37,829** frames at the expected timestamps.
The Recorder timeline reported **seven repeated submissions**. Independent
decoding found zero identical neighboring images. The timeline matched
**28,600** frames to the Windows display events.

Windows reported **17,357** frames displayed by hardware independent
flip and **11,250** by composed flip. All **7,377** reported drops
occurred in composed flip. The switch to sustained composed flip
occurred about **289 seconds** into the recovered interval. The longest
gap between Windows display events was **6.85 seconds**. The cause of
the change in presentation mode remains open.

The final desktop sample failed the Screen ownership check. The
analysis used a fixed 600-second native schedule window after the
first recorded submission and the 30-second warmup. The fixture now
saves the live interval before the final screenshot and records the
presentation mode on each matched Screen frame. Sustained Starfield
delivery and independent display-output capture remain open.
[Ten-minute Starfield evidence](evidence/mapgyver-particle-fullscreen-starfield-2026-12-13.json)

### GPU contention during Dust

The release fixture can now collect per-process Windows GPU engine
usage and NVIDIA clocks, power and slowdown flags alongside the native
trace. The timed capture ends promptly if its host exits.

A repeat of the five-million-quad workload captured **5,821** advancing
GPU intervals before the host exited. The same 3D engine was serving a
second MapGyver process. Its usage peaked at **82.01%**. Each row groups
one-second Windows samples by the load from other processes.

| Other processes' 3D engine usage | Samples with a frame ≥16.67 ms | Frames ≥16.67 ms | Longest GPU interval |
| --- | ---: | ---: | ---: |
| Below 50% | 5 / 20 | 49 | 90.51 ms |
| At least 50% | 143 / 143 | 3,169 | 101.58 ms |

The adapter reported 59–62 °C and zero thermal slowdown or hardware
power brake flags in these samples. NVIDIA reported its software power
cap in both groups. The earlier 574.96 ms interval had no adapter
telemetry. The quiet control exited during warmup, so sustained
delivery and physical scanout remain open.
[GPU contention evidence](evidence/mapgyver-particle-gpu-contention-2026-12-13.json)

### Studio materials

The Ambient Light parameter now scales an HDR studio environment.
Polished surfaces retain more of its directional contrast. Rougher
surfaces reflect a broader area. Metal tints the reflection with its
base color. Dielectric materials retain a diffuse fill. The HLSL and
WGSL shaders evaluate the same fitted GGX response in the existing
passes.

The D3D11 shader matched the numerically integrated GGX filter bands to
**0.0011** maximum absolute error on Intel and NVIDIA. The integrated
BRDF fit reached **0.078** maximum and **0.0095** mean absolute error
across the sampled roughness and viewing angles. Both shading paths passed the polished metal, rough metal, diffuse fill, zero ambient
and exact restoration of the sampled polished pixels on D3D11 and wgpu.
Holding geometry and
lighting fixed, the polished highlight reached 227 on the decoded
image. Increasing roughness to 1 reduced it to 147. All material
states covered the same 1,288 pixels. Both backends passed the deferred
shadow atlas, transparency, light group and project reload checks.
[Studio material evidence](evidence/mapgyver-particle-studio-2026-12-13.json)

| 1080p camera with one million spheres | Earlier shader median, two runs | Filtered shader median |
| --- | ---: | ---: |
| Forward | 6.73–6.74 ms | 7.21 ms |
| Deferred | 2.28–2.34 ms | 2.36 ms |

Each run timed 45 samples per path with two moving Spot shadows and
directional fill. The timing covers the isolated raster workload. The
deferred path is the normal choice at this opaque population. M25 still
needs moving specular edge checks and the remaining material and
transparency work.

### Sphere specular antialiasing

The sphere shader widens the GGX highlight according to how much the
surface normal changes within a pixel. Forward and deferred shading
use the same variance. The deferred path carries it in the existing
surface attributes. [Projected-space specular filtering](https://www.jcgt.org/published/0010/02/02/)

Moving a polished 8 px sphere across one pixel reduced its normalized
brightness swing by about **24×** across eight positions on D3D11.
Coverage matched at every position on NVIDIA and Intel. Forward and
deferred integrated radiance differed by at most **0.75%** on NVIDIA.
In the isolated 1080p test with one million spheres and two moving
shadowed Spots, the camera draw took **2.28 ms** at the median in
deferred shading. The portable particle suite passed **36** tests,
including shader validation. A matching portable subpixel image
capture remains open.
[Specular antialiasing evidence](evidence/mapgyver-particle-specular-aa-2026-12-13.json)

### Recorder frame ordering

Real-time takes queue fresh readbacks in capture order. A single
1080p60 track has about 33 ms of readback headroom. It writes the take
at the original constant frame rate and uses the stop time to finish
the last slots. The pending queue has a 64 MiB limit. The take manifest
counts frames received, frames discarded under queue pressure and
repeats of the last frame. Two locked tests exercised irregular arrivals,
stop and queue overflow. The full Recorder startup test also passed
four codecs, virtual audio, simultaneous tracks and frame-perfect
capture. [Recorder results](evidence/mapgyver-particle-recorder-cadence-2026-12-13.json)

| Scene | Decoded frames | Readbacks received | Repeats | Preview and Spout ticks | GPU frame p95 | GPU frame p99 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Concert | 663 | 663 | 0 | 302 / 302 | 6.14 ms | 6.86 ms |
| Concert, repeat | 679 | 678 | 1 | 302 / 302 | 10.48 ms | 11.32 ms |
| Starfield | 534 | 530 | 4 | 302 / 302 | 14.05 ms | 14.46 ms |
| Starfield, repeat | 533 | 528 | 5 | 300 / 300 | 11.10 ms | 12.07 ms |
| Dust | 533 | 531 | 2 | 300 / 302 | 12.00 ms | 13.06 ms |
| Fading spheres with density | 546 | 322 | 224 | 142 / 209 | 34.55 ms | 36.11 ms |

The app encoded every readback that reached the queue. Both Concert
takes decoded blackouts with lit frames on either side. Both Starfield
runs throttled the editor. Dust also missed two slots at the Screen.
The density run exceeded the GPU budget. These short captures used the
Windows Recorder's separate render path. Qualification still needs
the Screen and Recorder to deliver the same frame identity.

### Editor cadence

The independent particle camera now draws at **1280 × 720 and 30 fps**
on D3D11 and wgpu. It reuses its image between updates. The simulation,
main camera and shared shadows keep the show's rate. A new plan or a seek
refreshes the editor immediately.
[Timing and image checks](evidence/mapgyver-particle-editor-2026-12-12.json)

The Windows app ran the same four scenes as the [first capture](#gpu-time-in-the-app)
with the larger editor. Times below are GPU milliseconds. The first two
columns average editor work across all advancing ticks. The next two show
the median cost of the entire frame on ticks that drew or reused the editor.

| Scene | Editor 450p60 | Editor 720p30 | Frame with redraw | Frame with reuse | Frame p95 | Frame p99 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 5M additive sprites | 2.51 | 1.23 | 6.03 | 3.73 | 6.76 | 6.80 |
| 5M alpha sprites | 2.51 | 1.24 | 6.07 | 3.69 | 6.75 | 6.77 |
| 1M opaque spheres | 0.64 | 0.54 | 5.14 | 4.05 | 5.74 | 5.86 |
| 1M fading spheres with density | 2.29 | 1.45 | 9.62 | 6.61 | 9.76 | 9.84 |

- [x] Match 19,357 GPU intervals to 1,210 advancing ticks. The Window and
  Spout Screen accepted every tick. No scheduler slots or sender frame
  numbers were missing. All 605 editor redraws ran two ticks apart within
  their scenes. The editor skipped its volume passes on intervening ticks.
- [x] Replay the four traces and reproduce every reported timing. Average
  frame cost fell from 6.21 to 4.97 ms for additive sprites, 6.29 to 4.95 ms
  for alpha sprites and 8.65 to 7.83 ms with density. Opaque spheres rose
  from **4.12 to 4.44 ms**. Both sphere scenes took longer at p95. These
  were separate launches with different particle seeds. GPU clocks could vary.
- [x] Check the independent 720p camera alongside 1080p output on Windows
  wgpu. The timing table covers D3D11 only.
- [x] Step the Windows D3D11 editor down to 20 and 15 fps under load and
  recover one step at a time. The viewport displayed 30, 20, 15, 20 and
  30 fps. The same five buffers stayed live throughout the test.
- [ ] Check that the Screen and recording keep full quality through the
  rate changes and during a sustained take.

The pressure fixture temporarily increased Starfield sprites from 2 px
to 16 px. The main camera kept its 1080p extent and 60 Hz target. At 15 fps
the editor reduced its draws while the oversized scene still missed live
ticks. After returning to 2 px, the editor drew every third tick at 20 fps
and every second tick at 30 fps. Both output APIs accepted all **612**
advancing ticks in the two final measured windows.

The pressure test also exposed uneven births after recovery. With two
emitters at different lifetimes, the previous age calculation clustered
births near the start of the tick when only the first tickets fit. In that
run 37 measured ticks had no births. The new shader spreads successful
births across the whole step. Both final runs held five million live
centers in view and replaced particles on every measured tick.

The recorded cloud test held the editor at one draw every four scheduled
ticks. The 1080p H.264 take decoded all 530 frames and reported 158 repeats.
GPU frame time was **21.47 ms** at p95 and **24.40 ms** at p99. Compared with
the earlier short cloud take, p95 fell from 34.75 ms and repeats fell from
272. The comparison spans separate launches and includes the birth change.
The Screen and Recorder still missed their delivery targets.
[Pressure traces and recording check](evidence/mapgyver-particle-editor-pressure-2026-12-12.json)

### Shadow depth

The atlas now stores depth in two half-float channels with a signed
correction. It uses the same memory as before. Analytic spheres and cubes
use linear depth to select the closest caster across the light's range.
[Depth and paused image results](evidence/mapgyver-particle-shadow-depth-2026-12-12.json)

- [x] Compare sphere, sharp cube and rounded cube shadows under a Directional,
  a Spot and a distant Omni face. Coverage matched the ray reference in all
  nine light views. Across 9,900 covered pixels, decoded atlas depth differed
  from the depth buffer by at most 0.00000009 of the light's range.
- [x] Hold a 1080p Screen still in three fresh launches each with opaque
  spheres and fading spheres with density. All six held images matched.
  Each launch kept its simulation buffer and elapsed time fixed while
  paused. Together they covered 2,715 paused frames.
- [x] Restore shadows without changing a pixel. All six first restores and
  eight additional restores matched the original Screen images exactly.
- [x] Check the default one-texel filter against the previous filter under
  two moving Spots. Eight 1080p frames matched coverage. At most 25 pixels
  changed in a frame, with at most seven above the 0.005 error threshold.

Only one of six first restores matched in the earlier depth run. Comparing
pass outputs showed identical particle data, shadow maps and surface
buffers. The first differences appeared in lighting, at the edge of a
shadow. Keeping the depth comparison in a fixed arithmetic order on D3D11
resolved the mismatch. The default filter now reads nine texels instead of
16 on both backends. In 90 paired D3D11 draws of one million spheres, the
median camera pass went from 2.05 to 2.01 ms. The two shadows and camera
together went from 3.48 to 3.45 ms.

The six app runs used a 720p30 editor, fixed lights and no recording.
The Window and Spout Screen accepted all 1,813 advancing ticks. GPU frame
time at p95 ranged from 4.74 to 5.86 ms for opaque spheres and from 10.29
to 12.86 ms with density. These short runs include variation in system
load. They do not establish a sustained frame rate.
[Paused images, pass comparisons and paired timings](evidence/mapgyver-particle-shadow-stability-2026-12-12.json)

### GPU time in the app

The Windows app now measures individual GPU passes on demand.
[Capture instructions](../architecture/mapgyver-particle-media.md#native-gpu-pass-timing) ·
[Timings and image checks](evidence/mapgyver-particle-gpu-passes-2026-12-12.json)

The first capture ran four scenes on the RTX 5080 Laptop GPU in a development
build. Each scene used a 1920 × 1080 orthographic camera, Preview,
a mapped Spout Screen and an independent 800 × 450 editor camera.
The editor drew on every tick.
Each sample covers about five seconds after three seconds of warmup.
The table gives GPU time in milliseconds. Simulation, shadow and view
columns show medians. Frame times include composition and output work.

| Scene | Ticks | Simulation | Shadows | Main view | Editor | Frame p50 | Frame p95 | Frame p99 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 5M additive sprites | 302 | 0.83 | — | 2.54 | 2.52 | 6.07 | 6.76 | 6.78 |
| 5M alpha sprites | 301 | 1.19 | — | 2.52 | 2.49 | 6.18 | 6.80 | 6.83 |
| 1M opaque spheres | 300 | 0.22 | 1.15 | 1.92 | 0.64 | 4.13 | 4.33 | 4.41 |
| 1M fading spheres with density | 303 | 0.17 | 1.37 | 4.84 | 2.38 | 8.98 | 9.21 | 9.29 |

The smaller editor camera took nearly as long as the main camera for
sprites. Both drew all five pools. The [720p30 comparison](#editor-cadence)
measures the cost of rendering that second view less often.

- [x] Collect 21,111 GPU intervals across 1,206 advancing ticks. Every
  pool stepped once per tick. The Window and Spout sender accepted all
  1,206 submissions. All four Screen image pairs showed motion.
- [x] Check query exhaustion on D3D11. The renderer reported 105 requested
  intervals and 96 recorded, then collected two and zero on subsequent
  submissions. A completion from another device released no samples.
- [x] Share one atlas between cameras for two fixed Spots, an unshadowed
  fill and haze. Turning shadows off brightened 787,902 Screen pixels
  for opaque spheres and 835,031 with density.
- [x] Capture the same paused image twice. Both scenes matched exactly.
- [x] Restore shadows without changing a pixel. The first timing capture
  changed one pixel in each scene. The [repeat runs](#shadow-depth)
  passed after the depth comparison changed.

The first captures describe submitted capacity. Later runs measured live
and in-view counts on D3D11. The Concert fixture covers short moving-light
and blackout runs. Sustained release performance,
recording, physical display timing and portable GPU pass timing remain open.

### Sharp and rounded cubes

**Cube** now uses four vertices per particle in the camera and shadow
passes. Set **Cube Roundness** to control the bevel. It runs from sharp
edges at zero to a sphere at one. **Faceted Cube** keeps a polygonal bevel.
[Shape controls](../architecture/mapgyver-particle-media.md#solid-mesh-rendering)

- [x] Compare sharp and rounded cubes to a double-precision reference.
  All 48 views matched coverage at every pixel. Maximum absolute depth
  error was below 0.0000042. The checks include a camera inside the cube,
  near-plane crossings, immersive seams, three light views and eight poses
  per shape with a camera moving in eighth-pixel steps.
- [x] Read surface positions and normals from all 42 camera frames before
  lighting. Position error stayed below 0.274% of the half-width, even on
  a single-pixel cube. The distance between unit normals stayed below 0.00134.
- [x] Rotate the cube through a quarter turn at four bevel settings in the
  running application. Check the faceted silhouette and switch back.
  D3D11 and wgpu gave identical coverage counts in all 30 views. The
  difference from the calculated projected area stayed below 1.23%.
- [x] Cast a shadow from a rounded cube onto a second cube. On both
  backends the receiver's red level fell from 145 to zero, rose to 105
  at half opacity and returned to 145 when the caster moved away.
- [x] Check that the editor, output and both shadow tiles use four vertices
  per particle and share the same five simulation pools.

The RTX 5080 Laptop GPU drew one million fixed opaque cubes with 4.8 px
edges, a 1920 × 1080 camera and a 512 × 512 directional shadow. Both paths
used deferred lighting. The rounded mesh uses a faceted approximation of
the bevel. The new path computes the curved surface at the pixel.

| D3D11 draw times in ms | Indexed median | Analytic median | Analytic p95 |
| --- | ---: | ---: | ---: |
| Sharp cube shadow | 3.10 | 0.67 | 0.89 |
| Sharp cube camera | 4.49 | 1.91 | 2.52 |
| Sharp cube total | **7.58** | **2.58** | **3.41** |
| Rounded cube shadow | 18.39 | 0.63 | 0.68 |
| Rounded cube camera | 17.74 | 1.83 | 2.04 |
| Rounded cube total | **36.04** | **2.46** | **2.74** |

Each shape ran for 90 pairs with alternating draw order after six warmup
pairs. Times exclude simulation, the editor, Preview, Screen and recording.
Moving contacts, shadow edges and larger footprints still need review.

D3D11 uses separate sphere and cube shaders. The portable backend shares
one analytic shader. The D3D11 sphere comparison used one million spheres
and two moving shadowed Spots. All eight frames matched the shared shader
at every pixel in two runs. The dedicated shader saved 0.12 ms and 0.10 ms
at the median over 90 pairs each. Both variants exceeded 16.67 ms early
in the first run. The repeat peaked at 5.52 ms for the dedicated shader
and 5.65 ms for the shared shader. The cause of the spikes remains open.
Both runs are in the results.

The separate cloud regression with the dedicated sphere shader took
5.17 ms at the median and 7.05 ms at p95. All sphere, opacity, haze and
particle density references passed. Both application builds also passed
the five-pool editor and live birth checks.
[Raw samples and image checks](evidence/mapgyver-particle-boxes-2026-12-12.json)

### Particle density

Enable **Particles → Volumetric Light** in Solid Mesh mode and raise
**Particle Contribution**. Set **Density** to zero for clear air outside
the cloud. **Cloud Radius** scales the footprint. **Volume Only** hides the
solids and skips their shadow maps. The cloud does not cast its own shadow.
[Controls and rendering](../architecture/mapgyver-particle-media.md#volumetric-light)

- [x] On Windows D3D11 and wgpu, light green particles with a red light.
  The center red level rose from 142 for one particle to 174 for two. Fading
  the second to half opacity gave 162. Removing it restored 142.
- [x] Move the cloud, double its radius, black out the light, restore the
  surfaces, undo, redo and reopen the project. Verify a blue cloud with a
  perspective camera on both backends and in the independent wgpu editor.
- [x] Check that the editor and output both read all five simulation pools.
  Zero contribution skips the extra texture and draw. Volume Only also
  skips surface lighting and transparency draws.
- [x] Move a subcell particle through seven positions in the D3D11 grid.
  Test the first slice, the last slice and both sides of an atlas row
  boundary. The largest error in optical depth was below 0.000024 per cell.
  Every cell outside the expected footprint stayed empty.

The RTX 5080 Laptop GPU drew one million fixed opaque 4.8 px spheres at
1920 × 1080 with two moving shadowed Spots, directional fill and height
haze. The extra density texture used 15.8 MiB. Particle density changed
all 1,850,202 opaque pixels and 71,494 background pixels. All 140,112
pixels beyond the reach of the two filters matched the haze control exactly.

| D3D11 draw times in ms | Median | p95 | p99 |
| --- | ---: | ---: | ---: |
| Camera, shadows and height haze | 4.10 | 5.41 | 5.49 |
| Particle density draw alone | 0.80 | 1.11 | 1.12 |
| Camera, shadows, height haze and particles in the medium | 4.91 | 6.60 | 6.63 |
| Added time per pair | 0.82 | 1.14 | 1.53 |

These are 90 pairs with alternating draw order after six warmup pairs.
Timings exclude simulation, the editor, Preview, Screen and recording.
Each particle deposits its thickness in two adjacent depth samples.
Large clouds and thin occluders still need review in motion.
[Raw samples and image checks](evidence/mapgyver-particle-density-2026-12-12.json)

### Concert moving lights

Two shadowed Spots orbit over one million live 5 px spheres, with unshadowed
fill and height haze. The Windows D3D11 app accepted all **904** advancing
ticks at Preview and Spout across three short captures. At 1080p the GPU
frame time at p95 ranged from **5.21 to 5.69 ms**, including the population
counting passes. Each run measured about five seconds with both Spots lit.
[Concert frames and trace replay](evidence/mapgyver-particle-concert-2026-12-12.json)

- [x] Observe the advancing orbit through ordinary automation. Compare
  two fixed poses with the simulation held. Across the three runs, at
  least 89,935 pixels showed shaft light in open air at the first pose
  and at least 27,564 at the second. The shaft mask moved across at least
  96,050 pixels.
- [x] Black out the rig with one folder edit. The live and held Screen
  captures went fully black. The live simulation retained its buffer and
  accepted both Spot shadow views again when the lights returned.
- [x] Restore haze, shadows and the rig while paused. Every original
  pixel returned in all three runs. With the earlier build the inherited
  enable switch returned the held phase to zero. Restoring it changed
  1,077,497 pixels. The animation now reads the local speed setting.
- [x] Decode the blackout in the 1080p60 H.264 take. The output contained
  **48 consecutive black frames** between lit sections. The Recorder
  reported **10 repeated frames** across the 662-frame take.

Sustained recording, shared frame identity and physical Screen delivery
remain open. The Golden snapshot change is local to this checkout.

#### Concert fullscreen rehearsal

A six-second development-build rehearsal held **one million visible
5 px spheres** with both Spot shadows, Directional fill and haze at
1080p60. Windows reported all **361 advancing frames** displayed with
no drops. Preview shared the same frames, and the 720p editor drew
every second tick. Renderer GPU time including Screen Presents was
**4.99 ms p95** and **5.26 ms p99**.

The fixture uses the current Directional fill parameter schema. The
live and paused captures went fully black and the paused image
restored exactly.

A subsequent **12-second release smoke take** shared all **721
advancing frames** across Preview, fullscreen Screen and Recorder.
The 720p editor drew 360 frames. Renderer GPU p95 was **5.72 ms**.
The H.264 recording decoded all 1,582 frames, including a 50-frame
blackout, with zero repeated renderer submissions. The trace now
follows the image back to its composition when the Screen accepts
it on a later Present. Sustained qualification remains open.

With the bundled FFmpeg executable staged, a **20-second release
smoke take** shared all **1,202 advancing frames** and decoded all
**2,271 H.264 frames**. No submissions repeated during measurement.
The take had one repeat after the interval. The fixture reports it
in the take totals and scores repeats within the measured interval.
[Fullscreen rehearsal and release smoke evidence](evidence/mapgyver-particle-concert-fullscreen-preflight-2026-12-13.json)

The first sustained release attempt ended after **545.83 seconds
of native tracing** when the application exited. The Recorder had
not saved its take. The fixture now saves the starting checkpoint
as soon as measurement begins.
[Interrupted capture](evidence/mapgyver-particle-concert-fullscreen-interrupted-2026-12-13.json)

### Ten-minute fullscreen Concert

The release retry measured **600.07 seconds** after warmup. Renderer
GPU time was **6.13 ms p95** and **6.65 ms p99**. Windows reported
**35,877 of 35,943 advancing frames** displayed. All 38 reported drops
occurred in composed flip, and 28 advancing frames had no Screen
acceptance. Seven simulation submissions ran at 15 Hz.

The software H.264 queue filled about **376 seconds** into the measured
interval. Recorder stopped at **24,375 frames**, reported 83 repeats
and produced a partial take. The retry used the PATH FFmpeg encoder.
The ten-minute delivery gate remains open.
[Sustained Concert evidence](evidence/mapgyver-particle-concert-fullscreen-sustained-2026-12-13.json)

### Volumetric light

Enable **Particles → Volumetric Light** in Solid Mesh mode to see light
shafts. Each camera samples height haze along its own rays. Both cameras
share the scene's lights, shadow atlas and particle pools.
[Controls and rendering](../architecture/mapgyver-particle-media.md#volumetric-light)

- [x] On D3D11 and wgpu, shine a red Spot across the camera. The center
  red level was 59 with the beam open, 41 through a half-opacity sphere
  and zero behind an opaque sphere. Moving the sphere restored 59.
- [x] Check a blue beam at 4 px and 96 slices with a cube blocker, turn it
  away and switch to green with a perspective lens at 12 px and 32 slices.
  Verify falloff, beam controls, undo, redo and project reload.
- [x] Count five simulation pools, one shared shadow atlas and separate
  grids for the editor and output in the compiled plan. The independent
  wgpu editor also showed the green beam.
- [x] Compare every linear RGBA channel in seven 1080p D3D11 frames
  against the expected transmission through uniform haze. The largest
  error was below 0.00078, including the fading sphere. A single blackout
  draw returned zero RGB throughout. Recovery reproduced the lit frame exactly.

The RTX 5080 Laptop GPU drew one million fixed opaque 4.8 px spheres at
1920 × 1080 with two moving shadowed Spots and one fill light. The grid
used 240 × 135 tiles and 64 slices. The two half-precision atlases occupied
31.6 MiB together. The test confirmed a color change on all 1,850,202
opaque pixels and visible haze in the remaining 223,398 pixels.

| D3D11 draw times in ms | Median | p95 | p99 |
| --- | ---: | ---: | ---: |
| Camera and shadows in clear air | 3.56 | 4.82 | 4.84 |
| Scattering and integration alone | 0.40 | 0.55 | 0.55 |
| Camera, shadows and haze | 4.01 | 5.43 | 5.44 |
| Added time per pair, including final composition | 0.45 | 0.64 | 0.84 |

These are 90 pairs with alternating draw order after six warmup pairs.
Timings exclude simulation, the editor, Preview, Screen and recording.
This comparison kept Particle Contribution at zero.
[Raw samples and image checks](evidence/mapgyver-particle-volume-2026-12-12.json)

### Deferred lighting

The camera now finds the nearest opaque surface across all pools before
lighting it. This saves the most work where many particles and lights overlap.
Fading particles still use the opaque depth for occlusion.

- [x] Compare three 32-light scenes and eight positions of two moving Spots.
  Coverage matched across all 22,809,600 pixels. Packing surface directions
  changed some colors. In the eight shadowed frames, 132 pixels exceeded
  0.005 normalized RGB error. The peak was 0.04541.
- [x] Check opaque and fading layers in different orders on wgpu with DX12.
  Reject conflicting inputs and plans one byte below the surface budget.
- [x] Run both lighting paths through Windows D3D11 and wgpu startup. Both
  passed all 24 shadow states, intersecting spheres, fades and project reload.
  Both also passed the five-pool editor and live birth checks.

The RTX 5080 Laptop GPU drew one million fixed opaque 4.8 px spheres at
1920 × 1080. Each row gives D3D11 GPU milliseconds from 90 pairs with
alternating draw order. Only the last row includes shadow map draws.

| Lights and draws | Forward median | Deferred median | Deferred p95 | Deferred p99 |
| --- | ---: | ---: | ---: | ---: |
| 31 local Omnis and one directional fill | 3.30 | 1.68 | 1.71 | 1.78 |
| 32 narrow Spots | 1.86 | 1.67 | 1.98 | 2.00 |
| 32 overlapping Omnis | 21.54 | 3.36 | 3.39 | 3.39 |
| Two shadowed Spots and fill, camera only | 6.81 | 2.68 | 2.69 | 2.72 |
| Same camera and two 1024 px shadows | 8.72 | 4.59 | 4.61 | 4.65 |

With the moving Spots, the camera cost rose from 0.17 to 0.22 ms at 32,768
spheres and fell from 0.63 to 0.51 ms at 131,072. This sets the initial
capacity cutoff. Sparse scenes with a large capacity still pay for the extra
pass and 63.3 MiB of surface storage at 1080p. These runs exclude simulation,
haze, editor, Preview, Screen and recording.
[Paired samples and image errors](evidence/mapgyver-particle-deferred-2026-12-12.json)

### Clustered lights

The renderer now skips lights that cannot reach a surface. All cameras
and pools share a 3D grid for scenes with at least four local lights.
Moving lights update it with the same transforms used for their shadows.

- [x] Compare every FP16 channel with direct lighting on D3D11. All
  6,220,800 pixels matched across three 1920 × 1080 frames.
- [x] Check the last of 32 lights in isolation. D3D11 and wgpu both returned RGB
  (124, 1, 0) for the red Spot alone and in slot 32. Moving it outside
  its range darkened the sphere.
- [x] Move four Omnis with two casting shadows, then check zero intensity,
  slot reuse, undo and project reload through application startup.

The RTX 5080 Laptop GPU drew one million fixed opaque 4.8 px spheres in
90 paired D3D11 runs per scene. Each pair alternated between testing every
light and using the grid in the same shader. Times cover the camera draw
in milliseconds with shadows off.

| Lights | Direct median | Clustered median | Clustered p95 | Clustered p99 |
| --- | ---: | ---: | ---: | ---: |
| 31 local Omnis and one directional fill | 15.51 | 3.91 | 5.59 | 5.61 |
| 32 narrow Spots | 22.39 | 3.02 | 3.04 | 3.05 |
| 32 overlapping Omnis | 22.70 | 21.89 | 21.95 | 21.96 |

With full overlap the grid cannot remove any lights. That case exceeded
16.67 ms before deferred lighting. The measurements exclude simulation, grid construction, haze,
the editor, Screen and recording. [Test and timing samples](evidence/mapgyver-particle-clusters-2026-12-12.json)

The two moving shadowed Spots and one directional fill use the direct path.
That separate draw test took 6.62 ms at the median and 8.72 ms at p95
on this build. The camera portion still exceeded the 3.5 ms target at
5.12 ms median. GPU clocks and other system load can vary between runs.

### Contact-hardening shadows

The Solid Mesh **Shadow Filter** offers Basic, Soft and Contact
Hardening. Contact Hardening estimates how far the receiver is
from the caster and widens the filter with that distance, up to the
authored Shadow Softness. Sampling stays inside the assigned atlas tile.
[Percentage-Closer Soft Shadows](https://developer.download.nvidia.com/shaderlibrary/docs/shadow_PCSS.pdf)

The filter now integrates the exact overlap of each covered texel.
This keeps a one-texel caster visible throughout subpixel motion.
At one-eighth-texel intervals, Intel and NVIDIA both matched the
expected translucent shadow across all 48 covered sample positions
for each light. Maximum error was **0.00039** in the linear light
value. The neighboring opaque tile contributed no shadow.

| Light | Fixed filter near | Fixed filter far | Contact Hardening near | Contact Hardening far |
| --- | ---: | ---: | ---: | ---: |
| Directional | 36 | 36 | 8 | 32 |
| Spot | 36 | 36 | 8 | 32 |

The current WGSL shader passed validation in both geometry variants.
In an isolated D3D11 test with one million spheres and two shadowed
Spots, the new filter added **0.15 ms** median paired GPU time at
1080p. Full application delivery with this filter remains open.
With the earlier filter, both backends passed **30** authored lighting
states. Undo and redo restored exact Preview pixels and the filter
setting survived project reload.
[Thin-caster evidence](evidence/mapgyver-particle-thin-shadows-2026-12-13.json) ·
[Authored filter evidence](evidence/mapgyver-particle-contact-shadows-2026-12-13.json)

### Shared shadow atlas

The editor and channel cameras use the same shadow texture. The default
budget covers two lights at 1024 px per face. Authors can select one to four
lights, change the resolution and adjust softness. A light that exceeds the
budget continues illuminating the scene. The scene shows a warning.

- [x] Move each of two Spots independently. Remove the blocker in either
  beam and check that only its color returns to a white receiver.
- [x] Change the shadow budget while paused. Reassign a slot, fit a Spot
  after a six-face Omni, and reopen two shadowed Omnis at 512 px per face.
- [x] Correct self-shadowing on curved surfaces. At maximum softness the
  red channel on the lit sphere rose from 93 to 108. It matched the reference
  with shadows disabled on both Windows backends.
- [x] Verify that the independent editor and channel both sample one
  2048 × 1024 atlas in a compiled plan with five particle pools. The two
  Windows backends differed by at most one RGB level across all 24 preview
  samples in the [startup test](../../apps/mapgyver/tests/headless/particle-shadows.mjs).

The RTX 5080 Laptop GPU drew one million fixed opaque 4.8 px spheres in
90 paired D3D11 runs. Both paths used the same two moving 90° beams, a
2048 × 1024 atlas, a directional fill and a 1920 × 1080 camera. Times are
in milliseconds. Each total comes from the same frame's GPU timestamps.

| D3D11 pass | Faceted median | Smooth median | Smooth p95 | Smooth p99 |
| --- | ---: | ---: | ---: | ---: |
| Both shadow tiles | 20.27 | 1.66 | 1.88 | 2.14 |
| Camera and lighting | 23.93 | 5.68 | 7.69 | 8.47 |
| Combined | 43.99 | 7.32 | 9.54 | 10.61 |

This draw test excludes simulation, haze, editor, Screen and recording.
Continuous motion, shadow seams, contact quality and the full Concert run
still need review. [Lighting samples and GPU timings](evidence/mapgyver-particle-shadows-2026-12-12.json)

### Solid fades

The camera and shadow shaders no longer use a 4 × 4 dither pattern. Opaque
surfaces share a depth buffer across all particle pools. Fading surfaces
blend in front of that depth. Each shadow sample transmits light according
to the opacity of the nearest caster. Accumulating colored transmission
through several casters remains open in M26.

- [x] Compare every raw D3D11 camera and shadow pixel with reference coverage
  at eight opacities from zero to one. Repeat the camera check at 99% opacity
  and 64× brightness. All 17 checks passed with maximum alpha error below 0.0005.
- [x] Match the six opacity samples, overlapping spheres and a fading cube in
  Windows D3D11 and wgpu previews. Restore the original transparent particles
  after toggling an opaque color override while paused.
- [x] Verify that reversing the pool order gives the same blend on wgpu.
  Move an opaque surface in front of, between and behind the two fading layers.
  Check the memory budget with one byte less than the required space.

The RTX 5080 Laptop GPU drew one million 4.8 px spheres with 40% fading.
The 90 paired runs used a fixed population, one 512 × 512 directional shadow
and a 1920 × 1080 camera. Camera time includes the transparency passes.
These timings exclude simulation, the editor, Screen, recording and haze.

| D3D11 pass | Sphere median | Sphere p95 | Sphere p99 |
| --- | ---: | ---: | ---: |
| Shadow | 0.58 ms | 0.70 ms | 0.73 ms |
| Camera and transparency | 2.41 ms | 3.09 ms | 3.19 ms |
| Both | **2.98 ms** | **3.80 ms** | **3.93 ms** |

[Pixel results and timings](evidence/mapgyver-particle-transparency-2026-12-12.json) ·
[Test instructions](../../apps/mapgyver/tests/native/README.md#particle-sphere-depth-and-timing) ·
[Application checks](../../apps/mapgyver/tests/headless/particle-solid.mjs)

### Smooth spheres

**Sphere** now computes the surface position, normal and depth for each covered
pixel in camera and light views. **Faceted Sphere** keeps the adjustable triangle
mesh. D3D11 and wgpu both passed the intersecting sphere test. Two overlapping
spheres in different pools each hid the other on one side of the image. Both
backends also passed Directional, Spot and Omni shadows and animated light groups.

On the RTX 5080 Laptop GPU, the new sphere path used 8 million vertex shader
invocations across both passes, down from 192 million. The initial opaque
test used one million 4.8 px spheres over 90 paired runs. Times are in milliseconds.

| D3D11 pass | Mesh LOD 2 median | Sphere median | Sphere p95 |
| --- | ---: | ---: | ---: |
| 512 × 512 directional shadow | 6.41 | 0.60 | 0.73 |
| 1920 × 1080 camera | 13.08 | 2.39 | 2.89 |
| Both passes | **19.43** | **2.99** | **3.61** |

This measures the application's shaders in isolation with a fixed population.
Simulation, the editor, Screen, recording, a second shadow and volumetric light
remain outside this timing. The Concert run is still open.

All 16 D3D11 views matched a double-precision reference at every pixel for
coverage. Maximum absolute depth error was 0.00000157. Cases included a
single-pixel sphere, a large sphere, a rotated camera, near-plane crossings,
a camera inside the sphere, Room, Cylinder, Dome, panorama seams and light views.
[Reference test](../../apps/mapgyver/tests/native/particle_sphere.cpp) ·
[Timings and depth results](evidence/mapgyver-particle-spheres-2026-12-12.json) ·
[Additional Omni view](#shadow-depth)

### Windows startup checks

- [x] Save and reopen a five-million-slot scene with standalone and grouped Omni emitters.
- [x] Draw five pools into one target per camera. Verify that the independent editor reuses the simulation.
- [x] Start empty, fill all five pools and verify all 120 positions in a smaller grid that crosses GPU workgroup boundaries.
- [x] Check lighting, shadows and occlusion between two pools after saving and reopening a solid scene.
- [x] Keep the paused original pixel-identical while a duplicate plays and after its GPU storage retires.

The native editor reused the same five buffers in 85 submissions. All five
pools advanced in 67 of them. The editor added zero simulation steps, and the
trace lost zero rows. The wgpu camera showed all five end-of-pool markers.
Each full pool uses 64,004,704 bytes including controls and constants.
[Startup evidence](evidence/mapgyver-particle-startup-2026-12-12.json) ·
[Scale fixture](../../apps/mapgyver/tests/headless/particle-scale.mjs) ·
[Solid fixture](../../apps/mapgyver/tests/headless/particle-solid.mjs)

The scale test checks the new shader's full grid while paused before clearing
the pool and starting live births. In the [shadow atlas regression runs](evidence/mapgyver-particle-shadows-2026-12-12.json),
the first native run still showed an empty grid after 15 seconds. The next
four native runs and one wgpu run passed all 120 positions and all five pool
markers. Both backends passed again after the lighting and volume changes.
The intermittent empty preview after shader edits remains under investigation.

The [native lifecycle check](../../apps/mapgyver/tests/browser/native-particle-lifecycle.mjs)
now compares every RGBA value with the paused original. All 12 comparisons
across three fresh launches matched while the copy played and after
removal. The traces covered 991 shared Preview and Screen ticks and 228
ticks with the copy advancing independently. All 12 buffers retired.

An earlier run passed once in three launches. Capturing every conversion
revealed a change of one half-float step in 320 to 330 source pixels.
After sRGB conversion, 94 to 104 pixels changed by up to three levels.
Golden Video on D3D11 now keeps linear premultiplied samples intact during
composition. Three further captures each showed a single unchanged image.
The six hardware color checks passed on Windows with Intel and NVIDIA.
The change is in the local Golden checkout. The project pin is unchanged.
[Color captures and trace results](evidence/mapgyver-particle-paused-color-2026-12-12.json)

The same app build repeated the two shadow scenes. All ten restores matched.
The Window and Spout Screen accepted all 604 advancing ticks and the editor
drew 302 times. The wgpu build passed the atlas, haze, cloud and five-pool
startup fixtures separately. The exact Screen comparisons cover D3D11.

### Milestones

| Gate | State | Next evidence |
| --- | --- | --- |
| M21 · Frame measurements | In progress | Editor overlay, portable counts and timing, and one live tick across Preview, Screen and Recorder |
| M22 · Golden Video | In progress | Resource lifetime, indirect draws, depth sampling and plan limits |
| M23 · Five million quads | In progress | Visibility, overlap, camera cost and sustained births at full load |
| M24 · Solid geometry | In progress | Moving contacts and shadow edges, larger footprints and detail selection per view |
| M25 · Materials and transparency | In progress | Sorted overlaps, moving edges, soft intersections, reflections and output color |
| M26 · Lights and shadows | In progress | Fitted directional shadows, moving contacts and depth-dependent colored transmission |
| M27 · Volumetric light | In progress | Thin shadows, large clouds and stability with moving cameras and lights |
| M28 · Quality controls | In progress | Quality presets, editor throttling and undo across controls |
| M29 · Live delivery | In progress | Editor recovery, recorded runs, moving image review and platform checks |

## Next

Run each scene for ten minutes after a 30-second warmup. Keep Preview, a
mapped Screen, an independent 720p30 particle editor and H.264 recording active.
Check GPU frame time below 15 ms at p95 and 16.67 ms at p99. Verify frame IDs
on the display and in the decoded recording.

- [ ] **Starfield** with five million visible 2 px additive quads.
- [ ] **Dust** with five million visible 2 px alpha quads. The ten-minute
  Windows fixture passed with the 30 fps editor. Independent capture
  of individual frames at the display output remains open.
- [ ] **Concert** with one million visible 5 px spheres, two moving shadowed spots, fill and volumetric light.

[Rendering plan](../plan/mapgyver-particle-renderer.md) ·
[Qualification ledger](mapgyver-ledger.md#m21m29-particle-rendering)
