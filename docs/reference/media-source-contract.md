# Media source contract 2

`mapgyver.media.source@2` defines package-owned media with optional geometry,
timeline, generation and reviewed editing. The [Golden schema](../../apps/mapgyver/src/media/extensions/source_contract/schema.rs)
and [standalone inspection rig](../../apps/mapgyver/tests/fixtures/extensions/inspection-rig/extension.ts)
specify the wire format. Check the target host's exported SDK before using this
contract. A host that advertises only major 1 cannot run these declarations.

The opt-in desktop host exposes geometry from minor 0 and the `proposals`
policy from minor 1. The optional `proposals.tools` field requires minor 2.
The desktop `generation` field requires minor 3. Proposals that use
`rename` require minor 4. Optional `proposals.reviewMetadata` requires minor 5.
Reviewed repairs and constraint diagnostics require minor 6.
Reviewed parameter bindings require minor 7. Owner-linked duplication requires minor 8.
Allocating fresh member keys on duplication requires minor 9.
Copying indexed membership and exclusions requires minor 10.
Scoped surface bindings and their numeric columns require minor 11.
Reviewed timeline append in package tools requires minor 12.
Geometry raster images require minor 13 and Golden Video triangles 1 minor 2.
Minor 14 adds enum uniforms and compatible optional raster References.
Minor 15 adds numeric uniforms bound to compatible optional settings.
Minor 16 adds opt-in spatial samples to reviewed package tools.
Minor 17 adds animated focus distance on the output camera.
Minor 18 allows a view resolve to read a compatible Boolean setting.
Minor 19 allows tools to prepare and inspect proposals through a reviewed service.
Minor 20 allows reviewed generation to read compatible additions in authored settings.
Minor 21 lets an opted-in generation service present an outline for approval before proposing edits.
Minor 23 allows spatial parentage to use the authored Golden node hierarchy.

The source owns the settings, cue, layer and clip types, the renderer and any
generation service. Give incompatible authored types fresh identities. A field path
is a nonempty array of declaration IDs. Start at the specified root and follow
Golden folders. Select a collection explicitly before addressing a row.
Labels, array indices and project UUIDs are invalid as field selectors.

## Generation and review

Each entry of `generation.settings` and `generation.cueFields` has an explicit
`alias` and `path`. Use a unique alias across both lists. A path can appear once
per root. Aliases start with an ASCII letter and contain up to 64 ASCII letters,
digits, underscores or hyphens. For example, two controls can have the same leaf
declaration.

With minor 20, a generation path can traverse a compatible organizational
folder or address a compatible typed parameter. Golden materializes these
settings at project load using the declared defaults.

```json
[
  { "alias": "lensSpeed", "path": ["lens", "speed"] },
  { "alias": "motorSpeed", "path": ["motor", "speed"] }
]
```

The host copies scalar, vector, enum, text and color values under those names.
Reserve `duration`, `fps`, `cues`, `at`, `title`, `previous`, `currentScene`,
`openingFrame`, `reviewFrames`, `frameSize`, `references`, `guard`, `session`,
`review`, `snapshot`, `constructor` and `prototype`. Keep credentials, image permission and
project addresses in the host.

Use one read-only QuickJS service and one permission scope for `preflight`,
`prepare`, `finish`, `compose-generation` and the optional `frame-guides`.
List the methods under `usesServices` and declare `service` and
`aiGeneration` for that scope. Preflight receives the aliased inputs,
the [scoped snapshot](../../apps/mapgyver/src/media/extensions/source_contract/schema.rs)
under `snapshot` and any consented reference captions. It returns a
`request` for prepare and a `routes` list of exact catalog selections.
Use short route handles in the prompt. Compose receives the local request
and the validated finish result in `{ request, result }`. It can invoke
approved routes and returns the same
[typed change set](../../apps/mapgyver/src/media/extensions/source_contract/proposal.rs)
used by manual editing. The workbench keeps the approved generation with
the staged edit and verifies both at Apply. Discard cancels an outstanding
request and releases the staged changes.

Set `generation.inspection` to `true` and require media source 2 minor 22
to check the staged draft. Publish `inspect-generation` in the same service
and scope. Use the
[inspection schemas](../../apps/mapgyver/src/media/extensions/source_contract/schema.rs)
to extend the composed proposal with an `inspection` request and to declare
the inspector's input and output. Declare the same typed `context` in both
methods. Include the request on every draft that proposes changes. An outline
or an already-blocked result with no edits does not need inspection.

The inspector receives the staged package `context` and local
`observations`. Observations include the staged authored snapshot, review
extent, view and timeline where available. To measure animation, include
`sampling` with distinct staged spatial row handles in `subjects` and strictly
increasing nanosecond strings in `timesNs`. The host evaluates the requested
times on the staged scene. It accepts up to 256 times, 64 subjects and 256
subject samples per request. Each sample has the camera and its selected rows'
posed bounds and transforms when available. Choose times within the sequence
and account for motion between samples when reporting the findings.

An optional `refine-generation` method takes the same local input and returns
a `timesNs` list. Use it to request additional samples between the endpoints
of the initial observation set. All times must be distinct and increasing.
The host samples the same staged pose graph once more within the original
budget and runs final inspection with the combined observations.

An `error` from inspection blocks Apply. Warnings and failed constraints
enter the same ranking and repair path as other review diagnostics. The
inspector's evidence stays local. Select the brief summaries and diagnostics
needed for a repair before sending model-facing text.

Set `generation.outlines` to `true` to add an outline stage. Declare the optional
`outline` field on preflight and append that same field to the policy's complete
typed proposal schema for `compose-generation`. An outline has a summary and
up to 32 ordered items with `key`, `kind`, `label` and `description`. An item can
also carry a short `option` alias. Return an empty `changes` list with the outline.

The host displays the outline before requesting any expansion. Approval sends
the exact outline back through preflight with the original project capture,
history and approved provider routes. Keep all expansions within that capture's
shared budget. A proposal from the expanded request goes through normal review
before it can be applied.

Every field in the model-facing `finish.input` schema must be required and
data-only. A list of zero or one values can represent optional data. Normalize
that shape in `finish` before sending it to the typed composer.

Set `generation.repairs` to `true` and add the [optional repair field](../../apps/mapgyver/src/media/extensions/source_contract/schema.rs)
to the preflight input. Keep `repair` available for the host. A retry supplies
the same captured project inputs and an object with the best draft's `changes`,
up to 64 actionable `diagnostics` and the count in `omittedDiagnostics`. Use
that feedback to prepare a corrected proposal against the original snapshot.
When inspection is enabled, declare the optional typed `inspectionContext`
field in the repair record. The retained context lets a service keep the
original requirements and ask for scoped model edits. An approved outline
continues to constrain its repairs.
Return the same approved routes. The host checks the route identities and
revisions before model dispatch.

The workbench offers up to two repair attempts per capture. It ranks candidates
by hard failures, broken user constraints, warning count and affected intervals.
The best reviewed draft survives a failed, repeated or non-improving repair.
Automatic repair sends text. Adding images to a manual repair opens the image
consent page again for that send.

Guide requests require reference images and a geometry
binding. Select the view used for review, image size and guides by
`geometry.reviewView`. In the example, Depth comes first and Color supplies
the review. View IDs and trimmed labels must each be unique. A `resolveWhen`
switch requires a Boolean parameter and a renderer with a resolve pass.

## Spatial rows and tracks

Use the collection's built-in row enablement for an entire assembly. A row
whose `drawable` Boolean is false can still carry children. Organizational
folders have no effect on attachment. Only a direct `Reference` to a row of
this collection on this media instance can attach a child to a parent.
A missing parent role or empty reference means a root. Include disabled
rows in validation. Golden may store a recovery path, cached name and runtime
ID alongside a reference. Bind exclusively by its persistent UUID. Reject
projections, path-only references and UUIDs outside the bound collection.

In the 3D Editor, **Group into rig** inserts an empty transform above two or
more selected siblings. When the source binds a pivot, the rig's position
and pivot both start at the mean pivot position in parent space at the
current paused frame.
The new frame acts as identity, so each sibling keeps its existing local
transform, motion tracks and world trajectory. The group and attachment
edits share one undo entry.

| Spatial role | Required parameter and meaning |
| --- | --- |
| `position` | Vec3 giving the pivot position in parent space |
| `rotation` | Vec3 of local X, Y, Z angles in degrees |
| `scale` | Positive Float inherited uniformly by children |
| `pivot` | Optional Vec3 in local metres, default zero |
| `parent` | Optional Reference, empty by default |
| `boundsCenter`, `boundsSize` | Local Vec3 center and nonnegative full size |
| `drawable` | Boolean controlling the surface independently of descendants |

Use metres, seconds, right-handed axes, Y up, forward +Z and column vectors.
Apply X, then Y, then Z, so `R = Rz Ry Rx`. Sample local properties first.
Use `L = T(position) R S(scale) T(-pivot)` and `W = Wparent L`. Apply surface
dimensions only to the surface. The [numeric pose examples](../../apps/mapgyver/src/media/extensions/geometry/animation/tests/poses.rs)
show the positive Y arc and offset pivot.

The [compiled pose](../../apps/mapgyver/src/media/extensions/geometry/animation/pose.rs)
belongs to one captured media revision. Recompile after an authored change.
A root has depth one. Reject a missing parent, parent cycle or excessive
depth even in a disabled branch. Visit children in authored order. Only
enabled, drawable surfaces contribute to the world-space box of an assembly.
An assembly without a visible surface has no box. Its transform remains
available to the editor. A disabled assembly suppresses all descendants.

The camera can declare optional settings paths `eyeParent` and `targetParent`.
Each must select a direct Reference to a spatial row in this media. Empty
references leave the corresponding vector in world space. A bound vector
is a local point in that row. With `targetParent`, an optional Boolean path
`targetBounds` centers the target on the assembly box before applying the
rotated and scaled local offset. A disabled attachment or missing requested
box fails evaluation. Cameras resolve after the graph and cannot be parents.

These [executable fixtures](../../apps/mapgyver/src/media/extensions/geometry/animation/pose/tests/mod.rs)
use a one-second linear progression and no fades.

| Input | Expected result |
| --- | --- |
| Root at (10, 0, 0) turns +180° around Y with a child at (2, 0, 0) | Child origins at 0, 0.5 and 1 s are (12, 0, 0), (10, 0, −2) and (8, 0, 0). Reverse scrubbing gives the same positions. |
| That child has local size (2, 4, 6) and its parent is hidden | At 0.5 s the parent box spans (7, −2, −3) to (13, 2, −1). |
| Same root turns +720° or −720° with angular interpolation | At 0.125 s the child reaches (10, 0, −2) or (10, 0, 2). Shortest-path rotation holds the initial orientation. |
| Parent at (8, 0, 1), pivot (1, 0, 0), scale 2 and Y rotation −90°. Child at (3, 1, 4), pivot (−1, 0, 0), scale 0.5 | The child pin remains (0, 2, 5) throughout a half turn. The tip at local (1, 0, 0) reaches (2, 2, 5) halfway. |

Bind the clip's track collection using `timeline.tracks`. Each track has an
Enum `role`, a property key (text or enum), and a Reference `target` when row
outputs are available. Row tracks require a member of this media's collection.
Camera and global tracks have an empty target and route to their declared
uniforms. Camera eye and target are Vec3. Field of view, roll and positive
focus distance are optional Floats. Declare the focus path in `geometry.camera.focus`.
Starting at minor 17, camera and global track outputs can bind compatible
optional numeric uniforms. Their authored defaults supply the unanimated
render fallback when the setting is unavailable. Changing a label or display
order cannot redirect a track.

Declare one output per role and property pair, with a unique destination.
Each output declares two distinct endpoint paths on the track with the exact
destination type. Use `linear` for continuous values, `step` for discrete
changes, `rotation` for normalized shortest-path quaternion interpolation and
`angular` for signed degrees including full turns. Use a Golden curve for
optional progress and an Enum for `override` or `add` blending.

## Numeric render layout

Golden Video owns two procedure registers. The MapGyver parameter block starts
with four editor projection registers and a raster view selector. Follow them
with one vec4 per numeric uniform in declaration order. The program's
`parameters` must equal five plus the uniform count. View metadata stays outside
the shared numeric inputs.

The fifth register is `[view, count, instancesPerRow, intermediate]`. Its
first and last components are zero during compute. In raster passes, `view`
is the zero-based declaration index and `intermediate` is one when a resolve
pass follows. Select the review channel by its ID even if the first view is
Depth. The host uses that channel's resolved extent for frame review.

A view can select a fullscreen resolve with `resolveWhen`, a path to a Boolean
in its media settings. The triangle program must declare `resolve`. Since minor
18 the Boolean may be a compatible addition when `resolveFallback` supplies
the same value as its declared default. The fallback covers projects where the
setting is absent. The live setting controls the output view and Freeze Frame
as soon as it is present. Required Booleans have no `resolveFallback`.

With a collection, supply one texture and declare its ordered `columns`.
A `field` column reads a numeric row path. Spatial rows additionally require
each world column exactly once and may include each bounds column once.

| Column | Contents |
| --- | --- |
| `world-position` | World position of the local origin in xyz, including pivot compensation |
| `world-rotation` | Unit quaternion in xyzw order |
| `world-scale` | Accumulated uniform scale in x |
| `bounds-center` | Effective local bounds center in xyz |
| `bounds-size` | Effective local bounds dimensions in xyz |

### Raster images

Set `geometry.rasterInputs` to an ordered array of paths to Reference parameters
in the media settings. Each Reference can be required or a trailing optional
setting marked `compatibleAddition`. The latter gets its default when an older
project opens with the updated package. The shader program's `rasterInputs` count
must match the array length. A Reference can select a Media node, its first
output through a Reference Media node, or an explicit Channel. Ordinary channel
sizing and fit determine the image that the shader receives. Unassigned,
disabled and unavailable sources supply a transparent texel.

The images use linear premultiplied RGBA in consecutive raster bindings from
20, with their individual dimensions. Main outputs, the 3D Editor and Freeze
Frame use these images. Freeze Frame captures the selected review view and its
image producers at the requested frame position. A fullscreen resolve keeps the
same ordered images and receives its view's first pass at binding 19. Numeric
rows still use the compute texture.
See the [independent Image Window](../../apps/mapgyver/tests/fixtures/extensions/image-window/extension.ts)
and [Image Mixer](../../apps/mapgyver/tests/fixtures/extensions/image-mixer/extension.ts)
packages for one- and two-image bindings.

Use `geometry.uniformChoices` to append Enum settings after the numeric
`uniforms`. For each entry, give a required Enum `path` and an ordered `keys`
list of variant IDs. A matching variant supplies its one-based index in the
register's x lane. The default lane for unlisted values is zero. Include these
registers in the program's `parameters` count and in any guide input layout.

Use `geometry.optionalUniforms` for numeric settings marked as compatible
additions. Each entry declares a `path` through required settings folders and
a four-number `fallback` that must match the encoded authored default. These
registers follow the regular numeric and Enum registers. The host samples the
live setting when it exists and uses the fallback until the field is available.
Register widths and order stay the same when opening an older project. Include
these registers in the program and guide counts.

### Scoped surfaces

A spatial source can declare `geometry.surface` to take draw data from a
separate settings collection. Its `owner` is a Reference on each surface row.
It binds by UUID to a transform row in this media instance. A transform can
own one surface. Unattached surface rows stay available for editing.

```json
{
  "collection": ["covers"],
  "owner": ["part"],
  "visible": ["visible"],
  "boundsCenter": { "path": ["offset"] },
  "boundsSize": {
    "path": ["dimensions"],
    "through": { "link": ["profile"], "collection": ["profiles"] }
  }
}
```

Each field binding reads a required parameter on the surface, or follows one
direct Reference into a declared collection on the same media instance.
Both bounds parameters are Vec3 and dimensions are nonnegative. The host
uses the same bounds for the editor and the numeric bounds columns. A
transform without a surface keeps its inline bounds and drawable flag.
The surface's Boolean visibility and its enabled state control its draw.
An unresolved bounds link hides the owned surface, while descendants still
inherit the owner's transform.

A `surface-field` column takes a numeric `field` binding with the same shape
as a bounds binding. An optional `fallback` names a numeric transform
parameter of the same type. If the binding cannot resolve, the column uses
the fallback or a zero vector. A `surface-choice` column takes an Enum
`field` and an ordered `keys` list of unique enum variants. The x component
contains the one-based index of the selected key, or zero when absent or
unmapped. The three remaining lanes are zero.

### Packing rows

Zero-fill unused components. Keep the draw-index to row identity map in the host.
Only drawable rows enter the texture. A source without a collection has zero
texture inputs and no columns. Reserve at least
`max(1, collection.maxRows) × instancesPerRow` instances in the triangle program.

The logical `count` is the number of drawable rows at the current sample.
Pack them in authored collection order after filtering. Read a row at
`instanceIndex / instancesPerRow`. A live procedure reserves enough texture
height for rows whose visibility can change. Zero lanes pad the unused tail.
Use `count` to skip inactive instances in both compute and raster, since the
physical dispatch size can exceed the current count. With `drawEmpty`, a
textured source can use the first group for a background at count zero. An
untextured procedure always receives one group and a logical count of zero.
An empty textured source without `drawEmpty` clears to transparent.

Review inputs contain only the logical rows. The host pairs each guide with
its row UUID from the same sample and retains the attachment graph, world
pins and aggregate boxes locally. An empty assembly can remain selectable
even when it contributes no guide or texture row. The host accepts up to
64 attachment levels, counting the root as level one.

Use the [derived guide schema](../../apps/mapgyver/src/media/extensions/source_contract/geometry.rs)
for the `frame-guides` input. Each lane contains exactly four Numbers. The
`uniforms` list has exactly the declared uniform count, excluding host registers.
The `rows` list permits zero through the collection capacity with exactly one
lane per column. A schema capped at 22 uniforms cannot consume 24 supplied
uniforms. Preparation checks these dimensions before any invocation.

## Editing an assembly

Declare a view in category `3D` on the media settings to open the shared 3D
Editor. Additional views on those settings can provide package-specific tools
and inspectors. Each view outside `3D` gets its own media row action and opens
through Golden's extension view API. Declaration order does not affect access
to the shared editor.

The 3D Editor uses `reviewView` even when another enabled output appears
first. Set `geometry.spatial.nodeHierarchy` to `true`, require minor 23, and
declare `rowDepth` on the spatial collection. A child row inherits its
actual Golden parent's transform. The outliner uses the same rows and sibling
order. Use the collection address for scene roots and a parent row's root
address to create or move a child in a reviewed proposal. The collection
uses `minRows: 0` and omits `folderDepth` and the spatial `parent` binding.

Packages using the spatial `parent` Reference show the transform tree in
Attachments and the authored collection in Folders. Picking uses the nearest
active oriented bounds box. Framing a selected parent includes its drawable
descendants.

Pause playback before editing. The viewport converts world handles through
the sampled parent transform, including inherited scale. Moving the pivot
updates both local pivot and parent-space position so the surface stays
fixed at this frame. Camera handles use the attachment frame of each
endpoint, including the bounds center when enabled.

Choose **Keep local transform** to change the parent without editing local fields or **Keep
world pose here** to preserve the sampled world transform. The latter
solves for the local rotation, scale and pivot position under the new
parent. Other frames can change. Whole-path preservation is unsupported.
Gestures offset the base and active track definitions together, preserving
additive offsets and unwrapped angular turns. Scale changes multiply the
base and endpoints by the same ratio. The host checks constraints and
resamples the result before applying the edit. Undo groups a drag into
one history entry.

**Duplicate subtree** copies the selected row, its attached descendants and
their motion tracks in the original Golden folders and clips. It assigns new
identities and redirects internal links, including links to nested fields.
Links to objects outside the copy keep their original targets. Disabled
tracks stay disabled. A collection limit rejects the entire copy.

Declare `geometry.duplicateRows` to include additional rows owned by copied
rows. Each entry names a distinct settings collection and the path to its
required, empty-by-default Reference field. The owner must point directly to
a row in the copy, which can include a track or another owner-linked row.
The host follows these links until it has found every member. The member
stays in its Golden folder, keeps its enabled state and gets new identities.
References among copied members are remapped together with the spatial rows
and tracks.

```json
{
  "duplicateRows": [
    { "collection": ["mounts"], "owner": ["attached-to"] }
  ]
}
```

Declare `geometry.duplicateKeys.row` or `geometry.duplicateKeys.track` to rewrite
a String key on copied spatial rows or their tracks. Owner-linked rows can
declare their key with `duplicateRows[].key`. These paths are relative to the
copied row. An empty String remains empty.

Keys use `group/member` or an unqualified `member`. One copy assigns a fresh
group to each original group. It retains valid member suffixes when they are
unique. A key fragment starts with a lowercase ASCII letter and contains up to
64 lowercase ASCII letters, digits, underscores or hyphens. The copy assigns a
fresh member suffix for malformed keys or conflicts. Track rows with the same
key, target and property share the copied key. The host writes all copied keys
in the same history entry as the copied rows.

Declare `geometry.duplicateIndex` for a settings collection whose records index
assembly members. Each record has a local String key and an entries collection.
Each entry carries a scoped String key and a direct Reference to a member. The
host clones records with copied members and follows the optional `parent`
references within the index collection. It rewrites keys and targets on retained
entries and removes the remaining entries from the copied records. An optional
spatial `rowLink` is set from this membership so a copied row points to its
copied record.

An optional `exclusions` collection stores scoped String keys. The copy transfers
existing exclusions and adds omitted member keys. If any physical segment of a
key survives, that key remains a member. Typed fields outside the declared lists
copy with their record, and references to other copied rows follow the usual
remapping. Both copied records and new exclusions use the authored collection
limits and share the copy's undo entry.

```json
{
  "duplicateIndex": {
    "collection": ["registers"],
    "key": ["copy-key"],
    "parent": ["base"],
    "rowLink": ["registration"],
    "entries": ["links"],
    "entryTarget": ["object"],
    "entryKey": ["copy-key"],
    "exclusions": { "collection": ["skips"], "key": ["copy-key"] }
  }
}
```

**Delete** shows the affected objects, tracks and surviving references.
Choose whether to delete the subtree or keep the children. Retained
children attach to the nearest surviving parent or the scene root and keep
their current world pose. Camera endpoints attached to a removed row
become world-space points at the current frame. The review identifies
other local links that will be cleared. Resolve outside dependencies
before deleting. Changes to the project or playhead invalidate the review.
Each action takes one undo step.

## Reviewed changes

Declare the allowed `proposals.roots` from `settings`, `cue`, `layer` and
`clip`. Timeline roots require a bound timeline. List only the operations the
source uses. The host limits each request to the current media and its approved
handles. Addresses contain a short `handle` and a list of fixed `fields`.
An empty list addresses the item itself.

| Operation | Data |
| --- | --- |
| `create` | New handle, parent address, `row` or `folder` branch and label |
| `set` | Address `at` and a typed value with `kind` and `value` |
| `reference` | Address `at` and optional target address. Omission clears the link |
| `move` | Handle, parent address and optional preceding sibling handle `after` |
| `enable` | Address `at` and Boolean `enabled` |
| `delete` | Handle of a row or folder |
| `rename` | Handle of a row or folder and its new `label` |

The result contains a `changes` list of at most 4,096 operations within Golden's
payload budget. A literal can be `bool`, `int`, `float`, `str`, `enum`, `vec2`,
`vec3` or `color`. Structure is ordered. Assignments may reference a later
creation. The host decodes changes into Golden structural operations. Golden
checks the final addresses, types, ownership and permissions during preflight.
Renaming keeps the row's identity and its incoming references. The composer
can keep its earlier output schema when only the package's manual tools use
`rename`. A composer that proposes renames declares the extended change set.
A composer that supplies review metadata uses the result schema exported by
the opted-in policy. Existing changes-only results remain valid.

The trusted desktop workbench owns the session. A package supplies change
data. Keep project UUIDs, review tokens and the final Apply action in the
workbench. The proposal policy confers no direct access to desktop commands.

1. Pause playback and finish any active gesture. `begin` captures the media,
   selected items, review view and extent, authored values and timeline.
   The snapshot lists `items`, their `fields` and the selected handles.
   References use the same addresses as edits. A link outside the snapshot
   is marked `unavailable`. Handles are local to the capture. Never cache them
   as identities across sessions.
2. Send `session`, `changes` and any optional `review` or `timelineAppend` data
   to `preview`. The host checks the policy,
   prepares the edits in a detached copy of this media and evaluates the
   reviewed pose at the captured playhead. The validator can read clip timing
   and curves even when the change only edits settings. Only declared payload
   roots are writable. A capture supports 4,096 handles. One change set
   can address up to 32 existing authored roots.
3. Use the resulting `review` handle with `inspect` to read the exact changes,
   before and after values and any staged geometry. A fresh preview supersedes
   the previous review. Starting another session replaces the previous session.
4. After inspection and user approval, `apply` consumes the review handle in a
   single history step. Replacement changes are rejected. `discard` abandons
   the session without changing the project. A session expires after 15 minutes.
   A changed project, media subtree, history, registry or output resolution
   requires a fresh capture.

The workbench groups differences by the captured handles and compares the
live snapshot with the prepared state. A label shared by an added item and
a removed item still represents two identities. Organization moves display
both paths and positions. The review lists each removed track with its
original target, property and clip interval when those are available.
If a surviving track still references a proposed removal, the review shows
the track and its clip interval and disables Apply. Preserve the target,
retarget the track, or include removal of the track in the same change set.

Source details identify the installed package revision and the package tool
or generation service. A generated review lists the actual provider routes
used before staging. Resource estimates include authored item and track
counts, review output pixels and the selected view's sampled triangle
instances and packed row bytes.

### Review metadata

Set `proposals.reviewMetadata` to `true` and require minor 5 to include an optional
`review` object alongside `changes`. Each list below is optional and accepts up to
256 entries.

| List | Data |
| --- | --- |
| `replacements` | `{ removed, added }` pairs a removed item with a newly added item of the same kind in the same captured root. Each handle is used once. |
| `overrides` | `{ at, decision }` addresses a retained field. Use `keep-local` for an equal value, `accept-generated` for a changed value, or `detach` for a reference that is explicitly cleared. |
| `diagnostics` | `{ code, severity, subjects?, time?, expected, actual, remedy?, constraint? }` describes a rule check. Use a stable local ID for `code` and `info`, `warning` or `error` for severity. Set `constraint` to `true` when the diagnostic identifies a broken user requirement. |

Replacement and override entries describe the actual staged edits. Model
regeneration policy and persistent provenance with the package's typed fields.
Diagnostic subjects are up to 16 distinct captured or staged handles. For a
timed diagnostic, use `{ startNs, lengthNs }` with decimal nanosecond strings
describing a positive interval within the captured timeline. The host identifies
the reporting package. Review errors disable Apply. Warnings and informational
checks remain visible during approval.

### Reviewed timeline append

Set `proposals.timelineAppend` to `true`, require minor 12 and declare both
`layer` and `clip` in `proposals.roots`. The source must bind both authored
types to its timeline. A manual package tool can then propose native layers
and clips together with edits to their typed payloads. The generated review
and repair routes accept their existing result formats.

```json
{
  "timelineAppend": [{
    "handle": "turn-layer",
    "label": "Turn",
    "clips": [{
      "handle": "turn-clip",
      "label": "Turn outward",
      "startFrame": 0,
      "endFrame": 30
    }]
  }],
  "changes": [{
    "kind": "create",
    "handle": "turn-track",
    "parent": { "handle": "turn-clip", "fields": ["tracks"] },
    "branch": "row",
    "label": "Rotation"
  }]
}
```

Use distinct temporary handles for the new layers and clips. Use standard
changes to author layer fields, clip fields and tracks through those handles.
Track references can target captured items in the same scope. The host resolves
frame numbers against the paused sequence's captured frame rate, starting at
frame zero. Each clip needs an end frame greater than its start frame and within
the current timeline. A proposal can append up to 16 layers and 192 clips
in total. Apply commits the layer and clip timing, typed edits and references
in one history step. Existing layers and clips remain editable through the
timeline.

### Package tools

Declare each tool under `proposals.tools` with a local `id`, a button
`label` and the local `view` ID. A source may declare up to 64 tools.
The package must own the text view and
target the source's settings type. Declare `projectRead`, `command` and
`projectWrite` at that view ID. The tool is available when all three
permissions are approved on the active revision.

Export a named `action({ id, input })` from the view module. The workbench
passes the captured snapshot as `input` after the user selects the tool.
Return the same `{ changes, review?, timelineAppend? }` structure used for
preview. The action
runs in the isolated editor worker. It has up to 1.5 seconds and a JSON
input and output limit of 262,144 UTF-16 code units each.

A minor 16 tool on a source with spatial geometry and a settings proposal
root may declare `poseSamples: { count: 1, spanSeconds: 0 }` to receive
the current pose. For a bound timeline, use a count from 2 to 33 and a span
from 1 to 10 seconds. Samples start at the paused playhead and are evenly
spaced on distinct frame boundaries up to the end of the requested span
or timeline. Review tools receive `input.extent` from the actual review channel.

Each item in `input.poseSamples` has a `frame` number (null without a
timeline), `atNs` as a decimal string, and a `selection` list of
`{ handle, bounds }`. Bounds have world-space `min` and `max` triples
in the authored coordinates, including the selected row's visible
descendants. Empty and inactive assemblies have null bounds. Only selected
rows in the captured spatial graph are included. A source with a camera
also supplies its sampled world-space `eye` and `target`, vertical `fov`
when declared, `roll` in degrees, and the sampled `focus` distance when
declared. Sampled tool snapshots include `effectiveEnabled` for items so
tools can account for disabled timeline and row ancestors. A request may include at most 64
spatial rows and 256 row samples. Unscoped proposal requests and tools
without this declaration receive the regular snapshot.

For long timelines, a minor 17 tool may declare `trackInputs` to list the
track field paths its action reads. The action still receives clip timing,
track handles and enablement. An empty list omits track fields entirely.
The host retains the complete scoped state for staging, review and Apply.
Omit `trackInputs` for the full action snapshot.

For a failed fit or similar constraint, a minor 16 tool may return an
empty `changes` list with a blocking review diagnostic. The review shows
the reported problem and remedy without preparing an edit for Apply.

The workbench stages and inspects the result. The user can apply the
reviewed changes as one history step or discard them. Attachment and
permission checks are repeated before review and Apply.

#### Reviewed service tools

In minor 19, a tool can declare a `reviewedService` with a package-owned
read-only QuickJS service key and an action method ID.

```json
{
  "id": "build",
  "label": "Build from selection",
  "view": "editor",
  "reviewedService": {
    "key": "example.publisher.build@1",
    "action": "compose",
    "menu": "provider-menu",
    "inspection": {
      "method": "inspect-draft",
      "poseSamples": { "count": 2, "spanSeconds": 1 }
    }
  }
}
```

An optional `menu` method receives the scoped snapshot and returns `groups`
of selectable options with typed inputs. A group can also declare shared
inputs, captured targets, and a `targetGroup` to offer earlier selections as
targets. Each option has an opaque key. For catalog providers, encode the
exact revision in that key and check it in preflight. The workbench sends
`{ entries }` with each selection's `group`, `id`, `option`, typed `args`,
group `context` and optional `target`.

For a tool with no menu, the view's `action` export supplies the tool inputs. MapGyver sends
`{ snapshot, input }` to the service's `preflight` method. MapGyver supplies the
snapshot from the selected view and media, using the tool's capture options.
Preflight returns `{ request, routes }` as for reviewed generation. Declare
`preflight`, the action method and any inspection method in the same service
scope in `usesServices`. The action consumes `request`, can invoke the
approved provider handles, and returns `{ changes, review?, timelineAppend? }`.

An optional inspection receives `{ request, observations }` after MapGyver
stages the changes. `observations.snapshot` contains the staged items and
typed fields. `observations.extent` and, on timeline sources, `observations.timeline`
describe the captured view. If the inspection declares `poseSamples`, MapGyver
also supplies `observations.poseSamples` for the newly created and selected
spatial rows using the same sample format and bounds as tool captures.
The inspection returns `{ diagnostics }` with zero or more `info` or `warning`
findings in the review diagnostic format. The same approved provider handles
are available during the inspection. MapGyver checks the project and exact
routes again on Apply, and a declared inspection must complete first.

### Qualifying installed sources

The inspection rig publishes scoped motion and clearance contracts. The
[motion kit](../../apps/mapgyver/tests/fixtures/extensions/rig-motion/extension.ts)
calibrates a proposed angle. The [clearance provider](../../apps/mapgyver/tests/fixtures/extensions/rig-clearance/extension.ts)
measures the attached sensor's travel against its authored limit. Both
packages install on the same built host. The rig declares Depth first and
reviews in Color. Its lens and motor expose separate fields named `speed`.

Run the `extension-media-source` lane of [MapGyver qualification](../../.github/workflows/mapgyver-qualification.yml)
to build the host, export its SDK and exercise the installed workbench cases.
For local author checks, export the SDK from the target host and pack the
[fixture corpus](../../apps/mapgyver/tests/package/media-source-fixtures.mjs)
with the Golden archive backend and the repository's pinned tools.

```sh
node apps/mapgyver/tests/package/media-source-fixtures.mjs ./host-sdk ./qualification-packages
```

The command takes a fresh output directory and records the SDK and package
digests there. The SDK's Wasm template supplies the guest build for the two
source fixtures that include Rust guest code.
