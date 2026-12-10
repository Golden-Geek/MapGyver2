# Goal: a standalone Particle System media type for MapGyver2

An artist chooses **Add Media → Particle System** and immediately sees moving particles. The new media item owns an editable scene and a dedicated particle engine instance. The artist can add emitters and forces, control a camera, and author a custom GLSL particle behavior. MapGyver2 can preview, composite and map the resulting image through its usual media path.

## What belongs where

| Owner | Responsibility |
|---|---|
| MapGyver2 media host | Register, create, duplicate, save, load and dispose of the media item. Provide the project clock, graphics device, output dimensions and normal media output path through the existing host interfaces. The outer graph consumes the media output and can drive exposed controls through existing bindings. |
| Particle System media item | Own a serialized scene containing simulation settings, emitters, forces, behaviors, camera, appearance and references to custom GLSL definitions. New items start with one emitter and a usable camera. Duplicated items get independent live simulation state. |
| Particle engine | Own the GPU particle pool, emission, lifetime, force evaluation, integration and rendering. Advance the simulation once per host tick. Multiple consumers can render or sample the result without advancing time again. Reuse the host graphics device and renderer services. |
| Golden suite | Use standard Golden nodes for every relevant user-facing parameter and the established mechanisms for live binding, undo, persistence and generated inspection. Reuse graph widgets, registry or typed connections where they fit the particle editor. Store the authoritative scene on the media item regardless of which editor the artist uses. |

Keep the first scene editor simple: emitters and forces are named scene objects, a force can target all emitters or a selected group, and the camera controls the view. If the existing Golden graph already represents these relationships well, reuse it as a view of the media’s internal scene. A media item must be playable immediately from its default scene.

## Dedicated 3D editor panel

Opening a Particle System media item opens its 3D scene editor. Draw the live simulation with overlays for emitter shapes and extents, force volumes, directions and the output-camera frustum. Selection is bidirectional: pick an object in the viewport to select its Golden node, or select a node in the particle editor to highlight and frame it in 3D. Provide orbit, pan, zoom and frame-selection controls. The editor camera is independent of the output camera. Manipulating the output camera object updates the live media framing. Grid, guides, selection and gizmos draw only in the editor.

Show handles appropriate to the selected node: translation for a point emitter, orientation for a directional emitter or force, extent handles for a box emitter, and a radius handle for a vortex. Display the correct local or world axes and convert edits into the owning node’s coordinate space. Declare spatial roles on Golden parameter metadata or through the existing equivalent so a user GLSL attractor can expose a center and radius with the same gizmos. During a drag, update the canonical parameter continuously. Commit one undo transaction per gesture and restore the starting value on cancel. Both views consume the same simulation tick.

## User-authored GLSL

Let users create reusable **particle behavior nodes** from source inside the particle media editor. Start with two documented hooks: a spawn initializer that can set initial attributes and a force function that returns acceleration per live particle. The engine defines the available attributes, time, timestep, coordinate space, seed and parameter bindings. It controls dispatch, buffer ownership and integration. An artist can write a spiral emitter initializer or a point attractor without writing a complete GPU program.

Each definition has a stable ID, hook type, GLSL source and declared Golden parameters. Each instance has its own parameter values. Bundle the definition with the project using MapGyver2’s asset conventions. Preserve bindings across source edits. Compile source changes with diagnostics, retain the previous working program on failure, and update ordinary parameter values without recompilation or simulation reset. Choose the supported GLSL compilation path after checking the project’s actual backends and target devices.

## Inspector rule

Every relevant artist-facing setting is a standard Golden node. This includes emitter transforms, rate, spread and lifetime, force position, strength and target, simulation capacity, camera settings, appearance and parameters declared by user GLSL. Reuse existing types, metadata, grouping and generated controls. Aim for **zero particle-specific inspectors**. A viewport handle writes through the same Golden parameter and undo path as the inspector. Use one shared source editor and diagnostic display for GLSL definitions. Keep runtime GPU handles and buffers private to the engine.

## Delivery plan

Take one phase per Goal turn. Start with the latest phase commit and inspect the working tree. Implement the phase, run the acceptance check, review the scoped diff and commit. Record the checks and outcomes in the commit body. If a shared Golden package needs a change, commit the change in its owning repository and record the compatible revision in MapGyver2. End the turn at the verified checkpoint. Keep the last verified percentage if blocked.

| Turn | Complete | Deliverable and acceptance check | Suggested commit |
|---|---:|---|---|
| 1 | 10% | Trace one existing dynamic media type through creation, Golden parameters, ticks, GPU rendering, save/load and disposal. Identify the supported GLSL paths, actual suite extension points, coordinate convention and target hardware. Commit the integration note and baseline check results. | `docs: map standalone particle media integration` |
| 2 | 25% | Register Particle System as a native media type. Deliver one default emitter, one camera and the smallest GPU engine that draws moving particles. Verify that a newly created item appears in normal preview and mapped output without any graph wiring. | `feat: add standalone GPU particle media` |
| 3 | 40% | Complete the simulation lifecycle: bounded allocation, birth, expiry, reset, pause/resume and resource cleanup. Use the existing transport convention for time jumps. Verify independent instances, one update per tick with preview and output open, and no particle readback in the normal frame loop. | `feat: implement particle engine lifecycle` |
| 4 | 55% | Support multiple emitters, a directional force and a vortex, force targeting, camera controls and appearance. Edit them with standard Golden nodes. Verify a vortex moves both targeted streams, disabling one emitter lets existing particles expire, and camera motion leaves simulation state intact. Check a live binding, undo, duplication and scene reload. | `feat: compose emitters forces and camera inside particle media` |
| 5 | 75% | Ship the dedicated 3D particle editor panel. Pick and frame an emitter, drag its position, resize its shape, rotate a directional force and change a vortex radius. Verify bidirectional selection, Golden values, undo and cancel. Orbit the editor camera while the mapped output stays steady; then move the output camera and verify its framing changes. Confirm overlays stay out of mapped output and the panel adds no extra simulation step. | `feat: add 3D particle scene editor and gizmos` |
| 6 | 90% | Add the user GLSL definition and instance model, spawn and force hooks, shared source editing and diagnostics. In the app, author a spiral spawn initializer and an attractor with Golden parameters. Use the attractor twice with different values, manipulate its declared center and radius through the standard 3D handles, recover from a compile error and reopen the saved scene. | `feat: support user-authored GLSL particle behaviors` |
| 7 | 100% | Ship the example and concise GLSL hook reference. Reopen an older project and the new example on supported targets. Measure frame time and GPU memory at agreed resolutions and particle counts on named hardware. Exercise capacity, repeated create/delete, preview fan-out and reload. Record the verified parameter coverage, inspector count and performance results. | `test: validate standalone particle media and GLSL examples` |

Phase handoffs and checks are in the [particle media integration note](docs/architecture/mapgyver-particle-media.md).

## Planned rendering follow-up

- **Particle blending modes.** Add a typed **Blending Mode** control to the Particle Scene
  Inspector. Keep the current blend as the default for new and existing projects, and add
  **Additive** and **Soft Additive**. Additive accumulates overlapping light. Soft Additive
  reduces the contribution over already-bright particles to retain detail in overlaps.
  Verify that the modes look distinct, empty pixels stay transparent, and the same scene
  composites correctly in Media Preview and mapped output. Changing the mode must not reset
  the simulation.
- **Depth of field.** Add an optional output-camera effect with typed **Focus Distance** and
  **Aperture** controls. Keep it off by default. Verify that particles on the focus plane stay
  sharp, nearer and farther particles soften, and moving focus while paused changes only the
  image. The editor camera and its guides stay independent. Measure the effect's cost at 1080p
  and 4K before setting defaults for it.

## Visible status

Use only a percentage and three short lines. Increase the percentage after a phase passes and its commit exists. On a blocked turn, name the obstacle on Current. At completion use “Complete” and “None” for Current and Next.

**90% complete**\
**Previous** — Cross-built and inspected the unsigned ARM64 release installer and independent Spout receiver. [Receipt](docs/progress/evidence/mapgyver-particle-phase7-windows-arm64-release-candidate-2026-12-10.json)\
**Current** — Assembled and verified a local ARM64 qualification handoff that needs no repository checkout. [Receipt](docs/progress/evidence/mapgyver-particle-phase7-windows-arm64-handoff-2026-12-10.json)\
**Next** — Run the handoff on native ARM64 and finish the remaining native platform checks.
