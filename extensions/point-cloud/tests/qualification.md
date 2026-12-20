# Native scene qualification, 20 December 2026

The Windows debug build used native D3D11 on an NVIDIA GeForce RTX 5080 Laptop GPU. Both packages ran in fresh profiles on the same host executable. The host test is [sprite-scenes.mjs](../../../apps/mapgyver/tests/browser/sprite-scenes.mjs). It uses the product test harness for setup, UI input, snapshot assertions and preview readback. The installed package uses the scene contract directly.

| Artifact | SHA-256 |
| --- | --- |
| MapGyver.exe | `ae8999466d7671557519e77dbb0c6451065ba3a2016c27f50302177bdb50fe93` |
| Point Cloud 0.4.0 | `14805059cf5576e089f65fee77223c41e1328a0b9d844f7a1490f3004cd3c102` |
| Helix 1.0.0 | `7a62ffde467382d93f68afc154c2e843a4c417a860275057ab12e3077b4d8240` |

## Camera timing

The native test opened the existing Media Preview after editing in the shared viewport. It moved the camera for eight seconds with a sinusoidal GLSL deformation, an 800,000-point budget and a 1920 x 1080 output. The interval covers 7.5 to 0.5 seconds before the last presentation. Each accepted window delivery in that interval had a distinct matching full-resolution GPU procedure draw. The editor uses a separate 30 Hz draft target.

| Data | Total points | Draft | Eye edits | Matched draws | FPS | p95 interval | Longest interval |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Katabasis | 1,269,159,319 | 60,000 | 328 | 419 / 419 | 59.98 | 19.16 ms | 19.75 ms |
| Paris | 286,193,640 | 60,000 | 327 | 420 / 420 | 60.00 | 19.17 ms | 19.70 ms |

These numbers measure native preview delivery on one laptop. Camera input, out-of-core selection updates and physical display refresh can run at different rates. All recorded output events were accepted. Draft shows the configured count from a 131,072-point sample. Other GPUs, long sessions and larger blur radii remain unqualified.

Set `SCENE_TIMING=1` and follow the [native check](../README.md#building-and-testing) with each metadata path and a fresh output directory. Optional `SCENE_CAPTURE=1` uses windows-capture and OpenCV to capture the test process window with its GPU surfaces. The archived local evidence uses the directory names `controls-kata` and `controls-paris4`.

## Authoring and conversion

- Opened the 3D Editor from the media row, chose Top, framed Cloud and dragged Move, Rotate and Scale handles. Verified the three authored vectors and camera keyboard movement. The outliner showed only Cloud and Output Camera before creation, then an individual Custom row. All three labels aligned within one pixel. The radius handle appeared for a local modifier.
- With `SCENE_PREVIEW=1`, reduced the draft from 60,000 to 1,500 points and raised the preview diameter from 2.5 to 6 pixels. The two output JPEGs were identical. Framed the scan again after selecting cm and restored m.
- With `SCENE_MODIFIERS=1`, created Wave, Attraction, Vortex, Scatter and Noise. Both Perlin and Curl produced output. Ctrl-click added a third native key to the Golden Falloff Curve. A time-driven custom color stayed fixed at zero speed and resumed motion at negative speed.
- Switched to orthographic with focus blur and confirmed a different nonempty image. Applied a green GLSL override, submitted invalid GLSL and verified an error with the green output retained. Corrected the shader and verified a global custom modifier turned the output red.
- The [independent helix](../../../apps/mapgyver/tests/fixtures/extensions/helix) requested only GPU access. Its 4,096 generated sprites rendered on the same host and changing Width changed the image.
- [Decoder tests](decoder.mjs) exercised source dimensions, indexing, clipping and selection with LAS, LAZ, E57, ASCII and binary PLY, ASCII and binary PCD, PTS, CSV and XYZ. The center grid patch retained all sampled points after a 0.67 radian turn toward the edge. A 0.08 radian turn with a 180,000-point cap retained the original birth times for 100% of Katabasis and 97.31% of Paris samples. These are specific camera paths. A finite budget still trades detail between blocks.
- The native XYZ run with `SCENE_OPTICS=1` on the generated 110,000-point grid measured mean green values of 37.93 at baseline, 29.77 with defocus, 37.93 after disabling Depth of Field, 18.40 for near fade, 15.30 for far fade and 6.35 with Far Size enabled. A fully clipped frame was black. After reopening the range, brightness rose from 18.29 during staggered reveal to 37.28. Set `SCENE_XYZ` when running decoder.mjs to produce the input.
- With `SCENE_ROWS=1`, the native 70,000-point E57 run chained two custom modifiers. The first used a three-key native Golden curve. Switching off a flat zero curve immediately restored smoothstep. Re-enabling it restored the original gray points. Full influence made them red and the second modifier swapped red and blue. Saving and reopening preserved both row UUIDs in order, the enabled curve with all three key values and the blue output.
- The [native particle camera regression](../../../apps/mapgyver/tests/browser/native-particle-camera.mjs), 26 particle geometry, pass analysis and population tests, Svelte diagnostics, the 96-parameter schema check, 16 Golden contract and authored-tree tests, repeatable Golden code generation, Cargo formatting and the locked host and guest builds passed.
