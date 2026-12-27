# MapGyver media extension guide

Start a new repository from the [MapGyver Extension SDK template](https://github.com/Golden-Geek/MapGyverExtensionSDK).
It includes a color generator, a host SDK export, a package check, and a
workflow that publishes the installable archive on a matching version tag.
Existing extensions can pin the same repository's reusable workflows and use
its exported declarations from a submodule.

Use the [Golden Extension SDK](../../golden/packages/golden-sdk/README.md) to
declare an extension and export the host SDK from the MapGyver build you target.

For streamed geometry and the docked 3D editor, see [Streaming 3D sprite scenes](sprite-scenes.md).

For hosts declaring `mapgyver.media.source@2`, see [Media source contract 2](media-source-contract.md)
for spatial roles, scoped tracks, render columns, generation inputs and proposal review.

Open **Available** in Extension Manager to review releases from the
[signed catalog](extension-catalog.md). File, Git and catalog installs resolve
required dependencies together and present a single approval step.
Choose **Install from File** in Extension Manager to approve the selected
archive's scoped permissions and make it active. Installing a new archive for
an active package updates it in the same step, including newly declared scopes.
From a terminal, use `MapGyver.exe --install-extension PATH`. Use the manager
to disable a package or revoke a scope later. File and device selection still
binds access to the specific resources you choose. Extensions that include
native helpers use the [native trust review](../../golden/docs/architecture/native-helper-control.md).

Choose **Install from Git URL** and paste a public GitHub repository URL to
download its latest stable release for review. The release tag must match the
extension version and include one `.golden-extension` asset. Enable the
downloaded revision with **Install and enable** after reviewing its permissions.

The Extension Manager checks saved repository URLs when it opens. Use
**Check for Updates** to refresh the results and **Review update** to download
a newer release. The active revision keeps running until you apply the update.
Earlier archives remain available in the version picker. The desktop smoke
check uses the published Slime release in two isolated profiles. [GitHub
install and update check](../../apps/mapgyver/tests/browser/native-extension-repository.mjs)

- Ship the whole extension against an unchanged host build. Declare its schema,
  shaders, render bindings and editor tools in the package. A capability missing
  from the public SDK is platform work. Exercise it with independent packages
  before using it as an extension acceptance proof.
- Use the SDK's [presentation metadata](../../golden/packages/golden-sdk/README.md)
  to give the extension a concise summary, author, discovery tags, and project
  link. Use `description` for operating details and package a filled icon and
  any captioned screenshots under `assets/`. Set `presentation.icon` to the
  packaged PNG, JPEG, or WebP (up to 48 KiB and 512 pixels on either side).
  MapGyver uses that icon in Extension Manager, in the Add Media menu, and on
  media nodes from the active package. Packages without a usable icon retain
  their standard media glyph.
- Render and simulate at the resolution MapGyver supplies. A compute program
  declares `resolution` with its extent uniform, per-pixel storage buffers, and
  entries that dispatch over the image. Declare 1 × 1 placeholder input and
  output textures. MapGyver sizes those textures and dispatches to the requested
  media extent. Read the host's width and height in WGSL, guard the edges of
  partial workgroups, and use normalized coordinates for input. Test the same
  source at more than one size, including a non-square size with uneven workgroups.
- Put media-wide authored controls under **Media Parameters** and output-specific
  controls under the appropriate entry in **Channels**. The media source's
  `settings` declaration is attached to Media Parameters by MapGyver. Use real
  Golden folders for subgroups when they make a larger set of controls easier
  to navigate. Give separate setup controls a specific reason to live elsewhere.
- Use typed Golden parameters for user-editable settings that change the render.
  A custom editor writes the same parameters that the Inspector, presets,
  automation, undo, and project persistence use. Keep the pointer position,
  pressure, and in-progress gestures transient. Save brush mode and size as
  parameters when they change the rendered result.
- Set the source contribution's `editor` to the ID of the view that targets its
  authored settings. MapGyver shows an Open Editor action on compatible media
  rows when that view is available.
- For a GPU media source, put `bindings` in the packaged video program JSON
  and require `golden.video.compute@1` minor 2. Use `uniforms` to bind a resource
  to ordered `scalar`, `rgba`, `choice`, and `constant` values. Include padding
  for the shader's layout. A `choice` maps authored Enum values to f32 lanes.
  Use slash-separated paths such as `appearance/light` for controls in folders.
  Bind a `texture` by naming its Reference parameter. Bind a `pointer` with its
  resource and declared editor tool ID. The pointer block contains normalized
  x, y, pressure and an active flag as four f32 values.

[Trail Field](../../apps/mapgyver/tests/fixtures/extensions/trail-field/README.md)
uses a host-sized GPU field with typed brush controls and an interactive editor.

## Depth-tested geometry and named channels

Require `mapgyver.media.source@1` minor 3 and
[`golden.video.triangles@1`](../../golden/crates/golden_video/triangles.md).
The package supplies the shader, the meaning of each view and the ordered
parameter paths. This example comes from [Enamel tiles](../../apps/mapgyver/tests/fixtures/extensions/enamel/extension.ts).

```json
{
  "output": "triangles",
  "renderer": "draw",
  "geometry": {
    "views": [
      { "id": "beauty", "label": "Color", "enabled": true },
      { "id": "distance", "label": "Depth", "enabled": false }
    ],
    "uniforms": [["camera", "eye"], ["camera", "look"], ["camera", "lens"]],
    "collection": ["tiles"],
    "fields": [["z"], ["paint"], ["location"], ["turn"], ["size"]],
    "instancesPerRow": 2
  }
}
```

Declare one to eight views with unique IDs and labels. Keep IDs stable across
versions. Each creates an ordinary channel with its own enable switch and saved
identity. The first is the default output. Enable additional channels manually
and route them as needed. A shader can write a grayscale distance to a channel
while the GPU uses its own depth buffer for visibility. The package defines the
distance units and transfer function. Preview JPEGs are display encoded.

Each path traverses required fields in the settings or a collection row. A
Float, Int, Bool, Vec2, Vec3 or Color fills one zero-padded `vec4f`. The host
uses the sampled timeline value when available. Declare `parameters` equal to
five plus the number of uniform paths in the program JSON.

| WGSL registers | Contents |
| --- | --- |
| `frame[0..1]` | Golden Video size, timing and instance count. Compute uses a 1 × 1 target. Raster receives the channel resolution. |
| `frame[2..5]` | Live 3D Editor projection. Zero in ordinary channels. |
| `frame[6]` | Zero-based view index, row count, instances per row, zero. Compute sees view zero and runs once across matching views. |
| `frame[7..]` | Settings in the order of `uniforms`. |

With a collection, declare one compute texture at binding 3. Use
`textureLoad` to read the RGBA32Float column for each field at the row index.
The maximum row count times `instancesPerRow` must fit the declared capacity.
An empty collection produces a clear channel. For procedural geometry without
a collection, omit `collection`, use empty `fields` and declare zero textures.
The host dispatches one logical row. [Paper fold](../../apps/mapgyver/tests/fixtures/extensions/fold/extension.ts)
uses this form with a nested color parameter and two views.

### Grouping clips in the Sequence Editor

With `mapgyver.media.source@1` minor 8 a source with a bound timeline may add
`clipLayout` alongside `timeline`. Its two paths address distinct required enum
parameters under settings. Cover every enum value exactly once. The Sequence
Editor uses the Golden parameter editors for both settings. The following
example combines the [Paper fold](../../apps/mapgyver/tests/fixtures/extensions/fold/extension.ts)
layers and clips independently.

```json
{
  "clipLayout": {
    "layers": ["passes"],
    "blocks": ["spans"],
    "layerModes": [
      { "value": "Original", "by": "source" },
      { "value": "Joined", "by": "all", "label": "All inks" }
    ],
    "blockModes": [
      { "value": "Original", "by": "source" },
      { "value": "Joined", "by": "all" }
    ]
  }
}
```

Layer modes apply within a single parent. Use `source` to preserve authored
layers and `all` to combine populated layers under a label. For the other
modes, supply `clipLayout.target` as a path to a text or enum field on each
track. A source layer containing different targets stays intact.

- `target` combines layers with the same target.
- `partition` leaves layers matching the rule's `separate` target alone and
  combines the others under its `label`.
- `lookup` uses `clipLayout.lookup.collection`, a path from settings, and
  `key` and `group` paths relative to its rows. These must name text or enum
  parameters. Targets with missing or ambiguous keys stay separate.

Block modes include `source`, `all`, `cues` and `markers`. The latter filters
cue boundaries using a required Boolean at `clipLayout.marker` relative to the
cue's authored fields. An action crossing a boundary stays whole. See the
[Previs declaration](https://github.com/Golden-Geek/Previs/blob/v0.29.0/extension.ts) for all four modes.

The read-only `clipLayout` media operation accepts a sequence UUID in
`sequence` and returns the bound settings UUID, track collection ID and layout,
or null for an unbound sequence. Grouping affects display and multi-selection
only. Gestures change the real clips' timing or enablement through standard
history edits. The renderer and project file retain the original layers.

### Playing geometry tracks

Require `mapgyver.media.source@1` minor 7 and declare a timeline on the
triangle source. Add an `animation` record inside `geometry`. This example
addresses one uniform and one property of a row in the geometry collection.

```json
{
  "animation": {
    "target": ["subject"],
    "property": ["channel"],
    "from": ["start"],
    "to": ["end"],
    "progress": ["ease"],
    "rowKey": ["id"],
    "outputs": [
      { "target": "lens", "property": "Zoom", "path": ["rig", "fov"], "mode": "linear" },
      { "property": "Turn", "path": ["angles"], "mode": "rotation" }
    ]
  }
}
```

The first five paths are relative to each track in the clip's declared
collection. Use required text or enum selectors, numeric endpoints with equal
component counts and an optional Golden curve. Its horizontal axis is local
block time including source offset divided by block length. Its vertical value
is progress. Both clamp to 0 through 1. Omitting the curve gives linear time.

An output with a fixed target routes to a declared uniform. Otherwise the
track target selects a row by `rowKey`, a text or enum path relative to the
row. The output path must be a declared geometry field. Omit `rowKey` for
uniform-only animation. Use unique selectors and destination paths. A missing
row has no effect and duplicate matching IDs fail the render.

Use `linear` for continuous channels and `rotation` for XYZ degrees in the
3D Editor convention. Rotations follow the shortest quaternion arc.
`step` switches halfway through the move and selects the dominant contribution
in a blend. Integer and Boolean outputs require this mode. Destinations take
the leading components of each endpoint. Three components can drive a color
while retaining its alpha. Parameter constraints still apply.

Enabled blocks blend separately for each destination using Golden Timeline's
overlap and fade weights. The last row for a destination in one clip wins.
A completed block holds its endpoint through gaps unless it has an explicit
fade-out. A parent Sequence supplies local block time without seeking the
source. Rendering reads typed track data without running package scripts.

Media source 1.18 accepts `relativeToFirst: true` on linear Float outputs.
It offsets the absolute track samples by the difference between the authored
parameter and the first enabled track's From value. The authored value also
applies before the first block and when a fade releases the track.

Media source 1.19 lets an output declare `endpoints` as a pair of track-relative
paths. Declare these as trailing optional parameters marked `compatibleAddition`
with the same value type as the destination. The initial `from` and `to` paths
remain the fallback for older rows. When a project opens with its package active,
the host copies the legacy components into the typed parameters. The Inspector
shows the pair for the selected property and retains the ordinary row rename action.

Declare an optional track-relative `blend` path to a compatible Enum parameter
with `Override` as its default and `Add` as the other value. Override supplies
the interpolated track value. Add applies the interpolated offset to the base
parameter, then Golden Timeline blends the result by the block's fade and overlap
weights. Rotation offsets compose with the base orientation. This selector is
available for continuous outputs and preserves the exact From and To values at
the start and end of local interpolation. Destination constraints still apply.

### Resolving a triangle view

Media source 1.18 accepts an optional `resolveWhen` path on each geometry view.
It names a required Boolean settings parameter. Declare `resolve: true` in the
[triangle program](../../golden/crates/golden_video/triangles.md) and require triangle
contract minor 1. The enabled view writes an RGBA16 float intermediate with
`frame[6].w = 1`. Its fullscreen resolve samples that intermediate at binding
19. Other views, and ordinary draws while the switch is off, render directly to
the channel with `frame[6].w = 0`. The 3D Editor's orbit view also draws directly.

### Editing animated transforms

A geometry source that declares both spatial and animation bindings gets the
shared playhead and transform editing controls in the 3D Editor. Bind a
three-component endpoint pair to each animated gizmo property. Viewport handles
use the same evaluated properties as the renderer. The Inspector continues to
show authored values.

Offset mode translates the base pose and all matching endpoints, including
disabled tracks. Rotations compose in world space. Keyframe mode stores a
three-axis Golden animation lane under each contributing clip. The lane targets
the track's start parameter by UUID. Corrections use normalized local time,
independent of the Progress curve. Translation and scale add to the sampled
value. Rotation composes after the interpolated orientation. New corrections
start at zero at unedited boundaries. Changing block duration retimes the keys.

Pause before editing. A stale playhead, a missing active track in keyframe
mode or a partially faded rotation prevents the gesture. Select an individual
clip to open its correction curves in the Sequence Editor.
See [Paper fold](../../apps/mapgyver/tests/fixtures/extensions/fold/extension.ts)
and the [installed playback check](https://github.com/Golden-Geek/Previs/blob/v0.29.0/tests/playback.mjs).

### Editing a triangle scene in 3D

Set `editor` to a package view targeting the source settings. Give it a
distinct `label`, set `category: 'Media Editors'` and set
`hostPanel: 'mapgyver:spatial-editor'` to use MapGyver's shared spatial
viewport. Its icon comes from the package's `presentation.icon`. Add a
`spatial` record inside `geometry`. MapGyver also accepts older declarations
that select the viewport with `category: '3D'`. The [Enamel tiles declaration](../../apps/mapgyver/tests/fixtures/extensions/enamel/extension.ts)
uses the following paths.

```json
{
  "spatial": {
    "objects": [
      { "path": ["tiles"], "position": ["location"], "rotation": ["turn"], "scale": ["size"] }
    ],
    "camera": {
      "path": ["camera"], "eye": ["eye"], "target": ["look"], "fov": ["lens"]
    }
  }
}
```

Each object path identifies a required settings folder or the geometry
collection. A folder creates one entry in the scene outliner. A collection
creates one per row. Bind position and optionally rotation and scale to
distinct Vec3 fields relative to that folder or row. The editor uses degrees
for rotation and full object dimensions for scale. List the same inputs in
`uniforms` for folders and `fields` for rows. The optional camera uses its
own folder, Vec3 eye and target, and optional Float field of view and roll
in degrees. Include at least one object or camera. These bindings let the
standard editor change the original parameters through Golden history.

The editor renders view zero with its own live projection, sharing the
geometry pool. Read the following registers in the vertex shader. Use
`frame[5].w > 0` to recognize this projection. For ordinary channel output
use your own camera controls. See the [Paper fold shader](../../apps/mapgyver/tests/fixtures/extensions/fold/draw.wgsl)
for the perspective and orthographic calculations.

| Register | xyz | w |
| --- | --- | --- |
| `frame[2]` | Eye | Perspective slope |
| `frame[3]` | Right | Negative orthographic offset |
| `frame[4]` | Up | Negative viewport width |
| `frame[5]` | Forward | Viewport height |

Include a `timeline` on the same source to show both editor actions on the
media row. The spatial declaration describes how to edit the base pose.
It does not assign motion to timeline clips.

### Editing a spatial collection

Media source 1.13 adds an optional `geometry.spatial.items` palette for the
geometry collection. Each preset initializes typed fields on a new Golden
row. The host fills other defaults from the authored schema. For example,
the Enamel package declares a single tile preset.

```json
{
  "minimum": 1,
  "presets": [
    { "id": "tile", "label": "Tile", "values": [{ "field": "z", "value": { "Float": 0.65 } }] }
  ]
}
```

Match `minimum` to the collection's `minRows`. Set `key` to a required
string field for unique IDs and readable default row titles. The host
reserves live IDs and target names in the declared focus tracks when adding.
Set `visibility` to a required Boolean field used by your shader to control
output. Gizmo visibility stays local to the editor.

The editor uses the guard from `extensionInputs` to submit one `item`
action with empty `settings` to `applyExtensionPatch`. Choose
`{add: presetId}`, `{remove: rowUuid}` or `{visibility: {row: rowUuid, visible: false}}`.
The host resolves presets and row membership again before committing.
Removal leaves tracks in place. Use stable IDs to resolve targets.

With `generation.cueTitles: true`, replacing layers also names default
numbered cues from the first nonempty string in `cueFields` order.
The host preserves custom titles and undoes the changes with the scene.

### Empty scenes and disabled items

Media source 1.14 accepts `geometry.drawEmpty: true` for triangle
programs with a row collection. Use `minRows: 0` for a collection that
can be cleared and `initialRows: 1` for one default item. Declare
`rowCanBeDisabled: true` to let users turn off a whole row in the
outliner and Inspector. Its node, tracks and authored parameters persist.
The renderer packs enabled rows in order. Use the built-in switch for
whole items and reserve a visibility parameter for independent signals.

By default zero rows produce no draw. With `drawEmpty`, zero enabled
rows supply one zero-filled texture row and dispatch `instancesPerRow`
instances so a package can draw a background. The logical count at
`frame[6].y` stays zero. Handle this case before drawing object geometry.

### Folders in spatial collections

Media source 1.15 supports Golden collections with `folderDepth` and a
zero minimum. Set a scene preset's optional `folders` to an array of
labels such as `["Layout", "Furniture"]`. Adding the preset creates missing
folders in the same edit. Multiple presets can share a path.

For generation or a replacement patch, use a `grouped` initializer in
place of `collection` on a field that allows folders. Each entry supplies
`path` and the usual row `fields`. The path is relative to that collection.

```json
{
  "grouped": [
    { "path": ["Layout", "Furniture"], "fields": { "key": { "parameter": { "Str": "desk" } } } }
  ]
}
```

Author the same paths in review samples. The geometry packer visits rows
in depth-first order, so the first appearance of each branch determines
its position. Use a stable key for motion and keep layer grouping separate.
The 3D Editor follows the real folders, opens added items, and searches
folder names, labels and keys. Empty branches are omitted in the outliner.

## Timelines

Require `mapgyver.media.source@1` minor 2 to give each media instance its own
Golden timeline. Include a `timeline` record in the source contribution's
`data`. This example uses the [Lighting Score package](../../apps/mapgyver/tests/fixtures/extensions/light-score/extension.ts).

```json
{
  "timeline": {
    "cue": "studio.light-score:cue",
    "layer": "studio.light-score:layer",
    "clip": "studio.light-score:clip",
    "tracks": "levels"
  }
}
```

Declare all three types in the same package's `authoredTypes`. The layer
type's label supplies the Add Layer entry and the initial layer name.
`tracks` names a required collection directly on the clip type. Each row
can contain typed parameters, folders and native Golden curves. The
[Title Score package](../../apps/mapgyver/tests/fixtures/extensions/title-score/extension.ts)
uses a text cue and a collection of positions instead.

Open the Sequence Editor from the media row. Double-click the cue bar to
create a cue and edit its fields in the Inspector. Add a layer and double-click
its lane to create a clip. Each new cue, layer and clip gets a fresh
`extension_settings` folder. Clip timing stays in the built-in `timing` node.
The host retains type identities and the project stores the actual fields.
Existing values survive offline load. Creating more items needs the matching
package schema.

By default, dragging a cue stretches the two adjacent intervals. Ripple also
moves subsequent cues and the sequence end. Hold Alt at pointer down to
invert the mode for one drag. Turn off Follow Cues on a clip to preserve its
absolute position. A move that would cross cues, collapse a clip or truncate
a detached clip fails as one edit. The timeline declaration supplies authoring
and timing. Each rendering contract determines which values it consumes.

## Preparing a media replacement

The trusted application can use three `mapgyver.media` operations to apply a
package proposal. A package never receives a handle to the live engine.
The [Windows integration test](../../apps/mapgyver/tests/browser/native-extension-edits.mjs)
uses the same operations with two independent packages.

1. Read `extensionInputs` with `{media, settings, cueFields}`. Each list contains
   paths such as `[["view", "origin"]]` relative to the appropriate settings
   folder. The response includes a guard, ordered tagged parameter values and
   a timeline with duration in seconds, FPS and sorted cues. Each cue has
   `id`, `seconds` and `values`. Keep the guard and identities in the caller.
   Read at most 64 paths per list and 1,024 cues.
2. Prepare `{media, guard, settings, layers}`. The following example changes a
   parameter in a fixed folder and replaces the full contents of a variable
   collection. Omitted settings keep their current values. New rows start from
   schema defaults and get fresh UUIDs.

   ```json
   {
     "camera": { "folder": { "eye": { "parameter": { "Vec3": [3, 2, -5] } } } },
     "tiles": { "collection": [{ "z": { "parameter": { "Float": 0.4 } } }] }
   }
   ```

   Omit `layers` to preserve the timeline. Supply an empty array to clear
   its clip layers. Each new layer has a label, fields and clips. Each clip
   has a label, fields and integer `startFrame` and `endFrame` coordinates
   with an exclusive end. The fields use the same structure as settings.
   The sequence and its cues retain their identities. The limit is 256
   layers, 2,048 clips and 32,768 detached timeline field nodes.
3. Call `validateExtensionPatch` to build and check the detached edits without
   publishing them. This checks structural and field validity only. Review
   rendered output separately. Pass the same proposal to `applyExtensionPatch`
   for a new check and one atomic undo step. The operation rejects stale
   project, package, membership and history state. Take a new snapshot when
   any of these change. Never attach a fresh guard to a pending response.

## Offering generation on a media row

Require `mapgyver.media.source@1` minor 5. On a desktop media source with an
editor view, add a `generation` record alongside `editor`. For example, the
[Enamel fixture](../../apps/mapgyver/tests/fixtures/extensions/enamel/extension.ts)
asks for a single camera angle.

```json
{
  "generation": {
    "service": "studio.enamel.framing@1",
    "frameSize": true,
    "settings": [["camera", "lens"], ["camera", "share_sample"]],
    "cueFields": [["instruction"]]
  }
}
```

Name required scalar, vector or color parameters by paths relative to their
settings roots. Each path's last component becomes a unique input key in
its record. The app supplies unwrapped values. A bound timeline adds
`duration`, `fps` and sorted `cues` with `at` in seconds. Use an empty
`cueFields` list without a timeline. Reserve `previous` and `openingFrame`
for review. Project identities and the replacement guard stay with the host.

The optional `frameSize` flag in the example requires minor 10. Set it to
true and declare `frameSize` in the service request as a record with positive
integer `width` and `height` in pixels. The host resolves the first channel's
output size for generation and local staging. The desktop offers ratio presets
and custom dimensions. Reserve the `frameSize` input key for this purpose.

String parameters in `settings` are editable in the generation dialog.
Use descriptive parameter labels. The host keeps labels and write paths
outside the model request. Saving text and resolution uses one guarded
project edit. Generation uses a fresh snapshot and needs a separate click.

Publish a read-only QuickJS service under one permission scope and declare
all three methods in `usesServices`. Follow the [Golden generation service
contract](../../golden/packages/golden-sdk/README.md) for permissions,
`prepare` and `finish`. The service's `compose-generation` method receives
`{request, result}` locally and returns a typed record with these fields.

- Include a short `summary` and lists of strings for `issues` and `warnings`.
  Issues block application. For repair, include a structured `proposal` and
  an integer `repairLimit` from zero to five. A repair receives the original
  input plus `previous`. Derive concise diagnostics in the package.
- Optional `settings` use the replacement format above. Optional `layers`
  contain labels and fields. Supply clips in a flat `clips` list, with a
  zero-based `layer` index on each clip. The app joins them before validation.
  Omit both lists to preserve existing layers.

The desktop asks for explicit generation and separate approval to apply.
It checks the reviewed inputs and provider selection, then validates the
draft against the original guard. Editing a cue invalidates a pending draft.
The initial request contains no images unless the user attaches references
and approves the preview described below.

The desktop's **Auto-correct** setting is per request. With explicit opt-in,
the host can repeat text repair while issues or warnings remain. Return an
accurate `repairLimit` with each composition. A subsequent result can lower
the available budget. Text and visual requests share it. A separate opt-in
at **Review frames** permits sending revised sheets from that review to the
same model. The host checks the original guard and provider before each pass.
Use consistent, specific diagnostics. Automatic corrections keep a valid
proposal when the revision fails or has an equal or larger nonzero warning
count. Repeated diagnostics stop repair. Applying a proposal remains manual.

### Accepting visual references

On `mapgyver.media.source@1` minor 12, opt in with
`generation.referenceImages: true`. The app offers a temporary drawing
board and a local raster importer in both generation and focused editing.
Users preview the exact JPEGs and captions, then approve one request to
the displayed model. A text request omits the `references` key.

Declare the following optional input in each applicable service, including
the request nested in `compose-generation`. Keep `references` out of the
settings paths. The app supplies it only after confirmation.

```ts
const references = schema.list(
    schema.record([
        schema.field('caption', schema.string(131072)),
        schema.field('at', schema.number(0, 86400), false)
    ]), 8, 1
);
// Include schema.field('references', references, false) in the request.
```

In `prepare`, put the ordered metadata in the model input. Each optional
`at` is a time in seconds. When the user includes drawing details, the
displayed caption also lists block and arrow labels, normalized sRGB ink,
and normalized endpoints measured from the top left. The extension sees the
same caption. Size the service budgets for the entire prompt and references.
Return the number of references as `imageCount`
and allow zero through eight in the output schema. Golden checks this
against the separately supplied JPEGs. Extensions never receive image
bytes, paths or filenames. A repair receives no references. Continue to
handle explicit frame review separately. [Previs](https://github.com/Golden-Geek/Previs/blob/v0.29.0/custom.ts)
and [Enamel](../../apps/mapgyver/tests/fixtures/extensions/enamel/extension.ts)
show how to distinguish these inputs.

### Editing selected rows

On `mapgyver.media.source@1` minor 11, add an optional `generation.focus`
binding. The collection path is relative to media settings. Use direct
parameter names for row fields. The optional tracks binding addresses the
timeline's clip track collection. Here is a package without a timeline.

```ts
focus: {
    service: 'studio.enamel.focus@1',
    collection: ['tiles'],
    fields: ['location', 'size', 'z', 'paint']
}
```

On minor 14, add `context: ['turn']` to provide selected items' current
rotation for reference. Context fields use the same numeric array
representation as editable fields and must be disjoint from them.
When opted in, accept optional `context` and `enabled` fields in the
service's row schema. The former contains read-only parameter values,
the latter the item's effective Golden enabled state. Both are omitted
from track rows. Neither is writable through a focused edit.

Set `key` and `group` to string or enum field names for named rows and
group mentions. Omitting `key` uses each row's label. For animation, use
e.g. `tracks: {target: 'target', property: 'property', fields: ['from', 'to']}`.
The target and property are text or enum selectors. Only integer, float,
vector and color fields are editable.

Declare a separate read-only generation service using the same three
methods as above. Its request is `{prompt, rows}`. Each row includes
`name`, optional `group`, and `values` keyed by field name. All values
are numeric arrays, including one element for a scalar. Tracks include
`property`, `start` and `duration` in seconds. Use the zero-based index
within this request for each slot. The service's local
`compose-generation` must return `{changes: [{slot, field, value}]}`.
Use absolute values and preserve component counts. Validate package
semantics here. See [Enamel](../../apps/mapgyver/tests/fixtures/extensions/enamel/extension.ts)
and [Previs](https://github.com/Golden-Geek/Previs/blob/v0.29.0/focus.ts).

The desktop resolves selected rows and mentions, keeps UUIDs local,
checks the original values and shows a diff. The host checks membership,
the original project guard, field types and parameter constraints before
applying the changes together. A focused patch cannot replace collections,
layers or frame size. The app sends only the selected rows and prompt,
plus any explicitly approved references.

### Using current items in generation

On media source 1.16, a focus binding that declares `context` may also
declare `baseline: {collection: ['baseline'], key: 'identity'}`.
Use a separate typed collection in media settings with one text or enum
key per item. Include this list in the same full replacement patch as the
new items, using their final keys after any procedural expansion. Omit
it for partial edits. The host compares exact, distinct names. Supply
unique, stable IDs so folder changes leave the comparison unchanged.

Accept an optional `currentScene` in the full generation request.
When the user checks **Use current scene**, the app sends
`{rows, added, disabled, removed}` on the first request and each correction.
Rows use the focus format above and contain only enabled objects. Each
other list contains names. Added names may include disabled items.
No clip rows, UUIDs or baseline collection are sent. The package can
reduce this further before the model call. The app checks the original
project guard and shared values again before each call. Focused requests
remain scoped to the selection regardless of this checkbox.

### Freezing a camera frame

On media source 1.17, a triangle source with a timeline, spatial collection
and reference images can opt in with `generation.frameGuides: true`.
Declare a read-only `frame-guides` method on the same service and scope.
See [Previs](https://github.com/Golden-Geek/Previs/blob/v0.29.0/guides.ts) and
[Enamel](../../apps/mapgyver/tests/fixtures/extensions/enamel/extension.ts).

The host samples the specified timeline frame or current playhead, then
renders the first output view offscreen. The method receives `uniforms`
and `rows`. These contain four-number vectors in the package's declared
input order, excluding host slots and disabled rows. Empty collections
send zero rows, including when a background uses a dummy draw.

Return `eye`, `target`, `roll`, vertical `fov` in degrees and one guide
in `items` per enabled row. Each guide supplies `center`, full `size`,
Euler `rotation` and `form`. Use `box` or `sphere` for proportional resizing,
`anchor` for translation only and `skip` for objects without a stable
camera-space target. Match the rendered pose, including any shader camera
motion. The host resolves all editable addresses from the spatial roles.
A source with motion editing supports a local transform at the captured
time. Applying checks the original project and edit history, then samples
the result again. A reference image requires separate sharing approval.

### Staging a generated view

For triangle sources on `mapgyver.media.source@1` minor 6, include
`reviewFrames` and `proposal` in a valid composition result. Select up to
eight distinct zero-based frame numbers in ascending order. Publish and
consume a read-only `sample-generation` method on the same service and
permission scope. Its input is `{request, proposal, frame}`. Its output is
`{settings}` in the same typed patch format used for Apply. Sample the
candidate's actual tracks for that frame. Omitted settings still refer to
the original live media. Include all changes needed to reproduce that pose.

The desktop validates each pose and renders the first declared view in a
private Golden Video plan. The preview preserves the media aspect ratio
and scales the longest side to at most 512 pixels. It uses no live video
sources, editor cameras or UI captures. Failed or stale staging leaves
the project unchanged.

On `mapgyver.media.source@1` minor 9, a package can control image sharing
independently of local preview and text repair. Include a Boolean parameter
in `generation.settings` and return its value as `allowImageReview` from
`compose-generation`. False hides **Review frames**. Omitting the field
keeps the existing behavior for older packages. The desktop rechecks the
settings before each request.

Also declare `imageCount` in the output of `prepare`. Return 1 only when
sharing is enabled and a review request contains both `previous` and
`reviewFrames`. Return 0 for initial requests and text repairs. Golden
rejects missing or unexpected attachments before calling the provider.
Keep the sharing setting out of the model input. See the
[Enamel lens example](../../apps/mapgyver/tests/fixtures/extensions/enamel/extension.ts).

With a positive repair budget the user may explicitly send the displayed
contact sheet for review. Allow the optional `reviewFrames` field in the
input for `prepare`. The app adds that list alongside `previous` only for
visual review. Explain the sheet order and frame units in the model prompt.
The package receives no image data. The host checks a single JPEG against
the 1,024 pixel and 512 KiB limits, and counts the request against the same
repair budget. See the [package sampler](https://github.com/Golden-Geek/Previs/blob/v0.29.0/materialize.ts)
and the [workbench integration check](https://github.com/Golden-Geek/Previs/blob/v0.29.0/tests/workbench.mjs).

## Canvas sources

For `canvas-marks`, require `mapgyver.media.source@1` minor 1 and
`mapgyver.media.render-canvas@2`. Declare `canvasInput` on the source
contribution. Each path in `collections` leads from the previous scope through
folders to an ordered collection. Each row introduces a new scope for its
children. Scope 0 denotes the authored settings root. Each field in
`parameters` names a scope and a path to a typed parameter. Float, Int, and Bool
each occupy one f64 lane. Vec2, Vec3, and Color occupy two, three, and four lanes
in component order. The guest receives width and height in pixels followed by
one input record per innermost row, in authored order. Use the dimensions when
converting pixel measurements to normalized coordinates.

Emit nine f64 lanes per mark in this order `x, y, radiusX, radiusY, hardness,
red, green, blue, alpha`. Coordinates and hardness are normalized. The radii
must be between 1/16384 and 1/4 of their respective axis. Color uses straight
linear RGBA. The whole canvas result is validated before any marks render.

Use the Golden SDK's viewport `append` and `clear` actions for ordered row
edits. [Pressure Marks and Chalk Dots](../../apps/mapgyver/tests/fixtures/extensions/pressure-marks/README.md)
exercise different authored paths, action IDs, and input records on one host.
