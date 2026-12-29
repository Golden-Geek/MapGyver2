# Standalone Particle System media integration

## Million-particle scenes and Omni emitters

Set the Particle Scene's **Capacity** to as many as **5,000,000** live slots and
enter the emitter's **Rate** directly in particles per second. A steady population
is approximately Rate × Lifetime, capped by the scene capacity. For example,
1,250,000 particles/s and a 4-second lifetime fill the 5-million-slot scene on
Reset. Start with **Particle Size** at 1–2 px to limit overlapping transparency.
Frame rate depends on GPU, output resolution, overdraw and active forces or GLSL.

Choose **Omni** under an Emitter's **Shape** to launch evenly in every 3D
direction from its Position. Omni has no Rotation or Spread controls. It also
works as the Shared Emitter in Circle and Line groups. Point, Directional and
Box keep their original behavior.

Large scenes interleave scene-wide GLSL indices across up to five GPU pools.
Each camera draws all pools into one target in pool order. The independent editor
camera reads the same state without ticking it again. Five million 64-byte slots
and nine control entries per pool use about 305 MiB before render targets and
other scene resources. See the rendering plan
for the performance targets and qualification workload.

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

In Standard mode, **Output Camera → Positioning** has a starting Position and a Target
Position. Pan and Tilt orbit that target from the starting pose, and Roll rotates the camera
around its viewing axis. The **Animation** folder can be turned on or off. Pan Speed,
Tilt Speed and Roll Speed accumulate angles in degrees per second. Changing a speed keeps
the current angle, zero holds it, and negative values reverse it.
**Animation Fade Time** eases into the selected speeds when enabled. When disabled, the
camera carries its current angular velocities into the return and settles at the
authored pose. Zero switches instantly.

The **Particles** node contains capacity, transport, appearance, and the lifetime
and speed modifiers. It and **Output Camera** stay at the root of the scene.

Use **+** in the Particle Editor's **Scene Outliner** to add folders, emitters,
forces, or behaviors. Select a folder to add items inside it, or drag existing items
into it. Disabling a folder stops its emitters from spawning and bypasses its forces
and behaviors without resetting the simulation or changing their own enable switches.
Expand an Emitter Group or Force Group to select its patterns and shared objects.
Select either group and use the Outliner **+** to add a **Pattern Layer**. The Force Group menu
also offers additional shared forces.
The starter emitter can be removed like any other emitter, and a scene can be empty.

Use the Inspector's relative drags or type exact numbers for positions, rotations,
force strengths, and other open-ended controls. Values such as speed, damping, and
size keep only the bounds required by their meaning. Capacity, member and octave counts,
normalized fractions, and camera and emission angles retain their domain limits.

A force's Target chooses All particles or one of the eight existing emitter tags.
Positive strength pushes in the direction described below. Negative strength reverses it
for acceleration fields. For Vortex, the sign controls the spin while the pull stays inward.
**Local Force**, the first setting, is off by default. In that mode the force affects
its target group everywhere and has no move or scale controls. Radial, vortex, and
other position-based directions use world coordinates in this mode. When Local Force
is on, **Radius** defines a sphere around **Center**. **Inside Factor**
and **Outside Factor** multiply the strength on their respective sides of the sphere.
At **Weight Fade** 0%, each factor applies uniformly in its region. At 100%, smoothstep
fades the inside weight from full at the center to zero at the surface. The outside
weight rises from zero at the surface to full at twice the radius and stays full beyond
that. Intermediate settings blend the flat and eased weights.
Enable **Force Fade Curve** in **Positioning** to replace smoothstep with a custom
0–1 curve. X runs from 0 at the center or twice the radius to 1 at the sphere surface.
Y is the fraction of weight removed at 100% Weight Fade. Both regions use the same
curve, which starts linear and can be disabled to return to smoothstep.
Directional, Orthoradial, Orthoaxial and Vortex use their local +Z axis to orient the force.

| Force | Positive strength |
| --- | --- |
| Radial | Away from the center in 3D |
| Orthoradial | Tangentially around the axis |
| Vortex | Tangentially around the axis with an adjustable pull toward it |
| Directional | Parallel to the axis |
| Orthoaxial | Away from the axis, perpendicular to it |
| Perlin | Through a smooth, three-channel gradient-noise field |
| Curl | Along swirls derived from the curl of a Perlin vector field |
| Drag | Slows existing velocity wherever the field applies, with a nonnegative damping rate |

Vortex's **Inward Pull** defaults to 50% of its spin acceleration. At 0% it matches
Orthoradial.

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

An **Emitter Group** has one **Shared Emitter**. A **Force Group** starts with a **Shared Force**
and can contain additional forces. The group applies each enabled local force at every member of its
pattern stack. Each local force uses its own Center as the origin of the pattern. New shared
forces start with **Local Force** on. Each global force contributes one scene-wide field
with strength accumulated across the group's members.
Circle uses the
pattern's local XY plane, and Line uses its local X axis. Size is the circle radius or
full line length. The first Pattern holds **Members**, which sets the count for the whole
group. Every pattern can have its own shape, size, rotation, phase, and animation.
Patterns combine in Outliner order. **Add** adds the weighted offset, **Subtract**
subtracts it, and **Mix** moves the accumulated offset toward that layer's offset.
**Weight** runs from 0 to 1. A Mix weight of 1 replaces the offsets accumulated so far.
The same members move through the combined layout, with one simulation slot per member
and effective shared local object.

Shared force or emitter rotation remains independent of each pattern's rotation.
Enable **Animation Speed** for a looping orbit or a line that travels back and
forth. Changing speed or direction preserves the current phase. **Animation Fade Time**
eases motion in when enabled. When disabled, the pattern carries its current phase
velocity into a smooth return and comes to rest at the authored phase. Re-enabling
mid-return also preserves momentum. Zero Fade Time switches instantly.
**Phase** sets that starting layout. The viewport draws read-only member gizmos along the
pattern, showing each emitter's shape and each local force's influence sphere and axis
where applicable. The gizmos use the same relative motion as the renderer and inherit the group's
visibility. Edit the Pattern or shared template to change them. Simulation pause holds
the motion, and reset returns it to its starting phase. An emitter's Rate applies
to each member. For Circle layers, **Orient Along Path** points each member's local +Z along
the tangent in increasing phase, with local +Y normal to the circle. The shared Rotation adds
an offset in that frame. If several contributing layers request orientation, the last one
in Outliner order sets the orientation. Local forces retain their member positions. Global
fields with a rotation axis use a slot per member when they follow the path.
The eight-member emitter budget includes standalone emitters and the
primary emitter. You can keep additional forces and Force Groups in the scene and
switch between them using the Outliner enable controls or automation. The simulation
fills up to 32 built-in force slots in Outliner order, including nested folders. Disabled
forces and forces inside disabled folders use no slots. Animating Strength, Drag Damping,
or Optical Motion Strength to zero also releases slots. A local force with no outside weight
releases its slot when Radius or Inside Factor reaches zero. A zero-radius local force with
outside weight uses that weight everywhere. Each effective local force uses one slot per
pattern member. Global members with identical fields share one scene-wide slot. A Force Group
runs when all of its slots fit. The Outliner shows
a pause icon for enabled forces that are inactive and marks bypassed forces and groups with a warning.
Scenes with up to eight active force slots use inline GPU parameters. Scenes with more than
eight upload a force table shared across particle pools, and evaluate animated member
positions once per frame. The table shares the pattern-data binding and leaves 15 distinct
texture inputs for emitters and optical forces in those scenes.
These layout groups are separate from the emitter tags used for force targeting.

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

The authored state consists of typed Golden nodes and parameters. The renderer
evaluates the combined offsets for each member in the simulation's setup pass and
shares the per-layer animation phases with the viewport.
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

## Solid mesh rendering

Select **Particles → Appearance → Render Mode → Solid Mesh** to draw the live particles
as spheres or cubes. The default **Sphere** draws a smooth surface by intersecting
each viewing ray with the sphere. The same calculation gives shadow depth.
Choose **Faceted Sphere** to use a triangle mesh and set the number of segments
per octahedron edge with **Sphere LOD**.

**Cube** traces the six faces of a rotated cube. Enable **Cube Roundness**
to give it smooth edges and corners. A value of 0 keeps the edges sharp.
At 1 the cube becomes a sphere. **Faceted Cube** gives the bevel a polygonal
profile. Both use the same half-width and **Rotation**.

The analytic shapes use one quad per particle in the camera and shadow
passes. A second quad closes the seam on wrapping projections. The camera
uses the first surface at or beyond the near plane, including the exit
surface when the camera is inside a particle.
On D3D11, each shape has dedicated vertex and pixel shaders. The portable
path shares one analytic shader. Both paths reuse the simulation program.

The shape follows the particle's size and color curves. Its world size uses a fixed
450-pixel reference height, so editor, camera, and shadow views agree.

The **Material** folder controls base color, roughness, metallic, ambient fill, and
emission. Add an Omni, Spot, or Directional **Light**, or add a **Light Group** from
the Particle Outliner's Lights menu. Set the center and lighting properties on the
group's **Shared Light**, then set its member count and layers under **Pattern**.
Ambient Light scales a fixed HDR studio environment. The diffuse fill uses
cosine-filtered linear and quadratic lighting. Roughness changes the bandwidth
of the reflection. The shader uses a fitted GGX response with Smith visibility
and Schlick Fresnel. Metallic surfaces take their reflection tint from the base
color. D3D11 and wgpu evaluate the same coefficients in the existing material
passes. [Diffuse irradiance](https://lightfield.stanford.edu/papers/envmap/) ·
[GGX environment filtering](https://de45xmedrsdbp.cloudfront.net/Resources/files/2013SiggraphPresentationsNotes-26915738.pdf)

The renderer shades with up to 32 active lights in Outliner order. Zero intensity
releases a slot. Groups use their slots together. Studio lighting is available before
any lights are authored. Enable **Cast Shadows** under **Solid Mesh** to let particles
shadow one another. Directional Position and Range define that light's shadow volume.

**Shadowed Lights** selects one to four active lights with casting enabled in
Outliner order. The default is two. Each Light Group member uses one slot.
**Shadow Resolution** sets the edge of each tile to 512, 1024 or 2048 pixels.
The default is 1024. **Shadow Softness** adjusts the filter footprint from
a single comparison at zero to the widest filter at four. At the default
of one texel, four overlapping bilinear footprints share nine comparisons.
On each axis, the weights are `(1 − f, 1, f) / 2` for the fractional texel
position `f`. Each tap uses its own receiver slope correction. Other positive
widths use four bilinear footprints with independently placed samples.

The editor and output cameras share one shadow atlas per scene. A Spot or
Directional light uses one tile. An Omni uses six together. The atlas can
span up to 8192 pixels per axis and use up to 384 MiB for color and depth
including padding. At 2048 pixels per tile,
one Omni and two Spots fit. A second Omni still illuminates the scene and
the scene shows a warning. A later Spot can use any remaining space.
Reduce the resolution or disable casting on another light to free space.

Choose **Perlin Noise** on an Emitter, Force, or Light Group pattern or layer to move
its members inside a box or sphere centered at the group's shared position. **Box
Extent** sets the full dimensions along the pattern's local axes. **Sphere Radius**
sets the spherical bound. **Noise Seed** selects repeatable member paths. Enable
**Animation Speed** to follow the paths, and use **Phase** to set their starting pose.
Pattern layers mix the noise offsets with the other layers using the existing blend
and weight controls.

Golden reuses the simulation buffers for all views. Each camera or light shares
one depth attachment across all particle pools. Solid particles use weighted
transparency. The camera draws opaque particles first. Fading surfaces test
against that depth and contribute to two shared half-precision targets. One
stores weighted color and weight. The other sums optical depth so two layers
at 50% opacity give 75% coverage. The final blend favors nearer surfaces.
Color ordering is approximate where translucent particles overlap.

For scenes with at least 131,072 slots, active lights and fully opaque material
color, the camera first keeps the nearest opaque surface at each pixel. This
avoids lighting particles hidden behind other particles. The threshold uses
authored capacity so it requires no GPU readback. Small scenes and materials
with reduced opacity use forward lighting. Transparent fragments always shade
individually against the opaque depth. Shadows keep their own depth passes.

Golden Video supplies two transient RGBA32F attachments for deferred shading
on D3D11 and wgpu. One stores world position and a packed normal. The other
stores linear tint and a packed view direction. Both directions use two 15-bit
octahedral coordinates. An empty normal marks an uncovered pixel. The first
pool draws one full-screen triangle to light all visible opaque surfaces.
At 1080p these attachments add 63.3 MiB to the view's memory budget.

Each shadow sample stores the nearest caster's opacity and depth. The atlas
uses RGBA16F. Red stores normalized depth rounded to the nearest multiple
of 1/2048 and green stores the signed fraction of that step. Lighting and haze
read the same depth. On D3D11 the signed distance from the receiver to the
stored depth uses [HLSL `precise`](https://learn.microsoft.com/en-us/windows/win32/direct3dhlsl/dx-graphics-hlsl-variable-syntax)
to keep the arithmetic order stable at the shadow boundary. A distance of
zero counts as lit. Analytic spheres and cubes use the linear depth along
the light's forward axis for the depth test and the atlas. Fading casters
let light through continuously. Sprite blend, orientation and edge controls
apply to Sprite mode. Shadow passes run only when
casting is enabled. Increasing **Sphere LOD** for a faceted sphere or selecting
an Omni shadow increases triangle work. Animated light transforms are sampled
once per frame and shared with the output, editor, and shadow views.

Solid Mesh views apply the camera's Depth of Field settings to the lit
silhouettes. Mesh centers use the same focus calculation as sprites. A
depth-tested pass records the nearest visible mesh's depth and blur radius
alongside the composited mesh color. The aperture gather uses that depth to
preserve sharp foreground silhouettes and spread nearer blur across the
background. Translucent overlaps use the nearest mesh's radius for the combined
color. Each rendered camera view has its own blur targets and reads the
existing simulation pools.

With four or more active Omnis or Spots, the renderer divides the volume
covered by the lights into a 16 × 16 × 16 grid. Each axis stores a 32-bit mask
per interval. Intersecting the three masks at a surface gives the lights
that might reach it. The shader still evaluates distance and cone falloff
in Outliner order. Directional lights remain available everywhere.

Static scenes build the grid during capture. Animated scenes rebuild it
from the same light sample used for shading and shadows. Cameras and
particle pools share the result. The grid occupies 26 registers in the
raster copy of the force parameters. Simulation keeps its own values.
When many lights cover the entire scene, the shader still evaluates
each one and the cost rises accordingly.

## 3D lens flares

Enable **Lens Flare** on a light in a Solid Mesh scene. Local lights use
their position in the camera, and Directional lights use their aim. The
first eight active flares follow the Outliner and Light Group member order.

**Streak Strength**, length, width, angle and color shape the source glare.
**Streak Color Spread** offsets the red and blue channels. **Streak Glitch**
varies the position and brightness of streak segments at **Glitch Rate** in
show time. Set the rate to zero to hold a pattern. Ghosts have their own
strength, count, size, spacing and color. Spacing places the ghosts along
the line through the light and image center.

The deferred camera pass samples opaque depth at the projected light.
A blocker in front of the light attenuates its streak and ghosts.
Weighted transparency composites over the HDR flare result. A Volume
Only view composites the flares over its haze. Camera Preview, Screen
and Recorder consume the same camera result.

## Volumetric light

Select **Particles → Appearance → Render Mode → Solid Mesh**, then enable
**Particles → Volumetric Light**. Aim a Spot across the camera view. Enable
**Solid Mesh → Cast Shadows** and place a particle in the beam to cut a
shadow through the haze. Each Spot and Omni light and Light Group member
uses its own **Volumetric Intensity** and **Volumetric Softness**. Setting
the intensity to zero keeps the light on surfaces while removing its beam.

**Density** sets the amount of haze. **Height Falloff** halves the density
the specified number of times per world unit above **Base Height**.
**Scattering** redirects light into the view and **Absorption** darkens
objects behind the haze. **Scattering Color** tints the light. Raising
**Forward Scattering** brightens beams aimed toward the viewer.

Each camera covers the visible range of eligible Spot and Omni lights by
default. Automatic coverage uses logarithmic depth slices, with narrower
intervals near the camera. Enable **Limit Distance** to author a cutoff
along the camera ray. **Distance Fade** eases the haze out over the span
before the cutoff. The integration uses the fade over the full interval
so a fade narrower than a slice still contributes.

For a cloud around the particles, raise **Particle Contribution** from
zero to one. The control scales the resolved haze after particle overlap
has been accounted for. Set
**Density** to zero to clear the air between them. **Cloud Radius** scales
each particle's radius. Larger particles make thicker clouds. The emitter's
alpha, gradients, lifetime fade and distance fade control how much density
the particle contributes. Alpha in **Material → Base Color** affects the
surface and its shadow while leaving the cloud unchanged.
With **Volume Only** enabled, the camera hides the surfaces and skips their
shadow maps. This lets you light a cloud without drawing the solid particles.
The cloud attenuates the view but does not cast its own shadows.

Each camera divides the view into tiles and samples the haze at the center
of each depth interval. The defaults use 8 px tiles and 64 slices. Smaller
tiles sharpen narrow beams. More slices sample thinner occluders along the
ray. Two half-precision RGBA textures hold the individual samples and their
front-to-back integrals. At 1080p these textures together use 31.6 MiB,
in addition to depth and deferred surface storage.

Particle density uses one additional texture, 15.8 MiB per camera at the
same settings. One quad per particle deposits its optical thickness and
overlap weights across the projected footprint and the two depth samples
nearest its center. The shader clips each footprint to its slice. It
stores both depth samples in a single RGBA pixel across atlas rows.
Crowded cells blend with their neighbors before scattering. The overlap
response limits the added optical density per world unit, which gives
the strength control a wider useful range in dense clouds. Large particles
approximate their full depth with two samples.

Both cameras use the scene's light grid and shadow atlas. For each sample,
the shader evaluates the local density, light falloff, shadow transmission
and Henyey–Greenstein phase function. The camera interpolates the integral
at the depth of each opaque and fading surface. Uncovered pixels use the
full integral over the background. Every frame starts from the current
lights and camera. No previous frame contributes to the beam.

Volumetric Light starts off. Disabling it skips all volume work and restores
solid surfaces. Particle Contribution starts at zero and skips the extra
texture and draw. With both density controls at zero, the camera skips
the volume passes unless Volume Only is hiding the surfaces.

## Plane masks and mesh emitters

The Scene Outliner creation menu groups the particle objects under **Emitters** and
**Forces**. These shape controls apply to individual Emitters and the shared Emitter
template in an Emitter Group.

- Set **Shape → Plane**, choose a **Media Mask**, then select **Brightness**, **Alpha**,
  **Saturation**, **Red**, **Green**, or **Blue** in **Mask Source**. The media fills the
  emitter's local XY rectangle, with the top of the image at local +Y. The selected
  component is the birth probability at each attempted position. Brightness uses
  Rec. 709 luminance in linear RGB and Saturation uses HSV saturation. Existing particles
  keep their motion as the mask changes. An empty mask restores full-plane emission.
- Set **Shape → Mesh** and choose **Torus**, **Pyramid**, **Cone**, **Egg**, **Teapot**, or
  **Custom**. **Mesh Scale** sizes the shape uniformly. Procedural controls set torus radii,
  curved tessellation, or the height ratio as applicable. Custom imports take FBX, OBJ,
  STL, GLB and glTF. MapGyver centers the imported static geometry and fits its longest
  span to two scene units at scale 1. Keep any external glTF buffers with their model.
  Mesh files are limited to 64 MiB and 262,144 triangles.
- **Emit From** selects distinct **Vertices**, **Edges** weighted by length, **Surface**
  weighted by triangle area, or **Volume** inside a closed mesh. Volume uses stratified
  interior spans with a continuous random position along each span. A missing model or
  open mesh in Volume mode suspends new births for that emitter. Mesh preparation runs
  off the renderer and engine threads.

The [startup fixture](../../apps/mapgyver/tests/headless/particle-emission-shapes.mjs)
uses the native or portable preview to check rendered mask channels and mesh sampling.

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
rendering plan describes the current
workloads. The [qualification ledger](https://github.com/Golden-Geek/MapGyver2/blob/f06e4f924fd7b0d2c8809232fac5d9ca897cc8fc/docs/progress/mapgyver-ledger.md#m21m29-particle-rendering)
tracks acceptance.

## Trace from Add Media to output and disposal

1. **Create.** The [media backend catalog](../../apps/mapgyver/src/media/creation.rs) exposes
   `mapgyver.media.shader` to Golden’s Add Media menu. The menu and the `mapgyver.media`
   `CreateMedia` operation share the [subtree factory](../../apps/mapgyver/src/media/authoring.rs).
   It creates a `MediaNode` with a channel and a stable media/channel UUID pair.
   `assign_first_media` fills the first unassigned startup Surface for the first manager Media.
2. **Author and persist.** [ChannelNode](../../apps/mapgyver/src/media/channel_node.rs) declares
   Format, Source, Shader Code, File, and texture references as typed Golden parameters. Its
   [uniform authoring](../../apps/mapgyver/src/media/shader/uniforms.rs) adds typed child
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
Golden Video on D3D11 preserves the stored RGB of linear premultiplied
samples with positive alpha during composition. Fully transparent samples
return zero. Straight sRGB output divides by alpha once before encoding.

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
ARMv7 run does not qualify desktop GPU support. The platform status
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

Each pool has a bounded structured buffer for particle slots and GPU-only emission counters. Per
content tick, the setup kernel budgets births from the fractional emission rate. The update
kernel ages live particles. Each group of 64 threads marks free or expired slots in
two bit masks and reserves their tickets with at most one global counter update.
Each slot counts earlier bits to find its ticket within the group. The first tickets go to
emitters that requested a whole birth, one apiece, before allocating their remaining births.
Priority rotates after steps with free slots and multiple eligible emitters. This keeps
fractional rates from repeatedly missing their turn when another emitter fills the pool.
An emitter can hold one request until a slot opens. Exhaustion drops the remaining births
without replacing live particles or banking a burst. Lifetime is latched at birth.
Each successful birth samples its age across the entire simulation step using
its scene-wide slot index and birth generation. The age distribution therefore
stays spread when only the first tickets find free slots.
Setting the emitter rate to zero stops spawning without deleting live particles. Capacity is
bounded to 1–5,000,000 regardless of Inspector range metadata. Resize starts a fresh simulation.
A duplicate has distinct live state and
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
A scene admits up to eight authored emitter members and simulates up to 32 built-in force slots at once.
Older projects whose starter emitter was implicit still open with that emitter. Any emitter can stop
new births without killing existing particles. Point, Directional and Omni emitters spawn at their
position. Point emission uses an upward cone, Directional emitters orient the cone, and Omni covers
the whole sphere. Box
emitters spawn inside their rotated local extents. Particles retain their birth
group, tint and lifetime. Forces target All or one of eight groups. A directional force adds
constant acceleration along its axis, and a vortex combines signed tangential acceleration
with inward acceleration toward its axis. In Local Force mode, both use sphere weighting.

Emitter and force rotations apply X, Y, then Z with local +Z forward. In Standard mode the output
camera aims at its target and its Lens Type can be Perspective or Orthographic. Camera position,
target, Pan, Tilt, Roll and lens use typed Golden controls, as do the particle appearance settings.
**Particle Size** is the reference diameter in pixels at the default camera framing. Perspective
makes farther particles smaller in the editor and rendered output. With an orthographic lens,
depth does not affect size. In **Particles**, enable **Soft Edge** to override the appearance
preset with a feather from 0 (hard) to 1 (all the way to the center). When off, Soft Disc keeps
its built-in feather and Disc and Square keep hard edges. Camera and appearance edits redraw
the same particles, even while paused. The [appearance fixture](../../apps/mapgyver/tests/headless/particle-appearance.mjs)
checks perspective and orthographic pixels, feathering, depth of field, Undo/Redo, and project reload.

In **Output Camera**, enable **Depth of Field** and choose a **Focus Anchor**. **Camera**
measures from the camera eye and is the default for older projects. **Target** follows the
camera's Target Position. **Element** follows a selected emitter position or force center
in the same scene. A missing element falls back to the camera eye. **Focus Distance** is a
signed offset in scene units from that anchor. Zero focuses at the anchor and negative
values move focus toward the camera. Standard views use depth along the viewing axis.
Room, Cylinder, and Dome use radial depth from the eye. **Focus Range** sets the total depth
that stays sharp, centered on the resolved focus depth. At zero, only that depth stays sharp.
Particles outside the range gradually blur from its edges.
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

The editor uses a separate 1280 × 720 camera on both D3D11 and wgpu.
It samples the same particle buffers as the show camera. Opening only the
editor still requests the simulation owner. Four camera registers replace
the output projection for this view. The current viewport dimensions set
the projection and sprite proportions even when the intermediate texture
is stretched. Navigation updates the installed camera without replacing
its route. The grid and handles remain DOM overlays outside the rendered media.

The Windows editor targets 60 Hz while the renderer meets its deadlines.
Density, scattering, integration and the final view use the same
interval boundaries. Between updates, the preview compositor samples the
retained color texture. The live camera, simulation and shared shadow
atlas keep their own schedule. A new plan or transport discontinuity
refreshes the editor on its first demand. D3D11 also refreshes if another
generation wrote the target. Missing several intervals requires one redraw.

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

## Native GPU pass timing

The [Windows timing fixture](../../apps/mapgyver/tests/browser/native-particle-pass-timing.mjs)
uses a fresh editor profile for each scene. Build MapGyver with `native-video`
and the `native_qualification` helper with `native-qualification`. Set
`MAPGYVER_TEST_BINARY` and `MAPGYVER_NATIVE_QUALIFICATION_BINARY` to those
executables if they are outside `target/debug`. From the repository root run

```powershell
node apps/mapgyver/tests/browser/native-particle-pass-timing.mjs --count-controls
```

Pass `starfield`, `dust`, `spheres`, `cloud` or `concert` to select scenes.
The fixture uses the normal startup Surface, a 1920 × 1080 Spout Screen and
the editor's own camera. It captures Screen pixels before and after each
measurement. Results go to `target/particle-pass-timing/summary.json` with
separate directories for each trace and its two images. Set `MAPGYVER_PASS_DIR`
to keep a separate run. The receipt includes p50, p95, p99 and the maximum
for each stage. Each distribution uses only frames that ran that stage.
The fixture checks that the 1280 × 720 editor draws every second 1080p60
tick. It reports frame costs when the editor draws and when it reuses its
image. The average editor cost per tick includes both.

Add `--record-screen` to record the mapped Screen through the project
Recorder at 1080p60 H.264. The fixture starts the take before warmup and
stops it after the timed window. It runs FFprobe and decodes the take
after closing the app. It verifies frame count, format and particle
coverage in the decoded video, and reports the Recorder's repeat count.
The runner finishes the selected scenes and writes the receipt before
reporting cadence failures. Distinct decoded images can come from the
same source frame because H.264 can encode them differently. The repeat
count in the take manifest measures source reuse.

### Particle counts

With GPU pass timing enabled, each D3D11 camera runs a compute pass for
each particle pool. It reads the instance buffer and the camera constants
immediately after the first geometry or sprite phase. It runs once even if
the view also uses deferred lighting or transparent solids. Each group of
64 lanes sums four unsigned counts before adding to the camera totals.
The nine control records and padding lanes contribute nothing.

The `Counters` stage identifies the source texture. The render target identifies
the camera. Join both to the same submission token and read `counters` in order.

| Field | What it measures |
| --- | --- |
| Live | Slots with positive lifetime after simulation |
| In view | Live centers inside the camera with positive size and opacity after distance limits, gradients and fades |
| Births | Successful new particles on the last simulation step, excluding reset and failed spawns |
| Expired | Particles that reached their lifetime on the last step, including slots reused immediately |

The simulation writes the last two flags to the existing final word of each
64-byte instance. Read them once for an advancing tick. Paused frames retain
the last flags and a second camera can see the same update. The test checks
population balance per buffer and compares both cameras on shared ticks.
It subtracts nine control slots from each submitted count. In-view counts
precede occlusion, overlap and pixel sampling. A particle centered outside
the viewport can still cover an edge pixel.

The receipt reports `countMain` and `countEditor` separately. Total frame
time includes both when they run. The counters use 16 bytes of scratch space
and up to 1,536 bytes of staging per timing slot. Each finished submission
with counts uses one nonblocking map. Missing results invalidate the detail
sample. Ordinary rendering with pass timing off skips these dispatches.

Use `--count-controls` with `starfield` to check five paused resets before
the measurement. The test compares empty, partial, off-screen, transparent
and uneven two-pool counts with independent Spout Screen captures. The
1,000,001-slot case has 161 live particles in one pool and 160 in the other.
[Count shader](../../apps/mapgyver/src/media/particle/population.hlsl) ·
[Trace checks](../../apps/mapgyver/tests/browser/particle-population.mjs)

### Editor rate under load

The Windows presentation worker samples missed renderer deadlines and
Screen delivery once per second while a particle editor is open. It moves
the editor target from 60 to 30, 20 and 15 fps when two or more deadlines
are missed in a sample, or an active Screen's acceptance rate falls more than
2 fps below its requested rate. Six consecutive clean samples
raise the target one step. Device and project changes start a fresh sample.

The rate applies to the dedicated camera and its volume passes. The editor
shows the installed raster target. The same plan retains the simulation
owners, main camera, shadow atlas and Screen settings. Use
`native-particle-pass-timing.mjs starfield --editor-pressure` to increase
the authored particle size briefly and check the rate transitions after
the original size is restored. The fixture checks the viewport label and
then compares pass extents, schedule slots and buffer IDs in the trace.
The [camera pacing fixture](../../apps/mapgyver/tests/browser/particle-camera-pacing.mjs)
measures the editor draw intervals during orbit and pan in a light scene.

Live camera, emitter and appearance values request a fresh particle sample. A newer
continuous value can arrive while a render plan installs. The presentation owner lets
that plan finish and then captures the latest values for the next available frame.
Discrete changes such as resolution, pool capacity, enablement and source routing keep
their normal revision checks. Resolution comparisons use whole pixels so interpolating
an unchanged size cannot invalidate a pending frame. Frame-perfect export also fences
continuous edits.
The [output pacing fixture](../../apps/mapgyver/tests/browser/particle-output-pacing.mjs)
runs a timed preset recall with two emitters, a 1080p60 Shared Texture, the Final Media
Preview and the 3D editor. It checks intermediate plan samples as well as output delivery
and editor draws. Delivery counts alone can stay at 60 fps while a camera pose is held.

### Reading the trace

The two sphere scenes also capture the paused Screen twice, disable shadows,
then restore them. The fixture checks that removing shadows brightens the
image and requires exact RGB agreement while paused and after restoration.
It saves the timing receipt before reporting an exact image failure.
Add `--repeat-shadows` for four more cycles. The receipt counts changes
from the initial paused image and from the previous restore separately.
It checks the sequence of atlas draws after the final simulation step and
requires the same buffer and elapsed time through all the edits.

Concert uses a two-member Spot group moving in a circle, an unshadowed
directional fill and height haze. A folder enables the whole light rig
in one edit. The live test captures black and recovered frames and checks
that the same pool advances across the change. The held test marks the
sphere coverage with a temporary emissive pass. At two known orbit poses,
it measures shaft pixels outside that coverage and checks exact pixels
after restoring haze and the light rig. Turning off the folder removes
the lights from render work while their locally authored speed controls
retain the scene's motion phase. When recording Concert, the decoded frames
must show lit images before and after the blackout.

For an interactive trace, set `MAPGYVER_NATIVE_DIAGNOSTICS` to an output
directory and `MAPGYVER_GPU_PASSES=1` before launch. The second switch adds
up to 96 timestamp pairs to each of two renderer slots. Golden reads the
queries after the existing submission completes, without a flush or wait.
The capture is bounded by 256 MiB and ten minutes. Detailed traces can hit
the byte limit much sooner. Keep them short and check the capture footer.

- Join `GpuPass`, renderer `Gpu`, `FrameCpu`, `Schedule`, `Procedure` and
  `Output` by runtime, device generation and serial. Get the project epoch
  and resource generation from `FrameCpu`. Keep 64-bit counters and target
  IDs exact. Some editor texture IDs differ by one above 2⁶².
- Use only valid, ordered pairs inside the matching renderer section. Check
  that requested, recorded and observed counts match and ordinals are
  contiguous. Check sink drops and missing frames separately. Divide the
  difference in ticks by the matching GPU frequency.
- The procedure owner updates one pool. Camera and shadow passes read it.
  Camera clears belong to the first phase and weighted resolve belongs to
  transparency. Density, scattering and integration identify their consuming
  camera. Shadow atlas work is shared. Reused textures skip the draw.
- Output brackets identify both output and source. GPU intervals around
  delivery can include idle time. CPU submission includes the window and
  Screen calls. Retain their separate wall times. Neither metric proves
  scanout, completion of an encoder job or the exact live particle count.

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
The Windows qualification receipt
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

On the portable desktop, the 3D editor requests a separate 1280 × 720 raster view of the existing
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
`gh workflow run mapgyver-qualification.yml --ref <candidate> -f platform=windows-arm64 -f arm64_particle_performance=true`.
Use the `mapgyver-windows-arm64-install-evidence-<attempt>` artifact to verify Media Preview and Screen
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
performance. ARM64 build receipt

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
time under hardware load. Linux desktop receipt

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

On the published candidate, dispatch `mapgyver-qualification.yml` with `platform=desktop` and inspect the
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
Software Vulkan benchmark receipt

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
retirement. Portable lifecycle receipt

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
