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
