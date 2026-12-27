# Streaming 3D sprite scenes

Windows hosts with native video can expose `mapgyver.scene.sprites@1`. Check the exported SDK before packing. This is a MapGyver product capability built on Golden's extension manager, typed controls and native video procedures.

A media source declares `output: "sprites"` and points its renderer at a same-package video contribution to this contract. The contribution's `data.program` names a package JSON asset. Request GPU scope `sprites` on both the package and video contribution. For a renderer with a File binding also request file scope `scene-files`. To offer the docked workspace, target the source settings with a named extension view under `Media Editors`, set `hostPanel: 'mapgyver:spatial-editor'` and use its ID as the source editor. The package's `presentation.icon` supplies the editor icon. The view module can supply usage notes.

See the [file-free procedural helix](../../apps/mapgyver/tests/fixtures/extensions/helix) for a complete minimal example. Its descriptor is

```json
{
  "module": "points.wasm",
  "capacity": 4096,
  "bindings": {"position": "offset", "size": "diameter", "width": "width"},
  "inputs": ["width"]
}
```

## Descriptor

Use relative authored paths under the settings root for `bindings`. Every role is optional. The shared renderer reads these parameters when bound.

| Type | Roles |
| --- | --- |
| Vec3 | position, rotation, scale, eye, target, angles |
| Float | metersPerUnit, roll, fov, span, near, far, nearFade, farFade, fadeIn, stagger, size, farSize, referenceDistance, minSize, maxSize, previewSize, previewOpacity, previewGain, previewFloor, feather, opacity, gain, distance, range, blur, brightness, amount, frequency, speed, react |
| Int | previewCount |
| Enum | unit, projection (Perspective, Orthographic, Cylinder, Dome, Equirectangular), shape (Disc, Soft, Square), blend (Alpha, Additive, Screen), aperture (Soft, Bokeh) |
| Color | tint |
| Str | code |
| File | file |

Minor 1 adds target cameras, real units, fading, ordered modifiers and draft rendering in the shared particle editor. Bind position, rotation and scale together in one authored folder and camera eye and target in another. These objects and the individual modifier rows appear in the outliner. Other controls remain in the Inspector. Model rotations use degrees and Z-Y-X composition. The scale includes metersPerUnit, which defaults to 1. A camera with a target uses the shared editor basis with roll in degrees. For legacy eye/angles cameras, angles use Y-X-Z order and the camera looks down local negative Z. The guest always receives negative Z in front.

Near and far fades are world distances inside the clipping range. A positive referenceDistance enables inverse distance sizing outside orthographic mode. Set minSize and maxSize in pixels. Span is the vertical orthographic size. Size is the diameter in output pixels. Distance, range, blur and brightness drive disc-based depth of field. Code is a GLSL function body with writable local position `vec3 p`, straight `vec4 color` and pixel `float radius`. Read-only inputs are `vec3 rest` and floats `time`, `amount`, `frequency`, `react`. Live code passes through Golden's GLSL lowering. The last linked program remains active on a compilation failure.

Choose `capacity` from 1 to 3,145,728. Budget for a 20-byte texture and 20 bytes of procedure storage per sprite plus staging and decoding memory. Capacity sets the draw allocation even when fewer points are active. `inputs` lists up to 32 additional bound role names for the decoder, in order. Float and Int values pass directly. Bool maps to 0 or 1. `variants` maps each custom Enum role to its ordered list of values, passed as zero-based indices.

Minor 2 supports nested parameter groups. Bind camera and model controls underneath their respective top-level object folders. The generic `unitFactors` dictionary maps the bound `unit` enum values to positive scale factors. Far size is the final diameter at the clipping distance, interpolated from size. Group it under a disableable folder to bypass interpolation. Disabled folders skip bindings, so a blur inside a disabled lens effects group defaults to zero. The preview-only controls select how many sprites to draw from the draft, their pixel diameter, opacity, RGB multiplier and minimum luminance.

## Ordered modifiers

An optional `modifiers` descriptor has a `path` to an authored Golden collection, a `bindings` object mapping roles to paths relative to each row and a `programs` object mapping enum values to GLSL function bodies. Bind `active` and `global` as Bool, `mode` as Enum, `position` and `rotation` as Vec3, `radius`, `falloff`, `amount`, `frequency`, `speed` and `react` as Float and `code` as Str. A mode absent from programs uses that row's code. Limit the collection to 16 rows.

With minor 2, use `modifierTypes` for several independently typed collections. Each entry has a `label` for the create menu and can include a resource-free GLSL `helpers` library. Supply a `default` program when there is no mode. Each row may bind `order` as Int. The create menu appends by order. Ties use declaration order followed by collection order. A modifier's time is integrated at its speed for the lifetime of the active layer. Each active row has its own clock keyed by UUID.

For editable local falloff, bind `curve` to an authored Golden curve field. The renderer samples the native keys and easing at 32 positions across [0, 1] and clamps influence to [0, 1]. X measures distance inward from the influence boundary across the edge transition. Y is the applied fraction. Absent, disabled or empty curves use smoothstep.

After local code and model transformation, each enabled row modifies world-space p, color and radius in order. The shader receives center and the rotated Y axis as vec3 inputs in addition to the local hook inputs. Local influence falls off over the outer fraction of the sphere specified by falloff. Global rows affect every point. The draft shows the underlying geometry and editable guides.

## Decoder ABI

Supply a WebAssembly module with exported linear memory, no WASI and no direct filesystem access. The worker keeps one instance per live source. Camera requests coalesce while decoding. GPU animation runs independently. Imports from module `scene` are optional.

| Import | Result |
| --- | --- |
| `input(i32 index) -> f32` | 0–15 column-major model-view matrix, 16 projection index, 17 tangent of half vertical FOV, 18 span, 19 near, 20 far, 21–22 output width and height, 23 capacity, 24 onwards user inputs |
| `read(i32 file, i64 offset, i32 dest, i32 length) -> i32` | Bytes read, zero at EOF or -1 on failure. File 0 is the selected absolute local file. Further indices are single-component names from `siblings` in the same directory. |
| `seconds() -> f32` | Monotonic host clock for streaming transitions |
| `report(i32 ptr, i32 length)` | Editor status as up to 1024 UTF-8 bytes |
| `write(i32 file, i64 offset, i32 src, i32 length) -> i32` | During import only, writes a numbered cache output and returns length or -1 |

Export `update() -> i32` returning the address of the latest sprite array, -1 to keep the current array or -2 for a reported error. Export `count() -> i32`, `draft() -> i32` and `draft_count() -> i32`. The latter two describe a stable overview in local coordinates sampled on first load, up to 131,072 sprites in minor 2 with 20,000 drawn by default. Each record contains four little-endian f32 values, XYZ and the numeric value `1 + R + G*256 + B*65536` for 8-bit components. Zero marks an empty slot. The draft is independent of visibility.

For time-based reveal, export `birth() -> i32` returning a parallel f32 seconds array. Preserve timestamps for retained points, using a negative value for immediate visibility. The shader offsets each start by a stable fraction of stagger, then fades over fadeIn seconds.

For raw import, list extensions without dots in `imports`. The worker calls `convert(i32 formatIndex) -> i32` repeatedly with access to input 0 and as many numbered outputs as the primary file plus declared siblings. Return 1 to continue, 0 to publish or -1 to fail. The next update reads the completed outputs as ordinary inputs. Cache entries live under `%LOCALAPPDATA%/MapGyver/SceneCache` and are keyed by module, format, file count, path, length and modification time. Remove unused entries with the media closed.

Each decoder has a 384 MiB memory limit and four billion fuel units per update or conversion step. A frame can issue up to 8192 reads totaling 256 MiB. A conversion step can transfer up to 128 MiB over 65,536 calls. Total cache writes are capped at eight times input size with a 16 MiB floor and a 128 GiB ceiling. Long imports should return frequently so cancellation can be observed.

## Build the independent example

From the repository root in PowerShell, with the Rust WebAssembly target installed, run

```powershell
$d = 'apps/mapgyver/tests/fixtures/extensions/helix'
rustc --edition 2021 --crate-type cdylib --target wasm32-unknown-unknown -C opt-level=s -C strip=symbols "$d/helix.rs" -o "$d/points.wasm"
node golden/packages/golden-extension-tool/cli.mjs pack $d --host target/point-cloud/sdk3/sdk.json --out target/point-cloud/helix.golden-extension
node apps/mapgyver/tests/browser/sprite-scenes.mjs target/point-cloud/helix.golden-extension target/point-cloud/helix-evidence helix
```
