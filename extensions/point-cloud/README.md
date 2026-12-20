# Point Cloud 0.4

Use a Windows native-video build of MapGyver with `mapgyver.scene.sprites@1` minor 2 and native Golden curve fields. Version 0.4 uses schema 3. Create a new Point Cloud media for scans authored in earlier releases. Old projects retain their original settings and require their original package.

1. Install `PointCloud-0.4.0.golden-extension` in Manage Extensions. Approve GPU sprites and access to scene files.
2. Add **Point Cloud** from Inputs. Under **Media Parameters / Cloud / Source / Point Cloud File**, select a local Potree 2 `metadata.json` with `hierarchy.bin` and `octree.bin` beside it. Use DEFAULT encoding. You can also choose a supported raw file directly.
3. Open **3D Editor** on the media row. The editor uses the particle viewport, with an independent sample of the whole scan. Use the existing **Media Preview** panel to monitor the output. The media controls output resolution.

## Coordinates and navigation

**Cloud / Source / Unit** multiplies the centered source coordinates by 1 for m, 100 for cm or 1000 for mm. These are explicit multipliers. Selecting cm enlarges a scan by 100. Use **Cloud / Transform** for Position, Rotation and Scale. Y is up. Set rotation X to -90 degrees for Z-up scans. The default output camera suits large sites. For small objects move the camera closer and reduce the orthographic height.

Select **Cloud**, **Output Camera** or an added modifier in the outliner. Use the toolbar to move, rotate and scale where applicable. Press F to frame the selection or H for the whole scene. Orbit, pan and zoom with the particle editor controls. Click the view cube for orthographic views. The cube only changes the draft camera. For a top-down output, set the output camera position to (0, 1000, 0), target to the origin and projection to Orthographic. Adjust Orthographic Height in meters to suit the site.

With the output camera selected, focus the viewport and use WASD and Q/E to move both eye and target. Shift moves faster. The camera Inspector groups position, target and roll under Transform. Projection, clipping and field of view live in Lens. Disable Depth of Field to bypass blur while keeping the focus settings.

Select the media in Medias to edit **Preview**. Point Count draws a repeatable sample of up to 131,072 points. Point Size, Brightness, Shadow Lift and Opacity affect only this draft.

## Rendering

- Point Budget caps the selected records at up to 1,048,576. Smaller Spacing in Pixels requests finer detail. The decoder tests transformed blocks against the view and clipping planes, keeps a margin during turns and shares the budget across visible blocks. Cached selections survive slot changes.
- In Cloud / Appearance, Block Fade-In sets each new point's fade duration in seconds. Point Stagger spreads the start times over the specified number of seconds. Set both to zero for instant display. Near Fade and Far Fade control the width of the transitions inside the clipping planes in meters. Zero gives a hard cut.
- Point Size is the diameter in output pixels at the camera. Enable Far Size to interpolate linearly from Point Size to the chosen diameter at the far clip plane. Disable it for a constant diameter.
- Keep point diameter and blur modest when targeting 60 Hz. GPU cost depends on overlap, resolution and hardware. Transparent sprites have no solid occlusion. Focus blur expands and attenuates individual sprites. The draft omits shader deformation and lens effects.

## Live effects

Use the outliner **+** to add Wave, Attraction, Vortex, Scatter, Noise or Custom. Each type has its own set of parameters. Order determines the evaluation sequence, with lower numbers first. Up to 16 modifiers can be active. A modifier starts local. Drag the center and radius handles to position its influence or select Global. Edge Falloff controls the fraction of the radius occupied by the transition. Enable Falloff Curve and use the standard Golden curve editor in the Inspector to add keys with Ctrl-click and adjust segment easing. The left edge is the outer surface and the right edge is the fully affected interior. Disable the curve for smoothstep.

Wave moves along the local Y axis. Attraction pulls toward the center or pushes outward with a negative pull. Vortex twists around the local axis. Scatter is stable for a chosen seed. Noise offers Perlin displacement and Curl flow. Speed changes the rate of the modifier clock without resetting elapsed time. Set zero to pause or a negative rate to reverse.

Select a **Custom** modifier to open the GLSL editor. Click **Apply GLSL behavior**. A compiler error leaves the previous linked effect running. Try `examples/ripple.glsl`. The hook can write world-space `vec3 p`, straight `vec4 color` and pixel `float radius`. It can read original source coordinates `vec3 rest`, world-space `vec3 center`, rotated `vec3 axis` and floats `time`, `amount`, `frequency`, `react`. Map a live source to Live Input to drive react. Each frame starts from the original point. Increase Displacement Margin under Cloud / Source when effects cross a visibility boundary.

## Import

Select LAS, LAZ, ASCII or little-endian binary PLY, ASCII or uncompressed binary PCD, E57, PTS, or whitespace, comma or semicolon separated XYZ with optional RGB (0-255). The package builds a Potree 2 hierarchy in three streaming passes. The host caches three numbered files under `%LOCALAPPDATA%/MapGyver/SceneCache` corresponding to metadata.json, hierarchy.bin and octree.bin. Reopening an unchanged file reuses them. Keep the original file with the project. The import preserves position and RGB. For other attributes use a preconverted dataset.

For compressed PCD, other PLY variants, ZIP containing a single Potree directory, or portable conversions use the optional offline tool from the package source. It uses Python 3.11 with `requirements.txt` and downloads the checksum-pinned PotreeConverter 2.1.5 Windows binary on first conversion. The output is a fresh sibling directory ending in `-potree`. Existing directories are preserved.

```powershell
py -3.11 -m venv .venv
.venv/Scripts/python.exe -m pip install -r requirements.txt
.venv/Scripts/python.exe convert.py D:\Scans\walk.e57
```

## Building and testing

From the repository root with the pinned tools, the wasm32-unknown-unknown target and a built Golden archive tool, run

```powershell
cargo build --manifest-path extensions/point-cloud/decoder/Cargo.toml --release --locked --target wasm32-unknown-unknown
Copy-Item target/wasm32-unknown-unknown/release/cloud_decoder.wasm extensions/point-cloud/cloud.wasm
node extensions/point-cloud/schema.ts
node extensions/point-cloud/tests/decoder.mjs
target/debug/MapGyver.exe --export-extension-sdk target/point-cloud/sdk4
$env:GOLDEN_EXTENSION_ARCHIVE=(Resolve-Path golden/target/debug/golden_extension_archive.exe).Path
node golden/packages/golden-extension-tool/cli.mjs pack extensions/point-cloud --host target/point-cloud/sdk4/sdk.json --out extensions/point-cloud/dist/PointCloud-0.4.0.golden-extension
node apps/mapgyver/tests/browser/sprite-scenes.mjs extensions/point-cloud/dist/PointCloud-0.4.0.golden-extension target/point-cloud/evidence D:\Scans\walk-potree\metadata.json
```

The native check creates a fresh temporary profile. Use a new evidence path per run. Set `SCENE_TIMING=1` to also record window delivery during an eight-second camera move. Run decoder.mjs with additional metadata.json paths to exercise real out-of-core scans.
