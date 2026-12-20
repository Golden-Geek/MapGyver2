# Pressure Marks

Export the SDK from the MapGyver build under test. Build `guest.rs` and
`invalid-guest.rs` in separate directories. In each guest directory use the
SDK's `wasm_guest_Cargo.toml` as `Cargo.toml` and copy in `wasm_guest.rs`. Name
the selected guest source `guest.rs`.

```sh
cargo generate-lockfile --offline
cargo build --locked --offline --release --target wasm32-unknown-unknown
```

In separate package directories, put each resulting Wasm file beside copies of
`extension.ts` and `editor.ts` and name the file `render.wasm`. Pack both directories against
the exported host SDK.

```sh
golden_extension pack ./valid --host ./host-sdk/sdk.json --out ./pressure-marks.golden-extension
golden_extension pack ./invalid-output --host ./host-sdk/sdk.json --out ./pressure-marks-invalid.golden-extension
```

To qualify a second package against the same executable, use
[`chalk-dots`](../chalk-dots/) as an independent author directory. Build its
`guest.rs` using the same SDK template and put the resulting binary beside its
`extension.ts` and `editor.ts` as `chalk.wasm`. Pack it with the same author
tool and `--host` export.

From the MapGyver workspace, set `MAPGYVER_TEST_BINARY` to the app executable.
Use `MAPGYVER_TEST_FFMPEG` to select an FFmpeg build with rawvideo output when
one is outside `PATH`. Pass both archives and a fresh evidence directory to the
headless test.

```sh
node apps/mapgyver/tests/headless/pressure-marks.mjs pressure-marks.golden-extension pressure-marks-invalid.golden-extension ./evidence chalk-dots.golden-extension
```

The desktop test uses the bundled Windows workbench and approves the editor's
scoped Command and Project Write permissions in Extension Manager. It draws
with a simulated pen, checks the authored pressure samples, and verifies Clear,
Undo, and the same preview after closing the editor and reopening the project.

```sh
node apps/mapgyver/tests/browser/pressure-marks.mjs pressure-marks.golden-extension ./desktop-evidence chalk-dots.golden-extension
```

Omit the final archive argument to exercise Pressure Marks by itself.
