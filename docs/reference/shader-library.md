# MapGyver Shader Library

The desktop **Shader Library** panel opens on the **Official** grid. Search by shader name
or description. Drag a result onto **Medias**, a media folder, a Matrix cell, the Composition
canvas, Screen Warping, Surface Source, or a Sequence media layer. Matrix, Composition and
Sequence own the new shader where it was dropped. Dropping on a Screen or Surface imports
the shader into Medias and assigns it as the Surface source. Each drop is one Undo step.
Hover over a result to reveal **Add to Medias**. The button imports at the root of Medias
and selects the new media, even when the Medias panel is hidden. File Explorer offers the
same action on supported local media files. The project embeds the source and provenance of
online shaders. All providers share the grid and list views. Grid cards grow within a bounded
width between column changes. List and grid previews load near the viewport, with
visible entries first and a bounded cache for scrolling back. The **fx** chip marks shaders with
a declared texture input in the catalog. Use **File Explorer** for local shader files.

The Official provider shows published previews. [ISF.video](https://editor.isf.video/)
identifies each published gallery thumbnail with `thumbnailCloudinaryId`. Its `images` field
describes the shader's own image assets. MapGyver renders a still for compatible VIDVOX ISF
shaders on Windows, with a sample image for filters. ShaderToy displays public thumbnail
images when available.

On Windows, ISF.video imports embed a published custom vertex shader after the
`// @isf-vertex` line in the Shader Editor. It shares the fragment shader's ISF
inputs and frame values, and can pass floats, vectors, and fixed-size arrays of those
types through matching `varying` declarations. Sources can have comments before
their ISF JSON metadata. The metadata still defines the shader's controls and passes.

ShaderToy searches a metadata index from the [5 October 2024 ShaderToy archive](https://github.com/GabeRundlett/shadertoy-api-shaders/tree/f6d538adf936215ccf2d11ba9b4a6c79ccb448c5).
It fetches the selected shader from the archive without an API key and embeds editable GLSL
with source, author, and terms comments. Pass headers preserve Common, Buffer A–D and Image
wiring. Existing JSON sources still load. The index covers Image and Buffer shaders with
2D texture, video, webcam, or feedback inputs. Individual shaders retain their license terms.

Buffer names can be edited. ShaderToy archive output IDs determine the original buffer order,
and those IDs also connect pass inputs to their writers. Standalone exports with custom IDs
can use the original buffer names for ordering or list custom-named buffers in draw order.
The Common source is available to every draw pass.

FragCoord checks published, licensed GLSL entries before listing them on the Windows desktop.
A named `uniform sampler2D` becomes a Texture input with a label derived from its name.

To reproduce the index, run `python tools/mapgyver/shader-library/build-shadertoy-index.py <archive.zip> --check`
with the GitHub ZIP for the pinned commit. The index contains only titles, IDs, and input metadata.

The [starter collection](https://github.com/Golden-Geek/MapGyver2-Shader-Library) has calibration
generators, geometric and organic patterns, texture effects, and persistent feedback. The
repository lists the texture assignment for every effect. In the Shader channel Inspector,
expand **Textures** to connect a Media or a specific Channel. The folder appears when the
shader has an editable texture input. Bindings are kept when a shader change hides their slots.
ISF image inputs appear in declaration order. MapGyver uses each input's `LABEL` when present,
then its `NAME`.
Identifiers such as `sourceImage` and `flow_map` display as **Source Image** and **Flow Map**.
The channel exposes scalar and color controls as typed parameters. Named groups under
**Shader Parameters** start expanded and use different accents in declaration order.

## Name a texture in GLSL or ShaderToy

Put a label comment before the shader functions. For ShaderToy JSON, add it to the GLSL in the
Image or Common pass.

```glsl
// @label iChannel0 Source Image
// @label iChannel1 Flow Map
```

MapGyver also uses a direct alias such as `#define sourceImage iChannel0` when the channel has
no label comment. Slots without a name display **Texture 0**, **Texture 1**, and so on.
Visible slots and their labels follow the shader source, including file reloads. ShaderToy
buffer connections are internal to the shader. ShaderToy also accepts `iTexture` as an alias
for `iChannel0` and `iTexture0` through `iTexture3` as numbered aliases. Native Media textures
have one mip level, so `textureLod` and biased or gradient sampling use that level.

## Enable canvas steering

ShaderToy code that uses `iMouse` automatically gets **Pointer Position**, **Click Origin**
and **Pointer State** in the **Interaction** group under **Shader Parameters**. The editor
records the left-button press or touch origin and keeps it while the drag moves. The shader
receives lower-left pixel coordinates. `iMouse.z` is positive while pressed and `iMouse.w`
is positive on the first rendered frame of the press.

The Shader Editor recognizes a Point2D input named `pointerPosition` and an integer input
named `pointerState`. Declare either input or both. Position uses normalized lower-left
coordinates, with `[0, 0]` at the bottom-left and `[1, 1]` at the top-right.

```json
[
  {"NAME":"pointerPosition","LABEL":"Interaction/Pointer Position","TYPE":"point2D","DEFAULT":[0.5,0.5],"MIN":[0,0],"MAX":[1,1]},
  {"NAME":"pointerState","LABEL":"Interaction/Pointer State","TYPE":"long","DEFAULT":0,"MIN":0,"MAX":7}
]
```

**Pointer State** is a bitmask. It is `0` when all buttons are up, `1` for left (or touch),
`2` for right, and `4` for middle. Combine buttons with bitwise OR. For example, `3` means
left and right are held. GLSL can test the right button with `(pointerState & 2) != 0`.
Shaders that declare only **Pointer Position** use the left button or touch.

Start a drag inside the image. The canvas keeps tracking at the nearest edge when the
pointer leaves and clears the button state on release or cancellation. The Shader Editor
writes these Golden parameters in one undoable edit per drag. With the canvas focused,
the arrow keys nudge the position, Shift increases the step, and Home centers it.
Both parameters are also available for Inspector edits, automation, and timeline use.

For shaders with **Pointer Position**, set **Pointer Smoothing** in the Shader Editor to
ease clicks and drags toward the target. It is saved per channel and ranges from 0 ms
for instant movement to 1,000 ms. Position can keep moving after release. Button changes
and the original press coordinates take effect immediately, and one Undo restores the
position before the gesture.

For authoring, add a self-contained ISF v2 `.fs` file to the catalog repository and regenerate
its `catalog.json` with `node tools/build-catalog.mjs`. Save a 320 × 180 rendered WebP under
`thumbnails/` with the same filename stem. The catalog ships source and license
together so a listed shader can be imported from the fetched snapshot without another request.
Publish the source, preview, and generated catalog in the same commit on `main`.
