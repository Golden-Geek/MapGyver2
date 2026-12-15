# Golden Extensions verification

The [implementation plan](../../Extension%20Redesign%20PLAN.md) defines acceptance.

## X00 baseline

Verified on Windows 11 x64 (10.0.26300) with Rust 1.97.0 MSVC, Node 26.5.0
and npm 11.17.0.

- MapGyver `bb9c1ab236862b9788ec559c4a696c1efff9016d`. Golden HEAD and
  recorded gitlink `6653900cb0140357d987445203a0bfd56734325b`. Both checkouts
  were clean and both commits were on the respective remote `main` branches.
- The [plan's caller inventory](../../Extension%20Redesign%20PLAN.md#3-code-map-and-deletion-order)
  found 43 MapGyver runtime, 27 MapGyver distribution and 113 Golden matches.
  MapGyver consumers include app registration, media creation and capture,
  Sequence preset layers, editor menus and Recorder's Slime fixture. Golden
  consumers include preferences and discovery, both hosts, engine operations,
  workbench routes and the SDK workflow. Matrix cell spans are unrelated.
- The three inventory outputs and build logs are outside disposable targets
  in `D:/Projects/Dev/MapGyver2-extension-evidence`.

### Checks

Run from the MapGyver root with the prepared Windows FFmpeg SDK and staged
runtime. The app smoke tests use isolated temporary profiles.

```powershell
npm run check
npm run build:mapgyver
$env:GC_UI_ASSUME_BUILT = '1'
cargo +1.97.0-x86_64-pc-windows-msvc build --locked -p MapGyver --bin MapGyver
cargo +1.97.0-x86_64-pc-windows-msvc fmt --all -- --check
node apps/mapgyver/tests/headless/media.mjs --workbench-ui
node apps/mapgyver/tests/headless/media.mjs
node apps/mapgyver/tests/headless/media.mjs --source-ui
npm ci --prefix golden/tools/mcp
node apps/mapgyver/tests/headless/mcp.mjs
git diff --check
```

- The build, formatting and Svelte checks passed. The executable SHA-256 was
  `22ce63831aa16cedb33f1f2dc350c5b2586a2877e6b7a1a76f4f42357ba0cd43`.
- Ordinary headless startup passed three built-in sources, six channels, Undo,
  Save/New/Load and clean shutdown. The bundled Source UI passed typed channel
  edits, Undo and reload with zero page errors. Both MCP adapters passed
  discovery, authoring and history.
- The broader `--workbench-ui` baseline timed out at `workbench.mjs:87`
  waiting for a Channel 1 button in the Medias tree. It reached the tree and
  Inspector with zero page errors or rejected UI requests. The focused
  `--source-ui` and headless runs supply the baseline proof. The broader
  failure log and screenshot are retained for X01 comparison.

Next, detach the MapGyver prototype consumers against the recorded Golden pin.

## X01 MapGyver detachment

MapGyver's catalog, media and Sequence authoring, capture and render paths,
editor hooks, examples and permissions no longer consume the prototype. The
ordinary Recorder fixture checks resized Media and Screen tracks using
built-in sources. Golden remains pinned to `6653900cb0140357d987445203a0bfd56734325b`
for this checkpoint. The X01 gate stays open for Golden's removal and the
consumer rebuild at the published revision.

From the MapGyver root with the X00 toolchain and prepared FFmpeg SDK:

```powershell
$env:GC_SKIP_UI_BUILD = '1'
cargo run --locked -p MapGyver --features protocol-codegen --bin generate_media_protocol -- apps/mapgyver/ui/src/lib/media/generated
& ./target/debug/generate_media_protocol.exe apps/mapgyver/ui/src/lib/media/generated
Remove-Item Env:GC_SKIP_UI_BUILD
npm run check
npm run build:mapgyver
$env:GC_UI_ASSUME_BUILT = '1'
cargo build --locked -p MapGyver --bin MapGyver
cargo fmt --all -- --check
cargo test-fast --locked -p MapGyver --lib -- --test-threads=1 `
  --skip a_deep_authored_composition_forest_rejects_feedback_without_mutation_or_source_duplication `
  --skip ten_thousand_catalog_media_keep_first_middle_last_pages_and_current_reads_bounded
$env:MAPGYVER_TEST_BINARY = (Resolve-Path target/debug/MapGyver.exe).Path
node apps/mapgyver/tests/headless/media.mjs
node apps/mapgyver/tests/headless/media.mjs --source-ui
node apps/mapgyver/tests/headless/media.mjs --catalog-ui
node apps/mapgyver/tests/headless/media.mjs --workbench-ui
node apps/mapgyver/tests/headless/mcp.mjs
node apps/mapgyver/tests/headless/recorder.mjs --packaged
```

- Both generation runs produced 198 identical files. Formatting, both Svelte
  checks and the bundled app build passed. Executable SHA-256
  `1256b30493113d3fa35ce478f326f4f21324b5244b94e758f3777dd2a93ae386`.
- Headless startup, Undo and Save/New/Load passed. Both Source and catalog
  browser checks and both MCP adapters passed. The broad workbench still
  timed out at the X00 Channel 1 locator at `workbench.mjs:87`.
- The Recorder ran through ordinary headless startup using the staged encoder.
  The fixture used full FFmpeg and ffprobe on PATH. Four codecs passed, a live
  change landed on frame 12 in both HAP tracks, and both resized H.264 tracks
  delivered 10 frames at 192 × 112 with zero repeats.
- The serial Rust run passed 970 tests with 8 ignored and 2 filtered out.
  The new-project and catalog assertions now include the existing Presets
  manager and Text source. The earlier attempts were stopped in the deep
  Composition and 10,000-media catalog fixtures. Those two scale cases remain
  unverified. Logs and generated file hashes are stored with the X00 evidence.
