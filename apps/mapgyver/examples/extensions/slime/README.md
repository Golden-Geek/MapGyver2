# Slime Media

Slime is an installable GPU simulation. Agents follow a trail, deposit material,
and leave patterns as the field diffuses and decays. Paint seed strokes with a
mouse or pen in **Slime Editor**. The simulation runs beneath the live brush
overlay. The same Final channel is available in **Media Preview**, Composition,
and Screens. You can close the editor while the output runs.

From the workspace root with the pinned Node and Cargo tools installed:

```sh
npm ci
node apps/mapgyver/examples/extensions/slime/build.mjs target/slime-extension
cargo run --locked --manifest-path golden/Cargo.toml -p golden_extensions --bin golden_extension -- pack target/slime-extension target/slime.golden-extension
MapGyver --install-extension target/slime.golden-extension
```

Launch MapGyver and choose **Slime** in **Add Media**. Adjust **Speed**,
**Sensing distance**, and **Decay** in steps per tick, field pixels, and fraction
lost per tick respectively. **Pause** holds the field while you paint. Each stroke
is a single undoable edit. Editing seed strokes restarts the simulation. Reopening
the project rebuilds the field from the saved strokes and settings.

The package declares 16,384 agents and a 512 × 288 simulation field. MapGyver
resamples the field to the Final channel's configured resolution. Slime admits 32
strokes with up to 256 samples per stroke and resamples those records into up to 96
seed segments for the GPU reset.

## Compute renderer

The `mapgyver.media.compute` capability accepts package-provided WGSL on MapGyver
builds with Golden Video compute support. The `compute` renderer's `layout`
declares the shader asset, indexed resources, ordered `reset` and `step`
dispatches, and the index of its color `output`. Each dispatch specifies
group-zero binding numbers and the resource index at each slot. Both phases
must write the output using linear premultiplied RGBA. Golden validates shader
binding layouts, dispatch sizes, and memory use before allocation. MapGyver
advances the step passes on its primary renderer clock. Screen, Preview and
Recorder sample the current field at their configured output rates.

Each `uniforms` entry maps a buffer resource to ordered Golden parameter
paths. Float, Int, and Bool values occupy one 32-bit word each. Bool values are
0 or 1. Remaining words are zero. Optional `paused` points to a Bool.
Optional `seedStrokes` binds a collection of Float radii and ordered Vec3
position and pressure samples to a uniform buffer. The buffer starts with a
16-byte header whose first float records the segment count. Each segment contains
two `vec4f` endpoints with normalized X and Y, pressure-scaled radius, and
strength. Changing the packed seed data requests a reset.

See the [package manifest](extension.json) and [WGSL passes](slime.wgsl).
