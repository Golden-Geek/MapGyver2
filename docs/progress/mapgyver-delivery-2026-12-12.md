# MapGyver delivery notes through 12 December 2026

**Delivery through 12 December 2026 · 132/156 gates accepted (85%) · 9/21 phases complete**

[Implementation plan](../plan/MapGyver_Implementation_Plan.md) ·
[Qualification ledger](mapgyver-ledger.md) ·
[Beta 12 release notes](../../apps/mapgyver/releases/1.0.0b12.md)

## Media Extension SDK

M20 is in progress. Golden owns package discovery, typed extension nodes, operations, and
dockable panels. MapGyver contributes the Media extension point and routes extension output
through its ordinary Preview, Composition, Screen, and Recorder paths.
The first Golden commit adds package validation, local installation, developer folder
discovery, and a CLI to validate and pack extensions. Native CI verified package validation,
installation, and discovery on Windows, macOS, and Linux. M20/1 is accepted.
A non-media Golden node fixture now installs a Counter package and creates it through
the normal Add Item catalog. Windows and Ubuntu tests verified typed parameters, grouped
Undo and Redo, and save/reopen with the package absent. The document retained its node
identities and references, and the fixture resolved the same node again with a compatible
package.
Golden's WebAssembly worker now compiles and executes extension operations away from the
engine thread. Windows and Ubuntu tests covered instruction and memory limits, invalid
guest output, and rejection of results after project replacement. The Rust starter was
built, validated, and packed on Windows. The same archive installed and returned its
expected result on both platforms.
Golden's shared desktop and headless host now discovers packages before publishing the
first project. Apps can opt into a local store and expose declared node types through
their normal Add Item catalogs. Launch flags support archive installation and developer
directories. The non-media headless fixture passed on Windows, macOS, and Linux, including
New, Save, Open, and reopening with the package absent.
The host can now invoke installed WebAssembly operations through its authenticated HTTP
API and native runtime. Windows, macOS, and Linux tests verified JSON results, authoring permissions,
instruction limits, malformed output, and rejection of pending and new requests from a
replaced project. Golden scripts can call installed operations through
`gc.invokeAppOperation` and receive `onAppOperationResult` on a later engine turn.
Headless fixtures on Windows, macOS, and Linux verified that a script receives a guest
failure and can then complete another operation.
The authenticated panel catalog serves package assets for isolated web panels. Transport
tests passed on Windows, macOS, and Linux. Golden's workbench lists installed panels in the
dock menu and restores them by stable package ID. Panels can follow selection or bind to a
node, group typed parameter edits, and call declared WebAssembly operations.
The non-media Counter fixture passed in Chromium on Windows and Linux. It exercised grouped
undo and redo, tab switching, dock restoration, selection, operation denial, guest failure
recovery, and project replacement. The TypeScript starter built, validated, and packed on
Windows.
The Windows native fixture installed the Counter archive through the shared desktop launcher.
WebView2 158.0.4370.61 verified panel authoring, history, and dock restoration. An iframe's
attempt to invoke the native window command left the window state unchanged. Save and reopen
preserved the node identity and typed values with the package absent. Reinstalling restored
the editor and operation. The same saved project opened headless and passed edits, undo and
redo, and operation invocation with no editor. M20/2 is accepted.

Golden Video now validates an ordered WGSL compute chain before allocating its resources.
It binds persistent buffers and textures on the caller's device and uses Golden time to
handle pause, reset, and repeated demand at the same tick. The same Slime shader ran two
reset and three update passes on Windows native D3D11 and wgpu over DirectX 12. The
fixture checked the seeded and updated pixels, pause and reset, and identical output
when a second demand reused a tick. Ubuntu ran the same wgpu fixture on llvmpipe over
Vulkan. The macOS job compiled the Metal path and passed the device-independent tests.
Render-plan ownership, resource retirement, shared output across MapGyver consumers,
canvas and instanced drawing, and reusable 3D viewport helpers remain part of M20/3.

[Acceptance gates](../plan/MapGyver_Implementation_Plan.md#m20--deliver-the-media-extension-sdk) ·
[Golden package commit](https://github.com/Golden-Geek/GoldenCore/commit/017068860c8d74b3cae3dd33484aaa67fa780f5b) ·
[Golden node fixture](https://github.com/Golden-Geek/GoldenCore/commit/665f296b7651fbfe86a517eab32b625a57b798d3) ·
[WebAssembly worker and starter](https://github.com/Golden-Geek/GoldenCore/commit/3c8ba81744ede6c56f9127f614d3837799e10915) ·
[Native SDK test matrix](https://github.com/Golden-Geek/GoldenCore/actions/runs/48964043837) ·
[Shared host tests](https://github.com/Golden-Geek/GoldenCore/actions/runs/48965868679) ·
[Hosted operation tests](https://github.com/Golden-Geek/GoldenCore/actions/runs/48978941076) ·
[Script operation tests](https://github.com/Golden-Geek/GoldenCore/actions/runs/48983095774) ·
[Panel transport tests](https://github.com/Golden-Geek/GoldenCore/actions/runs/48983807342) ·
[Workbench and cross-platform tests](https://github.com/Golden-Geek/GoldenCore/actions/runs/48986230105) ·
[Native desktop and headless fixture](../../golden/crates/golden_core/tests/fixtures/extension-workbench/README.md) ·
[Fixture compile and SDK matrix](https://github.com/Golden-Geek/GoldenCore/actions/runs/48988410055) ·
[TypeScript panel starter](../../golden/crates/golden_extensions/examples/panel-starter/README.md) ·
[Golden Video compute](https://github.com/Golden-Geek/GoldenCore/commit/34fbdf7548c6c147cbdb58c2fb9f9c851a63e378) ·
[Compute test matrix](https://github.com/Golden-Geek/GoldenCore/actions/runs/48990467768)

## Current qualification

The reported shadow banding reproduces in the previous Windows build without Video decoding.
A lossless grayscale ramp with 48 shadow codes collapsed to eight in Media Preview. One
project-wide Color precision setting in Project Settings → Render Quality defaults Media
and Screens to 16-bit float working color and offers an explicit 8-bit Economy option.
The Render Quality group is always on. Windows Media Preview and the mapped Raw and 2× Smooth
Screen paths preserved all 48 codes exactly. The setting applies live and supports Undo and
project reopen. This does not change the final connector or encoder bit depth.
Native Video file workers now wake at the prepared frame boundary when it precedes the normal
poll, and Windows outputs use the renderer's cadence origin instead of re-anchoring to first
delivery. The renderer samples the committed Video clock and GPU publication without taking the
writer locks. Two 1080p60 numbered-frame runs delivered all 720 measured frames in sequence,
without repeats or skips. The user accepted 60 fps as the scope of this feedback gate. Higher
rates remain available. Sustained and physical playback qualification is still open.
[Local color and cadence evidence](evidence/mapgyver-render-quality-2026-12-11.json) ·
[Shadow ramp fixture](../../apps/mapgyver/tests/headless/render-quality.mjs) ·
[Numbered Video fixture](../../apps/mapgyver/tests/browser/native-video-cadence.mjs)

Windows 4× anti-aliasing now uses 126.6 MiB less memory per tested 1080p or 4K Screen
generation. Pixel, allocation and retirement checks passed on Intel and NVIDIA. NVIDIA
1080p still meets the timing budget. NVIDIA 4K and both Intel sizes improved but remain
over budget. Next, reduce render cost at those sizes and rerun the same comparisons.
Physical recovery and mixed-display checks remain open. No manual action is needed now.
[AA results](mapgyver-m14-antialiasing.md#sustained-comparison--2026-11-25) ·
[Display checks](mapgyver-m14-screen-defaults.md)

## Recent delivery

- **Particle groups.** Light Groups share light settings across their members. Perlin Noise
  layers move grouped emitters, forces, and lights within a box or sphere centered on the group.
  Solid particles use up to 32 active lights per scene, and zero intensity frees the slot.
  [Particle authoring](../architecture/mapgyver-particle-media.md)
- **Recorder.** A take can save multiple Media, Channel and composed Screen outputs plus
  routed audio. The top bar groups Record/Stop and settings, and the compact track
  outliner shares the Medias and Screens dock. The Windows workbench fixture decoded
  H.264, H.265, ProRes and Hap files, verified an identical Media/Screen change frame,
  and checked a standalone stereo WAV.
  Windows and macOS packaging use the same FFmpeg build for playback and recording.
  The Debian package declares FFmpeg as a runtime dependency.
  The Windows x64 workbench fixture recorded all four video formats and embedded audio
  with only the packaged encoder available to MapGyver.
  [Recorder guide](../architecture/mapgyver-recorder.md) ·
  [Checks](evidence/mapgyver-recorder-2026-12-10.json)
- **Solid particle meshes.** The Particle editor can render tessellated spheres and
  sharp or rounded cubes with a shared material and up to four scene lights. Directional,
  Spot, and Omni lights support optional particle shadows. Windows D3D11 and portable
  wgpu preview fixtures checked silhouettes, lighting, shadows, depth across pools,
  and project reload. Sustained mesh throughput and physical outputs remain open.
  [Authoring guide](../architecture/mapgyver-particle-media.md#solid-mesh-rendering)
- **Particle System.** The editor adds Orthoradial, Radial, Perlin, Curl and Orthoaxial
  forces, a Scale Over Life curve, and shared Emitter and Force Groups with animated Circle
  and Line patterns. Windows D3D11 mapped Screen pixels and portable wgpu preview pixels
  verified the new behavior. Startup automation covered group limits, Undo, and project
  round-trips, including older particle projects.
  Vortex adds an adjustable pull toward its spin axis.
  The Scene Outliner uses Golden's searchable tree with filled particle icons, shared group
  settings, and per-node enable switches. Numeric controls no longer impose arbitrary caps.
  Scenes can store additional forces and Force Groups. Up to 32 built-in force slots fill in
  Outliner order. Zero-effect forces release slots based on the current parameter values.
  Enabled forces show a pause icon when inactive and carry a warning if they were bypassed.
  Scene settings live under Particles. Disableable folders organize emitters, forces, and
  behaviors without moving Particles or Output Camera, and scenes can retain no emitters.
  Outliner eye buttons hide viewport gizmos without disabling objects, and a held drag
  paints the first eye's new state across rows. The toolbar below search filters force,
  emitter, and unselected gizmos. Overridden eyes are blue and locked until the
  filter clears, preserving individual eye states.
  Emitter and Force Groups show read-only gizmos for each generated member at its
  live simulation position. New Force Groups start with Local Force on.
  Add multiple shared forces to a Force Group through the Scene Outliner. Each force
  has independent settings and enablement, and uses the group's member count and animation.
  Emitter and Force Groups combine multiple patterns in Outliner order, with independent
  Weight, Add, Mix, or Subtract, and animation controls for each layer. Circle layers
  can orient members along the tangent, with shared Rotation applied as an offset.
  Their disableable Animation Speed preserves the current position when edited.
  Animation Fade Time eases motion in and carries the current momentum into a smooth return
  to the authored phase when disabled.
  Drag adds targeted damping, and Perlin and Curl
  support up to five octaves while retaining the single-octave defaults in older projects.
  The Windows workbench and portable previews verified targeted damping and force bypass.
  Scenes now admit up to 2,000,000 live particles, with full-sphere Omni emission for
  standalone and grouped emitters. Windows D3D11 and portable wgpu tests verified births
  and output with emitters set to 2,000,000 births/s. Both editor
  paths drew all eight pools through the same simulation state as their channel output.
  The viewport now has separate Move, Rotate and Scale tools, shape-specific handles, and
  a camera-aligned perspective view cube with orthographic axis views. The viewport fills its
  pane and animates both Frame Selected and Frame All.
  The Output Camera and its target have independent Move handles and a link toggle for moving
  both together without changing their offset. Color Boost no longer has a fixed range.
  Emitters also latch Birth Color, while an optional scene color overrides live particles.
  Color Over Life and Color Over Speed are optional Golden gradients, and Scale Over Life
  now uses its curve's own enable switch.
  Plane and Torus add oriented emission surfaces. Plane emitters can sample a live Media
  mask. Mesh emitters support five procedural shapes and custom FBX, OBJ, STL, GLB and
  glTF geometry with vertex, edge, surface and volume emission. The creation menu groups
  particle objects under Emitters and Forces.
  [Emission shapes fixture](../../apps/mapgyver/tests/headless/particle-emission-shapes.mjs)
  Built-in forces expose Local Force
  first, with separate inside and outside weights and smoothstep fade in local mode.
  Standalone forces default to global.
  Optical Flow Force and Optical Emitter share a GPU motion field for matching Media inputs.
  They use the authored projection plane in 2D and can use a grayscale depth surface in 3D.
  The force can act along the full projection axis or fade out with distance.
  Windows D3D11 and portable wgpu headless runs verified motion without a separate Video preview,
  quiet static input, 2D and 3D birth positions, and local/global force response in rendered pixels.
  The fixture also checked mode changes, Undo/Redo, and saved texture references after project reload.
  [Optical particle fixture](../../apps/mapgyver/tests/headless/particle-optical.mjs) ·
  [Optical particle controls](../architecture/mapgyver-particle-media.md#optical-flow-force-and-optical-emitter)
  Orient Particle defaults to Face Camera. Along Velocity follows projected motion and
  reveals Particle Stretch to adjust length without affecting width.
  Particle Inspector sections now use standard Golden folders, and Capacity, Rate,
  and Stretch are draggable. Additive is the default Blend Mode, with Alpha and
  Soft Additive available. Soft Additive brightens overlapping particles with a
  gentler roll-off. Color Boost keeps overbright RGB in Additive and Alpha. The Output Camera
  orbits a target with independently animatable Pan and Tilt in Standard mode. Roll and
  Roll Speed rotate around the camera's viewing axis. Its Animation folder
  can be disabled, and speed edits retain the current angles. The editor previews the
  animated camera along a continuously recorded trail and a prediction. Disabling animation
  carries the current momentum into the return, and the camera toolbar's Path slider controls
  the displayed time range. The editor also feathers the grid edges and eases notched wheel zoom.
  The Output Camera's Depth of Field folder has its own enable switch. It keeps
  the original Soft style and offers Fast, Gaussian,
  and hexagonal Bokeh. Blur Brightness adjusts the light in wide halos without
  changing opacity or the sharp area. Focus Range extends that area in front of
  and behind Focus Distance.
  The Output Camera's Background Color defaults to opaque black and supports transparency.
  Projection Mode offers six routable Room faces, a partial or wrapping Cylinder, and
  180°/210° Dome Master or equirectangular output. Room checkboxes mute the face signal
  without changing its route. The immersive camera can move and rotate as one rig, and
  distance fades and depth of field apply in all four modes.
  [Projection rendering fixture](../../apps/mapgyver/tests/headless/particle-projections.mjs)
  [Projection Inspector check](../../apps/mapgyver/tests/browser/native-particle-projections.mjs)
  [Windows editor check](../../apps/mapgyver/tests/browser/native-particle-controls.mjs) ?
  [Rendered appearance check](../../apps/mapgyver/tests/headless/particle-appearance.mjs)
  [Scale fixture](../../apps/mapgyver/tests/headless/particle-scale.mjs)
  [Particle System guide](../architecture/mapgyver-particle-media.md#authoring-forces-patterns-and-size)
- **Sequence.** The docked editor supports media, audio, curves, triggers and cues. Timeline
  editing includes trimmed filmstrips and waveforms, fades, clip-local parameter animation
  and gain envelope lanes, layer groups and locks, frame snapping, and clip positioning in
  2D. Media Layers and Layer Groups can
  expose independent channels alongside Final. Windows checks covered authored output
  with the editor closed, cold Video cuts and seeks, and live audio edits without queue resets.
  [Sequence editor guide](../architecture/mapgyver-sequence.md) ·
  [Remaining Sequence work](mapgyver-ledger.md#sequence-media)
- **Matrix.** Rounded cards and tinted Group panels separate selection from playback. Layer
  timing, transition inheritance, nested navigation, and saved OSCQuery controls use typed
  Inspector parameters. Windows workbench and headless checks covered managed app startup,
  late discovery, and state and action delivery.
  [Grid behavior](../architecture/mapgyver-matrix-grid.md) ·
  [Matrix playback and OSCQuery](../architecture/mapgyver-matrix-controls.md)
- **Media authoring and preview.** Empty Matrix, Sequence and Composition editors can create
  and open media in one Undo step. The first media can fill an unassigned first Screen Surface
  without creating a Screen or replacing a source. Native previews retain the previous image
  during cold source switches. Screen Warping shows when its Screen is disabled.
  [First-media check](../../apps/mapgyver/tests/browser/first-media-screen.mjs) ·
  [Preview check](../../apps/mapgyver/tests/browser/preview-tab-handoff.mjs)
- **Inputs and outputs.** Windows x64 OMT video works as a Media input and Screen output.
  NDI receive and send with routed audio passed local checks. Webcam settings use Golden's
  standard Inspector. New Webcam media select the first detected camera. Each manual override
  is one optional value, off by default so the camera keeps its own settings.
  Older parameters with generic type labels regain their setting names, including Capture
  Resolution. The channel header shows the live capture resolution, frame rate, and pixel format,
  with no manual reload button.
  Horizontal Flip is on by default and changes the rendered feed without restarting capture. Kinect v2
  pixel modes, built-in Media FX, Custom Shader FX and Screen masks use their supported Windows paths.
  [OMT contract](../architecture/mapgyver-omt.md) ·
  [NDI evidence and remaining LAN checks](mapgyver-ledger.md#execution-board-and-return-queue) ·
  [Webcam checks](../../apps/mapgyver/tests/browser/webcam.mjs) ·
  [Media FX check](../../apps/mapgyver/tests/browser/native-media-fx.mjs) ·
  [Built-in FX check](../../apps/mapgyver/tests/browser/native-builtin-fx.mjs) ·
  [Screen mask check](../../apps/mapgyver/tests/browser/screen-masks.mjs)
- **Media FX.** Edge Detection can smooth camera noise and keep source colors. Keying now
  has independent HSV ranges, inverse extraction and multiple perceptual color swatches, all
  with an overlay preview. LUTs include 11 looks and custom lookup-table images. Pixel Sorting
  has a temporal Mosh mode alongside strict sorting. The native built-in test samples rendered pixels.
  Feedback Loop adds recursive trails with selectable blends and per-frame transforms, blur,
  and color shifts. The focused Windows check verifies menu creation, recursive pixels,
  live edits, bypass, Undo, and project reload.
  Lens Flare uses the current frame's highlights for Cinematic reflections, Anamorphic streaks,
  and Starburst rays, with adjustable Threshold, Intensity, and Size. The Windows preview check
  verifies all three styles, highlight tracking, live controls, Undo, and project reload.
  [Media FX controls](../../apps/mapgyver/README.md#media-fx)
- **Source parameters.** Shader and Web inputs now mirror their declarations as typed Golden
  Parameters without an exposure step. Compatible edits keep their node identities, labels can
  group inputs, and shader compile failures appear on the Shader Channel and its owning Media.
  Windows authoring checks verified changed defaults, insertion order, regrouping without identity
  loss, compile-warning recovery, Web reload and reopen, and Web Inspector edits in rendered output.
  [Shader authoring](../../apps/mapgyver/README.md#shader-media) | [Page author API](../web-media-controls.md)
- **Web Media.** Windows development checks covered URL and local HTML playback, input,
  provision/retry, page controls, and live texture input. Neither baseline engine met the
  1080p60 delivery budget. Frame retention improved WebGL but did not close the gate.
  Native Media Preview distinguishes Web loading from navigation, HTTP, runtime and frame
  failures. Reload can retry a failed page without editing its URL. Unrenderable sources show
  actionable warnings in native channel previews.
  Published runtimes, installed timing and native Mac/Linux playback remain open.
  [Preview warnings check](../../apps/mapgyver/tests/browser/native-media-warnings.mjs) ·
  [Page author API](../web-media-controls.md) · [Web qualification](mapgyver-ledger.md#web-media)

## Platform qualification

| Platform | Verified | Still open |
| --- | --- | --- |
| macOS | Both architectures passed relocated bundles and Rectangle and Fullscreen pixel checks. | Physical external-display cadence and recovery. |
| Desktop Linux | Ubuntu 24.04 and 26.04 packages passed clean installs, media, workbench and virtual display recovery. | Physical X11 and Wayland cadence and reconnect. |
| Raspberry Pi ARM64 | Debian 13 ARM64 package passed desktop, media and virtual output checks. | Native Raspberry Pi OS build and HDMI output. |
| Raspberry Pi armhf | Package install and headless authoring passed in emulation. | Desktop, media and Screen output on 32-bit Raspberry Pi OS. |
| Windows ARM64 | Native installer, headless authoring, WebView2 startup and independent installed H.264 Spout playback passed. | Interactive authoring, Media Preview, physical output and recovery, and a native NDI SDK. |

See the [platform return conditions](mapgyver-ledger.md#execution-board-and-return-queue).

## Remaining qualification

- **Controlled Windows desktop.** Check external display defaults and native New, physical
  pointer input and Explorer drops, display timing, and device loss during Video overlap.
- **Video, audio and Shared Texture.** Finish sustained timing, resource and recovery
  checks, routed physical audio capture and endpoint recovery, and the remaining GPU/format
  cases. Extended Video formats remain deferred until requested.
- **Independent or installed checks.** Qualify NDI on a separate LAN peer, ShaderToy with a
  live API key, clean Windows installs, and signed desktop updates. Repeat the Windows GPU
  startup check on the reporter's hardware.
- **Final Windows release qualification.** Resolve the 32-bit App Control retirement case
  and parallel Video and older Matrix/tool-fixture failures. Run the full app and installer
  regression after the retained prerequisites.

[Exact gates and return conditions](mapgyver-ledger.md#execution-board-and-return-queue)
