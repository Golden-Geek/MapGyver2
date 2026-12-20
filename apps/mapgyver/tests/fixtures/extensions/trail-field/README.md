# Trail Field

Export the SDK from the MapGyver build under test and pack the fixture with
the public Golden CLI.

```powershell
MapGyver.exe --export-extension-sdk ./host-sdk
golden_extension pack apps/mapgyver/tests/fixtures/extensions/trail-field --host ./host-sdk/sdk.json --out ./trail-field.golden-extension
```

Use **Install from File** to activate Trail Field with its declared GPU and
editor Command scopes, then add a Trail Field generator in Medias. Open
**Add Panel → Extensions → Trail Field** and
select the generator. The panel shows a live trail. Drag inside it to paint.
**Brush Mode** and **Brush Size** are available under the generator's **Media
Parameters**. Set Brush Mode to **Erase** to remove existing trail. The shader
computes at the media resolution supplied by MapGyver.

The package's `trail.json` binds its authored controls, texture reference, and
pointer action to the resources read by `trail.wgsl`. [Pointer Lamp](../pointer-lamp/README.md)
exercises the same public capability on the same host with different resources and controls.

Set `MAPGYVER_TEST_BINARY` to the bundled Windows app. The desktop test
installs the archive in an isolated profile, grants GPU execution and the
editor's Command scope in Extension Manager, then samples the actual GPU
output during pen input, Sequence scrubbing, and playback. It also records
a mapped Spout Screen, reloads the workbench, and joins the encoded frames
to the native renderer diagnostics. It checks that media thumbnails and
filmstrips sample the current field, hold the image for the thumbnail
lease, and refresh after the lease expires. Trail Field recording uses
Realtime to capture the running simulation. Put a full FFmpeg build on `PATH` to
decode the take. If the app has no bundled Recorder encoder, point
`MAPGYVER_RECORDER_FFMPEG` to the absolute path of a compatible FFmpeg build.
For the Web texture checks, stage the Windows CEF helper and set
`MAPGYVER_WEB_RUNTIME_EXE` to `golden_web_runtime.exe` in that staging directory.
[Web runtime build and staging](../../../../../../golden/tools/web-runtime/README.md)

```powershell
node apps/mapgyver/tests/browser/trail-field.mjs ./trail-field.golden-extension ./evidence
```
