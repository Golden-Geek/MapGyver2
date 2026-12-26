# Previs qualification

[Previs](https://github.com/Golden-Geek/Previs) is an independently installable procedural 3D media extension for MapGyver. Use the extension repository for authoring and package development, and the [media extension guide](../reference/media-extensions.md) for the host contracts.

## Phase 4 evidence

The installed Windows workbench test creates Previs media and timed cues, generates and reviews a draft, and verifies that applying the typed result supports undo and redo. The host checks snapshot freshness before staging and applying the draft. The same host exercised an independent Enamel package and its field-of-view edit. [Installed workbench test](https://github.com/Golden-Geek/Previs/blob/c7d11fc0eeeaed76e535d5612ed913b9109634d0/tests/workbench.mjs)

## 23 December 2026 · ARMv7 default graphics and recording

Previs 0.28.0 passed installed workbench checks and the synchronized Color and Depth Recorder comparison on Windows x64, Windows ARM64, Ubuntu amd64, Debian arm64, Intel macOS and Apple Silicon. Each target matched all 60 Color and Depth reference pairs. [Integrated installer results](https://github.com/Golden-Geek/MapGyver2/actions/runs/51180699438)

The Debian armhf installer completed the same qualification in a full-system Debian 13 guest. With software OpenGL, the Recorder produced 60 synchronized 1920 × 720 frame pairs without repeats or discarded frames. All decoded pixels and presentation timestamps matched the independent references. [ARMv7 installer run](https://github.com/Golden-Geek/MapGyver2/actions/runs/51185232315)

## Run qualification

Use `platform=extension-previs` in the [manual qualification workflow](../../.github/workflows/mapgyver-qualification.yml). For installed local checks, put FFmpeg and ffprobe on PATH and set `MAPGYVER_TEST_BINARY` to the installed host executable. Give each check its own output directory under the ignored `docs/progress/evidence/` directory.

```sh
node extensions/previs/tests/portable.mjs docs/progress/evidence/previs-playback
node extensions/previs/tests/recorder.mjs docs/progress/evidence/previs-recording --headless --smoke
```
