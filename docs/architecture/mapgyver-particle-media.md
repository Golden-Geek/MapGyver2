# Standalone Particle System media integration

## Million-particle scenes and Omni emitters

Set the Particle Scene's **Capacity** to as many as **2,000,000** live slots and
enter the emitter's **Rate** directly in particles per second. A steady population
is approximately Rate × Lifetime, capped by the scene capacity. For example,
500,000 particles/s and a 4-second lifetime fill the 2-million-slot scene on
Reset. Start with **Particle Size** at 1–2 px to limit overlapping transparency.
Frame rate depends on GPU, output resolution, overdraw and active forces or GLSL.

Choose **Omni** under an Emitter's **Shape** to launch evenly in every 3D
direction from its Position. Omni has no Rotation or Spread controls. It also
works as the Shared Emitter in Circle and Line groups. Point, Directional and
Box keep their original behavior.

Large scenes distribute simulation across up to eight backend-bounded pools with
unique scene-wide GLSL indices. The channel combines their premultiplied images in
pool order, and the independent editor view draws the same state through its own
camera without ticking it again. The pool buffers take about 122 MiB total at
maximum capacity, before render targets or other scene resources.

## Authoring forces, patterns and size

The Inspector uses Golden Folder nodes for Appearance, Emission, Physics, Positioning,
Simulation and camera settings. In **Particles → Appearance**, **Blend Mode** defaults to
Additive. **Soft Additive** uses screen blending so overlapping particles add less light
as each color channel approaches white. **Alpha** layers particles over one another.
**Color Boost** multiplies the final linear RGB after birth color, overrides and gradients,
without increasing alpha. Additive and Alpha retain RGB values above 1.0 until a downstream
SDR stage clips them. Soft Additive caps each particle's RGB contribution at 1.0 before blending.

**Output Camera** has a **Background Color** that defaults to opaque black in every projection
mode. Set its alpha to zero to composite particles over other media.

**Output Camera ? Positioning** has a starting Position and a Target Position. Pan and
Tilt orbit that target from the starting pose. The **Animation** folder can be turned
on or off. Pan Speed and Tilt Speed accumulate angles in degrees per second. Changing
either speed keeps the current angle, zero holds it, and negative values reverse it.
**Animation Fade Time** eases into the selected speeds when enabled. When disabled, the
camera carries its current pan and tilt velocities into the return and settles at the
authored pose. Zero switches instantly.

The **Particles** node contains capacity, transport, appearance, and the lifetime
and speed modifiers. It and **Output Camera** stay at the root of the scene.

Use **+** in the Particle Editor's **Scene Outliner** to add folders, emitters,
forces, or behaviors. Select a folder to add items inside it, or drag existing items
into it. Disabling a folder stops its emitters from spawning and bypasses its forces
and behaviors without resetting the simulation or changing their own enable switches.
Expand Emitter and Force Groups to select their Pattern and Shared Template nodes.
The starter emitter can be removed like any other emitter, and a scene can be empty.

Use the Inspector's relative drags or type exact numbers for positions, rotations,
force strengths, and other open-ended controls. Values such as speed, damping, and
size keep only the bounds required by their meaning. Capacity, member and octave counts,
normalized fractions, and camera and emission angles retain their domain limits.

A force's Target chooses All particles or one of the eight existing emitter tags.
Positive strength pushes in the direction described below. Negative strength reverses it
for acceleration fields.
**Local Force**, the first setting, is off by default. In that mode the force affects
its target group everywhere and has no move or scale controls. Radial, vortex, and
other position-based directions use world coordinates in this mode. When Local Force
is on, **Radius** defines a sphere around **Center**. **Inside Factor**
and **Outside Factor** multiply the strength on their respective sides of the sphere.
At **Weight Fade** 0%, each factor applies uniformly in its region. At 100%, smoothstep
fades the inside weight from full at the center to zero at the surface. The outside
weight rises from zero at the surface to full at twice the radius and stays full beyond
that. Intermediate settings blend the flat and eased weights.
Axial, Orthoaxial and Orthoradial use their local +Z axis for direction, not for weighting.

| Force | Positive strength |
| --- | --- |
| Radial | Away from the center in 3D |
| Orthoradial | Tangentially around the axis |
| Axial | Parallel to the axis |
| Orthoaxial | Away from the axis, perpendicular to it |
| Perlin | Through a smooth, three-channel gradient-noise field |
| Curl | Along swirls derived from the curl of a Perlin vector field |
| Drag | Slows existing velocity wherever the field applies, with a nonnegative damping rate |

For Perlin and Curl, Noise Frequency sets the base feature size and Noise Evolution
morphs the field without translating it: simulation time advances a fourth noise axis,
and the Curl force uses only spatial derivatives. Set Noise Evolution to zero to freeze
the noise pattern. Octaves adds up to four finer layers.
Roughness controls how strongly each successive layer contributes, and Lacunarity
sets its frequency relative to the preceding layer. A single octave is the default.
Both kinds normalize the weights so raising the octave count doesn't automatically
increase strength.

Drag has Damping in inverse seconds instead of signed Strength. Overlapping Drag
forces add their weighted rates. A Directional Force with Local Force off has uniform
strength, while the other force types still determine their direction as usual.

An **Emitter Group** or **Force Group** has one **Pattern** and one **Shared Emitter** or
**Shared Force**. The template's position is the pattern center. New Force Groups start
with **Local Force** on. A global Force Group does not offset its members by the pattern
and has no individual influence volumes. Circle uses the
pattern's local XY plane, and Line uses its local X axis. Size is the circle radius or
full line length. Shared force or emitter rotation remains independent of the pattern's
rotation. Enable **Animation Speed** for a looping orbit or a line that travels back and
forth. Changing speed or direction preserves the current phase. **Animation Fade Time**
eases motion in when enabled. When disabled, the pattern carries its current phase
velocity into a smooth return and comes to rest at the authored phase. Re-enabling
mid-return also preserves momentum. Zero Fade Time switches instantly.
**Phase** sets that starting layout. The viewport draws read-only member gizmos along the
pattern, showing each emitter's shape and each local force's influence sphere and axis
where applicable. The gizmos use the same relative motion as the renderer and inherit the group's
visibility. Edit the Pattern or shared template to change them. Simulation pause holds
the motion, and reset returns it to its starting phase. An emitter's Rate applies
to each member. Member counts share the existing eight emitter and eight force slots
per scene, including standalone objects and the primary emitter. These layout groups
are separate from the emitter tags used for force targeting.

**Plane** places births uniformly across a rectangle in local XY, using **Plane Size**
for its full width and height. **Torus** distributes births across the ring surface,
using **Inner Radius** for the hole and **Tube Radius** for the cross-section. Both
shapes use the emitter's Rotation and launch along local +Z with its selected Spread.

Set **Birth Color** on an emitter or Shared Emitter. It applies to future births only.
Enable **Particle Color** in the scene Inspector to override that color on every live
particle, including while paused. Disable it to return to the stored birth colors.
**Color Boost** is an unrestricted multiplier for the final linear RGB and leaves alpha unchanged.

Select **Particles** in the Scene Outliner to find **Color Over Life**, **Color Over Speed**,
and **Scale Over Life** in the Inspector. Their editors start folded. Both gradients
are off by default and use their own enable switches. Life uses
normalized age (0 at birth, 1 at death). Speed uses the particle's current velocity
magnitude, from 0 to **Gradient Max Speed** in scene settings. Enabled gradients
multiply the base RGBA and each other, before end-of-life fade. Use a white base
color to show gradient colors without tinting. New scenes start with a green-to-yellow-to-red-to-black
life gradient and a blue-to-red speed gradient.

**Orient Particle** defaults to **Face Camera**. Choose **Along Velocity** to align the
particle's length with its motion as seen by the current camera. This reveals **Particle
Stretch**, a length multiplier where 1 keeps the original proportions and 2 doubles
the length without changing the width. Particles with no visible motion keep the
camera-facing shape. Both settings redraw live particles, even while paused.

Use the **Scale Over Life** curve's own enable switch in the same Inspector.
Both axes are locked to 0–1. X is lifetime progress and Y multiplies Particle Size
(0 is invisible, 1 is unchanged). The default curve eases in from zero, holds near full
size, then eases back to zero. It is off by default. Toggling or editing any of
these effects redraws live particles without resetting their simulation.
Curves start compact when nested in another node's Inspector. Selecting a curve
directly gives it a taller plot. Drag the grip below the plot to resize it, or focus
the grip and use the up and down arrow keys.
Older projects import their saved scene color and emitter tint into emitter birth
colors, and their previous size-effect toggle into the curve's enable state. Saved scale
values above 1 are clamped to 1.

The authored state consists of typed Golden nodes and parameters. The renderer packs
one template per group and samples the same relative motion used by the viewport.
Scene Pause and Reset also apply to this motion. Projects saved with the former Animation
menu import Along Shape as enabled Animation Speed and Still as disabled.
It samples the shared Golden curve into a 30-point lookup. The vertex stage interpolates
size and samples the gradients. The two gradients share GPU space for up to sixteen
stops, packed in pairs with their authored positions and interpolation modes. Larger
gradients are sampled to fit, while the project retains all authored stops. D3D11 and
portable wgpu use the same bounds and register layout.

Run the [D3D11 editor and mapped Screen fixture](../../apps/mapgyver/tests/browser/native-particle-media.mjs)
with `--patterns` or the [startup automation fixture](../../apps/mapgyver/tests/headless/particle-patterns.mjs)
with `--portable-pixels` against a portable build. Use `--motion-pixels` for the focused
pattern trajectory and fade-back pixel check.

## Optical Flow Force and Optical Emitter

Add **Optical Flow Force** or **Optical Emitter** from the Scene Outliner. In **Optical Flow**,
set **Motion Texture** to a Media or Channel. Both tools measure motion from successive rendered
frames. A still or missing texture produces neither force nor births. **Optical Flow Sensitivity**
sets how much small motion gets through, and **Motion Strength** scales the resulting acceleration
or birth velocity. Negative strength reverses direction.

- **2D** maps the texture to the object's local XY plane using **Position**, **Rotation**, and
  **Plane Size**. The force acts within the projected rectangle along its entire normal axis by
  default. Enable **Local Force** to fade from full strength at the plane to zero at **Falloff Distance**.
- **3D** uses an optional grayscale **Depth Map**. Black is at the plane and white is
  **Depth Factor** world units along local +Z. This scales both displacement from the plane and
  motion along +Z. Local forces fade from the depth surface in this mode. With no depth input,
  3D behaves like the flat projection. Switching modes keeps the authored depth and falloff settings.
- **Optical Emitter** uses **Rate** as a ceiling. It tests positions on the projection and
  spawns only where it detects motion. Births take the local flow velocity and, in 3D, the depth
  surface position. Reset does not prefill births from an old image.

The renderer computes one bounded field for each demanded motion and depth texture pair, shared
across scenes, pools, and views. Sensitivity, transforms, falloff and strength are applied by the
consumers without resetting flow history. A new field takes one frame to establish its history.
Both backends keep these samples on the GPU. The fixed search area is intended for consecutive
frames, not tracking large jumps across edits or cuts.

## Initial integration

Phase 1 traces Shader Media at MapGyver `7e27c30c2` and Golden
`f3dd1c36955022f45db20d6380a56c23c9781324`. The
[particle media goal](../../MapGyver2-Particle-Media-Goal.md) owns acceptance and progress.

## Trace from Add Media to output and disposal

1. **Create.** The [media backend catalog](../../apps/mapgyver/src/media/creation.rs) exposes
   `mapgyver.media.shader` to Golden’s Add Media menu. The menu and the `mapgyver.media`
   `CreateMedia` operation share the [subtree factory](../../apps/mapgyver/src/media/authoring.rs).
   It creates a `MediaNode` with a channel and a stable media/channel UUID pair.
   `assign_first_media` fills the first unassigned startup Surface for the first manager Media.
2. **Author and persist.** [ChannelNode](../../apps/mapgyver/src/media/channel_node.rs) declares
   Format, Source, Shader Code, File, and texture references as typed Golden parameters. Its
   [uniform authoring](../../apps/mapgyver/src/media/shader/uniforms/authoring.rs) adds typed child
   parameters and reconciles surviving input keys on layout changes. The generic project codec
   reconstructs nodes through [AppNode](../../apps/mapgyver/src/app/mod.rs), with product admission
   in [persistence.rs](../../apps/mapgyver/src/media/persistence.rs). A project saves the node tree
   and values, not the compiled shader or GPU handles.
3. **Capture and prepare.** [Channel capture](../../apps/mapgyver/src/media/capture.rs) snapshots
   the demanded channels and dependencies with revision guards. The
   [media renderer](../../apps/mapgyver/src/media/rendering/mod.rs) gathers demand across Preview,
   Screen and other routes. Its [shader worker](../../apps/mapgyver/src/media/rendering/shaders.rs)
   compiles the demanded sources off the render and engine threads and wakes the renderer when
   preparation finishes. The [pass builder](../../apps/mapgyver/src/media/rendering/shaders/passes.rs)
   builds the ordered draws for a channel texture. Consumer branches sample that texture rather
   than owning separate source programs.
4. **Tick and draw.** The [video worker](../../golden/crates/golden_video/src/runtime/worker/plans.rs)
   samples Golden time and admits content work at its cadence. Cached presentation can run
   separately without a new content tick. The
   [D3D11 renderer](../../golden/crates/golden_video/src/native/backend/render.rs) evaluates demanded
   passes in order on the host device. Shader passes from one effect share a
   [frame sample](../../golden/crates/golden_video/src/native/pipeline/shader.rs), and a Screen
   mapping and native Preview live in the same Windows presentation runtime. The shader clock is
   a useful deduplication example, not a lifecycle model for mutable particle state.
5. **Remove, reload and recover.** The source worker drops cache entries that are no longer
   wanted. Project replacement fences old captures, clears media entries and replaces the video
   runtime’s project epoch. Plan generations retire only after their tracked GPU work completes.
   Closing the renderer closes the runtime. Shader Media reports compile failures and clears
   the invalid source’s output. Particle behavior edits must instead keep the last valid program.

## Extension points for the next turn

- **Document.** Register `Particle System` in the same factory and keep one ordinary output
  channel. Use the [Sequence media subtree](../../apps/mapgyver/src/media/authoring.rs) as the
  precedent for a media-owned scene. Add the scene, emitter and camera as registered Golden nodes
  with typed parameters, not a scene JSON field. Use the output channel’s resolved render extent,
  not the editor viewport size. Capture an immutable view of resolved parameter values for the
  renderer. Key each live simulation by media identity within its project and device lifetime so
  reload and duplication cannot alias state. Parameter or route revisions alone must not replace
  the pool.
- **GPU.** The pinned [public render plan](../../golden/crates/golden_video/src/plan/mod.rs) has
  fragment draws and previous-frame textures but no compute, structured storage or instanced
  draw operation. The [backend trait](../../golden/crates/golden_video/src/runtime/backend.rs) is
  crate-private. Extend `golden_video` with a bounded, app-neutral GPU pass and resource contract
  for compute and instanced rendering on the host device. Keep emission, integration, camera,
  behavior binding and scene policy in MapGyver. Charge pool bytes to resource admission and retire
  them with GPU completion fences. Record the verified, published Golden revision before updating
  the product pin. Do not start a second device, implement per-consumer simulations, or route
  particle state through a CPU readback. Advance once on an admitted content tick, not on plan
  publication, output presentation or viewport repaint. For lifecycle work, use the same
  `TimeSnapshot`/epoch convention as the existing media transport and explicitly handle time
  discontinuities rather than integrating a seek-sized delta.
- **Editor.** Golden provides the generic Inspector, Vec3/float/enum/color/reference parameters,
  selection, history and `createUiEditSession`. The
  [spatial editors](../../apps/mapgyver/ui/src/lib/spatial) are a precedent for coalescing a
  pointer gesture into one edit. Store spatial-role information on the parameter declaration or
  stable definition metadata. Keep the 3D viewport and gizmos product-owned. Golden’s
  [GraphCanvas](../../golden/packages/golden-graph-ui/index.ts) is a 2D presentation widget and
  can be an alternate scene view if useful. It is not the scene model or the 3D renderer.
- **Behavior source.** Keep stable definition and input IDs separate from source and display
  names. Reuse the [Shader Editor](../../apps/mapgyver/ui/src/lib/shader) source control and the
  [project-relative asset locator](../../golden/crates/golden_assets/src/locator.rs) conventions.
  Definitions and instances own typed declarations and values. Parameters update buffers on the
  existing program. A successful source revision swaps only the compiled hook and a failed one
  reports a diagnostic against the authored source without displacing the working program.

## Coordinates and compilation

Use +X right, +Y up, and +Z forward. The default output camera sits on −Z looking into +Z.
Oriented nodes use local +Z as forward. Translations are in scene units and angles are in
degrees, with local edits resolved through the owning node’s transform. Legacy projects
reflect stored spatial Z positions on load once. Authored Euler angles are retained, and
existing GLSL definitions receive legacy coordinates through a compatibility wrapper.
Camera projection and clip depth are converted at the backend boundary. The top-left texture boundary is
as `(0, 0)`, with texture Y down as in MapGyver’s media and Screen layout. Editor and output
cameras have independent transforms over the same world and simulation. The renderer writes a
linear, premultiplied-alpha media image over the authored camera background.

The [pinned fragment compiler](../../golden/crates/golden_video/src/shader/compiler.rs) uses
Naga’s GLSL frontend and validator, writes HLSL, then runs D3DCompile for `ps_5_0`. It is gated to
Windows D3D11 and cannot compile a spawn or force hook as-is. The
[portable renderer](../../golden/crates/golden_video/src/wgpu_backend/mod.rs) instead uses WGSL
pipelines and does not execute Golden’s fragment-program operation. For particle hooks, wrap the
authored functions in an engine-owned GLSL 450 compute entry point, validate the resulting module
and resource layout, then lower to D3D11 `cs_5_0` through the HLSL/FXC route or to WGSL for wgpu.
That is the proposed path based on the checked-in backends, not a verified compute compiler yet.
Prove compilation, bindings and dispatch on each backend before advertising support. Hooks do not
declare their own entry point, resources, dispatch or synchronization.

The existing target matrix is Windows x64/ARM64 on D3D11, macOS Apple Silicon/x64 on wgpu Metal,
and desktop Linux x64/ARM64 on wgpu Vulkan or GLES. Qualify Windows first on the available Intel
Graphics and NVIDIA GeForce RTX 5080 Laptop GPU. Then verify native Windows ARM64, representative
Metal and Vulkan devices, and compute/buffer limits on the selected Linux adapter. A headless
ARMv7 run does not qualify desktop GPU support. The [platform status](../progress/mapgyver-status.md)
tracks the remaining Pi and desktop hardware gaps. Use 1080p and 4K for the proposed comparison,
with a default, representative and admitted maximum pool size fixed before performance runs.

## Baseline checks

Windows x64 on 2026-12-10, using Rust/Cargo 1.97.0 (MSVC), Node 26.5.0 and npm 11.17.0:

- Locked MapGyver tests passed (six `shader` tests and one `media::tests::duplication` test).
  MapGyver formatting and both npm workspace type checks also passed.
- The existing bundled WebView2 app passed `native-shader-parameters.mjs` and
  `native-shader-diagnostics.mjs`. These cover typed inputs, live file replacement, real GLSL/ISF
  output and compile diagnostics.
- `native-shader.mjs` passed the mapped Screen pixel checks for half-alpha GLSL, an invalid
  source, recovery and reopening the saved shader. The broader script did not finish. An open
  dock group menu intercepted its next click on the Shader row at line 191. No product behavior
  or fixture was changed in this documentation phase to work around that baseline failure.

These are Shader Media and checkout baselines, not Particle System qualification.

## Phase 2 checkpoint

On Windows D3D11, Add Media → Particle System now creates a media-owned Golden scene with a
default point emitter, an output camera and one `Final` channel. The initial pool holds up to
768 particles and starts with visible emission. The generic Inspector exposes the scene,
emitter and camera parameters. The channel follows the normal media resolution policy and
the first media automatically routes into the existing startup Surface.

Golden `21d75b6eaf0ae9231a33278866f0e74ac1e514cc` adds the app-neutral native procedure.
It uses the render worker’s D3D11 device, a bounded structured buffer and an instanced draw.
Preview and mapped output consume the pass texture. The pool is separate from target size and
from the authored node tree. `particles.hlsl` is MapGyver’s bundled GPU program. It is not yet a
user-authored GLSL hook. The portable backend does not render this pass yet.

The [native acceptance fixture](../../apps/mapgyver/tests/browser/native-particle-media.mjs)
created the media from the real WebView2 menu on an NVIDIA GeForce RTX 5080 Laptop GPU.
It verified the default emitter and camera, the existing Surface’s automatic source, installation
of regular Media Preview, and changing particle pixels in three actual Preview captures and
three independent 640 × 360 Spout captures of the mapped Screen. The Screen samples also had
transparent empty pixels. This is a functional Windows x64 check, not a timing, memory, or
cross-platform qualification. Next, complete lifecycle and prove per-tick fan-out and instance
independence directly.

## Phase 3 lifecycle

`Paused` and `Reset` use the standard Golden parameter path. Pause holds this scene rather than
pausing the renderer. Camera and appearance edits can still redraw the held particles. Resume
reanchors to the next admitted content sample without catching up elapsed paused time. Reset
rebuilds the deterministic, immediately visible starting distribution for that media identity,
including while paused. A Golden clock epoch change is a discontinuity, not an integration
interval. It resets the pool, and reverse playback holds the forward-only simulation. A late
positive simulation step is capped at 100 ms.

One bounded structured buffer holds the particle slots and a GPU-only emission counter. Per
content tick, the setup kernel budgets births from the fractional emission rate. The update
kernel ages live particles and lets free or expired slots claim that budget. Exhaustion drops
excess births without replacing live particles or banking a burst. Lifetime is latched at birth.
Setting the emitter rate to zero stops spawning without deleting live particles. Capacity is
bounded to 1–2,000,000 regardless of Inspector range metadata. Resize starts a fresh simulation
rather than restoring an older pool of the same size. A duplicate has distinct live state and
its own deterministic seed. A scene with no remaining output demand may retire its pool, and
reopening it starts a fresh distribution.

The compiled channel pass issues one logical simulation update per admitted content tick, shared
by Preview and all Screen consumers. Setup and advance are ordered GPU stages of that update.
Cached presentation only redraws initialized state. Golden’s completion-retained plans own the
structured buffer and constants. Allocation, command submission and last-owner release are
observable in opt-in diagnostics without inspecting the buffer. Particle storage has no CPU
access or staging copy. Qualification reads only finished Preview and Screen pixels, externally
to the simulation path.

Golden `9f81e85f8127fae524223aa09de5f494da7ca2ed` supplies the transport fence and procedure
traces. The [native lifecycle fixture](../../apps/mapgyver/tests/browser/native-particle-media.mjs)
with `--lifecycle` verified pause, repeatable reset positions, resume, one-slot birth and expiry,
and independent duplicate state on Windows x64 with the RTX 5080 Laptop GPU. One successful
capture joined 334 simulation steps to accepted deliveries for both Media Preview and Spout
Screen. Another 76 shared delivery ticks contained a held original and an advancing duplicate.
All five observed pools were released while the app was still running. The one-slot and default
payloads were 256 and 37,072 bytes respectively, excluding driver storage. Lifecycle validation
uses native Preview installation and output acceptance rather than requiring the editor window
to be in the foreground. Add `--visible-preview` for the extra owned-window pixel samples.

## Phase 4 scene composition

The standard Golden Inspector Add menu offers named Emitters, Directional Forces and Vortices.
A scene admits up to eight emitter members and eight force members across all its folders.
Older projects whose starter emitter was implicit still open with that emitter. Any emitter can stop
new births without killing existing particles. Point, Directional and Omni emitters spawn at their
position. Point emission uses an upward cone, Directional emitters orient the cone, and Omni covers
the whole sphere. Box
emitters spawn inside their rotated local extents. Particles retain their birth
group, tint and lifetime. Forces target All or one of eight groups. A directional force adds
constant acceleration and a vortex adds signed tangential acceleration with radial falloff.

Emitter and force rotations apply X, Y, then Z with local +Z forward. In Standard mode the output
camera aims at its target and its Lens Type can be Perspective or Orthographic. Camera position,
target, Pan, Tilt and lens use typed Golden controls, as do the particle appearance settings.
**Particle Size** is the reference diameter in pixels at the default camera framing. Perspective
makes farther particles smaller in the editor and rendered output. With an orthographic lens,
depth does not affect size. In **Particles**, enable **Soft Edge** to override the appearance
preset with a feather from 0 (hard) to 1 (all the way to the center). When off, Soft Disc keeps
its built-in feather and Disc and Square keep hard edges. Camera and appearance edits redraw
the same particles, even while paused. The [appearance fixture](../../apps/mapgyver/tests/headless/particle-appearance.mjs)
checks perspective and orthographic pixels, feathering, depth of field, Undo/Redo, and project reload.

In **Output Camera**, use the **Depth of Field** folder's enable switch and set
**Focus Distance** in scene units. The folder starts disabled and keeps its settings when off.
**Focus Range** sets the total depth that stays sharp, extending half that distance in
front of and half behind Focus Distance. At 0, only the focus plane stays sharp, as in older
projects. Particles outside the range gradually blur from its edges.
**Max Blur** limits the radius in output pixels. **Blur Style** offers Soft (the
original look), Fast (a simpler falloff), Gaussian (a bright core and soft halo), and Bokeh
(a six-sided aperture). All four draw directly with the particles, without a separate
blur pass. Fast simplifies the shading, and reducing Max Blur also reduces the number
of pixels large halos cover.

Wide halos spread the particle's light over more pixels and look dimmer. Raise
**Blur Brightness** above 1 to restore some of that light without changing opacity.
It affects defocused particles only. The independent editor orbit stays sharp.

### Immersive output

Select **Output Camera** in the Particle Editor and change **Projection Mode**. The editor keeps its
own view of the scene and draws guides for the selected projection.

- **Standard** exposes the existing `Final` channel with a perspective or orthographic lens.
- **Room** exposes six channels, one per wall, floor and ceiling. The Room checkboxes
  switch the signal on or off without changing the channel IDs or breaking Screen routes.
  The room is centered horizontally with its floor at local Y = 0. Front is +Z and right is +X.
  An anchor chooses the center of the floor or the point below the middle of a wall. Apply a
  local offset to put the eye inside the room. When using a wall anchor, move the eye inward
  to make that wall projectable. Each face uses an off-axis view from the same eye, so its physical
  edges meet the neighboring faces. The authored `Final` identity becomes private in Room mode
  and returns when another projection is selected.
- **Cylinder** exposes one unwrapped `Final` channel. Set the angle spread, center angle, radius,
  height, ground offset and camera offset from the center of the cylinder's bottom. Zero degrees
  looks towards +Z. Positive angles turn towards +X. The default 360° output wraps across the seam.
- **Dome** exposes `Final` as a square 180° or 210° **Dome Master**, or as a 2:1 full-sphere
  **Equirectangular** image. A circular master uses equidistant fisheye geometry with the zenith
  at center and the +Z front at the bottom. Pixels outside the circle contain no particle image.
  Use equal radius and height for a hemisphere. Changing their ratio adjusts the angular
  mapping for a taller or flatter dome. The format fits inside the media resolution, so a square
  4096 × 4096 media resolution gives a 4K square master. These are source layouts for the venue's
  playback, warp or blend pipeline, not projector calibration profiles.
  [IMERSA Dome Master guidelines](https://imersa.org/guidelines) ·
  [Fulldome UK format recommendations](https://www.fulldome.org.uk/wp-content/uploads/FDUK-2026-Film-Submission-Guide.pdf)

In Room, Cylinder and Dome, **Move (W)** and **Rotate (E)** transform the whole projection rig
and its camera. Position and Rotation are shared across the immersive modes. Room anchors and
cylinder camera offsets are local to the rig. Positions, offsets and dimensions are unranged.

**Min Distance**, **Max Distance**, their fades and **Depth of Field** stay active across all
projection modes. Standard measures depth along the viewing axis. Immersive modes measure it
from the eye, so clipping and blur agree where room faces meet. A zero fade clips at the limit.
Projection changes do not restart the simulation while the scene stays in use.
The [immersive projection fixture](../../apps/mapgyver/tests/headless/particle-projections.mjs)
exercises face routing, rig transforms, shared optics, history and legacy imports.

In Standard mode, selecting **Output Camera** automatically shows **Move (W)** handles for the
camera and target, without changing the tool used for other objects.
The target has a labeled round handle and dashed axes. Turn on the link icon in the viewport
toolbar to move both by the same amount, preserving the camera's aim and distance. Either set
of handles moves the pair, and a linked drag is one Undo step. These handles edit the rendered
camera without moving the editor's own view. The animated camera has a separate live
frustum. The purple trail records the camera's actual past positions and ages out even
after animation stops. The cyan trail predicts its motion. Select the camera and use the
viewport toolbar's **Path** slider to set the time window for both trails from 0.25 to
6 seconds. It starts at 2 seconds and does not change the rendered output.

The shared Golden procedure
at `681cb9103bbd437f77b4b784f38a471ad78eecc4` carries a bounded parameter block without changing
GPU storage on value edits. The D3D11 pool uses 64-byte slots, nine counter slots and a
1,424-byte constant block. One-slot and default payloads are now 2,064 and 51,152 bytes,
excluding driver storage.

The native `--scene` fixture used the regular WebView2 media menu, Golden authoring and binding,
native Preview, and an independent 640 × 360 Spout Screen. On the RTX 5080 Laptop GPU, the vortex
moved only the red stream when targeting Group 1 and moved both streams when targeting All.
A live binding to directional strength moved only the green stream. Undo and redo restored
the target. Returning from the edited orthographic camera to the original perspective view
restored the exact held RGBA frame. After disabling the red emitter, its particles expired and
the green emitter kept drawing. Duplication remapped the internal binding to the duplicate,
and save and reload preserved the scene and mapped pixels. A Phase 3 project with a sparse
default emitter also reopened with that emitter active.

The lifecycle rerun joined 315 simulation ticks to Preview and Screen deliveries and observed
all five GPU pools retire. Formatting, both npm type checks, all four shader stages, five
locked MapGyver tests, and 56 locked Golden plan/procedure tests passed. Golden also passed the
combined D3D11 and wgpu compile check. An existing MapGyver process held the usual Cargo output
path, so native acceptance used the freshly linked executable from `target/debug/deps` in an
isolated profile. Rendering acceptance remains Windows D3D11 only.

## Phase 5 particle editor

Use **Open Particle Editor** on the media row or its context menu. The scene list and the
viewport select the same Golden nodes. Use right drag (or Alt-drag) to orbit, middle drag
(or Shift-drag) to pan, the wheel to dolly, and **F** to animate to the selected object. The
3D view fills the working pane, with a centered floating toolbar. The perspective view cube
follows camera orientation, dollies into orthographic axis views without resizing the target
plane, and returns to perspective when you orbit away. The working grid tilts with the move
and fades toward a circular edge around the scene origin. Its radius follows the zoom.
**H** or the Home icon frames all scene objects in perspective. In the editor's Home and
Front views, +Z goes into the scene. The Guides switch fades the grid in and out and
toggles shapes, picking and gizmos immediately. The output camera is a separate selectable
object with its own position, rotation and frustum. The directional force arrow uses a fixed
editor-only anchor because the force is global in the selected particle groups.

The toolbar shows only the active tool. **W** moves along world-axis arrows or in the camera
plane from the yellow center handle. **E** shows a Local/Global switch for the axis rings.
The outer camera-plane ring remains available in either mode. **R** edits the selected
object's authored dimensions where available, including
box faces, plane edges, force sphere radii, torus radii and group patterns. The handles read
typed Golden parameters tagged `mapgyver.spatial.*`. Only parameters under manual control
show writable handles. Each drag submits canonical values in one Golden edit session.
Escape restores the original value without leaving an Undo transaction or discarding Redo.

The native editor uses Golden `cba6b1abf7c18184f26fa7202dbbdae9e6f3b67b` for a raster-only pass
at 800 × 450. The pass depends on the raw media
procedure even when the editor is its only consumer. It samples the same GPU buffer and clock
as the normal output. Four view-local camera registers replace the output-camera registers for
the second raster only. The pass uses the current viewport dimensions for projection and sprite
proportions even when the intermediate texture is stretched. Camera navigation updates the installed preview binding without
changing its route. The editor grid and handles are DOM overlays and never enter the model's
texture, FX, Matrix or Screen outputs. Native D3D11 is required for live particles in this panel.

The [native editor fixture](../../apps/mapgyver/tests/browser/native-particle-editor.mjs),
invoked as `native-particle-media.mjs --editor`, exercised real WebView2 gestures on the
RTX 5080 Laptop GPU. Picking and list selection updated the ordinary Inspector. The point
emitter moved +0.206 world units on X, the rotated box grew from 1.00 to 1.78 on local X,
the force rotated about Y by 63 degrees, and the vortex radius grew from 4.00 to 5.07. Golden
reported values before release, and Undo, Redo and Escape restored the expected values. A
repeat also canceled a gesture with Redo available and verified that it still worked.

At 640 × 360 the mapped Screen was byte-identical through orbit, pan, zoom and guide toggling.
Moving the output camera shifted the particle centroid 18.6 pixels left, and Undo restored
the exact held RGBA frame. On 203 advancing and 212 held presentations accepted by both the
native window and Spout Screen, the viewport used the same storage and elapsed time as the
owner with no compute dispatch of its own. The optional foreground-window pixel capture did
not run because the owned fixture was not foreground. These results use the accepted native
draws and independent mapped pixels, with no simulation readback.

Software checks passed for the locked native build, 20 MapGyver particle/preview/contract
tests, three viewport geometry tests, 80 Golden Video tests, 68 Golden history-related tests,
and 75 Golden Video UI tests. MapGyver and Golden formatting and the pinned npm type checks
were clean.

## Phase 6 GLSL behavior definitions

In the Particle Editor, create a **GLSL Behavior Definition**, choose its Hook in the standard
Inspector, and edit its embedded source in the drawer. Declare up to four Float, Vec3 or Color
inputs there. The Inspector edits their defaults. **Add instance** creates independent Golden
parameter nodes initialized from those defaults, with a persistent reference to the definition
and a target of All or a group. One definition can drive multiple instances. A Vec3 declaration
can expose a Center, Rotation or Extent role, and a Float can expose a Radius. The same 3D
handles used for built-in objects edit those instance parameters. Declarations and embedded
source use the same project-owned Golden persistence as embedded Shader Media. Saving needs no
external GLSL files, and instances never persist GPU state or compiled bytecode.

```glsl
void spawn(inout Particle p, Context ctx, Parameters inputs);
vec3 force(Particle p, Context ctx, Parameters inputs);
```

Each definition supplies one of these GLSL 450 functions. `Particle` exposes world-space
`position` and `velocity`, `age` and `lifetime` in seconds, and straight linear RGBA `tint`.
Spawn can change position, velocity, lifetime and tint before the particle begins moving.
`force` returns world-space acceleration in units per second squared. `Context` exposes show
seconds `time`, simulated seconds `elapsed`, timestep `dt`, deterministic unsigned `seed`,
zero-based pool-slot `index`, and the inherited `group` (1–8). `emitter` is the world-space
emitter origin for Spawn and zero for Force. `Parameters` exposes the declared symbols as
`inputs.symbol`. Hooks cannot modify the pool, run their own dispatch, declare globals or
resources, preprocess source, loop or synchronize. MapGyver bounds the results before use.
The shader compiler limits local value sizes and expanded work and bounds dynamic indexing.

On Windows D3D11, Golden validates GLSL function libraries with Naga and lowers their functions
to HLSL. MapGyver links them into its engine-owned compute shader on a bounded preparation
worker. The normal native procedure still owns emission, lifetime, integration and clock.
The compiled program is keyed by definition source and schema, not values or targeting.
Parameter edits only populate the fixed constant block. A new valid program leaves the same
pool and clock intact. On invalid GLSL the editor shows the compiler report and the last working
program stays active. On a fresh load with no previously compiled source, the built-in simulation
remains available until the embedded source compiles. The portable backend does not execute
these hooks yet.

MapGyver pins the verified Golden revision `19f62d7e9ca6dcf5825f16b80616eda9bcac5d07`.
The [native behavior fixture](../../apps/mapgyver/tests/browser/native-particle-behavior.mjs),
invoked as `native-particle-media.mjs --behavior`, authored both shaders in the shared editor
and checked their output through an independent 640 × 360 Spout Screen. On an RTX 5080 Laptop GPU
the spiral increased the colored footprint of each stream from 64 pixels to over 3,700. Two
instances of one attractor, targeting different groups, moved the red centroid from Y=213 to 148
and the green centroid from Y=213 to 264. A center drag moved only the green attractor by 0.81
world units, and its radius changed from 3.10 to 3.67 without advancing the compile revision.

A bad edit produced diagnostics and both instances kept pulling with the previous program.
A valid edit reversed the forces, moving the red centroid to Y=286 and the green to Y=166.
The held mapped RGBA frame was byte-identical across the failure and the successful swap.
Saving and reopening preserved the definitions, instances, Inspector binding and reversed motion.

The lifecycle rerun observed 295 shared Preview and Screen ticks and retired all five pools.
With the fixed hook registers reserved up front the allocation payload was 2,704 bytes for one
particle and 51,792 bytes at default capacity. The 3D editor still shared the exact simulation
on 232 advancing and 226 held presentations.

Pinned software checks passed for the locked native build, 16 MapGyver tests, and 92 Golden
Video shader, procedure, plan and preview tests with both D3D11 and wgpu features enabled.
Three opt-in Golden hardware tests remained ignored. Both workspace npm type checks, Rust
formatting in each repository, and formatting for the changed Svelte and TypeScript files passed.

## Phase 7 example and qualification

[Particle Spirals](../../apps/mapgyver/examples/particle-spirals.mapgyver) is a normal sparse
project with the GLSL source and inputs embedded. The desktop resource manifest includes it.
Extraction from the local unsigned x64 NSIS installer recovered the exact checked-in project
by SHA-256. This was a resource check, not an installed or signed release qualification.
The [hook reference](../reference/particle-glsl.md) describes the two hooks and how to operate
the example. Its Screen has the Surface wired to the media, with output off by default. This
exposed a capture bug where a Particle Editor open on its own lost the channel during native
presentation capture. The actual host now retains `ParticleView` channel demand when it adds
Screen routes, and the editor-alone test runs through native presentation capture. The example
opens and compiles in the 3D editor before any Screen is enabled.

The native qualification fixture loads the checked-in example and a Phase 3 sparse project
from commit `b2c0790d0` (machine display hints removed, original particle graph retained).
On each Windows adapter it checks independent mapped pixel motion, typed parameters and the
shared Inspector header, live retirement of three new pools after create/publish/delete, and
the example's output after reload. The cases include both conditional emitter shape controls
and both camera projections. The audit covers 35 fixed typed Golden fields across the scene,
emitter, camera, directional force, vortex, definition and instance, plus Float, Vec3 and Color
GLSL declarations and values. Zero particle-specific Inspector implementations are registered.
The source string is a standard Golden parameter edited in the shared code editor, not in a
particle-specific Inspector.

The measurement preset fixes both the media and Raw Spout Screen at 1920 × 1080 or 3840 × 2160,
at a requested 60 Hz. The ordinary Media Preview remains installed. It exercises pools of 768,
16,384 and 65,536 with both GLSL hooks active, two emitters at 1,500 particles/s each, 24-second
lifetime and 4-pixel sprites. The initialization algorithm fills the configured capacity under
this preset. The fixture verifies the authored and allocated capacity without reading the pool.
Each cohort settles for at least 1.8 seconds and samples at least five seconds. The GPU timings
span the renderer batch, not just the particle compute or physical display age. Memory is the
sampled DXGI process/adapter usage plus separate renderer texture and exact pool payload counters.
The sample excludes diagnostic pixel readbacks. No timing threshold was set for this goal.

| Extent | Slots | Intel GPU p95 | RTX 5080 Laptop GPU p95 | Intel / NVIDIA DXGI local high |
| --- | ---: | ---: | ---: | ---: |
| 1920 × 1080 | 768 | 5.62 ms | 1.48 ms | 104.2 / 100.6 MiB |
| 1920 × 1080 | 16,384 | 4.70 ms | 0.19 ms | 106.3 / 101.6 MiB |
| 1920 × 1080 | 65,536 | 5.10 ms | 0.66 ms | 114.4 / 105.7 MiB |
| 3840 × 2160 | 768 | 8.48 ms | 0.94 ms | 198.3 / 194.3 MiB |
| 3840 × 2160 | 16,384 | 7.40 ms | 1.32 ms | 200.4 / 195.4 MiB |
| 3840 × 2160 | 65,536 | 7.30 ms | 0.79 ms | 208.6 / 199.4 MiB |

Each adapter joined 1,810 advancing content ticks to both accepted Preview and Screen
deliveries, with exactly one simulation update per tick. Renderer CPU p95 was 0.45–0.76 ms
across the cohorts. The tracked GPU pool payloads were 51,792, 1,051,216 and 4,196,944 bytes.
All three pools created in the repeated create/publish/delete check retired while the app was
still running on each adapter. A separate run during concurrent builds observed 38–50 accepted
paired frames per second on Intel at 4K. The steady run is not a guaranteed throughput floor.
The [Windows qualification receipt](../progress/evidence/mapgyver-particle-phase7-windows-2026-12-10.json)
records hardware and driver versions, hashes, and the timing and memory summaries for each cohort.

Reproduce the Windows matrix on the pinned build with
`node apps/mapgyver/tests/browser/native-particle-qualification.mjs`. It selects each available
hardware adapter through saved preferences and verifies that the observed renderer uses it.
`node apps/mapgyver/tests/headless/particle-projects.mjs` verifies the same files through the
normal project host on other platforms. Pass `--desktop` to use the bundled desktop host.

Windows x64 D3D11 qualifies the live feature. Ubuntu x64 under WSL built with the locked default
features, opened both projects, and round-tripped the example in headless mode and the desktop
host under Xvfb.
This verifies the document, not a Linux GPU or physical display. Native Windows ARM64, Metal and
desktop Linux execution and performance are still open.

### Portable runtime prerequisite

Golden `4a8e4a6aa2a28c9e262696de883f219d8749fca1` uses one bounded procedure contract for
D3D11 and wgpu. Both use the same per-pool clock, plan dependencies, allocation limits and
project/pass lifetime. On wgpu, raster-only views share structured storage but each has its own
constants, so view edits can redraw independently without updating the pool or the other camera.
The shader ABI validates uniform length, pool stride, access mode, shader stages and dispatch size
before use. Resource-free GLSL libraries use the same work and value limits as the D3D11 route and
are emitted under separate WGSL symbol prefixes so multiple definitions can link together.

The Golden GPU fixture compiled GLSL into an actual WGSL procedure and checked exact rendered
pixels on the RTX 5080 Laptop GPU via DX12 and on Vulkan llvmpipe under Ubuntu WSL. It observed one
step at an admitted timestamp across two views, independent view uniforms, and preserved pool
state across shader replacement. Reset and final retirement returned the expected initial state.
It copies only the rendered qualification image, never the structured pool.

A locked Windows build of MapGyver against this revision passed the native `--behavior` and
`--lifecycle` regressions on the RTX 5080 Laptop GPU. Embedded GLSL still retained the last good
program through a compile error, and save/reopen kept the live strength binding. The lifecycle
fixture observed 369 single-update ticks shared by Preview and Screen, and all five pools retired.

This proves the shared runtime independently of MapGyver's portable presentation path.

### MapGyver portable rendering checkpoint

The wgpu renderer uses the same typed scene capture and particle ABI as D3D11. MapGyver owns the
WGSL simulation and sprite shader. One shared preparation worker links the authored GLSL hooks
for the active backend. It keeps the last valid program on error without replacing the particle
pool. The project format, GLSL contract and Windows native 3D presentation stay unchanged.

On the portable desktop, the 3D editor requests a separate 800 × 450 raster view of the existing
particle pool. Camera navigation updates a small live parameter block through the desktop host
without changing the authored output camera, reinstalling the renderer plan, or recording undo.
The transient view is scoped to the current project and viewport identity. Browser-only clients
of a portable build use the editor's Home camera. The browser preview path reads back rendered
images for bounded JPEG delivery, not particle storage. A physical output continues to use the
normal Screen route.

`node apps/mapgyver/tests/headless/portable-particle.mjs`, with an explicit portable MapGyver
binary and FFmpeg on PATH, rendered the checked-in Particle Spirals project on Ubuntu x64 under
WSL using Vulkan llvmpipe. It passed in the normal headless host and the bundled desktop host
under Xvfb. Both runs saw mint and coral motion in the channel preview, an independent 3D view
and the 1920 × 1080 mapped Screen image. Pausing held the delivered pixels in all three views.
Moving the authored camera changed the channel and Screen image without changing the 3D view.
Editing the GLSL spawn tint changed the rendered image, and a reset with invalid GLSL still used
the last good program. The Phase 3 project also reopened and animated on the same renderer.
This verifies the actual software render path, not physical scanout or native GPU performance.

The locked Windows x64 build also passed the existing native behavior and lifecycle fixtures
on the RTX 5080 Laptop GPU. The lifecycle regression joined 355 single-update preview/Screen
ticks and recorded retirement for all five pools. The behavior fixture preserved diagnostics,
the live strength binding, and the saved project round-trip.

The ten focused Rust tests and both npm type checks passed with the pinned tools. The broader
WSL suite was not green. The pre-change baseline reproduced 74 failures. The two other
non-contract failures passed on a serial rerun, and the generated contracts passed once the
scratch checkout had the current fixtures. Two unrelated scale tests were still running when
the broad run was stopped.

Qualification remains open for physical desktop Linux GPUs and displays, macOS Metal, and
native Windows ARM64. The x64 D3D11 qualification above remains the hardware baseline.

### Windows ARM64 qualification handoff

The Windows ARM64 workflow has an opt-in particle qualification on the installed app. It opens
the copy of Particle Spirals from the installer, checks its bytes against the checked-in project,
and runs the same native D3D11 and independent Spout measurements as Windows x64. The receipt
identifies the app, receiver, project files, host architecture and observed GPU. The workflow
retains the aggregate receipt and failure details without changing the default installer check.

After the candidate revision is available on GitHub, dispatch the test with
`gh workflow run mapgyver-windows-arm64.yml --ref <candidate> -f particle_qualification=true`.
Use the `mapgyver-windows-arm64-install-evidence` artifact to verify Media Preview and Screen
fan-out, the six 1080p and 4K cohorts, and live retirement after repeated create and delete.
The earlier hosted ARM64 run exercised Spout color and video output, not particles.
[Prior ARM64 installer run](https://github.com/Golden-Geek/MapGyver2/actions/runs/48497066296)

The updated fixture rejected a mismatched package resource before launch. It passed on the RTX
5080 Laptop GPU on Windows x64 using the example extracted from the installer, with all six
cohorts, 1,812 paired single-update frames, and three pools retired before shutdown.

The locked ARM64 target check and cross-build passed for both app and receiver from the clean
product source. Extraction from the unsigned debug NSIS installer recovered the exact example
and five pinned FFmpeg libraries. Its ARM64 executable differed from the linked app only by
Tauri's NSIS marker. This verifies the payload, not native installation, GPU execution, or
performance. [ARM64 build receipt](../progress/evidence/mapgyver-particle-phase7-windows-arm64-build-2026-12-10.json)

### Linux desktop output checkpoint

The Linux desktop package check now opens the installed Particle Spirals project and compares
its bytes with the checked-in source. It reads the app-owned X11 Rectangle directly and a
separate Weston output for Wayland Fullscreen. Both must show moving particles before a browser
preview is requested. Channel, 3D editor, Screen preview and native output are then exercised
together. Pausing holds the rendered images. Moving the authored camera clears the Screen and
leaves the 3D view unchanged. The native output also reflects the edited GLSL tint and retains
the working program across an invalid source edit and reset.

Ubuntu x64 under WSL and Vulkan llvmpipe passed the 640 × 360 X11 Rectangle and the 640 × 480
Wayland Fullscreen fixture from both the ordinary build and the extracted Debian package.
The Phase 3 project also reopened and animated on both outputs, and the X11 window retired on
disable before app shutdown. Headless and desktop preview-only runs continued to pass. The
standalone Weston check still passed without a custom test command. The Wayland test observes a
fixture-owned virtual display. These runs don’t qualify a physical Linux GPU, display, or frame
time under hardware load. [Linux desktop receipt](../progress/evidence/mapgyver-particle-phase7-linux-desktop-2026-12-10.json)

### macOS WindowServer qualification handoff

The Apple Silicon and Intel workflow jobs now run the particle fixture from the relocated app
bundle and use its packaged Particle Spirals project. They record the app and project hashes.
The fixture uses the existing PID-scoped WindowServer observer to find the native Rectangle
after the workbench opens, then captures the Rectangle's pixels independently of browser
preview. It accepts Retina backing pixels without treating Cocoa's logical dimensions as
physical pixels. It also checks that the output window retires while the workbench is alive.

The observer tests passed for window ownership boundaries, backing dimensions, disappearance
during capture, and invalid or duplicate output. The shared fixture continued to pass from the
Debian package on X11 and Wayland. The two macOS jobs previously passed generic bundle and Screen
checks, but the particle step in this revision has not run on either architecture.
[Earlier macOS platform run](https://github.com/Golden-Geek/MapGyver2/actions/runs/48319643406)

On the published candidate, dispatch `mapgyver-platform.yml` with `profile=debug` and inspect the
`mapgyver-macos-*-particle-evidence` artifacts. These checks cover native pixels, GLSL recovery,
camera independence, and project reload. Metal timing and memory qualification still require a
hardware measurement.

### Portable GPU measurement checkpoint

The portable renderer's existing frame snapshot measures CPU submission time, and its resource
ledger reports admitted reservations. Neither is a GPU timer or a device memory measurement.
Golden's opt-in measurement stream records GPU timestamps around an encoded renderer batch and
tags each result with the submitting plan and completion token. It excludes CPU time, native
presentation and compositor time. A bounded ring reads back only the timestamps, never the
particle pool or rendered image. Unavailable, busy and invalid samples are reported separately
from measured samples.

The stream counts allocated procedure pools, their buffer payloads including retained plans,
and which submissions encoded steps, resets, preview copies and window presentation. Allocator
snapshots include allocated and reserved bytes on DX12 and Vulkan. Metal has a device allocation
counter when built with IOSurface support, but that path has not run on a Mac. These counters
describe allocations, not physical VRAM residency or display scanout.

With locked Rust 1.97.0, the synthetic full-size renderer fixture returned timed batches and
allocator readings for both 1920 × 1080 and 3840 × 2160 plans on an RTX 5080 Laptop GPU via DX12
and on Vulkan llvmpipe under WSL. Both adapters passed the forced pass-boundary timestamp test
and the two-view procedure test, which observed one shared buffer and no extra step for the
second view. The Windows D3D11 and wgpu features also checked together. The wider Golden suite
found one generated contract mismatch, reproduced on the unchanged pin. The committed
qualification fixture's `PreviewView.ts` lacks the already-authored `raster_parameters` field.

That fixture demonstrated measurement on synthetic workloads. The MapGyver authoring workload
was then measured through its ordinary app startup and automation, as recorded below.

### MapGyver portable particle benchmark checkpoint

The local candidate `9937540337dbeb029d4b94e9002cb13f872041fe` on
`codex/portable-particle-benchmark` uses Golden `4f2f906171f227b21ac4f8c628cf56132d4f549b`
in a scratch build. The MapGyver pin remains at the published revision. The candidate adds
process-local evidence capture only for the main portable renderer. Capturing is opt-in and
the renderer never writes or waits on the trace file.

The benchmark opens the packaged example's authored scene, sets two emitters to 1,500 particles/s
with 24-second lifetimes, and exercises 768, 16,384 and 65,536 slots at both 1080p and 4K. It
matches GPU timing, allocation reports, real raster extent and exact buffer payload to the same
plan and completion tokens. It also checks that the preview delivers frames, the native Screen's
pixels advance, and fan-out adds no step. The portable pool counters exclude separate uniforms,
so their payloads are 49,728, 1,049,152 and 4,194,880 bytes. The Screen's drawable extent is
recorded separately from the high-resolution media render target.

All twelve cohorts passed on x64 WSL2 with Vulkan llvmpipe. X11 used a 640 × 360 Rectangle and
Wayland used a 640 × 480 Fullscreen drawable on nested Weston. Every measured advancing batch
in the receipt encoded one particle step, preview readback and native window output. There
were 272–301 measured batches per cohort, with no gaps or duplicate tokens.
[Software Vulkan benchmark receipt](../progress/evidence/mapgyver-particle-phase7-portable-benchmark-2026-12-10.json)

The pinned-toolchain checks also passed the ordinary no-diagnostics portable particle fixture,
both MapGyver npm type checks, the benchmark analyzer's negative cases, and the locked Golden
Video suites on Windows and Linux. The stale qualification fixture was regenerated and its
repeat generation produced no changes.

After publication and verification, integrate the candidate with the published Golden pin and
run `node apps/mapgyver/tests/headless/portable-particle-benchmark.mjs` with
`MAPGYVER_TEST_BINARY` set to the candidate app. Select `--native-output=x11`,
`--native-output=wayland` in the Weston fixture, or `--native-output=macos`. Omit the option for
headless preview-only benchmarking. Set `MAPGYVER_PARTICLE_BENCHMARK_ARTIFACTS` to preserve the
receipt and trace outside the disposable targets. These software Vulkan results do not qualify
Linux hardware or Metal, and the Windows ARM64 D3D11 qualification remains open.

The candidate's lifecycle follow-up `4b0faf93506c87240dad2b432a19ffcfc1a47a13` passed on X11,
Wayland and headless preview with the same app binary. It created, published and deleted scenes
with 768, 16,384 and 65,536 slots while an independent 123-slot preview kept the renderer live.
After each deletion, the same device and project continued delivering the preview and returned
to exactly one 8,448-byte pool. The typed capacity field admitted 1 for a request of 0 and
65,536 for a request of 65,537. Reopening the bundled example then restored its own 768-slot pool
and Screen route. The trace analyzer rejects a device or project restart as evidence of live
retirement. [Portable lifecycle receipt](../progress/evidence/mapgyver-particle-phase7-portable-lifecycle-2026-12-10.json)

The local candidate `75eaa1e4f5d7051bf07d9e8062ab54320aa7b3fc` adds a manual
`particle_qualification` input to the platform workflow. After the Golden changes are
published and verified, pin that revision on the candidate and dispatch
`mapgyver-platform.yml` with `profile=debug` and `particle_qualification=true`.
The Apple Silicon and Intel jobs run the six cohorts and lifecycle checks against each
relocated app. The job records the product and Golden revisions and exports only the log,
measurement trace, and receipt. The receipt is written after a clean app shutdown and
identifies whether the runner was hosted. Hosted evidence is not evidence of bare-metal
performance. [GitHub runner origin context](https://docs.github.com/en/actions/reference/workflows-and-actions/contexts#runner-context)

The benchmark checks the reported backend and adapter throughout the run. Set
`MAPGYVER_PARTICLE_BENCHMARK_EXPECT_BACKEND=Vulkan` and
`MAPGYVER_PARTICLE_BENCHMARK_EXPECT_ADAPTER` to the intended adapter name for a controlled
Linux run. Mac qualification requires the actual `Metal` backend. Workflow lint and the
four analyzer tests passed. The full X11 Vulkan run passed with the backend check enabled.
Requesting Metal on the same local build instead produced only a Vulkan trace and failed
without a pass receipt. No Mac or Windows ARM64 qualification run has been dispatched.
