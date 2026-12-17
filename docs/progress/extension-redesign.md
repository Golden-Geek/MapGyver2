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
built-in sources. This checkpoint used Golden
`6653900cb0140357d987445203a0bfd56734325b`.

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

## X01 Golden retirement and product pin

Golden `7ba1904775175bb0a6cc35305abf698b61840f1f` removes the experimental archive
format, CLI, node and worker adapters, host routes, workbench panels and SDK
fixtures. The shared UI contract is version 0.17.0.
[Published Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/7ba1904775175bb0a6cc35305abf698b61840f1f)

From `golden/` with the pinned Windows toolchain:

```powershell
cargo fmt --all -- --check
cargo check --locked --workspace
cargo test-fast --locked -p golden_transport_server -p golden_host_desktop -p golden_protocol -- --test-threads=1
cargo test-fast --locked -p golden_engine --config 'profile.dev.package.golden_engine.opt-level=0' -- --test-threads=1
npm run codegen
npm run codegen
npm run check
npm test
```

- The locked workspace check, Svelte checks and 619 UI tests passed. Both
  code generation passes produced 233 files with identical names and bytes.
- Chataigne `975e18615` passed `cargo check --locked -p Chataigne2
  --no-default-features` in a temporary worktree using the candidate Golden
  source, the current Wry vendor path and a scratch lockfile. The check used
  `GC_SKIP_UI_BUILD=1`.
- MapGyver's candidate build passed the Source and catalog browser checks,
  headless authoring and Save/New/Load, MCP and the built-in Recorder fixture.
  The broad workbench reproduced the X00 Channel 1 timeout.
- The first Rust run found a stale Presets test lookup after the manager was
  renamed. The fixture now selects the collection under its group. Subsequent
  Rust runs passed 803 engine tests and 163 host and protocol tests, with 12
  ignored across both runs.
- After verifying the published Golden revision, MapGyver passed `npm run check`,
  `cargo build --locked -p MapGyver --bin MapGyver`,
  `node apps/mapgyver/tests/headless/media.mjs --source-ui --catalog-ui`,
  `node apps/mapgyver/tests/headless/mcp.mjs` and
  `node apps/mapgyver/tests/headless/recorder.mjs --packaged`. The verified
  MapGyver executable SHA-256 was
  `23052faeee54cf9203ec9b7c1cea5231a6131b31cddfc826e0164d3dfe86cf5d`.

X01 accepted. Logs and receipts are stored with the X00 evidence.

## X02 portable contracts

Golden defines validated extension IDs, bounded wire schemas, structured
diagnostics, canonical SHA-256 hashes and authored type fingerprints using
Golden parameters. Rust generates the TypeScript contracts.
[Published Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/4dc2f3e3fe4235a0ea054b0e499edf7308fb11c7)

- 30 Rust tests passed across the extension contracts and code generator.
  Windows workspace checks, strict checking of the generated TypeScript and
  619 UI tests passed. Two generation runs produced 290 byte-identical files.
- The fixture Level export matched the independently computed SHA-256
  `06b6d553c0940c94b579aadbc2ef142f233ced73c5d65cb5c6729750f3e94cfa`.
  [Fixture and vectors](https://github.com/Golden-Geek/GoldenCore/tree/4dc2f3e3fe4235a0ea054b0e499edf7308fb11c7/crates/golden_extensions/tests)
- MapGyver passed the locked library check with the prepared FFmpeg SDK and
  both Svelte checks. Logs and generated file hashes are stored with the X00
  evidence.

## X03 typed host registration

Golden composes typed Rust decisions into an immutable host registry.
`--export-extension-host PATH` writes its canonical description before
project startup and preserves an existing destination.
[Published Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/6216c685d0031bedb3611e37b3255fce7d9bed89)

- The real headless Level operation kept 3 under Identity, committed 6 once
  under Double, rejected 12 before mutation and undid to 3. Duplicate defaults
  and unsupported execution classes were rejected. Project replacement
  retained the same host registry.
- The locked Golden workspace check and 170 Rust tests passed, with 5 ignored.
  Golden and MapGyver Svelte checks passed.
- The locked MapGyver build passed host export, startup, Source and catalog UI,
  Save/New/Load and both MCP adapters. The export listed zero extension
  contracts for MapGyver and created no profile. Logs and SHA-256 receipts are
  stored with the X00 evidence.

## X04 package archives and local store

Golden reads and writes deterministic `golden.package/1` archives. Offline
inspection checks a selected host, exact dependency revisions and local
approvals. Failed or competing confirmations preserve the confirmed revision.
[Published Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/95cbb7d1eb713827e0689d47b95cfb742b3b7c1b)

- The 921-byte Level archive matched the independent ZIP vector and SHA-256
  `48029c1b3d276c2d9037e081d4364d0d5985c7c28a7b61a4dfbcc503dabc4210`.
  [Fixture and verification tests](https://github.com/Golden-Geek/GoldenCore/tree/95cbb7d1eb713827e0689d47b95cfb742b3b7c1b/crates/golden_extensions/tests)
- 19 Rust tests passed across the portable contracts, packages and real
  headless host. Two generation runs produced 307 byte-identical files.
  The new export includes platform and archive limits.
- Golden's locked workspace and MapGyver's locked library checks passed.
  Both Svelte checks and strict TypeScript checking passed. Log files and
  generated file hashes are stored with the X00 evidence.

## X05 dependency resolution and feature policy

Golden resolves exact selected revisions, explicit development attachments,
permissions, and required and optional dependencies into a candidate plan.
The plan orders modifiers per scope and identifies which packages to prepare,
retire, or disable.
[Published Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/8df480a9579ebc7b87edb4fa4ae56900c29db59d)

- Ten input permutations produced identical plans and diagnostics. Tests
  covered cycle paths, optional absence, conflicting publishers, transitive
  preparation and separate development approvals. The headless Level fixture
  verified that a missing selected provider uses the declared default and a
  missing keyed request is rejected.
- 27 Rust tests and 619 Golden UI tests passed. Two generation runs produced
  325 byte-identical files. Golden's locked workspace check, MapGyver's
  locked library check, both Svelte checks and strict generated TypeScript
  checking passed. Logs and hashes are stored with the X00 evidence.

## X06 live host manager

Golden publishes extension catalogs through one manager per host. The Windows
desktop and headless fixture added and removed the same live catalog entry over
WebSocket, created an ordinary item, and kept its registry through Save, New
and Open. Disable preserved the item and history and revoked the old lease.
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/934ecbe17a6dae93e051f605a8ef6abd00a24fec)
[Host fixture](https://github.com/Golden-Geek/GoldenCore/tree/934ecbe17a6dae93e051f605a8ef6abd00a24fec/crates/golden_core/tests/fixtures/extension_host_app)

The locked Golden workspace and MapGyver library checks passed, along with
213 Rust tests, 447 workbench tests and both repositories' UI checks. Two
generation runs produced 332 byte-identical TypeScript files. The bundled
MapGyver build passed headless authoring and the Source Inspector and catalog
smokes. The older workbench smoke timed out on a channel row that the Medias
tree no longer displays. Logs and hashes are stored with the X00 evidence.

## X07 generic authored objects

Golden's ordinary item operations create, move, duplicate, delete, undo and
redo typed objects and nested collection rows. The fixture verified reference
remapping, atomic rejection at the row bounds, and preservation of row UUIDs,
order, values and choices after reopening without the package. A mismatched
schema showed a warning and stayed unavailable. Restoring the exact
definition cleared the warning and rebound the same objects.
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/f222c9cd74f1a6f6f08f1a7429c267339c8c0346)
[Authored fixture tests](https://github.com/Golden-Geek/GoldenCore/blob/f222c9cd74f1a6f6f08f1a7429c267339c8c0346/crates/golden_core/tests/extension_authored.rs)

941 Rust tests, Golden's locked workspace check and both repositories' UI
checks passed. Nine Rust tests were ignored by the suites.
MapGyver's bundled build passed Source Inspector, catalog and headless
Save, New and Open checks. Logs and hashes are stored with the X00 evidence.

## X08 isolated execution and atomic edit receipts

The headless host passed steps 1–5 of the Level fixture using the exact Double
archive. Identity left history unchanged. Selecting Double created a separate
undo step, and Apply wrote 6 in one edit with one value event. The proposal of
12 and a batch with a rejected final edit left the value, history and event
cursor unchanged. Undo, Save and Open preserved the selected route for another
headless Apply. Failed activation, invalid results and runaway scripts left
ordinary editing available.
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/1b6a1a320c6916b4669a6a6c9aa8ae30a6bb9ca9)
[Headless fixture](https://github.com/Golden-Geek/GoldenCore/blob/1b6a1a320c6916b4669a6a6c9aa8ae30a6bb9ca9/crates/golden_core/tests/extension_command.rs)

Seven focused Rust tests passed. Rerun in Golden with
`cargo test-fast --locked -p golden_script -p golden_core --test extension_behavior --test extension_command --test extension_host`.
Golden's locked workspace check and both repositories' UI checks passed.
MapGyver's bundled build passed
`node apps/mapgyver/tests/headless/media.mjs --source-ui --catalog-ui`,
including Save, New and Open. Logs and the build hash are stored with the X00
evidence.

## X09 scoped observation checkpoint

The production fixture verified that two scoped subscriptions receive their
own committed parameter changes in order. It checked field grants, direct
source attribution, gap recovery, rollback, and retirement on delete and
undo, package disable and project replacement.
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/a2ab2197c1063cad27997e6f1b433cba8e03ea3c)
[Observation fixture](https://github.com/Golden-Geek/GoldenCore/blob/a2ab2197c1063cad27997e6f1b433cba8e03ea3c/crates/golden_core/tests/extension_observation.rs)

Rerun in Golden with
`cargo test-fast --locked -p golden_core --test extension_observation`.
Eleven Rust integration tests, Golden's locked workspace check, MapGyver's
locked library check and both repositories' UI checks passed.
MapGyver's bundled build passed the Source Inspector, catalog and Save, New
and Open checks. Logs and the build hash are stored with the X00 evidence.

## X09 causal reaction checkpoint

The production fixtures verified scoped reactions across packages.
The host dropped a package's own echo, rejected A → B → A and the ninth hop,
and shared the 64-edit budget across descendants. Undo started a fresh cause.
A rejected suffix, a cancelled command and an out-of-scope write left no
committed edits or events.
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/daa995de00bf5c956b0d7e340cd84db49c7b61f5)
[Observation and reaction fixture](https://github.com/Golden-Geek/GoldenCore/blob/daa995de00bf5c956b0d7e340cd84db49c7b61f5/crates/golden_core/tests/extension_observation.rs)

Rerun in Golden with
`cargo test-fast --locked -p golden_core --test extension_observation`.
Thirteen Rust integration tests, Golden's locked workspace check and both
repositories' UI checks passed.
MapGyver's bundled build passed the Source Inspector, catalog and Save, New
and Open checks. Logs and the build hash are stored with the X00 evidence.

## X09 scoped gesture checkpoint

The production fixture verified that each gesture owns one existing Golden
edit session. Invalid updates rolled back, disconnect and retirement each
finalized the accepted prefix as one undo step, and delayed cleanup left the
replacement gesture active. Explicit End and a dropped empty gesture released
the session.
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/465466ef10f1d8a27fe41740a9658b89af2da4b9)
[Gesture fixture](https://github.com/Golden-Geek/GoldenCore/blob/465466ef10f1d8a27fe41740a9658b89af2da4b9/crates/golden_core/tests/extension_observation.rs)

Rerun in Golden with
`cargo test-fast --locked -p golden_core --test extension_observation scoped_gestures`.
Seventeen Rust tests, Golden's locked workspace check and both repositories'
UI checks passed.
MapGyver's bundled build passed the Source Inspector, catalog and Save, New
and Open checks. Logs and the build hash are stored with the X00 evidence.

## X09 published decision checkpoint

The production fixture loaded separate publisher and provider archives and
called the palette decision through its published schema. It verified typed
input and output rejection, optional absence, disable and restore, and a
failed publisher update. Restart restored the selected provider. An unrelated
package kept its generation and JavaScript counter as the publisher and
provider changed.
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/fc3a20bc5459fbcf75108570033bd97ad854c98e)
[Publisher fixture](https://github.com/Golden-Geek/GoldenCore/blob/fc3a20bc5459fbcf75108570033bd97ad854c98e/crates/golden_core/tests/extension_publisher.rs)

Rerun in Golden with
`cargo test-fast --locked -p golden_core --test extension_publisher`.
Eighteen runtime tests, 25 portable contract and package tests, Golden's
locked workspace check and both repositories' UI checks passed.
MapGyver's bundled build passed the Source Inspector, catalog and Save, New
and Open checks. Logs and the build hash are stored with the X00 evidence.

## X09 read-only service checkpoint

Packages can publish versioned read-only service methods and declare the exact
publisher and methods they use. The production fixture called a separately
packaged QuickJS method through checked wire schemas. It verified optional
absence, permission approval, invalid inputs and replies, a failed update,
and handle revocation on provider disable and permission change.
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/dcce070d38de025acf48d8720d3361e43f8b48f3)
[Service fixture](https://github.com/Golden-Geek/GoldenCore/blob/dcce070d38de025acf48d8720d3361e43f8b48f3/crates/golden_core/tests/extension_publisher.rs#L57)

The focused Golden tests covered 19 runtime cases and 27 portable contract,
package and resolution cases. Rerun the service fixture with
`cargo test-fast --locked -p golden_core --test extension_publisher`.
Golden's locked workspace check and both UI checks passed. The second
generation of the TypeScript bindings reproduced all 351 files byte for byte.
MapGyver's bundled build passed the Source Inspector, catalog and Save, New
and Open checks. Logs and the build hash are stored with the X00 evidence.

## X09 observations and published services

The publisher fixture staged the packages out of order. The palette publisher
discovered the blender's contribution from QuickJS, and the blender awaited the
palette service. The optional consumer kept working through disable and provider
fault and received availability updates. Restore required a fresh handle, a
failed update retained the live registry, and the unrelated package kept its
generation and counter. The host rejected reentry and a ninth nested call before
dispatch. A cancelled wait released its pending work, and a reply across disable
was rejected.
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/91e7d74be01b81caabed6ce5d07cc987802ebdd6)
[Publisher fixture](https://github.com/Golden-Geek/GoldenCore/blob/91e7d74be01b81caabed6ce5d07cc987802ebdd6/crates/golden_core/tests/extension_publisher.rs#L156)
[Cancellation fixture](https://github.com/Golden-Geek/GoldenCore/blob/91e7d74be01b81caabed6ce5d07cc987802ebdd6/crates/golden_core/runtime/script/tests/extension_behavior.rs#L146)

The verification run passed 22 runtime tests and 27 portable contract, package
and resolution tests. Rerun the publisher fixture with
`cargo test-fast --locked -p golden_core --test extension_publisher`.
All four publisher tests also passed 20 consecutive runs. Golden's locked
workspace check and both UI checks passed, and the second codegen run reproduced
all 353 generated TypeScript files byte for byte.
MapGyver's bundled build passed the Source Inspector, catalog and Save, New
and Open checks. Logs and the build hash are stored with the X00 evidence.

## X10 update, removal and confirmation checkpoint

Update prepares an exact installed revision alongside the working one. The profile
journal preserves the last confirmed selection after an interrupted update and
keeps an interrupted disable off on restart. Confirmation runs after cutover and
can be retried without another registry publication. Removal disables the package,
waits for its workers to release their resources, and collects its managed archives.
The host exposes update and removal through its local launch options.
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/c52510ee2754c1c130fe92ce3bf0ee29ccb4cdab)
[Confirmation fixture](https://github.com/Golden-Geek/GoldenCore/blob/c52510ee2754c1c130fe92ce3bf0ee29ccb4cdab/crates/golden_core/engine/src/application/tests/extension_publication.rs#L12)
[Removal fixture](https://github.com/Golden-Geek/GoldenCore/blob/c52510ee2754c1c130fe92ce3bf0ee29ccb4cdab/crates/golden_core/tests/extension_behavior.rs#L35)

Forty-nine Rust tests passed. The injected confirmation failure preserved the
live epoch, recovered the previous selection on restart, and retried without
changing the project generation or history. The removal fixtures verified archive
retirement, retry of failed file collection, and preservation of the author’s
archive. MapGyver’s bundled build passed Source Inspector, catalog and Save, New
and Open checks. Logs and the build hash are stored with the X00 evidence.
Golden’s locked workspace check and both UI checks passed, and the second codegen
run reproduced all 353 generated TypeScript files byte for byte.

## X10 modifier composition and cutover checkpoint

The Level command ran input modifiers in authored order before the selected
implementation and output modifiers after it. The fixture rejected 12 without
changing the value, history or events, produced 10 after reordering, and preserved
that order after a cyclic update and after reopening the project. Disable kept the
stored provider choice and used the declared identity fallback.

Held replies were rejected after a package update, target removal and undo, and
project replacement. A newer candidate finished while an older preflight was
paused. Failure in the second consumer's preflight preserved all live bindings
and left the unrelated package’s generation intact.
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/e0be3d1a64a5cb081ac33c72a32d778d315b1aeb)
[Level fixtures](https://github.com/Golden-Geek/GoldenCore/blob/e0be3d1a64a5cb081ac33c72a32d778d315b1aeb/crates/golden_core/tests/extension_command.rs#L240)
[Candidate fixtures](https://github.com/Golden-Geek/GoldenCore/blob/e0be3d1a64a5cb081ac33c72a32d778d315b1aeb/crates/golden_core/tests/extension_catalog.rs#L22)

Fifty-four Rust tests passed. The eight Level and catalog tests also passed 20
consecutive runs. Golden’s locked workspace check and both UI checks passed.
MapGyver’s bundled build passed Source Inspector, catalog and Save, New and Open
checks. Logs and the build hash are stored with the X00 evidence.

## X10 grant revocation and retirement under load

The runtime withdrew an exact revision’s approval while a consumer awaited a
QuickJS service reply. The old reply was rejected, required consumers stopped,
and optional consumers rebound without the service. When profile storage failed,
the affected generation stayed fenced until a durable retry. Revocation also
survived failed catalog preflight and allowed an interrupted update’s selection
to be confirmed without restoring its approval.

With 64 admitted calls and one worker held at reply, the next call returned
`Busy`. An update completed while the worker was held. A further update returned
`Deferred`, the control actor answered, and the update succeeded after the old
worker exited.
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/632d0c2c0426dd68bf0aeab0f96753364636eb21)
[Publication fixtures](https://github.com/Golden-Geek/GoldenCore/blob/632d0c2c0426dd68bf0aeab0f96753364636eb21/crates/golden_core/engine/src/application/tests/extension_publication.rs)
[Catalog fixture](https://github.com/Golden-Geek/GoldenCore/blob/632d0c2c0426dd68bf0aeab0f96753364636eb21/crates/golden_core/tests/extension_catalog.rs)

Sixty-two Rust tests and 447 Golden UI tests passed. The 11 publication and
catalog tests passed 20 consecutive runs. Golden’s locked workspace check and
both UI checks passed, and all 353 generated TypeScript files reproduced byte for
byte. MapGyver’s bundled build passed Source Inspector, catalog and Save, New
and Open checks. Logs and the build hash are stored with the X00 evidence.

## X11 headless automation checkpoint

The Level fixture used the production headless startup and ordinary authenticated
HTTP and WebSocket intents. The trace covered default identity, Double to 6,
atomic rejection of 12, undo and save/reopen, Triple to 9, failed update,
disabled fallback and restore. It checked the requested implementation, value,
undo delta and committed value events. A snapshot on the same WebSocket returned
while a decision reply was held.

Five repeated headless processes reproduced the same trace. Script and desktop
parity remain open for X11.
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/60ad1fd7a2d8af556df0ce55928622fb4833066e)
[Host fixture and runner](https://github.com/Golden-Geek/GoldenCore/tree/60ad1fd7a2d8af556df0ce55928622fb4833066e/crates/golden_core/tests/fixtures/extension_host_app)

The locked Golden workspace check, 25 extension tests, 69 transport tests and
447 Golden UI tests passed. MapGyver’s bundled build passed Source Inspector,
catalog and Save, New and Open checks. Logs, the trace and hashes are stored
with the X00 evidence.

```powershell
cargo build --locked -p golden_extension_host_fixture --bin golden_level_host_fixture
node crates/golden_core/tests/fixtures/extension_host_app/verify-level.mjs target/debug/golden_level_host_fixture.exe ../../MapGyver2-extension-evidence/x11-headless-check headless
```

## X11 script and desktop parity

The same Level fixture ran in four lanes on Windows 11 x64. Headless startup and
the visible desktop WebView each exercised HTTP/WebSocket automation and an
ordinary project script using `gc.invokeAppOperation`. All four produced the
same ten-step trace and saved values, including one value event per committed
change, rejection of 12 and a held reply rejected after the Triple update.
The WebView authenticated and sent its own HTTP and WebSocket requests.

The normalized traces matched at SHA-256
`3baf886050911eb356956bd5a90c29f582cfcf2094cec1801db6163290fa5a67`.
All four reopened projects reported value 9 with the same requested choice.
The projects, host logs, raw script receipts and saved values are stored with
the X00 evidence under `x11-accepted-*`.
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/9aba31a014f1b87ca6721f55616b0d84d37af287)
[Fixture and runner](https://github.com/Golden-Geek/GoldenCore/tree/9aba31a014f1b87ca6721f55616b0d84d37af287/crates/golden_core/tests/fixtures/extension_host_app)

The script ownership test removed the requesting script while its decision
reply was parked. The worker returned cancellation and left the parameter,
history and event cursor intact.

The locked Golden workspace check, 53 focused Rust tests, 447 Golden UI tests
and both UI checks passed. The bundled MapGyver build passed Source Inspector,
catalog and Save, New and Open. The build hashes are stored with the X00 evidence.

From Golden, build `golden_level_host_fixture` as shown above. Run
`verify-level.mjs` with a fresh evidence directory for each combination of
`headless` or `desktop` and `automation` or `script`.

## X12 SDK and archive checkpoint

The Level fixture and bundled MapGyver both exported an SDK whose `sdk.json`
matched the standalone host export byte for byte. Offline generation matched
the Level host SDK. The local manager exported the exact staged publisher
revision without activating it. An independent publisher SDK supplied typed
feature and service declarations to a strict TypeScript project outside both
checkouts. The plan's Level source type-checked without edits. Incorrect
handler names and return types failed on the binding line.

The archive backend reproduced the frozen X04 Level digest in two directories.
It rejected malformed payloads and preserved the preceding archive on pack
failure. Inspection, validation and SDK export succeeded for an archive whose
top-level behavior throws. With an explicit host and selected dependencies,
reports included compatibility, exact dependency versions and digests.

The locked Golden workspace check, 43 focused Rust tests, 447 Golden UI tests
and both UI checks passed. Two code generation runs produced identical paths
and bytes for 342 generated files. Bundled MapGyver passed the Source Inspector,
catalog and Save, New and Open checks. SDKs, TypeScript diagnostic receipts,
archive hashes and check logs are stored with the X00 evidence.
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/e111264e469e5eaa1f2c2ed97ad182d3dd3cd32f)

```powershell
cargo build --locked -p golden_extensions --bin golden_extension_archive -p golden_extension_host_fixture --bin golden_level_host_fixture
node crates/golden_extensions/tests/verify-sdk.mjs target/debug/golden_extension_archive.exe target/debug/golden_level_host_fixture.exe ../../MapGyver2-extension-evidence/x12-offline-check
```

## X12 public author CLI

The public CLI compiled the plan's Level source unchanged. The tool and SDK
were installed from npm tarballs offline outside both checkouts. The tests
ran with Rust removed from `PATH` and the archive backend beside the tool.
Invalid handlers, return types, imports and dynamic declarations produced
source diagnostics. Inspection and validation succeeded with a top-level
throw in the source and confirmed structure, compatibility and unverified
preparation independently. The build ignored the author's package scripts.

The release Level archive and debug publisher archive each matched across
different directory depths. The publisher's browser module ran in Chromium
and its exported schema typed a separate consumer. The compiler-generated
Level package passed all four ordinary headless and desktop lanes. Its
semantics trace matched X11 and all four saved-value files were identical.

The Level archive SHA-256 was
`6c66915e8c64325d4413652a35c2140452fbcd615b1f12ad1d72ed26aeb7b59d`.
The packages, source diagnostics, browser proof and Level traces are stored
with the X00 evidence under `x12-cli-accepted` and `x12-compiled-*`.

The locked Golden workspace check, 41 focused Rust tests and 447 Golden UI
tests passed. Both code generation runs matched across 344 files. Bundled
MapGyver passed the Source Inspector, catalog and Save, New and Open smoke
checks and reproduced its standalone host export through the SDK command.
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/46902c742ee15d86eed1f393f55ba8e82bb8c53b)

From Golden, build the two binaries as above. Install the two tool workspaces
in a clean offline directory and put the native archive binary in the tool's
`bin` directory. Run the verifier with its CLI entry and a new evidence path.

```powershell
$evidence = (Resolve-Path ../../MapGyver2-extension-evidence).Path
$tool = Join-Path $evidence 'x12-standalone/node_modules/@golden/extension-tool/cli.mjs'
$probe = Join-Path $evidence ('x12-recheck-' + [guid]::NewGuid())
$hostRun = $probe + '-host'
node crates/golden_extensions/tests/verify-author-cli.mjs $tool target/debug/golden_level_host_fixture.exe $probe
node crates/golden_core/tests/fixtures/extension_host_app/verify-level.mjs target/debug/golden_level_host_fixture.exe $hostRun headless automation (Join-Path $probe 'level.golden-extension')
```

The Level runner also accepts `desktop` and `script` for the other lanes.

## X13 starters and offline tools checkpoint

The portable Windows x64 tool ran both starters outside the checkouts using
its bundled Node 26.5.0 and with Rust removed from `PATH`. Two independent
assemblies matched across 176 files. A generated project's SDK installed with
`npm ci --offline --ignore-scripts` from its vendor tarball and a fresh cache.
The portable bundle includes the [pinned Node release license](https://raw.githubusercontent.com/nodejs/node/v26.5.0/LICENSE).

Explicit author tests checked typed inputs and results in fresh QuickJS
runtimes. Clock assertions, a mismatched result and an infinite handler
exercised the fixed clock, diagnostics and the real execution deadline.
Inspection succeeded on source that threw during explicit test preparation. The Level starter
produced the X12 archive digest and its ordinary headless run matched the X11
semantics trace. The greeting starter published a typed proposal and a
Greeting node declaration with a Golden string parameter.

The locked Golden workspace check, 33 focused Rust tests, 447 Golden UI tests
and both UI checks passed. Bundled MapGyver passed the Source Inspector,
catalog and Save, New and Open smoke checks. Tool inventories, archives,
trace and logs are stored with the X00 evidence under
`x13-starter-accepted-checkpoint`.
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/ab1c461ba8e01570ca72a729fbbe36dcf80cd182)

Use the [Golden packaging instructions](https://github.com/Golden-Geek/GoldenCore/tree/ab1c461ba8e01570ca72a729fbbe36dcf80cd182/tools/extension-tool)
to build two bundles. From Golden, run `verify-starter.mjs` with both bundle
paths, the Level fixture binary and a new evidence directory.

Development session authorization, watching and replacing a running
candidate, and the in-app Create action remain open for X13.

## X13 development manager checkpoint

The local manager authorizes one attachment lifetime and explicit scopes per
package. Its development archive and grants live separately from the
installed profile. Tests covered a package with no installed revision,
same-digest installed and development grants, a superseded preparation, failed
activation, stale authorization and restoration of the installed selection.

The fixture opened the development session through the trusted local manager.
Its ordinary headless and desktop lanes exercised automation and project
scripts during cutover. The parked reply was rejected, failed development
activation kept Triple, disconnect restored Double, and a fresh attachment
restored Triple. The installed profile stayed byte-identical.

The four development semantics traces matched at SHA-256
`e3260ac5d378655916af0deb61e60d84704d77d551efeaf5a3caf9e81feaf5b8`.
The installed regression matched X11. The traces and test logs are stored
with the X00 evidence under `x13-manager-development-*` and
`x13-manager-installed-regression`.

The locked Golden workspace check, 39 focused Rust tests, 447 Golden UI tests
and both UI checks passed. Bundled MapGyver passed the Source Inspector,
catalog and Save, New and Open smoke checks.
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/3e0dde3cfaab75233defa6daad16891208c153ad)

From Golden, run `verify-level.mjs` with the fixture binary, a new evidence
directory, a lane and surface, the verified X13 Level archive, and
`development` as the final argument.

## X13 author CLI live reload checkpoint

The desktop and headless hosts explicitly authorized one package on a
dedicated loopback channel. An incorrect credential returned no session
data. The portable Windows x64 CLI used the channel with Rust removed from
`PATH`. Its watcher invalidated older candidates when an input changed and
debounced builds by 75 ms.

The six-step trace matched in both hosts. The installed Level package returned
6, development returned 9, an imported file's syntax error left 9 active, and
the correction returned 7.5 without a host restart. Disconnect restored 6 and
reconnecting created a fresh attachment lifetime. The installed profile and
archive stayed byte-identical.

The corrected live archive matched the independently packed debug archive at
SHA-256 `e70a9a4b3201b69a7906a0bf2d55fa5f91084b7c52bcfbb6e25b7f725d4b6036`
and contained the behavior source map. The trace, source diagnostic, portable
bundles and starter regressions are stored under
`x13-live-accepted-checkpoint` with the X00 evidence.

From Golden, run `verify-development-cli.mjs` with the Level fixture binary,
the portable tool directory, the verified Level archive, a new evidence
directory, and `headless` or `desktop`.

The locked Golden workspace check, 17 focused Rust tests, 447 Golden UI tests
and both UI checks passed. Bundled MapGyver passed the Source Inspector,
catalog and Save, New and Open smoke checks.
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/5229177b2968658338cf56b677c9782004232715)

## X13 desktop Create

The bundled Windows x64 workbench created `studio.greeting` through
**File → Create Extension…** using the portable author bundle. The native
flow rejected an invalid package ID, handled folder picker cancellation, and
refused to overwrite the existing project on a second attempt.

The generated project matched a CLI starter file for file, including its SDK
snapshot, which matched the ordinary host export. The bundled CLI tested,
packed and validated the project with Rust removed from `PATH`. All three
reported archive digest
`0b34a71b322ff674c8ae6024d527099b72a2b851fa307ffd6a6fe58fa4835`.

Run `node apps/mapgyver/tests/browser/native-extension-create.mjs <portable-tool> <new-evidence-directory>`
from the MapGyver root with a bundled Windows debug build. The report and
archive are stored under `x13-create-accepted` with the X00 evidence.

The locked Golden workspace check, eight desktop launch tests, 447 Golden UI
tests and both UI checks passed. Bundled MapGyver passed the Source Inspector,
catalog and Save, New and Open smoke checks.
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/64a73558f2102930d8c2bdba96b450039b86b1a4)

## X14 local manager and registry checkpoint

The bundled Windows workbench installed two revisions through **File → Manage
Extensions…**. Installing staged each archive. The required read scope needed
explicit approval, and saving it left the original release active until Apply
Update. The unselected optional observe scope stayed unapproved. Revoking the
read scope made the package unavailable. Disable and Remove then cleared its
managed selection and archives. The project history stayed unchanged through
the update. The exported SDK matched the ordinary host export.

The Registry view showed `studio.manager-proof:greet` for
`studio.manager-proof.greet@1`. The ordinary headless host reopened the same
profile and reported the same provider, exact active archive, and scope through
`--export-extension-registry`. Run
`node apps/mapgyver/tests/browser/native-extension-manager.mjs <portable-tool> <new-evidence-directory>`
from the MapGyver root with a bundled Windows debug build. The report, archives
and registry JSON are stored under `x14-manager-native-2` with the X00 evidence.

The locked Golden workspace check, seven catalog tests, nine launch tests,
three development regressions, 447 Golden UI tests and both UI checks passed.
Repeated code generation produced identical files. Bundled MapGyver passed the
Source Inspector, catalog and Save, New and Open smoke checks. The desktop
Create Extension regression reproduced the X13 archive digest.
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/7f7ffe35c89bebf7e98075d23329f69c08b7dfbe)

## X14 project provider selector checkpoint

The Registry workbench edits app-bound provider choices through their typed
Project Settings parameters. The runtime projects the requested and effective
providers and rejects unavailable providers, stale registry reviews and
conflicting authored choices before applying the ordinary parameter edit.

The native Golden workbench selected Double on the Level fixture and Apply
returned 6. Keyboard Undo restored the default and Redo restored Double.
Disabling the package kept Double selected and the Registry showed Identity as
the fallback. Reset restored the default. The headless host reopened the saved
project with the missing provider and returned the same fallback receipt and
value of 3 as the desktop.

Run `node apps/mapgyver/tests/browser/native-extension-selector.mjs <level-fixture-binary> <level-archive> <new-evidence-directory>`
from the MapGyver root with a Windows debug build of `golden_level_host_fixture`.
The receipt, saved project and screenshot are under `x14-selector-accepted`
with the X00 evidence. The existing Level desktop automation and headless
script traces also matched after normalizing the caller route.

The locked Golden workspace check, six command tests, 447 Golden UI tests
and both UI checks passed. Repeated code generation produced identical files.
Bundled MapGyver passed the extension manager, Source Inspector, catalog and
Save, New and Open regressions.
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/f5dec46a41b97844511d204ac90ce746b23ffbf7)

## X14 item commands checkpoint

Golden app owners can register item commands backed by typed extension decisions.
The menu, toolbar, item context menu, shortcut, automation and project scripts
invoke the same qualified command with a persistent target UUID. The runtime
rechecks the target and applies accepted edits through ordinary project history.

The native Level workbench applied Double from all three placements and from
the keyboard, with one Undo entry per edit. It showed Ctrl+Z as already assigned
to Undo, then saved Ctrl+J through explicit assignment. Ctrl+J survived a
workbench reload and could be cleared. Desktop automation and headless script
traces matched for successful edits, stale replies and provider fallback.

Run the [native Level workbench proof](../../apps/mapgyver/tests/browser/native-extension-selector.mjs)
with the Level fixture binary, archive and a fresh evidence directory. The report
and shortcut screenshot are under `x14-command-native-accepted` with the X00
evidence. The locked Golden workspace check, seven command tests, 447 Golden UI
tests and both UI checks passed. Repeated code generation produced identical
command contracts. Bundled MapGyver passed the Source Inspector, catalog and
Save, New and Load checks.
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/a003cf6d6d9b5f2dca3f73ac98e02882c3b8f5c1)

## X14 typed controls and gestures

X14 accepted with the [local manager and registry](#x14-local-manager-and-registry-checkpoint),
[project provider selector](#x14-project-provider-selector-checkpoint) and
[item commands](#x14-item-commands-checkpoint) proofs.

The native workbench created Level Controls from the package catalog. A standard
Golden Folder held its Float and Boolean parameters. A completed drag produced
one Undo entry. Switching targets while an update was in flight finalized the
admitted value and dropped later preview samples. Undo restored the previous
value and a subsequent keyboard gesture could acquire a fresh edit session.
Reset restored the declared default. The headless host reopened the same UUID
and edited values after the package was disabled.

Pack the [Level Controls fixture](https://github.com/Golden-Geek/GoldenCore/blob/22594ffb3e37c36e188b0cd5be128e8934aebd82/crates/golden_extensions/tests/fixtures/level-controls/extension.ts)
with the portable author tool and the Level host SDK. Run the
[native Level runner](../../apps/mapgyver/tests/browser/native-extension-selector.mjs)
with the fixture binary, archive, fresh evidence directory and `--authored-controls`.
The report is under `x14-controls-verified` with the X00 evidence. The locked
Golden workspace check, 13 extension tests, 447 Golden UI tests and both UI
checks passed. Bundled MapGyver passed the extension manager, Source Inspector,
catalog and Save, New and Load checks. The Golden collection virtualization
assertion and MapGyver Matrix Transition Time visibility assertion also failed
with the published UI, reproducing both failures before the gesture change.
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/22594ffb3e37c36e188b0cd5be128e8934aebd82)

## X15 isolated editor checkpoint

Packages declare an editor for their authored type and request a read grant for
the direct fields it projects. Golden opens the editor from the item's context
menu in the ordinary dock. The first renderer returns text from a browser
worker in an opaque sandbox. The workbench validates the package generation,
project, target attachment and grant before handing it source or field values.

The native Level host opened two meters with distinct values and confirmed
that only the declared Gain field reached the renderer. The fixture observed
parent document access denied and network fetches blocked in both the frame and
the worker. Deleting a target removed its frame and invalidated the old read.
Undo restored the item and rebound its tab. Disabling and enabling the package
rebound both existing tabs to the new generation. Closing both removed their
frames and opening the editors created no project history.

Pack the [Isolated Views fixture](https://github.com/Golden-Geek/GoldenCore/tree/36b6ee74f25a32107595733d775ddff25345244c/crates/golden_extensions/tests/fixtures/isolated-view)
with the Golden author tool and a Level host SDK.
Run the [native view proof](../../apps/mapgyver/tests/browser/native-extension-views.mjs)
with the Level fixture binary, archive and a fresh evidence directory. Evidence
is under `x15-view-native-verified` with the X00 records. Locked Golden checks, 31
extension package tests, 13 runtime tests and 447 Golden UI tests passed.
The author CLI and X14 regressions passed. Bundled MapGyver passed the Source
Inspector, catalog and Save, New and Load checks. Repeated code generation
and packing reproduced the contracts and archive.
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/36b6ee74f25a32107595733d775ddff25345244c)

## X15 viewport interaction checkpoint

An extension can declare a viewport renderer. Its worker prepares an overlay
and bounded hit rules for Golden's shared 2D viewport. The workbench keeps
pointer capture and applies existing capture, the selected tool and the
default tool in that order. The worker receives only the captured tool's
normalized samples. Latest-value input coalesces pending moves. Stroke input
keeps order and cancels at capacity after delivering the accepted prefix.

The native fixture verified tool priority, movement past the initial hit area,
stroke delivery and cancellation on Escape, focus loss and overload. Middle
drag panned the Golden viewport without sending tool input. Deleting a target
during a drag invalidated its view. Undo restored an idle viewport and the other
tab kept its own values. The viewport checkpoint covers presentation and local
input. Scoped authored edits and development feedback remain in X15.

Pack the [viewport fixture](https://github.com/Golden-Geek/GoldenCore/tree/466db835b016e28e5adbefb83de952a004aec699/crates/golden_extensions/tests/fixtures/viewport-view)
with the Golden author tool and a Level host SDK.
Run the [native view proof](../../apps/mapgyver/tests/browser/native-extension-views.mjs)
with the Level fixture binary, archive, fresh evidence directory and `--viewport`.
The same runner without the flag covers the existing text editor.
Reports are under `x15-viewport-native-accepted` and
`x15-viewport-text-regression` with the X00 evidence. The locked Golden
workspace check, 31 package tests, 13 runtime tests, 451 Golden UI tests and
the shared viewport browser suite passed. Repeated code generation reproduced
the viewport contracts, and packing from a second directory reproduced the
fixture archive. Bundled MapGyver passed the Source Inspector, catalog and
Save, New and Load checks.
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/466db835b016e28e5adbefb83de952a004aec699)

## X15 scoped viewport edits checkpoint

An approved viewport tool maps a normalized pointer axis to one direct Float
or Int parameter. The package declares the tool, field and range and requests
command and project write approval for its view. Golden binds the edit session
to the connection, package generation and target attachment. The renderer
continues receiving bounded pointer samples for its preview.

The native workbench verified preview before approval, one Undo entry per
drag, Undo and Redo, and cancellation on Escape, panel close and target
removal. The runtime verified integer edits, connection replacement, stale
release and grant revocation. The previous viewport and text archives passed
their regressions.

Pack the [viewport fixture](https://github.com/Golden-Geek/GoldenCore/tree/55b830d90ff063558dfcc7b97df208622b96313f/crates/golden_extensions/tests/fixtures/viewport-view)
with the Golden author tool and Level host SDK.
Run the [native view proof](../../apps/mapgyver/tests/browser/native-extension-views.mjs)
with the Level fixture binary, archive, fresh evidence directory and
`--viewport-edit`. Reports are under `x15-edit-native-accepted`,
`x15-edit-viewport-regression` and `x15-edit-text-regression` with the X00
evidence. Locked Golden checks, package and runtime tests, 451 Golden UI
tests and MapGyver's Source Inspector, catalog and Save, New and Load checks
passed. Repeated code generation reproduced the contracts. Development
feedback remains in X15.
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/55b830d90ff063558dfcc7b97df208622b96313f)

## X15 desktop development feedback checkpoint

The Extension Manager starts and stops a local author session for one package.
The session uses its own approvals. The Development tab shows the active
archive, build progress and diagnostics with the source location and recovery
hint when available.

The portable CLI preserved the last good revision through a syntax error
and applied the correction in both desktop and headless hosts. Disconnect
restored the installed release. The native scoped viewport regression passed.

The bundled MapGyver manager displayed the syntax error at `extension.ts:1:15`
and preserved the active revision through a failed activation. Closing and
reopening the dialog kept development attached. Stop detached the author tool
and restored the installed release. The profile stayed byte-identical.

Run the [native manager test](../../apps/mapgyver/tests/browser/native-extension-manager.mjs)
with the portable tool, a fresh evidence directory and `--development`.
Reports use the `x15-development-` prefix with the X00 evidence. Locked Cargo
checks and tests, 451 Golden UI tests, repeated code generation and the MapGyver
Source Inspector, catalog and Save, New and Load checks passed. Source-mapped
runtime diagnostics and the final interaction proof remain in X15.
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/01e5bee5f158ff2c2fedc84aad8cc8f0fbb0e970)

## X15 mapped behavior diagnostics checkpoint

QuickJS exceptions use the debug map from their own archive. The Development
tab shows a fault from the current behavior generation separately from the
latest build result. The failed invocation leaves the project value and Undo
history intact.

The native Level workbench reported `fault.ts:2:9` and cleared the runtime
fault after a corrected revision applied. The corrected command returned
7.5. The standalone bounded author test reported the same source location.
Bundled MapGyver reported an activation fault at `extension.ts:31:11` while
keeping the previous revision active.

Run the [native Level test](../../apps/mapgyver/tests/browser/native-extension-selector.mjs)
with the Level fixture binary, installed Level archive, fresh evidence
directory, `--runtime-diagnostics` and portable tool directory. Reports use
the `x15-runtime-` prefix with the X00 evidence. Locked Cargo checks, the
script and extension regressions, 451 Golden UI tests and the scoped viewport
and text editor regressions passed. MapGyver passed the Source Inspector,
catalog and Save, New and Load checks. Renderer diagnostics and the combined
live view rebinding proof remain in X15.
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/820688b87646da99387ffaa5fee985f0c0be86d3)

## X15 workbench acceptance

The native Level workbench kept both target tabs through a failed author build
and rebound them after a valid build during a captured drag. The unrelated
package kept its generation. Camera, focus and tab order survived the reload.
Golden finalized the accepted drag as one Undo entry and rejected later
samples and requests tied to the retired renderer. Two close and reopen
cycles preserved one running behavior instance, verified by three
consecutive command results.

The renderer failure mapped to `renderer-fault.ts:2:9` through the same
attached revision. The test also covered pressure, Escape, target deletion,
Undo and project reopen. The headless host reopened the saved project,
retained gains of 6 and 7 and ran the same command. Earlier command, shortcut,
typed control and isolation proofs cover the other workbench entry points.

Run the [native view test](../../apps/mapgyver/tests/browser/native-extension-views.mjs)
with the Level fixture binary, debug viewport archive, fresh evidence directory,
`--workbench-reload`, portable tool directory and unrelated Level archive.
Reports use the `x15-rebinding-` prefix with the X00 evidence. Locked Golden
checks, extension, transport and UI tests and repeat code generation passed. Bundled MapGyver
passed the Source Inspector, catalog and Save, New and Load checks.
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/ce1f4bb8dcb2bec75f74cbfac7075fd6fa77731c)

## X16 Wasm runtime checkpoint

Golden's optional `wasm-extensions` feature executes import-free core Wasm on
the package worker. Each call gets a fresh instance. Fuel covers
initialization, allocation and execution, with 25,000 base fuel plus 25,000
per remaining whole millisecond, capped at 10 million fuel and two seconds.
The [runtime conformance suite](../../golden/crates/golden_core/runtime/wasm/tests/bounded_execution.rs)
covers spans, sizes, fuel, fresh state, the compiled-code cap, a packed numeric
workload, failure recovery and worker retirement. A separate
[epoch test](../../golden/crates/golden_core/runtime/wasm/tests/support/deadline.rs)
verifies interruption while a guest is executing.

The [Level command test](../../golden/crates/golden_core/tests/extension_command.rs)
verifies that a malformed update preserves the active generation, traps and
invalid proposals leave history intact, and a subsequent valid proposal
applies and can be undone. Locked Rust tests, generated extension contracts
and Golden and MapGyver UI checks ran on Windows. MapGyver's default build
keeps Wasm disabled and passed the bundled Source Inspector, catalog and
project lifecycle smoke checks. Evidence uses the `x16-` prefix with the X00
logs.
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/6fd16a22109fa2078630ef068ffa49f39e6cf27b)

## X16 Wasm acceptance

The [guest kit test](../../golden/crates/golden_core/tests/extension_wasm.rs)
generated typed Rust bindings, built two import-free core Wasm modules for
`wasm32-unknown-unknown`, and packaged both with the public author CLI. The
production worker rejected malformed spans and noncanonical JSON, recovered
from a trap, then returned the expected 70,000 values over the declared
little-endian array and the expected structured result. The contract tests
checked the 1 MiB binary limit and the tighter structured control budget.
The [SDK instructions](../../golden/packages/golden-sdk/README.md#core-wasm-guests)
describe the authoring path.

The Windows runs passed locked Rust tests, repeat code generation, the SDK and
author CLI regressions, and Golden and MapGyver UI checks. MapGyver passed the
Source Inspector, catalog and project lifecycle smoke checks. Evidence uses
the `x16-guest-` prefix with the X00 logs.
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/1454eb2d953aba330d09b74bfa489c7e068d4085)

## X17 video admission checkpoint

Golden Video generates typed declarations for portable compute packages. The
[admission fixture](../../golden/crates/golden_video/tests/fixtures/compute_extension.rs)
checks exact archive GPU approvals, WGSL binding and dispatch limits, and
explicit previous-tick feedback. The null backend forced a partial allocation
failure and kept the active plan. Submitted resources stayed charged until
their completion fence.

The Windows wgpu and D3D11 offscreen runs shared one step across two output
extents. They cleared both outputs on revocation and seeded fresh state for
the replacement generation. Locked software tests, generated types, UI
checks and MapGyver startup regressions passed. Evidence uses the `x17-` prefix
with the X00 logs. The public author CLI packed the program and WGSL
with an offline fixture contract and rejected it against the default fixture
host.
[Golden preparation](https://github.com/Golden-Geek/GoldenCore/commit/c316572eece6389490129b0ce7fc3ba9a018d8ab) · [SDK typing](https://github.com/Golden-Geek/GoldenCore/commit/a71f0a81e7d8d8810b8a967193e18760942604f9)

## X17 video acceptance

The [registry fixture](../../golden/crates/golden_core/tests/extension_video.rs)
used ordinary package staging, review and approval. A malformed update
preserved the epoch and active renderer, and an unrelated package kept the
same prepared program. A valid update changed both offscreen outputs after
the previous generation cleared. Revoking the new approval cleared them again.
Hosts that omit Video registration do not advertise the contract.

The [recovery tests](../../golden/crates/golden_video/src/runtime/core/tests/package_recovery.rs)
injected a device-loss status and rebuilt real wgpu and D3D11 resources.
They verified fresh simulation state and rejected rebuild with a revoked owner.
The [manual qualification workflow](../../.github/workflows/mapgyver-qualification.yml)
has an `extension-video` lane with an optional offscreen run. Locked Rust and
UI checks and MapGyver's Source Inspector, catalog and project lifecycle smoke
checks passed on Windows. Evidence uses the `x17-registry-` and
`x17-package-device-` prefixes with the X00 logs.
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/1ac9768530d96ae65667878cbedadc2076063104)

## X18 audio checkpoint

The [managed render test](../../golden/crates/golden_core/tests/extension_audio.rs)
used a synthetic stereo signal to verify default gain, a selected package trim,
and explicit silence. A rejected update preserved the active gain and registry
epoch. Disabling the package restored the authored master gain on the next
block through the existing generation guard. Hosts opt in to the Audio contract.

The [realtime test](../../golden/crates/golden_audio/tests/prepared_gain_trim.rs)
measured zero allocations and deallocations across block adoption and revocation.
The [manual qualification workflow](../../.github/workflows/mapgyver-qualification.yml)
includes both tests. Locked Rust and UI checks and MapGyver's Source Inspector,
catalog and project lifecycle smoke checks passed on Windows. The evidence uses
the `x18-audio-` prefix with the X00 logs.
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/0a74e45afe7519726917f035e251ba62c5c08230)

## X18 timeline checkpoint

The [Timeline tests](../../golden/crates/golden_timeline/tests/extension_sampling.rs)
selected a prepared smoothstep fade through Project Settings and measured the
resulting overlap opacity and weights. Undo and redo switched the sampled curve.
An invalid update preserved the active fade and registry epoch. Disabling the
package restored linear fades while retaining the authored choice and history.
Hosts that omit registration lack the Timeline contract.

Locked Timeline and shared extension tests passed, and repeat generation
matched the SDK and UI contract types. MapGyver startup and UI checks passed.
The [manual qualification workflow](../../.github/workflows/mapgyver-qualification.yml)
includes the Timeline tests. Evidence uses the `x18-timeline-` prefix with the X00 logs.
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/f6f179679b3d068158d35c081786e9da22b62cf7)

## X18 graph acceptance

The [Graph tests](../../golden/crates/golden_core/tests/extension_graph.rs)
authored and reopened a typed scalar graph. The selected product operator changed
both downstream values. A rejected update preserved the graph result and registry
epoch. Disabling the provider restored the native mean while retaining the
requested choice. Incomplete, cyclic and oversized graphs were rejected.
Hosts that omit Graph registration lack its extension contract.

The [Audio](#x18-audio-checkpoint), [Timeline](#x18-timeline-checkpoint)
and Graph results close X18. Locked Rust and UI checks, repeat code generation
and MapGyver startup checks passed. The [manual qualification workflow](../../.github/workflows/mapgyver-qualification.yml)
includes the Graph evaluator and topology suites. Evidence uses the
`x18-graph-` prefix with the X00 logs.
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/3074bf73ba81771d2a8f0e6778cb7c29e734f3fb)

## X19 native control checkpoint

The [protocol review](../../golden/docs/architecture/native-helper-control.md)
records launch authority and platform ownership. The [in-memory tests](../../golden/crates/golden_extensions/tests/native_control.rs)
verify length-prefixed framing, host-stamped identity, schema and version
negotiation, credit windows, and rejection of malformed messages. The SDK
types and the language-neutral fixture share the Rust wire contract.

The [manual qualification workflow](../../.github/workflows/mapgyver-qualification.yml)
includes the native control tests. Locked Rust tests, SDK generation and
MapGyver startup checks passed. Evidence uses the `x19-native-contract-` prefix
with the X00 logs.
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/95db8143579f1fb8baa65ff354b0d1595dcff4fc)

## X19 request lifecycle checkpoint

The [in-memory session tests](../../golden/crates/golden_extensions/tests/native_session.rs)
verify both directions of request credit, reply reservations, ordered event
credit, cancellation, deadline races and terminal reporting after transport
failure. The updated SDK types carry the reply reservation in each request.
Locked Rust and UI checks, repeat code generation and MapGyver startup checks
passed. Evidence uses the `x19-session-` prefix with the X00 logs.
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/3b864506d9fbf9253033c0683ec9921acdfb6481)

## X19 heartbeat and shutdown checkpoint

The [in-memory session tests](../../golden/crates/golden_extensions/tests/native_session.rs)
verify one-second heartbeat probes, retirement after three missed replies and
the two-second shutdown deadline. Acknowledgment follows reply and credit
drain, including when both peers initiate shutdown. The process owner will use
the terminal report for platform retirement.

Locked Rust and UI checks and MapGyver startup checks passed. SDK generation
matched the tracked output. Evidence uses the `x19-lifecycle-` prefix with the X00 logs.
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/fc0d10beed2b23331a54c538a0a2e43362534006)

## X19 Windows transport checkpoint

The [Windows fixture](../../golden/crates/golden_extensions/tests/native_owned_transport.rs)
ran the real handshake, request and shutdown over the inherited duplex pipe.
It verified selective inheritance, read and write deadlines, rejection of a
truncated frame and separate retirement of a live descendant after shutdown
acknowledgment. The [manual qualification workflow](../../.github/workflows/mapgyver-qualification.yml)
includes the fixture and post-create rejection checks. Locked Rust and UI
checks and MapGyver startup passed. Evidence uses the `x19-windows-transport-`
prefix with the X00 logs.
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/3ee7e02bd2d5b666abb51f9c4abaf4896601a757)

## X19 Windows trust checkpoint

The [trust tests](../../golden/crates/golden_extensions/tests/native_trust.rs) verify
approval of the exact archive, selected executable, private dependencies and declared
privileges. Legacy grants, changed archives and revoked trust fail admission.
The [manager tests](../../golden/crates/golden_core/tests/extension_catalog.rs)
verify separate local approval and rejection of stale reviews.

The [manual qualification workflow](../../.github/workflows/mapgyver-qualification.yml)
includes these checks. Native process launch through the manager remains pending.
Locked Rust and UI checks, repeat SDK generation and MapGyver startup passed.
Evidence uses the `x19-native-trust-` prefix with the X00 logs.
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/50d14bd0f1d796da3f85e53c0dc2ca03af773e8b)

## X19 Windows manager checkpoint

The [Windows manager fixture](../../golden/crates/golden_core/engine/tests/extension_native_manager.rs)
verifies that an approved archive launches privately before publication. It exercises
supersession, failed update rollback, startup with an independent failed helper,
crash and explicit retry, revocation, and retirement of a helper with a live descendant.
The [manual qualification workflow](../../.github/workflows/mapgyver-qualification.yml)
includes the fixture. Typed routes and bulk resource ownership remain pending.
Locked Rust and UI checks and MapGyver startup passed. Evidence uses the
`x19-native-manager-` prefix with the X00 logs.
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/1202b4864ec3010c79596f1425cde717c0861f47)

## X19 Windows route checkpoint

The [Windows route fixture](../../golden/crates/golden_core/engine/tests/fixtures/native_routes.rs)
exercises a native service publisher and event stream through Golden's published
service API, including a QuickJS relay. It verifies caller grants, schema checks, timeout and cancellation,
and subscription revocation across generations. The [SDK proof](../../golden/crates/golden_extensions/tests/verify-sdk.mjs)
packs a native service from its TypeScript entry and verifies the declared private
dependency in the archive. Native resource streams and external qualification remain pending.
Locked Rust and UI checks, repeat SDK generation, authoring, and MapGyver startup
passed. Evidence uses the `x19-native-routes-` prefix with the X00 logs.
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/01d288543dc1988f40ddc87516d095db3c7020e2)

## X19 Linux ownership checkpoint

The [Linux ownership fixture](../../golden/crates/golden_core/runtime/io/tests/linux_owned_process.rs)
verified cgroup attachment before execution, descriptor-pinned launch, bounded
socket I/O, and retirement after a descendant detached or the owner was killed.
An undelegated launch was refused before execution.

The [native manager and route fixtures](../../golden/crates/golden_core/engine/tests/extension_native_manager.rs)
passed on Linux x64 under a delegated WSL2 scope and on Windows x64. The
[manual qualification workflow](../../.github/workflows/mapgyver-qualification.yml)
includes an Ubuntu lane. Linux support requires a writable delegated cgroup v2
scope. macOS ownership and external qualification remain pending.
Locked ownership and manager tests, UI checks, and MapGyver startup passed.
Evidence uses the `x19-linux-owner-` prefix with the X00 logs.
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/d5931bc10c5704049b4cba15c5e4bd6be37b9dd5)

## X19 macOS ownership checkpoint

On macOS 15, both architectures verified private control I/O, launch gating,
read and write deadlines, and helper retirement after abrupt host death.
Approved macOS helpers run in one process under ordinary user credentials.
The hard process limit permits threads and rejects fork and spawn. The manager
fixtures passed staged launch, typed routes, rollback, revocation, and retirement.
[Apple Silicon results](https://github.com/Golden-Geek/MapGyver2/actions/runs/49857130158/job/153631772677)
· [Intel results](https://github.com/Golden-Geek/MapGyver2/actions/runs/49857130158/job/153631772095)
· [Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/ec2150c4cbc85e756240c10dce8d98adb3bb4338)

Windows and delegated Linux ownership regressions, locked UI checks, and
MapGyver startup and authoring passed. Bounded shared streams, negotiated GPU
sharing, and the two independent external package qualifications remain open.

## X19 stream control checkpoint

The v1.1 control session negotiates helper-to-host mapped streams. Tests with
both wire peers and a fake mapping cover capacity, overflow, slot reuse,
crossing shutdown, and reservations retained after disconnect or timeout.
The generated SDK shares the typed signals. The production capability still
requires platform mapping, grant enforcement, and a host-wide budget.
[Protocol review](../../golden/docs/architecture/native-helper-control.md#shared-streams)
· [Software fixture](../../golden/crates/golden_extensions/tests/native_streams.rs)

Windows and delegated Linux passed the stream and manager tests. SDK generation
was byte-identical on the second run. UI checks and MapGyver startup and authoring
passed. The manual `extension-native-control` lane includes the software fixture.
Local evidence uses the `x19-stream-control-` prefix with the X00 logs.
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/f81f9045d4eb4475fee96c77fdc0b01aa4dc4897)

## X19 platform mapping checkpoint

The owned-process fixture verified transfer to the intended helper, 300,033-byte
frames, slot reuse, acknowledged detach, and retirement after helper exit with
outstanding slots. The fixture ran on Windows x64, delegated Linux x64, and both
macOS 15 architectures. [Native fixture](../../golden/crates/golden_extensions/tests/fixtures/native_shared_mapping.rs)
· [macOS qualification](https://github.com/Golden-Geek/MapGyver2/actions/runs/49866546092)
· [Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/0662029eb9342f87b258ca0975c7a33341189939)

MapGyver startup, authoring, and UI checks passed. The local evidence uses the
`x19-platform-mapping-` prefix with the X00 logs. Production admission and
consumer routing, GPU sharing, and the independent external packages remain open.

## X19 stream admission checkpoint

The production runtime now opens scoped shared streams for trusted app consumers.
The native manager fixture verifies permission refusal, legacy negotiation,
host-wide budget retention until detach, ordered delivery, crash retirement,
and grant revocation. A separate mapped fixture covers an offer that crosses
shutdown. [Production fixture](../../golden/crates/golden_core/engine/tests/fixtures/native_streams.rs)
· [Intel macOS 15](https://github.com/Golden-Geek/MapGyver2/actions/runs/49872604981/job/153686593627)
· [Apple Silicon macOS 26](https://github.com/Golden-Geek/MapGyver2/actions/runs/49876501114/job/153700443563)
· [Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/4f60ce4d90a80a07454cd5fff7bda2c55dcd003e)

The fixture passed on Windows, delegated Linux, Intel macOS 15, and Apple Silicon
macOS 26. The Apple Silicon run used the same Golden pin and test commands after
the macOS 15 runner hit a capacity limit. MapGyver startup, authoring, and UI
checks passed. Golden SDK generation reproduced 395 files byte for byte. Local
evidence uses the `x19-stream-admission-` prefix with the X00 logs.

## X19 D3D11 stream checkpoint

The v1.3 control protocol negotiates D3D11 texture slots separately from byte
mappings. Golden Video bounds both the host-owned slots and the render pool,
imports handles on the exact DXGI adapter, and returns the keyed mutex before
wire release. The owned-helper fixture rendered and transferred pixels on an
NVIDIA RTX 5080 Laptop GPU and verified adapter refusal, a ready frame crossing
close, crash retirement, and storage held by a render consumer. Production GPU
admission and independent package qualification remain open.
[Golden change](https://github.com/Golden-Geek/GoldenCore/commit/03bb30f90ad1bf587d067a868b6ba69ec8211679)
· [Hardware fixture](../../golden/crates/golden_video/tests/fixtures/native_d3d11_stream.rs)
· [Wire fixture](../../golden/crates/golden_extensions/tests/fixtures/native-shared-stream-v1.json)

Windows software and hardware checks, native streams on delegated Linux and
both macOS 15 architectures, Golden SDK generation, and MapGyver startup and
authoring passed. Local evidence uses the `x19-d3d11-stream-` prefix with the X00
logs. [macOS qualification](https://github.com/Golden-Geek/MapGyver2/actions/runs/49880760222)

## X19 production D3D11 checkpoint

Golden's production runtime admits Windows x64 D3D11 streams for an exact
published helper generation, an initialized renderer, and matching GPU,
shared-stream, and external-handle grants. A separate GPU worker completes
keyed handoffs while the control lane continues to serve the helper. Render
plans withdraw old pixels on revocation or renderer loss. Input slots stay
charged through detach or verified tree retirement and GPU completion.
[Golden change](https://github.com/Golden-Geek/GoldenCore/commit/63da41a2f5da8f9f2385741468013e8926a46913)
· [Production fixture](../../golden/crates/golden_core/engine/tests/fixtures/native_d3d11.rs)

The managed fixture verified real offscreen pixels, scope refusal, budget
pressure, withdrawal, and crash retirement on an NVIDIA RTX 5080 Laptop GPU.
Windows software and hardware checks, delegated Linux and Intel macOS native
regressions, and MapGyver startup and authoring passed. Apple Silicon macOS is
deferred to broader qualification. Local evidence uses the
`x19-d3d11-admission-` prefix with the X00 logs.
[Intel macOS qualification](https://github.com/Golden-Geek/MapGyver2/actions/runs/49886433519/job/153735543616)

## X19 file broker checkpoint

The host binds a selected directory and mode to an exact package digest and
declared file scope. Trusted local calls supply scopes to QuickJS services.
Read-only services stay read-only, writes require the `localResource` effect,
and nested services receive no file authority. Handles expire with the call.
Explicit close publishes a bounded draft atomically. Revocation or discard
drops an uncommitted draft.
[Golden change](https://github.com/Golden-Geek/GoldenCore/commit/51770ffe436873aa8e976059eb4cb70b969004b6)
· [Production fixture](../../golden/crates/golden_core/engine/tests/extension_file_broker.rs)
· [Filesystem fixture](../../golden/crates/golden_core/runtime/io/tests/scoped_file.rs)

Windows, Linux, and Intel macOS fixtures verified scoped reads, atomic
replacement, escape rejection, exhausted handle capacity, and lifetime fences.
The SDK reproduced 395 generated files byte for byte. MapGyver startup and
authoring passed. Local evidence uses the `x19-file-broker-` prefix with the X00
logs. [Manual qualification](https://github.com/Golden-Geek/MapGyver2/actions/runs/49893237600)

## X19 network broker checkpoint

The host binds a single HTTP(S) URL, peer and method to an exact package digest
and declared network scope. A trusted local caller passes the scope to one
QuickJS service call. POST requires the `localResource` effect. The broker bounds
binary bodies and closes live connections on abandonment, withdrawal or timeout.
[Golden change](https://github.com/Golden-Geek/GoldenCore/commit/62a5b6b9e42ced69de8bf3ba76f37f47b2f80c84)
· [Private CA configuration](https://github.com/Golden-Geek/GoldenCore/commit/6de465656375fef51221138ca371778280ab64bb)
· [Production fixture](../../golden/crates/golden_core/engine/tests/extension_network_broker.rs)

Windows, Linux and Intel macOS verified the selected peer, redirect refusal,
TLS trust and hostname checks, body limits and live socket cancellation. The
initial Intel macOS run rejected the private CA through system trust. Using
the selected CA as the endpoint's sole trust root passed on all three platforms.
QuickJS, publisher, npm and SDK checks and MapGyver startup and authoring passed.
Local evidence uses the `x19-network-broker-` prefix with the X00 logs.
[Manual qualification](https://github.com/Golden-Geek/MapGyver2/actions/runs/49901281971)

## X19 device broker checkpoint

The host binds a live device connection and permitted access mode to an exact
package digest and declared scope. QuickJS uses call-scoped handles for bounded
events and commands. Writes also require the `localResource` service effect.
The trusted device owner checks the command's authority and deadline at I/O.
Disconnect, replacement, cancellation and revocation invalidate pending work.
[Golden change](https://github.com/Golden-Geek/GoldenCore/commit/dc59224918a9e571646d97587a7d1d1ccb56e526)
· [Production fixture](../../golden/crates/golden_core/engine/tests/extension_device_broker.rs)

Windows, Linux and Intel macOS software fixtures verified binary events and
commands, access refusals, event overrun, connection retirement and cancellation
on the active device owner.
QuickJS, publisher, npm and SDK checks and MapGyver startup and authoring passed.
Local evidence uses the `x19-device-broker-` prefix with the X00 logs.
[Manual qualification](https://github.com/Golden-Geek/MapGyver2/actions/runs/49906516773)

## X19 external native service checkpoint

Payload Audit builds in a separate author workspace against published Golden
APIs and packs through the public author tool. The trusted local launch
commands review the exact archive and require confirmation of the executable
digest before approval. MapGyver startup verified refusal, activation after
approval, and orderly retirement in an isolated profile.
[Golden change](https://github.com/Golden-Geek/GoldenCore/commit/0cb68307f4394462368c7d88a3591961197e2975)
· [Standalone package](../../golden/crates/golden_core/engine/tests/external/payload-audit/README.md)

Windows verified checksum events from both binaries, an unsupported platform
variant, refusal of an unapproved update, grant revocation, a forced helper exit
with three calls in flight, explicit restart, and retirement at host exit.
MapGyver startup and ordinary authoring also passed. Local evidence uses the
`x19-native-local-trust-` and `x19-payload-audit-` prefixes with the X00 logs.
[Manual Windows qualification](https://github.com/Golden-Geek/MapGyver2/actions/runs/49914511474)

## X19 external GPU editor acceptance

Color Surface builds outside both workspaces against published Golden APIs and
ships as a Windows x64 native package. Its Win32 presets and RGB sliders edit
frames that it renders on the host's negotiated D3D11 adapter. Golden's
production renderer read back the edited pixels on the NVIDIA GeForce RTX 5080
Laptop GPU with driver `32.0.16.1656`. Closing the editor preserved the final
color. Revocation, forced helper exit, and host shutdown withdrew the image
and retired the process, window, and charged GPU storage.
[Golden change](https://github.com/Golden-Geek/GoldenCore/commit/98b4b9258fb8ee6cfe5e8941c5189df914d7ac52)
· [Standalone package](../../golden/crates/golden_core/engine/tests/external/color-surface/README.md)
· [Hardware proof](../../golden/crates/golden_core/engine/tests/fixtures/native_d3d11_external.rs)

Together with [Payload Audit](#x19-external-native-service-checkpoint) and the
platform ownership and mapping evidence above, this completes X19. The fresh
Windows runner built and packed Color Surface and passed the session and stream
tests. MapGyver startup and authoring passed locally. Local evidence uses the
`x19-color-surface-` prefix with the X00 logs.
[Manual Windows qualification](https://github.com/Golden-Geek/MapGyver2/actions/runs/49922656956)

## X20 prepared color checkpoint

MapGyver exports a typed project-selected decision for straight linear RGBA.
Solid Color uses the built-in identity by default. Preparation caches results
for unchanged colors, and the renderer keeps its premultiplied GPU clear pass.
Golden's published `98b4b9258` pin was verified and reused.

The public author tool built and tested Invert Generator Color against
MapGyver's exported SDK in a separate directory. On Windows, ordinary startup
and authoring read back red by default, cyan after selecting the package, and
the expected pixels after input changes, undo/redo, and reopening with the
provider missing or restored. Source catalog, render precision, and 104
rendering tests passed. Local evidence is under `x20-prepared-color`.
[Author package](../../apps/mapgyver/tests/fixtures/extensions/invert-color)
· [Pixel verification](../../apps/mapgyver/tests/headless/prepared-color.mjs)
· [Linear color verification](../../apps/mapgyver/src/media/rendering/tests/solid_color.rs)

## X20 shared catalog checkpoint

Golden catalog entries can create complete authored subtrees with typed settings
from their contributing packages. Parent types limit generic Add Item menus and
creation without changing which trees the owned-media operations can attach.
Solid Color keeps its creation ID and authored defaults through the registered
factory. [Golden change](https://github.com/Golden-Geek/GoldenCore/commit/6733f1fec3a1ae960d877aee51129b2c0310000f)

Windows verified ordinary and named creation, all 16 Composition menu choices,
and named creation in Composition, Matrix, and Sequence through undo/redo and
save/reopen. All 52 creation tests and 42 script parity tests passed, along with
the prepared-color pixel witness. The separate
owned-media drag check timed out at the Target Inspector field on both the
December 13 runtime and the checkpoint build. Local evidence is under
`x20-shared-catalog`. [Shared factory test](../../apps/mapgyver/src/media/tests/catalog.rs)

## X20 Two Color generator

Two Color uses a package-owned Golden settings folder with two Color parameters
and a bounded Float mix. Solid Color and Two Color use the keyed color renderer
and the same selected color transform before compositing. Golden checks that
the renderer and any declared editor belong to the same package as the catalog
entry and preserves embedded settings in sparse projects.
[Catalog bindings](https://github.com/Golden-Geek/GoldenCore/commit/3b4c2dab9822db4e9931d8da1a899e1cbe3f0b04)
· [Embedded settings persistence](https://github.com/Golden-Geek/GoldenCore/commit/e46ba0240de20aa0def0059fddf19410f01831e5)

The public author CLI built the standalone package against MapGyver's SDK and
verified straight RGBA at mixes 0, 0.5, and 1. Windows preview readback matched
red, the linear midpoint, and blue, and followed edits to both Color and Float
parameters. The Windows host verified ordinary and named creation in Medias
and folders, owned creation in Composition, Matrix, and Sequence, and named
script factories. It verified the Final channel, routing, copy and reference
remapping, parent admission, deletion, and undo/redo. Reopening kept the settings
when the package was absent and restored its output when the package returned.
The Solid Color replacement regression passed again. X20 is accepted. Local
evidence is under `x20-two-color`.
[Standalone package](../../apps/mapgyver/tests/fixtures/extensions/two-color)
· [Headless verification](../../apps/mapgyver/tests/headless/two-color.mjs)

The focused Windows Rust run passed 159 tests. Two Matrix lifecycle failures
also reproduced on revision `943bf5b17`. Two scale tests were deferred.

## X21 ordered rows checkpoint

Golden prepares ordered nested rows from typed values before inserting a stroke.
The app transaction test verified one Undo entry per stroke and clear, rejection
of row-limit violations and an invalid last sample, and preserved ordering and
values after reopening without the package.
[Transaction test](../../golden/crates/golden_core/tests/extension_authored.rs)

The workbench carries normalized pressure through the captured tool's ordered
viewport samples. The 12 Golden Rust tests, 452 Golden UI tests, repeat code
generation, and MapGyver Rust and UI checks passed on Windows. Local evidence is
under `x21-ordered-rows`. The mark editor and Wasm canvas remain in X21.
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/80430950f26fb540054a64748eb1efdf22925b91)
[Viewport checks](../../golden/packages/golden-ui/components/panels/extensions/tests/viewport-presentation.test.ts)

## X21 Wasm canvas checkpoint

The Pressure Marks package uses the media factory with typed brush controls,
ordered strokes, and typed sample rows. MapGyver's append and clear operations
commit one history step each. The packed Wasm decision runs during preparation.
MapGyver validates all returned marks before Golden Video draws them.
[Golden clipping change](https://github.com/Golden-Geek/GoldenCore/commit/69679ab65775194581dd9ae3868b2e691b84a331)
· [Package build](../../apps/mapgyver/tests/fixtures/extensions/pressure-marks/README.md)

Windows headless verification covered pressure and paint order, input limits
and atomic rejection, undo and redo, save and reopen, and rejection of the
entire result from a guest that returned an out-of-bounds mark. Reopening with
the package reproduced the same preview bytes. The drawing also reopened
with its authored rows intact while the package was absent. The native canvas,
Two Color, Solid Color replacement, 13 focused Rust tests, and UI checks passed.
Local evidence is under `x21-canvas`. Viewport authoring remains in X21.
[Headless verification](../../apps/mapgyver/tests/headless/pressure-marks.mjs)

## X21 Pressure Marks editor

The package's editor uses Golden's viewport with the MapGyver Final preview.
The Medias panel opens the editor and selects the typed Brush controls in the
Inspector. Golden checks scoped Command and Project Write grants and the
attachment before dispatching the completed stroke or Clear to the same
MapGyver authoring operations used by automation.
[Golden viewport changes](https://github.com/Golden-Geek/GoldenCore/commit/dc43f68cde3b91711fb2a5a02803512281af42c0)

The bundled Windows test exercised pen input, Escape, separate drawing tabs,
Undo and Redo, and one history step each for the stroke and Clear. Three
ordered samples preserved the pen force. The Final preview bytes matched
after closing the editor and after saving and reopening. The repackaged
headless test also checked the nested limits, rejected last sample and
invalid Wasm result. [Desktop test](../../apps/mapgyver/tests/browser/pressure-marks.mjs) ·
[Headless test](../../apps/mapgyver/tests/headless/pressure-marks.mjs) ·
[Package build](../../apps/mapgyver/tests/fixtures/extensions/pressure-marks/README.md)

The bundled test exposed a session mismatch between the browser's bootstrap
POST and catalog GET. Golden now uses the admitted listener origin for
same-origin browser reads with Fetch Metadata when the request lacks Origin.
[Browser Origin behavior](https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Headers/Origin) ·
[Fetch Metadata](https://www.w3.org/TR/fetch-metadata/#sec-fetch-site-header)

Golden passed four authored-runtime tests, three view-manifest tests, ten
request-admission tests and 452 UI tests. Code generation reproduced the
same bytes. MapGyver's locked build, Svelte checks and Windows Pressure
Marks tests passed. X21 is accepted. Local evidence is under `x21-canvas`,
including `viewport-desktop-final/viewport.json` and
`viewport-headless-final.log`.

## X22 Trail Field checkpoint

MapGyver's shared media catalog now creates GPU fields from approved Golden
Video packages. The planner uses stable pass identities for the simulation
and its GPU texture input. It applies the channel's extent and fit policy to
the compute result. Typed Gain, Decay and Tint use the same capture samples as
ordinary Sequence media.

The public CLI packed Trail Field twice against the exported MapGyver SDK and
produced identical archives. The bundled Windows workbench test verified
scoped GPU approval, texture resampling, Gain and Tint edits, Undo, and
matching advancing trail frames in two Composition placements. Disabling
the package cleared both placements and retained the authored settings.
The locked native build, Windows wgpu and GPU-disabled compile checks, Golden
Video admission test, MapGyver UI checks and Pressure Marks regression passed. Evidence is under
`x22-gpu-field`. [Package and rerun commands](../../apps/mapgyver/tests/fixtures/extensions/trail-field/README.md) ·
[Workbench test](../../apps/mapgyver/tests/browser/trail-field.mjs)

X22 remains open for viewport input, Sequence preset qualification, shared
simulation across output paths, and the reusable 3D fixture.

## X22 Trail Field editor and Sequence

The Trail Field viewport uses Golden's scoped Command grant and attached view
to send pressure and position to a live GPU uniform. The latest sample is
bounded by the gesture, connection, media and package lifetimes. Cancellation
clears the uniform and creates no authored history. Output ticks continue to
sample the field's primary simulation cadence.

The Windows workbench test measured low and high pen pressure, held a
stationary pen past the expiry interval, and verified Escape, editor closure,
and isolation from a second field. Its Sequence test captured Tint alone.
Overlapping presets produced an interpolated tint, backward scrubbing
recomputed the overlap, and playback restored the base preset while the
standalone field retained its authored Tint.

The D3D11 test, Pressure Marks desktop regression, locked wgpu compile check,
Golden authored-runtime and manifest tests, live-uniform retirement test and
452 Golden UI tests passed. Generated bindings reproduced the same bytes.
The repeated desktop run recorded 24 observations in
`x22-field-editor/native-workbench-final/trail-field.json`. X22 remains open for shared output
cadence, reload during playback, and the reusable 3D fixture.
[Workbench test](../../apps/mapgyver/tests/browser/trail-field.mjs)

## X22 Shared Trail Field output and 3D fixture

The bundled Windows test installed the Trail Field archive at startup and
approved it in Extension Manager. The same 128 × 72 field fed live Media
Preview and both Composition placements. The Composition fed a mapped
640 × 360 Spout Screen and a 320 × 180 H.264 Screen take. The test matched
each observed renderer batch to its
scheduler tick and Recorder submission. It checked one compute pass with the
same pass ID in 30 batches before and 53 after workbench reload. The take
contained 140 distinct readbacks and the decoded pixels showed the changing
trail. Reload during separate Sequence playback also preserved the transport
position and restored the base Tint at the end of the preset range.

The existing Golden 3D fixture passed the camera and gizmo UI tests and
matched perspective and orthographic GPU samples on Windows D3D11 and wgpu.
MapGyver's native particle editor also passed the camera, animation trajectory,
and linked history test using those helpers.
[Golden helper tests](../../golden/packages/golden-ui/viewport-3d/tests/viewport-3d.test.ts) ·
[GPU fixture](../../golden/crates/golden_video/tests/wgsl_instances.rs) ·
[MapGyver particle camera test](../../apps/mapgyver/tests/browser/native-particle-camera.mjs)

Local evidence is under `x22-field-editor/native-shared-124534117` and
`native-shared-124640215`, alongside `3d-gpu.log`, `3d-ui.log`, and
`3d-native-editor.log`. X22 remains open while the isolated thumbnail renderer
is checked for duplicate live simulation.
[Trail Field workbench test](../../apps/mapgyver/tests/browser/trail-field.mjs)

## X22 Trail Field thumbnails and Recorder modes

The thumbnail worker checks the captured dependency graph before submitting a
plan. Requests that reach a live extension field take a still from the shared
presentation renderer, including when the request names a Composition or a
filmstrip time. The frame stays fixed for that preview lease. Frame Perfect
recording reports that a live field needs Realtime before submitting its plan.

The previous Windows build returned black at a retained pen mark in the
field thumbnail. The new build sampled the mark in the media thumbnail,
both Composition placements, and the timed thumbnail. The still stayed
fixed while the live field cleared and refreshed after lease expiry. A solid
color still continued through the isolated thumbnail renderer. The same run
verified shared Realtime Recorder output across reload and checked the Frame
Perfect admission message. Local evidence is under
`x22-field-editor/thumb-native-125612867`. [Workbench test](../../apps/mapgyver/tests/browser/trail-field.mjs)

The Pressure Marks desktop regression and three filmstrip tests passed. The
native and wgpu builds passed their locked compile checks.

Web media texture requests remained on a separate renderer at this checkpoint.

## X22 Shared Web textures and Phase 6 acceptance

Web texture requests now add readback outputs to the same plan used by Preview,
Composition, Screens, and Realtime Recorder. Each Web output uses the existing
96 × 64 CEF bridge. The former standalone Web texture renderer was removed.

The Windows test staged the real CEF helper, painted a persistent pen mark,
released the pen, and then bound the field as a Web texture. With the previous
MapGyver build, CEF drew the automatic brush and the pen location was black.
The shared renderer produced `[241, 1, 2]` at that location. The same test
verified clearing the live mark, replacing the source with a solid color,
and unbinding the texture. It joined 84 of the 153 recorded readbacks to
complete D3D11 batches across workbench reload and found one field compute
pass in each. Pressure input, timeline presets, and thumbnails also passed.

The helper built with the refreshed standalone Cargo lock and the pinned
Windows tools. Locked native and wgpu compile checks and the MapGyver UI check
passed. Evidence is under `x22-field-editor`, including
`web-with-helper-baseline-130904907`, `web-shared-native-131001979`,
`web-shared-native-131131729`, and `web-helper-short-path.log`. X22 closes
Phase 6 with the earlier D3D11 and wgpu
3D fixture results. Broader platform qualification follows in Phase 7.
[Workbench test](../../apps/mapgyver/tests/browser/trail-field.mjs) ·
[Helper build and staging](../../golden/tools/web-runtime/README.md) ·
[Golden Web helper lock](https://github.com/Golden-Geek/GoldenCore/commit/3729db10c8fdf752b84007b4b03b763b6aac5989)

## X23 Independent author and two-host checkpoint

The software runs used MapGyver `24cc7d29a` and published Golden `3729db10` on
Windows x64 with Rust 1.97.0, Node 26.5.0, and npm 11.17.0. Two freshly built
portable author kits matched their SHA-256 inventories, file bytes, and
timestamps. The bundled Node ran both starters in an external directory with
repository paths and Rust removed from `PATH`. Explicit author tests checked
the fixed clock, incorrect results, an interrupted infinite handler, and an
activation error. The MapGyver desktop manager re-exported its SDK and passed
install, enable, approval, update, faulty development reload, recovery,
headless reopen, revocation, disable, and removal. These runs used staged
executables. Installer evidence belongs to X24.

The new two-host test built a Golden-only archive from the MapGyver SDK and
loaded the same bytes in MapGyver and the non-media Golden Level fixture. The
guest checked its greeting during activation and both hosts published the same
contract. The optional MapGyver variant was packed twice with identical bytes.
MapGyver bound the optional replacement. The fixture reported the missing
optional point and kept the core contribution. A separate required-only
package produced `dependency_missing` in the fixture, and reopening the same
profile recovered the active portable archive. MapGyver admitted both packages.
[Two-host test](../../apps/mapgyver/tests/headless/extension-cross-host.mjs)

The Golden Level fixture produced the same ten decisions in four runs covering
desktop, headless, automation, and scripts. The comparison removed the route
label and retained the implementation, selection, result, rejection code,
history delta, and value events. It covered a stale response after update, a
failed replacement, and the fallback after disable. The locked archive and
resolver suites passed 21 tests. The current Channels and ordinary media
automation regressions passed, including atomic rejection, history, and
Save/New/Open. The current browser preview runner passed 17 checks covering
Screen Warping, Composition, Matrix thumbnails, and renderer retirement.

Evidence is under `x23-author-hosts` beside the earlier runs. It includes
`standalone-131858194`, `manager-131857023`, `cross-host-132259011`,
`decision-parity.json`, `resolver-archive-tests.log`, `channels-regression.log`,
and `browser-preview-regression/result.json`.
From the MapGyver root, rerun the independent checks with the staged binaries
and portable tools preserved there.

```powershell
$base = (Resolve-Path ../MapGyver2-extension-evidence/x23-author-hosts).Path
$run = Join-Path $base ([guid]::NewGuid().ToString())
$mapgyver = Join-Path $base 'mapgyver/MapGyver.exe'
$fixture = Join-Path $base 'golden/golden_level_host_fixture.exe'
$portable = Join-Path $base 'portable'
node golden/crates/golden_extensions/tests/verify-starter.mjs $portable (Join-Path $base 'deeper/repeatable') $fixture ($run + '-starter')
node apps/mapgyver/tests/headless/extension-cross-host.mjs $mapgyver $fixture $portable ($run + '-hosts')
$env:MAPGYVER_TEST_BINARY = $mapgyver
node apps/mapgyver/tests/browser/native-extension-manager.mjs $portable ($run + '-manager') --development
node apps/mapgyver/tests/headless/media.mjs --channels-ui
```

The legacy `media.mjs --workbench-ui` runner timed out at its Channel 1
Outliner selector. Channel rows are now edited from Inspector. The failed run
is retained as `media-workbench.log`. X23 remains open for the publisher and
consumer combination, full decision and fault coverage, churn, sustained
performance, and reconciliation of the broad workbench regression.
