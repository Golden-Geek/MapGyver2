# MapGyver qualification ledger

**135/165 accepted (82%) · 10/30 phases complete.** Only complete gates are counted.
See the [plan](../plan/MapGyver_Implementation_Plan.md) and [current status](mapgyver-status.md).

## Phase acceptance

| Phase | State | Gates | Evidence |
| --- | --- | ---: | --- |
| [M00 Baseline](mapgyver-m00-baseline.md) | Accepted | 1/1 | Baseline 1/1 |
| <a id="m01-acceptance-items"></a>[M01 Native route](mapgyver-m01-native-feasibility.md#functional-route-decision--2026-10-28) | Accepted | 4/4 | Host/GPU/lifetime/decision 4/4 |
| <a id="m02-acceptance-items"></a>[M02 Shared shell](mapgyver-m02-shell.md) | Accepted | 7/7 | Build/identity/discovery/tools/host/isolation 7/7 |
| <a id="m03-acceptance-items"></a>[M03 Rendering](mapgyver-m03-render-foundations.md) | Blocked production qualification | 8/9 | Foundations 7/7; recovery 1/1; qualification 0/1 |
| <a id="m04-acceptance-items"></a>[M04 Media](mapgyver-m04-source-parity.md#m04-phase-audit) | Accepted | 8/8 | Sources 6/6; Reference 1/1; Preview 1/1 |
| <a id="m05-acceptance-items"></a>[M05 Screens/editors](../plan/MapGyver_Implementation_Plan.md#m05--deliver-screens-surfaces-and-shared-navigation) | Pending physical timing checks | 9/10 | Authoring/warp/calibration 3/3; editors 2/2; physical 2/3; bounds/workbench stats 2/2 |
| <a id="m06-acceptance-items"></a>[M06 Composition](../plan/MapGyver_Implementation_Plan.md#m06--deliver-child-media-composition-and-editor) | Accepted | 5/5 | [Child model 1/1](mapgyver-m06-model.md); [dependencies 1/1](mapgyver-m06-dependencies.md); [native output 1/1](mapgyver-m06-native.md); [editor geometry 1/1](mapgyver-m06-editor.md); [panels 1/1](mapgyver-m06-panels.md) |
| <a id="m07-acceptance-items"></a>[M07 Matrix](../plan/MapGyver_Implementation_Plan.md#m07--deliver-child-media-matrix-playback-and-grid) | Accepted | 4/4 | [Model 1/1](mapgyver-m07-model.md#m071-acceptance--2026-11-03); [playback 1/1](mapgyver-m07-playback.md); [grid 1/1](mapgyver-m07-grid.md); [native/scale 1/1](mapgyver-m07-native.md) |
| <a id="m08-acceptance-items"></a>[M08 App control](../plan/MapGyver_Implementation_Plan.md#m08--deliver-reusable-optional-app-control) | Blocked retained qualification | 3/4 | Golden process 1/1; [configuration/demand 1/1](mapgyver-m08-configuration.md#configuration-and-demand-acceptance--2026-11-03); [runtime 1/1](mapgyver-m08-runtime.md); [remaining acceptance 0/1](mapgyver-m08-retirement.md) |
| <a id="m11-acceptance-items"></a>[M11 Feedback](../plan/MapGyver_Implementation_Plan.md#m11--resolve-the-2026-11-03-feedback-before-video-and-final-qualification) | Accepted | 10/10 | [Stability 1/1](mapgyver-m11-stability.md); [capacity 1/1](mapgyver-m11-capacity.md); [GPU 1/1](mapgyver-m11-gpu.md#native-preferences-acceptance); [media 1/1](mapgyver-m11-inspector.md#m114-acceptance); [discovery 1/1](../architecture/mapgyver-sender-selection.md); [canvas 1/1](../architecture/mapgyver-canvas-controls.md); [Composition 1/1](../architecture/mapgyver-owned-media.md); Matrix 1/1; [identity 1/1](evidence/mapgyver-m11-workbench-identity-2026-11-04.json); pattern 1/1 |
| <a id="m12-acceptance-items"></a>[M12 Feedback](../plan/MapGyver_Implementation_Plan.md#m12--resolve-the-2026-11-05-feedback-before-video) | Accepted (user revision) | 11/11 | [Stability 1/1](evidence/mapgyver-m12-handoff-acceptance-2026-11-05.json); [Inspectors/enabled 1/1](evidence/mapgyver-m12-inspectors-2026-11-05.json); [re-entry/default windows 1/1](evidence/mapgyver-m12-reentry-2026-11-05.json); [Column Groups 1/1](evidence/mapgyver-m12-group-acceptance-2026-11-05.json); [grid 1/1](evidence/mapgyver-m12-grid-acceptance-2026-11-05.json); [locks/follow 1/1](evidence/mapgyver-m12-spatial-bindings-2026-11-05.json); [spatial editor 1/1](evidence/mapgyver-m12-spatial-acceptance-2026-11-05.json); [thumbnail Fit 1/1](evidence/mapgyver-m12-thumbnail-fit-2026-11-06.json); [typography 1/1](evidence/mapgyver-m12-typography-2026-11-06.json); [menu icons 1/1](evidence/mapgyver-m12-menu-icons-2026-11-06.json); [Screen AA qualification 1/1 (user acceptance)](evidence/mapgyver-user-acceptance-2026-11-08.json) |
| <a id="m13-acceptance-items"></a>[M13 Feedback](../plan/MapGyver_Implementation_Plan.md#m13--resolve-the-2026-11-06-feedback-before-video) | Blocked: format prerequisites | 13/14 | [Source defaults 1/2](evidence/mapgyver-m13-sender-defaults-2026-11-06.json); [Matrix layout/controls/drops/transitions 4/4](evidence/mapgyver-m13-transition-metadata-2026-11-07.json); [smoothness 1/1 (user acceptance)](evidence/mapgyver-user-acceptance-2026-11-08.json); [default Screen 1/1](evidence/mapgyver-m13-initial-screen-2026-11-07.json); [shared manager/time UX 2/2](evidence/mapgyver-m13-time-drag-2026-11-07.json); [Picture 1/1](evidence/mapgyver-m13-picture-acceptance-2026-11-07.json); [App Control Inspector 1/1](evidence/mapgyver-m13-app-control-inspector-2026-11-07.json); [canvas background 1/1](evidence/mapgyver-m13-surround-acceptance-2026-11-08.json); [targeting 1/1](evidence/mapgyver-m13-targeting-acceptance-2026-11-08.json) |
| [M10 Video](../plan/MapGyver_Implementation_Plan.md#m10--deliver-video-playback-in-codec-tiers) | Pending qualification | 7/10 | [Common codecs1/1](evidence/mapgyver-m10-common-acceptance-2026-11-09.json); [HAP1/1](evidence/mapgyver-m10-hap-acceptance-2026-11-09.json); [typed transport1/1](evidence/mapgyver-m10-transport-acceptance-2026-11-10.json); [seek1/1](evidence/mapgyver-m10-warm-seek-2026-11-11.json); [Matrix1/1](evidence/mapgyver-m10-matrix-video-policy-2026-11-12.json); [fade-loop Blocked0/1](evidence/mapgyver-m10-fade-loop-2026-11-18.json), [time cropping1/1](evidence/mapgyver-m10-time-crop-2026-11-18.json), [subtitles1/1](evidence/mapgyver-m10-channel-subtitles-2026-11-18.json), extended formats 0/1 deferred; integration0/1 retained qualification |
| <a id="m14-acceptance-items"></a>[M14 Editor/Matrix feedback](../plan/MapGyver_Implementation_Plan.md#m14--apply-the-2026-11-08-feedback-after-first-pass-video) | Active (4× AA render cost) | 7/10 | [Selection/hover Blocked0/1](mapgyver-m14-selection.md); [smooth navigation Accepted1/1](mapgyver-m14-navigation.md); [actions/order1/1](mapgyver-m14-composition-actions.md); [zero scale1/1](mapgyver-m14-zero-scale.md); [media enabled1/1](mapgyver-m14-enabled.md); [display defaults Blocked0/1](mapgyver-m14-screen-defaults.md); [sender name1/1](mapgyver-m14-sender-names.md); [4× AA Active0/1](mapgyver-m14-antialiasing.md); [Matrix enabled1/1](mapgyver-m14-matrix-enabled.md); [Layer Stop1/1](mapgyver-m14-layer-stop.md#second-pass-verification-2026-11-20) |
| <a id="m15-acceptance-items"></a>[M15 Latest feedback](../plan/MapGyver_Implementation_Plan.md#m15--apply-the-2026-11-17-latest-feedback-before-remaining-video) | Accepted | 15/15 | [Controls1/1](mapgyver-m15-parameter-control.md); [selection/colors1/1](evidence/mapgyver-m15-matrix-selection-2026-11-17.json); [appearance1/1](evidence/mapgyver-m15-matrix-appearance-2026-11-17.json); [presets1/1](evidence/mapgyver-m15-presets-acceptance-2026-11-17.json); [shared feedback1/1](mapgyver-m15-editor-feedback.md); [startup1/1](evidence/mapgyver-m15-startup-targets-2026-11-17.json); [Surface display1/1](evidence/mapgyver-m15-surface-display-2026-11-17.json); [Surface links1/1](evidence/mapgyver-m15-surface-links-2026-11-18.json); [alignment1/1](evidence/mapgyver-m15-geometry-alignment-2026-11-18.json); [Gradient1/1](evidence/mapgyver-m15-gradient-2026-11-19.json); [sender defaults1/1](evidence/mapgyver-m15-external-sender-defaults-2026-11-18.json); [custom colors1/1](evidence/mapgyver-m15-object-colors-2026-11-18.json); [color menus1/1](evidence/mapgyver-m15-matrix-color-menus-2026-11-18.json); [compact Groups1/1](evidence/mapgyver-m15-compact-groups-2026-11-18.json); [nested rails1/1](evidence/mapgyver-m15-group-rails-2026-11-18.json) |
| [M16 SGF Feedback](../plan/MapGyver_Implementation_Plan.md#m16--deliver-sgf-feedback-after-subtitles) | Pending: Video audio qualification | 13/14 | [Matrix transport 1/1](evidence/mapgyver-m16-matrix-transport-2026-11-18.json), [Layer transport 1/1](evidence/mapgyver-m16-layer-transport-2026-11-18.json), [Column Group transport 1/1](evidence/mapgyver-m16-column-group-transport-2026-11-18.json), [Auto Next 1/1](evidence/mapgyver-m16-cell-auto-next-2026-11-18.json), [wait modes 1/1](evidence/mapgyver-m16-navigation-waits-2026-11-18.json), [transition indicators 1/1](evidence/mapgyver-m16-transition-lines-2026-11-18.json), [empty Cell hover 1/1](evidence/mapgyver-m16-empty-cell-hover-2026-11-18.json), [compact opacity/blend controls 1/1](evidence/mapgyver-m16-compact-controls-2026-11-18.json), [Video audio functional 0/1](evidence/mapgyver-m16-video-audio-2026-11-18.json), [Video intro/loop 1/1](evidence/mapgyver-m16-separate-loop-2026-11-18.json), [Matrix Cell audio 1/1](evidence/mapgyver-m16-matrix-cell-audio-2026-11-18.json), [OSCQuery 1/1](evidence/mapgyver-m16-oscquery-addresses-2026-11-19.json), [seamless previews 1/1](evidence/mapgyver-m16-seamless-previews-2026-11-19.json), [linked outlines 1/1](evidence/mapgyver-m16-linked-outlines-2026-11-19.json) |
| [M17 NDI Media and Screen Output](../plan/MapGyver_Implementation_Plan.md#m17--deliver-ndi-media-and-screen-output) | Blocked | 0/2 | NDI Media receive 0/1, NDI Screen Output send 0/1. Independent LAN and clean installation remain. [Local output checks](evidence/mapgyver-m17-ndi-screen-audio-2026-11-19.json) |
| [M18 Feedback after NDI](../plan/MapGyver_Implementation_Plan.md#m18--deliver-feedback-after-ndi) | Blocked | 4/6 | Project Settings, [File Explorer](evidence/mapgyver-m18-file-explorer-2026-11-19.json), [Inspector selection](evidence/mapgyver-m18-creation-selection-2026-11-20.json) and [browser previews](evidence/mapgyver-m18-browser-spatial-2026-11-20.json) Accepted. Direct OS file drops and live ShaderToy verification are Blocked. |
| [M09 Final qualification](../plan/MapGyver_Implementation_Plan.md#m09--qualify-the-actual-app-and-windows-artifact) | Waiting | 0/1 | Revised actual-app qualification 0/1 |
| [M19 Cross-platform](../plan/MapGyver_Implementation_Plan.md#m19--cross-platform-delivery) | Pending | 1/6 | [Apple Silicon workbench accepted](https://github.com/Golden-Geek/Chataigne2/actions/runs/44933901297). [Remaining gates](#execution-board-and-return-queue). |

### M20 Media Extension SDK

| Phase | State | Gates | Evidence |
| --- | --- | ---: | --- |
| [M20 Extensions](../plan/MapGyver_Implementation_Plan.md#m20--deliver-the-media-extension-sdk) | Accepted | 5/5 | Packages, the reusable host, Golden Video, the MapGyver samples and qualification are accepted. The non-media fixture passed in Windows WebView2, Chromium on Windows and Linux, and the headless SDK matrix on Windows, macOS, and Linux. Golden Video's runtime fixture verified shared Slime output, state retention across plan edits, and reset on project replacement on Windows D3D11, Windows wgpu over DirectX 12, and Ubuntu wgpu over software Vulkan. macOS compiled the Metal path and passed the device-independent tests. The null-runtime fixture verified budget admission and completion-based retirement. [1080p60 measurements](evidence/mapgyver-m20-1080p60.json) · [Render-plan tests](https://github.com/Golden-Geek/GoldenCore/actions/runs/48996900972) |

Golden Video's public canvas now draws geometry, brush dabs, bitmaps, and literal or tiled
text through the existing compositor on both backends. Runtime pixel checks covered hard
and feathered edges, paint order, filtered bitmap alpha, and literal text in a 16-bit float
working target. They passed on Windows D3D11, Windows wgpu over DirectX 12, and Ubuntu
software Vulkan. macOS passed compilation and shader validation. Local-time and FPS labels
remain native D3D11 features. [Canvas tests](https://github.com/Golden-Geek/GoldenCore/actions/runs/48999176401)

One WGSL procedure rendered two instances through the regular Video runtime on Windows D3D11,
Windows wgpu over DirectX 12, and Ubuntu wgpu over software Vulkan. It verified a plan texture
read, a transparent fallback, and an independent raster view sharing the same GPU instance pool.
macOS passed compilation and program validation. [Instancing tests](https://github.com/Golden-Geek/GoldenCore/actions/runs/49001040586)

**M20/3 accepted.** Golden ships orbit, pan, zoom, framing, projection and transform-gizmo
helpers. The TypeScript tests validated the camera rows and projected sample positions consumed
by the instanced Video fixture. Both Windows GPU paths and Ubuntu software Vulkan matched
perspective and orthographic pixels. macOS passed software checks. MapGyver uses the shared API
in the Particle editor. A focused native workbench smoke check exercised orbit, pan, wheel zoom,
and one authored emitter axis edit using the development frontend. The broader gizmo suite
stopped at its Directional Force menu lookup. [3D fixture and matrix](https://github.com/Golden-Geek/GoldenCore/actions/runs/49002752495)

**M20/4 accepted.** Drawing and Slime 1.1.0 installed from Golden archives into clean
profiles. Tests used the ordinary Add Media menu and docked editors, captured mouse
and pen strokes, checked undo and redo and independent copied records, and reopened
the saved project. The Golden viewport displayed rendered pixels beneath the live
gesture. Preview, Composition and mapped Screen frames matched with both editors open
and closed. Slime restored the authored seed and changed pixels when simulation resumed.
The browser and automation fixtures passed with Windows x64 D3D11 and Ubuntu 26.04
under WSL2/Xvfb with wgpu and llvmpipe over Vulkan. The mapped Screen evidence is
rendered output sampled by the host. Native display, device recovery, shared Recorder
cadence and 1080p60 measurement are part of the final qualification.
[Drawing test](../../apps/mapgyver/tests/browser/drawing-extension.mjs) ·
[Slime test](../../apps/mapgyver/tests/browser/slime-extension.mjs) ·
[Golden SDK matrix](https://github.com/Golden-Geek/GoldenCore/actions/runs/49033510682)

The combined plan fixture adds and removes window preview, browser frames and a
recording atlas while the Screen stays active. It verifies one stable Slime compute
pass and checks that the browser's Screen image and recording atlas use the same
Screen texture. Golden readback tests match two outputs by device and submission
serial before comparing their pixels. The plan fixture passed on Windows and Linux.
D3D11 and wgpu matched the readbacks on Windows. The Golden compute workflow also
passed on Windows, Ubuntu and macOS.
[MapGyver plan fixture](../../apps/mapgyver/src/media/rendering/tests/shared_extension.rs) ·
[Golden readback tests](https://github.com/Golden-Geek/GoldenCore/actions/runs/49035398551)

The 1080p60 native baseline measured the normal mapped Spout Screen with the
extension editor closed and Recorder off. D3D11 on an RTX 5080 Laptop GPU accepted
558 Drawing frames over 9.28 seconds and 565 Slime frames over 9.40 seconds after
warmup. The capture records CPU and GPU intervals, owned texture bytes, driver,
workload and fixture hashes. [Baseline measurements](evidence/mapgyver-m20-screen-baseline.json)

Portable recording now takes an atlas from the same plan as browser Preview and
desktop Screens. Golden sizes its readback from the current plan. In Linux WSL2
with software Vulkan, the ordinary host recorded paused, already-advanced Slime
through both Screen and direct Media tracks. The captured image was closer to the
live field than the original seed. A second take changed resolution and reset the
shared clock on request, and the Screen and recording both returned to the seed.
The same test passed through the native desktop host under Xvfb and observed the
X11 Screen output window. [Recorder test](../../apps/mapgyver/tests/headless/recorder-slime.mjs) ·
[Golden GPU checks](https://github.com/Golden-Geek/GoldenCore/actions/runs/49037007614)

The Windows desktop uses its existing D3D11 device and render plan for browser
Preview and the mapped Spout Screen. The preview-only run let the Screen advance
Slime alone, paused the simulation, and then opened Preview. Its first frame
showed the advanced state. Golden's hardware attachment test matched the
completion token of a dynamically attached readback and its peer in one
submission, then verified that removing the readback kept the peer, device
generation and time epoch active.
[Windows Preview test](../../apps/mapgyver/tests/headless/recorder-slime.mjs) ·
[Golden compute checks](https://github.com/Golden-Geek/GoldenCore/actions/runs/49038614646)

Windows desktop and headless Recorder now attach an atlas to the live renderer.
The D3D11 desktop Spout take's first frame differed from the advanced Browser
Preview by 0.44 RGB levels on average, versus 16.91 levels from the seed. The
headless run measured 0.12 versus 3.09 levels. Both runs compared Screen and
direct Media tracks, then changed the take resolution and explicitly reset to
the seed. Ubuntu wgpu under WSL2 passed the same test with llvmpipe in headless
and X11 desktop sessions. Golden wakes the preparation worker when pixels enter
the bounded readback queue. [Recorder test](../../apps/mapgyver/tests/headless/recorder-slime.mjs) ·
[Golden compute checks](https://github.com/Golden-Geek/GoldenCore/actions/runs/49039674023)

The Windows WebView2 workbench and Ubuntu X11 desktop host passed both packaged
editors after a capture-loss fix. A pressed pointer can keep drawing inside the
canvas when WebView2 releases capture. The tests used real mouse and pen events,
checked the live overlay and committed typed paths, and verified undo, duplication,
save and reopen, Composition, and mapped Screen pixels. The Ubuntu test drove the
desktop service from Chromium under Xvfb with software Vulkan.
[Drawing test](../../apps/mapgyver/tests/browser/drawing-extension.mjs) ·
[Slime test](../../apps/mapgyver/tests/browser/slime-extension.mjs)

Golden's D3D11 test injected the renderer loss status after completing GPU work.
The real device rebuild restored the plan identity on a new hardware device
generation, reconstructed the authored compute seed, and reconnected both
readbacks to the same submission. [Golden recovery test](https://github.com/Golden-Geek/GoldenCore/commit/fdb60560)

The 1080p60 comparison used identical saved Drawing and Slime projects and a
single Spout sink for both the SDK and direct Golden Video routes. Both used the
same number of render passes and matched owned texture bytes. The SDK and direct
GPU p95 times were 0.32 and 0.33 ms for Drawing, and 0.14 and 0.15 ms for Slime.
With Browser Preview, native Window and Recorder active, every Recorder submission
matched Screen and Window. All browser samples matched those same submissions.
Both H.264 takes decoded 665 frames. Slime reported 42 encoder repeats.
[1080p60 measurements](evidence/mapgyver-m20-1080p60.json) ·
[Matched benchmark](../../apps/mapgyver/src/media/rendering/tests/extension_performance.rs)

**M20/5 accepted.** MapGyver compute extensions advance on the renderer's primary
clock. A hardware D3D11 test compared 30 Hz Screen frames before and after a 24 Hz
consumer joined a 60 Hz simulation. Every corresponding image matched. The wgpu
test compared the same trajectory with and without the extra 24 Hz submissions.
Golden passed the compute workflow on Windows, Ubuntu and macOS. The packaged
editors and Recorder were replayed with the final pin on Windows and Ubuntu.
[Mixed-cadence tests](https://github.com/Golden-Geek/GoldenCore/actions/runs/49042285371) ·
[Benchmark fixtures](../../apps/mapgyver/tests/fixtures/media-extensions)

### M21–M29 Particle rendering

Crowded-cell smoothing and an overlap response brought median opacity
from 96.6% to 62.6% at 0.30 contribution in the 300,000-particle native
reference. D3D11 and wgpu confirmed graduated strength and height falloff
in the held Omni scene. The sparse cloud checks passed.
[Dense haze evidence](evidence/mapgyver-particle-dense-haze-2026-12-13.json)

Camera-native streaks and ghosts passed all 25 authored states on D3D11
and wgpu. An opaque blocker hid the source flare. The ghost placement,
show-time glitch, independent lights and save and reload checks passed.
Eight flares added 0.22 ms at the median in the isolated 1080p camera
test with one million spheres.
[3D lens flare evidence](evidence/mapgyver-particle-lens-flares-2026-12-13.json)

At 300,000 sphere slots, the matched Particle Test Omni shadow pass
fell from 30.32–34.90 ms to 1.05–1.89 ms at the median. Both short
1080p repeats held 60 simulation ticks per second. Conservative range
and face culling preserved the two-face seam reference.
[Particle Test Omni evidence](evidence/mapgyver-particle-test-omni-2026-12-13.json)

The moving Omni reference paired 40 shadowed and unshadowed poses
at each of three atlas resolutions with one million spheres. With
1024 texels per face, the atlas took 3.55 ms at the median and the
1080p camera plus atlas measured 5.72 ms at p95. Four poses per
resolution restored the unshadowed image exactly.
[Moving Omni evidence](evidence/mapgyver-particle-moving-omni-2026-12-13.json)

A short Concert rehearsal paired Preview, a connected fullscreen
Screen and the 720p30 particle editor with one million visible
spheres. Windows reported all 361 advancing frames displayed and
the app verified blackout and recovery on the identified Screen.
The 12-second release smoke take then shared all 721 advancing
frames across Preview, Screen and Recorder. Independent H.264
decoding found the recorded blackout and recovered lighting.
The bundled encoder shared all 1,202 advancing frames in a
20-second check with zero repeats during measurement.
[Concert fullscreen rehearsal](evidence/mapgyver-particle-concert-fullscreen-preflight-2026-12-13.json)

The sustained Concert retry measured 600.07 seconds with renderer
GPU time of 6.13 ms at p95 and 6.65 ms at p99. The H.264 queue filled
during the take. Windows reported 38 dropped Presents and 28 other
advancing frames had no Screen acceptance. The gate remains open.
[Sustained Concert evidence](evidence/mapgyver-particle-concert-fullscreen-sustained-2026-12-13.json)

The authored volume checks verified Omni cloud width, unlit clouds
under Directional lights, Spot height controls and forward scattering
on D3D11 and wgpu. One wgpu reload returned no preview image and
the repeat passed.
[Volumetric control evidence](evidence/mapgyver-particle-volume-controls-2026-12-13.json)

Automatic haze covered a Spot 42 units from the camera on D3D11 and
wgpu. The 3-unit manual limit extinguished the same beam and the fade
softened the cutoff. The authored distance and fade survived automatic
mode and project reload.
[Volumetric distance evidence](evidence/mapgyver-particle-volume-distance-2026-12-13.json)

Contact Hardening now includes every covered texel. Intel and NVIDIA
passed all four subpixel sweeps for a one-texel translucent caster.
The earlier authored filter check passed 30 lighting states, exact undo
and redo images, and project reload on D3D11 and wgpu.
[Thin-caster evidence](evidence/mapgyver-particle-thin-shadows-2026-12-13.json) ·
[Authored filter evidence](evidence/mapgyver-particle-contact-shadows-2026-12-13.json)

Starfield held five million visible quads through all 36,001 simulation
frames in a recovered ten-minute interval. GPU p95 was 9.53 ms and
p99 was 10.01 ms. Windows reported 28,607 display frames and 7,377
drops in composed flip. The final desktop pixel check failed and the
sustained Starfield gate remains open.
[Ten-minute Starfield evidence](evidence/mapgyver-particle-fullscreen-starfield-2026-12-13.json)

With the desktop reference before warmup, the ten-minute Dust
release run passed all Windows fixture checks. Preview, Screen
and Recorder shared all 36,007 advancing frames. The editor drew
every second live tick at 720p. Independent display-output capture
remains open.
[Corrected ten-minute evidence](evidence/mapgyver-particle-fullscreen-dust-qualified-windows-2026-12-13.json)

Sphere specular antialiasing passed all eight moving subpixel
positions on NVIDIA and Intel. The portable particle suite
validated the WGSL shader.
[Specular antialiasing evidence](evidence/mapgyver-particle-specular-aa-2026-12-13.json)

Over 600.08 seconds, fullscreen Dust shared all 36,006 advancing frames
with Preview and Recorder. Windows reported each frame displayed and
the H.264 take decoded all 37,873 frames with zero repeats. Including
Screen retries, the renderer used 8.93 ms p95 and 9.23 ms p99 of GPU
time. The 720p editor drew 60 fewer frames than its 30 fps target.
Independent display-output capture remains open.
[Ten-minute fullscreen evidence](evidence/mapgyver-particle-fullscreen-dust-sustained-2026-12-13.json)

The fullscreen Dust run matched all 3,601 advancing renderer frames
to Windows hardware independent flip events, Preview and Recorder.
The take decoded all 5,466 frames with zero repeats. Renderer GPU
time including Screen retries reached 8.30 ms p95 and 8.50 ms p99.
Individual display-output frames and the ten-minute workloads remain
open. [Fullscreen Dust evidence](evidence/mapgyver-particle-fullscreen-dust-2026-12-13.json)

The [ten-minute Dust release run](evidence/mapgyver-particle-sustained-dust-2026-12-13.json)
kept five million live centers in view throughout the advancing frames.
GPU time reached 14.71 ms at p95 and 15.66 ms at p99. The largest interval
lasted 574.96 ms. The run missed 1,652 scheduled slots and the take
repeated 1,788 frames. Sustained delivery remains open.

A partial Dust repeat found an over-budget frame in all 143 Windows
samples with at least 50% 3D engine usage from other processes. Below
50%, five of 20 samples contained one. The quiet control exited during
warmup. [GPU contention evidence](evidence/mapgyver-particle-gpu-contention-2026-12-13.json)

The [shared Windows delivery check](evidence/mapgyver-particle-shared-delivery-2026-12-13.json)
joined all 2,421 advancing submissions to Preview, Spout and Recorder
across eight short 1080p60 captures. Seven takes met cadence and GPU
targets. Concert repeated its final frame in one take. Both five-million
scenes passed twice. After a 30-second warmup, Dust shared 3,611 of
3,611 advancing frames over one minute at 1080p60 and decoded all 5,476
take frames without a repeat. Physical scanout and ten-minute delivery
remain open.

The [studio material check](evidence/mapgyver-particle-studio-2026-12-13.json)
verified roughness-filtered reflections and diffuse fill in the existing
Material controls. D3D11 and wgpu passed forward and deferred authoring
checks. The D3D11 filter bands were within 0.0011 of numerical
integration on Intel and NVIDIA. The isolated deferred camera took
2.36 ms at the median with one million spheres. Moving specular edges
and the other M25 delivery checks remain open.

The [Recorder queue check](evidence/mapgyver-particle-recorder-cadence-2026-12-13.json)
verified bounded frame ordering and decoded six 1080p60 takes. One Concert
take recorded all 663 frames without repeats. The second reported one repeat.
Every repeat across the six takes corresponded to a shortfall in readbacks
received by the Recorder. Those captures used a separate Recorder render path.

The [Concert check](evidence/mapgyver-particle-concert-2026-12-12.json)
measured 904 advancing ticks with one million spheres and two moving
Spot shadows. Preview and Spout accepted every tick. Each held image
matched after the rig returned. The H.264 take decoded 48 consecutive
black frames and reported ten repeats. Sustained delivery remains open.

The [editor pressure check](evidence/mapgyver-particle-editor-pressure-2026-12-12.json)
passed the four rate transitions in two runs on D3D11 while retaining
the same five simulation buffers. A seeded birth age spread removed the
empty birth ticks seen after load. The two final recovery windows kept
all five million live centers in view and submitted all 612 ticks to
Preview and Spout. The recorded cloud take used a 15 fps editor and
repeated 158 of 530 decoded frames.

The [short recording trials](evidence/mapgyver-particle-recording-2026-12-12.json)
decoded all 3,228 frames at 1080p60. Five of six takes repeated frames.
The first Starfield take reported zero repeats and 13.98 ms GPU frame
time at p99. Its repeat reached 18.69 ms and reported 70 source repeats.
Sustained delivery and shared Recorder frame identity remain open.

The [population capture](evidence/mapgyver-particle-population-2026-12-12.json)
counted all five million live sprite centers in the main view and one
million in each sphere scene. Every measured tick had births and expirations.
Five paused reset controls matched the Screen captures. Across 1,208 ticks,
Preview and Spout accepted every submission. The sustained recording and
physical delivery gates remain open.

The [paused color check](evidence/mapgyver-particle-paused-color-2026-12-12.json)
passed 12 exact RGBA comparisons across three launches while a duplicate
played and after removal. Golden Video now preserves linear premultiplied
samples on D3D11. The change is local and the project pin is unchanged.
The combined app build passed ten shadow restores and accepted all 604
advancing ticks at both the Window and Spout Screen.

The [shadow depth check](evidence/mapgyver-particle-shadow-depth-2026-12-12.json)
passed all nine D3D11 light views. The additional Omni face brings the
reference totals to 16 sphere views and 48 cube views. One of six first
restores matched in the initial run. After preserving the depth comparison
order, [six fresh launches](evidence/mapgyver-particle-shadow-stability-2026-12-12.json)
matched every held and restored image. Eight further restores also matched.

The [720p30 editor run](evidence/mapgyver-particle-editor-2026-12-12.json)
matched 605 editor draws to 1,210 advancing ticks and 19,357 GPU intervals.
All Window and Spout submissions were accepted. Average GPU frame time fell
for sprites and cloud density and rose for opaque spheres. Verification of
visible counts, editor recovery, physical output and recording remains open.

The [Windows timing capture](evidence/mapgyver-particle-gpu-passes-2026-12-12.json)
matched 21,111 GPU intervals to 1,206 advancing ticks across four short
application runs. Both paused scenes repeated exactly before an edit.
Restoring shadows changed one pixel in each scene in that early capture.
The repeat runs above passed. The sustained delivery gate remains open.

| Phase | State | Gates | Evidence |
| --- | --- | ---: | --- |
| [M21–M29 Particle rendering](../plan/mapgyver-particle-renderer.md) | In progress | 0/9 | Windows D3D11 and wgpu passed five-pool draws, live births, intersecting sphere depth, weighted transparency and 24 lighting states with a shared shadow atlas. D3D11 matched 16 sphere views, 48 cube views, 17 opacity checks and three clustered lighting frames. For one million rounded cubes, the median isolated camera and shadow draw fell from 36.04 to 2.46 ms. [Cube results](evidence/mapgyver-particle-boxes-2026-12-12.json) Deferred lighting passed 11 image comparisons. The isolated 1080p camera draw for one million spheres under 32 overlapping Omnis fell from 21.54 to 3.36 ms at the median. Windows D3D11 and wgpu passed 23 beam checks and 17 cloud checks. D3D11 passed seven haze reference frames and seven density checks. The camera, shadows, haze and particle density took 4.91 ms at the median in an isolated 1080p run. Application throughput and moving image quality remain open. [Cloud results](evidence/mapgyver-particle-density-2026-12-12.json) · [Volume results](evidence/mapgyver-particle-volume-2026-12-12.json) · [Renderer progress](mapgyver-particle-renderer.md) · [Sphere results](evidence/mapgyver-particle-spheres-2026-12-12.json) · [Fade results](evidence/mapgyver-particle-transparency-2026-12-12.json) · [Shadow results](evidence/mapgyver-particle-shadows-2026-12-12.json) · [Lighting results](evidence/mapgyver-particle-clusters-2026-12-12.json) · [Deferred lighting](evidence/mapgyver-particle-deferred-2026-12-12.json) |

## Recorder software check

The Windows ordinary host passed the bundled workbench and automation fixture for
four real encoders, aligned Media/Screen frames, embedded audio and standalone WAV.
The portable wgpu route compiled with the locked tools. Sustained high-resolution capture,
installed delivery and cross-platform runtime/physical qualification are not covered by
this smoke check. [Recorder evidence](evidence/mapgyver-recorder-2026-12-10.json)

## Execution board and return queue

M14/8 is the active Windows qualification gate. Reduce supersampled render cost at the
over-budget sizes and recheck NVIDIA 1080p under the same budget. No manual action is
needed for this next step. The other rows describe when to resume open work.

| State | Gate | Missing requirement or return condition |
| --- | --- | --- |
| Blocked | M19/2 | Both Mac architectures passed relocated bundles and captured Rectangle and Fullscreen pixels. Return on a physical Mac with a connected external display to verify scanout cadence and unplug/reconnect against the saved UUID. |
| Blocked | M19/3 | Ubuntu 24.04 and 26.04 release packages and the clean Ubuntu hosted job passed desktop, media and virtual display recovery checks. Return on a physical Linux desktop with an external monitor to verify reconnect and cadence for X11 and Wayland. |
| Blocked | M19/4 | The installed Debian 13 ARM64 package passed the native desktop, media and virtual output suites. Return on a Pi with the current 64-bit Raspberry Pi OS and HDMI to verify the on-device build, desktop, media and real Screen output using the Pi GPU. |
| Blocked | M19/5 | The ARMv7 package built and passed clean install and headless authoring locally and on the hosted runner. Under QEMU the hosted WebKit view stalled and local Solid Color preview aborted. Return on 32-bit Raspberry Pi OS with VideoCore and HDMI to test those paths and establish whether the failures reproduce outside emulation. |
| Pending | M19/6 | Native SDK, installer, headless authoring, WebView2 startup and [installed H.264 through native Spout](https://github.com/Golden-Geek/Chataigne2/actions/runs/45692693008/job/139484347947) passed. Return for interactive authoring and Media Preview. Physical output and recovery require an unoccluded ARM64 desktop. Native NDI requires an ARM64 vendor SDK and runtime. |
| Blocked | M13/2 | [Complete available app catalog](evidence/mapgyver-m13-app-catalog-2026-11-07.json) passes70/68 native layouts; earlier live/source/Intel device/D3D9 proof retained. Return on exposed NVIDIA D3D9 source, supported same-LUID NVIDIA loss/revised identity contract, actual backend/new path for named rejected allocations, authoritative metadata/revised contract for unadvertised interpretation. Every exact prerequisite/action remains in the receipt; no full gate credit or unchanged rerun. |
| Blocked | M03/9 | [Proved elapsed GPU-path failures](evidence/mapgyver-m03-gpu-path-lower-2026-11-05.json), original sync-0 deadline misses and [53.602 MiB lifecycle peak growth against the 32 MiB cap](evidence/mapgyver-m03-late-drain-2026-11-05.json) remain. GPU-scope/deadline/memory proposals await explicit decisions; unchanged targets still bind. Return after a decision or a justified owning implementation addressing an original failure. No new presentation-policy/clock probe. |
| Pending | M05/8 | [Common-QPC software checkpoint](evidence/mapgyver-m05-native-qpc-2026-11-06.json) demonstrated capture and activation on owned app windows but did not produce M05 timing samples. Return after M13/2: one fresh owned 30-action baseline plus independent raw-pixel/clock/terminal replay, at most one justified comparison. Original p95<=50ms, same-frame moving correspondence and complete physical scope remain open. Earlier 73.2444/75.8513 ms bounds and cumulative limits remain preserved. |
| Blocked | M08/4 | [Named x64 matrix and retained WOW64 case](mapgyver-m08-retirement.md): singleton/launcher/breakaway/access/project/script and fresh elevated Ready/Idle/token/cleanup now pass. Candidate fenced assignment still returns WOW64 Exited(0), active/pending zero and one unmatched accounting entry; candidate removed and stashed. Return on the explicit pending x64-versus-positive-WOW64 scope answer, or new authoritative barrier/owning correction. No entry waived or assumed to be a distinct child; M09 remains gated. First-pass Video proceeds under the explicit 2026-11-08 priority. |
| Pending | M10/4 | Unfinished and release-blocking. Return in the qualification pass or for a reproduced active-product dependency defect. Recheck [coherent binaries/source inputs](evidence/mapgyver-m10-producer-build-2026-11-14.json), original native OverlayOff/environment prerequisites, then run existing three-receiver H264 controller and inspect path/age/lineage/cadence/resources. [NVIDIA H.264](evidence/mapgyver-m10-h264-nvidia-2026-11-14.json) cadence/CPU and 21,608 direct-File matches retain one-cohort scope. Reference coverage was 2/3 and the 4K30 upper age was 59.3588 ms. Complete path, profile, series, performance-tier, resource, recovery and render-thread origin remain open along with the [Intel](evidence/mapgyver-m10-resident-sustained-2026-11-13.json), [HAP](evidence/mapgyver-m10-two-4k60-hap-2026-11-13.json) and [ProRes](evidence/mapgyver-m10-prores-alpha-sustained-2026-11-13.json) sustained cases. |
| Blocked | M14/1 | [Verified editor recovery](mapgyver-m14-editor-recovery.md) closes the exact Source Undo and old-project mutation failures on both GPUs. Return with OS-level desktop automation or hands-on input to verify physical pointer input and same-frame image/control/hit agreement. Retain any uncovered Matrix active/outgoing selection cases in that pass. |
| Blocked | M14/6 | [Startup and New at RTK](mapgyver-m14-screen-defaults.md#physical-rtk-startup-and-new) passed with real pixels on both GPUs and two connected externals. [Display clearing](mapgyver-m14-screen-defaults.md#clearing-a-fullscreen-target) is verified. Return for a controlled physical session covering one-external defaults, simultaneous and atomic output on both externals, hot-plug and native Ctrl+N. |
| Active | M14/8 | [Direct blending](mapgyver-m14-antialiasing.md#direct-source-over-compositing--2026-11-25) passed pixels and resource checks. [Sustained timing](mapgyver-m14-antialiasing.md#sustained-comparison--2026-11-25) still exceeds GPU p95 on NVIDIA 4K and GPU and submission limits on both Intel sizes. Return with a lower-cost supersampled render stage. Unsupported-hardware rejection and physical output/recovery remain open. |
| Blocked | M10/9 | [Playback and relink verified on both GPUs](evidence/mapgyver-m10-fade-loop-2026-11-18.json). Return in an elevated Windows test session for genuine device loss during overlap, fresh post-recovery direct/Reference pixels and the remaining wider shared-consumer/storage cases. |
| Pending | M16/1 | [Video audio](evidence/mapgyver-m16-video-audio-2026-11-18.json) passed functional checks on a live WASAPI stream. Return in the hardware qualification batch with a controllable audio endpoint. Measure the routed output through OS-level capture, disconnect that exact device during playback and verify automatic restoration at the current transport time. |
| Pending | M10/3 | User-deferred until requested. [WebP Picture](evidence/mapgyver-m10-webp-picture-2026-11-19.json) is verified. [MKV H.264/PCM/SubRip](evidence/mapgyver-m10-mkv-tracks-2026-11-19.json), [MKV HEVC/Opus/SubRip](evidence/mapgyver-m10-mkv-loop-2026-11-19.json), [legacy and DXV3 including translucent High Quality](evidence/mapgyver-m10-dxv-2026-11-19.json), and [active file replacement](evidence/mapgyver-m10-file-replacement-2026-11-19.json) passed functional checks. Sustained DXV3 Normal passed NVIDIA connected identity, visible deadlines, CPU, connected age and tracked retirement. Intel passed visible deadlines, connected age and CPU after sharing and conversion. The [direct-upload audit](evidence/mapgyver-m10-direct-upload-gpu-2026-11-19.json) bounds all tested DXV batches. Intel exceeds GPU budget and NVIDIA timing remains inconclusive. [Sustained MKV](evidence/mapgyver-m10-mkv-sustained-2026-11-19.json) passed NVIDIA connected identity, visible deadlines and tracked retirement. Minimized deadlines, missing witnesses, MKV 4K age, further profiles, repeats, recovery and license requirements remain open. |
| Blocked | M17/1 | [Bundled and fallback runtime startup](evidence/mapgyver-m17-ndi-startup-2026-11-19.json) passed live gain, loss, reconnect and missing or incompatible runtime guidance. Return with an independent LAN sender and clean Windows installation for A/V offset and drift, network recovery, final-use retirement and distribution. |
| Blocked | M17/2 | [Local SDK receipts](evidence/mapgyver-m17-ndi-screen-audio-2026-11-19.json) verify concurrent and minimized publication, live changes, a missing audio device, sender withdrawal and renderer retirement on New, and same-process reload. Return with an independent LAN receiver to measure offset, drift and recovery, and with a clean Windows installation to verify distribution. |
| Blocked | M18/1 | All [Medias](evidence/mapgyver-m18-medias-file-drop-2026-11-19.json), [editor](evidence/mapgyver-m18-editor-file-drop-2026-11-19.json) and [Matrix/App Control](evidence/mapgyver-m18-matrix-app-drop-2026-11-19.json) targets passed with disk-backed Windows WebView2 input. Return with direct Explorer-to-MapGyver input to verify actual drags, rejection, Undo and reload. |
| Blocked | M18/4 | The [Shader Editor and file reload](evidence/mapgyver-m18-embedded-glsl-2026-11-19.json), [live Media textures](evidence/mapgyver-m18-shader-textures-2026-11-19.json), [ISF persistent passes](evidence/mapgyver-m18-isf-history-2026-11-19.json), [ShaderToy Buffer passes](evidence/mapgyver-m18-shadertoy-buffers-2026-11-19.json), [embedded ISF inputs](evidence/mapgyver-m18-isf-uniforms-2026-11-19.json), [embedded GLSL/ShaderToy uniforms and FragCoord metadata](evidence/mapgyver-m18-glsl-uniforms-2026-11-20.json), [File-mode uniforms](evidence/mapgyver-m18-file-uniforms-2026-11-20.json), [local Shader Library](evidence/mapgyver-m18-local-shader-library-2026-11-20.json), [online ISF catalog](evidence/mapgyver-m18-online-isf-library-2026-11-20.json) and [FragCoord.XYZ gallery](evidence/mapgyver-m18-fragcoord-library-2026-11-20.json) are verified. [ShaderToy API fixture](evidence/mapgyver-m18-shadertoy-library-2026-11-20.json) passed. Return when the API is reachable with a valid app key to browse, drop and render a supported live shader and reopen it. |
| Waiting | M09/1 | After all feature and retained qualification gates pass, including M17 and M18, complete Q01–Q06, actual-app statistics and Windows artifact checks, including high-refresh interaction. [Retained native Matrix case](evidence/mapgyver-m13-picture-acceptance-2026-11-07.json): after explicit Layer exposure, the timed three-source interruption assertion still fails; two experiments exhausted, cause unproven. Return at final qualification to this exact case after software prerequisites and reconcile actual captured sources against the original retention contract. No full five-test native target pass is claimed. Reconcile remaining older source-drop/Reference fixtures before final regression. [Supplementary legacy Matrix UI failures](evidence/mapgyver-m13-transition-metadata-2026-11-07.json): the parameter fixture stops at Blend Mode after opacity; the viewport fixture’s center header clicks leave the Matrix inspected and its Time-control wait expires. Both hosts exit0, pages/rejections are clean, causes unproven. Return at final regression to reconcile current hit regions and selection/history settling, then complete both original fixture scopes; no full UI-suite pass is claimed. [Global product-tool contract debt](evidence/mapgyver-m10-bundled-runtime-2026-11-09.json): reconcile legacy app-local UI-watch and desktop-shutdown assertions with their current shared owners, then rerun the full tool contracts before final qualification. |

**M09 parallel software return.** The default parallel Video suite failed the typed-policy
generic QuickJS callback assertion and the timed-column preload `!idle.is_current()` assertion
in separate runs. All 110 Video tests passed sequentially, with six hardware tests ignored.
Cause is unproven. Fix or reconcile those failures and rerun the original parallel suite
before final qualification.

**M09 test-feature return:** [The new optional-boundary check](evidence/mapgyver-m10-source-allocation-2026-11-13.json)
found four unchanged native-test calls to qualification-only `capture_pixels` under bare `d3d11`.
Before final qualification, gate those fixtures with their required feature and rerun the original
all-target command. Without FFmpeg, the production d3d11 library and complete qualification
all-target strict checks already pass; no bare-d3d11 all-target pass is claimed.

## Sequence Media

The Windows app's clip animation check exercised the hierarchical Animate menu, lane
hiding and reopening, removal and Undo, gradient and stepped keys, and audio gain key
editing. Duplicated blocks retained the shared source binding and remapped their own
positioning targets. The 14 focused Rust tests passed, including independent clip playback,
project reopen and migration from the old Audio Block envelope. The positioning browser
check still passed with rendered pixels. The broader Audio Layer workflow remains blocked
at the previously recorded replacement-undo failure.

Windows workbench checks covered Timeline authoring, positioning, per-panel target restore,
cold Video cuts and seeks, and playback with the editor closed. Headless file tests covered
frame-aligned Duration extension, replacement trims and Undo/Redo. The Windows audio suite
passed all 16 tests, and five Sequence audio tests passed five additional runs. Those checks
covered gain changes, metadata edits, seeks and a stalled actor. The broader Audio Layer
browser check hit a pre-existing replacement-undo failure. An embedded Curve editor now keeps
key, segment, and handle interaction in the current Inspector. Selection-only clicks no longer
open history edits, and a new drag can capture while the previous Curve edit finishes. The shared
browser fixture covered nested handle editing and the delayed edit handoff. The MapGyver runtime
check passed live key editing and exact Undo/Redo. Physical listening, dedicated App Control
  layers, layer/group blending, and external timecode remain open. The isolated Windows
  workbench verified opt-in Media Layer and Layer Group channels in the Inspector and
  Reference picker, distinct Media Preview and mapped Screen pixels, Undo/Redo, copy,
  and project reload including older projects without the new settings.
[Editor and test links](../architecture/mapgyver-sequence.md) ·
[Headless clip lengths](../../apps/mapgyver/tests/headless/sequence-video-length.mjs) ·
[PCM regressions](../../apps/mapgyver/src/audio/playback/tests/sequence.rs) ·
[Curve selection](../../apps/mapgyver/tests/browser/curve-selection.mjs)

## Web Media

Windows x64 development checks covered Screen pixels, browser input, local HTML isolation,
typed page controls, texture input, first-use provisioning, interrupted download and offline
reuse. They used a staged runtime and do not qualify published packages.
[Windows Screen fixture](../../apps/mapgyver/tests/browser/native-web-media.mjs) ·
[Provisioning fixture](../../apps/mapgyver/tests/headless/web-runtime-provisioning.mjs)

On Windows x64, the NVIDIA RTX 5080 Laptop GPU and staged CEF 156.0.31 helper were tested
with the workbench minimized and preview editors closed. The independent Spout receiver
matched page frame IDs to exact output versions. The target is at most 0.1% missing frames
and a whole-cohort p95 age of at most 50 ms.

| 1080p60 development sample | Distinct frames received | Missed | Whole-cohort p95 upper age |
| --- | ---: | ---: | ---: |
| WebGL baseline, 120 s | 6163 / 7201 | 14.41% | Unbounded |
| WebGPU baseline, 120 s | 6967 / 7200 | 3.24% | 25.37 ms |
| WebGL with recent-frame retention (25 ms age limit), 120 s | 7192 / 7200 | 0.111% | 34.03 ms |

The baseline Windows trace located gaps at renderer sampling. The retention result remains
above the delivery limit and does not qualify the current 35 ms path, WebGPU, installed
playback or physical presentation. On Linux, headless input and the portable route were
exercised under WSL/Xvfb and llvmpipe. Native Web pixels and timing require a Vulkan DRM
render node. On macOS, both runtime archives passed staging and offline reuse with test
executables. Native app startup, IOSurface pixels and timing remain open. Published runtime
pins and installed 1080p60 qualification remain open on the supported desktop targets.
[Cadence fixture](../../apps/mapgyver/tests/browser/native-web-cadence.mjs) ·
[Portable renderer fixture](../../golden/crates/golden_video/tests/web_renderer.rs)

## Other release checks

- **Matrix OSCQuery.** The extracted local unsigned Windows x64 NSIS bundle, built without
  bundled NDI, passed desktop Inspector, headless transport and Windows managed-process checks.
  All five FFmpeg DLLs matched their pins. Verify silent install and uninstall in a Windows
  profile without MapGyver installed.
  [Transport checks](../../apps/mapgyver/tests/headless/matrix-oscquery-transport.mjs) ·
  [Managed-process checks](../../apps/mapgyver/tests/headless/matrix-oscquery-managed.mjs)
- **Desktop updates.** Verify an installed upgrade between signed releases on Windows and macOS.
  Browser fallback is used for Debian packages.
  [Signing setup](../../apps/mapgyver/README.md#desktop-update-signing)
- **OMT video.** The Windows x64 workbench passed an independent round trip at 128×72 and
  24 FPS before and after reopening. Silent installer qualification remains open.
  [OMT setup and behavior](../architecture/mapgyver-omt.md)
- **Windows GPU startup.** The Automatic adapter fallback passed on the local setup. Retest the
  updated installer on the original reporter's hardware. [GPU notes](mapgyver-m11-gpu.md)

## Evidence and maintenance

- [Qualification contract](mapgyver-qualification-contract.md) owns the workloads, budgets,
  runner method and NVIDIA Overlay prerequisite. The user's 16 November Overlay Off setting
  stands until they report a change or authoritative evidence shows otherwise.
- [Evidence directory](evidence/) retains qualification receipts, including failed runs, and
  captures consumed by tests. [Historical acceptance through 2 November](https://github.com/Golden-Geek/MapGyver2/blob/1485d2bfacf6ec3843abc10fd868d1576b817d56/docs/progress/mapgyver-evidence-through-2026-11-02.md)
  and the [previous detailed ledger](https://github.com/Golden-Geek/MapGyver2/blob/ad8ffb269f9bdcfe79f11740b831576e16483317/docs/progress/mapgyver-ledger.md)
  are preserved in Git history. Their old execution instructions are superseded.
- Update the acceptance table and return conditions in place. Keep validated results linked
  from their owning report. Do not turn temporary run notes into new gates or credit partial
  checks as Accepted.
