# MapGyver media extensions

## Authoring with the versioned SDK

Use the SDK outside the MapGyver checkout. Edit the included package folders in
any editor, then run the supplied `golden_extension` executable to validate or
pack them. The SDK examples are plain HTML, CSS, JavaScript and WGSL. A panel
can also use TypeScript or another frontend framework and package its built
assets. The manifest's `requires` map selects the supported API versions.

```powershell
bin/golden_extension.exe pack examples/drawing drawing.golden-extension
bin/golden_extension.exe pack examples/slime slime.golden-extension
```

MapGyver compiles the package's WGSL for its active GPU backend. Extension
authors can write shaders, panel behavior, typed node schemas, and timeline
contributions with the published extension points. The MapGyver and Golden
Rust binaries supply those extension points and their runtime contracts.

## Installing

Each example ships as one archive, `drawing.golden-extension` or
`slime.golden-extension`. In MapGyver, open **File → Manage Extensions**,
choose **Install from File**, then restart MapGyver. Use **Remove** in the
same window before installing a newer archive with the same extension ID.
MapGyver stores the installed packages in `%APPDATA%\MapGyver\extensions`
on Windows.

- [Drawing](drawing/README.md) is in **Add Media → Extensions**.
- [Slime](slime/README.md) is in **Add Media → Simulation**, alongside **Particle System**.

Both store typed Golden settings and records inside **Media Parameters**.
Select the media to edit those parameters in the Inspector, or use the
**Open Editor** icon in the media outliner to interact with the live viewport.

## Media metadata

A `mapgyver.media` contribution can set `category` to `Files`,
`Generators`, `Inputs`, `Compositing`, `Simulation`, or `Extensions`.
When omitted, the category is `Extensions`. The optional `icon` names a
packaged SVG or PNG up to 8 KiB. It appears in the Add Media menu and outliner.

For top-bar commands, declare `mapgyver.media.menu` version 1 and add a
`menu` to the media definition. Drawing demonstrates the `clearRecords`
action, which takes the path to one of the media's declared record collections.
It acts on the selected media with one Golden history entry.

## Compute media API 2

A media definition can request the native compute viewport with `viewport`.
Its `inspector` array names the schema paths to show in the standard Inspector.
Set `embedPanel` to `sidebar` or `overlay` to mount the package's custom HTML
beside or over the viewport. In a desktop
window the viewport samples the GPU render target through the same native
surface used by built-in editors.

- `liveInput` names a uniform buffer and a package-defined endpoint. A
  sandboxed panel calls `writeInput(name, bytes)` with a block of the declared
  size. The host checks the endpoint and size before publishing the latest
  bytes to the running compute instance. The package defines the byte layout.
- `textureRows` binds a Golden collection to an RGBA8 GPU atlas and a uniform
  buffer. `textures` lists the Reference fields in column order. Each
  collection row occupies one atlas row and one 16-byte-aligned uniform row.
  Bindings are authored Float values, enum indices in manifest order, or a flag
  indicating a filled texture reference. The shader determines the role of
  every texture and field.

## Canvas media API 1

A media definition can declare the `canvas` renderer and name a package
WebAssembly operation. The host gives the operation the output width and height
as two unsigned 32-bit words. Its manifest projection then appends numeric
parameter fields and collection rows in order. A collection starts with its
unsigned row count and each row uses the same rule recursively. The packet
uses little-endian 32-bit words. Float, vector, and color components are IEEE
754 floats. Int uses signed words and Bool uses zero or one.

Return zero or more 40-byte commands. Each command contains a shape ID, four
normalized edges in left, top, right, bottom order, four linear straight RGBA
components, and a shape argument. All words after the shape ID are floats.
Shape 0 fills a rectangle. Shape 1 fills a feathered ellipse, with the
argument setting the hard portion of its radius. Shape 2 outlines an ellipse,
with the argument setting its normalized half-width. The host validates the
commands and passes them to Golden Video.
