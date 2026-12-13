# Drawing Media

Drawing is an installable MapGyver example. Its panel captures pen pressure and gives
a mouse constant pressure. Each stroke stores its size, linear color, wetness, and
ordered position and pressure samples in Golden parameters. Undo removes one stroke.
MapGyver replays the saved data through Golden Video's canvas at the Final channel's
resolution. Preview, Composition and Screens can consume that channel with the
editor closed.

Install `drawing.golden-extension` from **File → Manage Extensions** and
restart MapGyver. Then choose **Add Media → Extensions → Drawing** and use
the Open Editor icon on the Drawing row. Brush settings appear in the editor
and in the main Inspector. The editor shows the rendered drawing beneath your
current gesture. With Drawing selected, **Drawing → Clear drawing** removes all
strokes in one undoable edit.

To build the archive from the workspace root with the pinned Node and Cargo tools:

```sh
npm ci
node apps/mapgyver/examples/extensions/drawing/build.mjs target/drawing-extension
cargo run --locked --manifest-path golden/Cargo.toml -p golden_extensions --bin golden_extension -- pack target/drawing-extension target/drawing.golden-extension
```

The package uses the public Golden panel and record APIs. Its WebAssembly
operation reads X, Y, and pressure from each sample and computes the palette,
opacity and geometry of the canvas commands. X and Y are normalized to the
whole image. Brush radius is a fraction of the shorter image edge. Wetness
changes feathering and coverage. The SDK includes the built WASM module and
its Rust source for authors who want to change the brush model.

A Drawing can produce up to 8,192 canvas commands. The project preserves the
authored strokes if the canvas exceeds the renderer's work budget.
