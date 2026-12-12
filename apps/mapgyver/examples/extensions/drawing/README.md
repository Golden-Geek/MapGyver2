# Drawing Media

Drawing is an installable MapGyver example. Its panel captures pen pressure and gives
a mouse constant pressure. Each stroke stores its size, linear color, wetness, and
ordered position and pressure samples in Golden parameters. Undo removes one stroke.
MapGyver replays the saved data through Golden Video's canvas at the Final channel's
resolution. Preview, Composition and Screens can consume that channel with the
editor closed.

From the workspace root with the pinned Node and Cargo tools installed:

```sh
npm ci
node apps/mapgyver/examples/extensions/drawing/build.mjs target/drawing-extension
cargo run --locked --manifest-path golden/Cargo.toml -p golden_extensions --bin golden_extension -- pack target/drawing-extension target/drawing.golden-extension
MapGyver --install-extension target/drawing.golden-extension
```

Launch MapGyver, choose **Drawing** from **Add Media**, and open **Drawing Editor**
from the Drawing row. The editor shows the rendered drawing beneath your current
gesture. The same Final channel is available in **Media Preview**.

The package uses the public Golden panel and record APIs and declares the MapGyver
`canvasStrokes` renderer. The renderer reads X, Y, and pressure from a Vec3 parameter
on each sample. X and Y are normalized to the whole image. Brush radius is a fraction
of the shorter image edge. Wetness changes feathering and coverage.

A rendered Drawing admits up to 32,768 samples and 8,192 brush dabs. The project
preserves the authored strokes if the canvas exceeds rendered work limits.
