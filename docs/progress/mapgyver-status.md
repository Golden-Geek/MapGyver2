# MapGyver status

Updated 13 December 2026. Progress is based on accepted gates.

| Scope | Progress | Accepted |
| --- | --- | --- |
| Overall delivery | `████████░░` **86%** | 134 / 156 gates |
| Phase completion | `████░░░░░░` **43%** | 9 / 21 phases |
| Media Extension SDK · M20 | `████████░░` **80%** | 4 / 5 gates |
| Editor and Screen feedback · M14 | `███████░░░` **70%** | 7 / 10 gates |
| Cross-platform delivery · M19 | `██░░░░░░░░` **17%** | 1 / 6 gates |
| Final Windows qualification · M09 | `░░░░░░░░░░` **0%** | 0 / 1 gate |

## Past

Completed phases and acceptance evidence are in the qualification ledger. The December delivery
notes preserve the feature and release history. [Qualification ledger](mapgyver-ledger.md) ·
[December delivery notes](mapgyver-delivery-2026-12-12.md) ·
[Beta 12 release notes](../../apps/mapgyver/releases/1.0.0b12.md)

## Current

### Media Extension SDK

Drawing and Slime install from Golden archives. Windows D3D11 and Linux wgpu
passed Add Media, pressure authoring, duplication, undo and redo, save and reopen,
and editor, Preview, Composition and mapped Screen pixels. The editors show
host-rendered frames beneath the live brush overlay.
[Qualification evidence](mapgyver-ledger.md#m20-media-extension-sdk)

One render plan now supports native and browser previews alongside a recording.
The shared-plan test keeps one Slime compute pass as consumers join and leave.
Golden readbacks identify the GPU submission that produced each frame.
[Shared plan and readback checks](mapgyver-ledger.md#m20-media-extension-sdk)

The first Windows D3D11 Screen runs accepted 60 frames per second at 1080p.
GPU frame time at p95 was **0.41 ms** for Drawing and **0.21 ms** for Slime
on the RTX 5080 Laptop GPU. [Screen baseline](evidence/mapgyver-m20-screen-baseline.json)

Portable Preview and Recorder now share the live renderer. Linux wgpu recorded
the already-advanced Slime field from both the Screen and direct Media tracks.
The same checks passed with a desktop Screen window open under Xvfb. Changing
take resolution worked, and an explicit time reset restored the seed in both
Preview and the recording. [Recorder test](../../apps/mapgyver/tests/headless/recorder-slime.mjs)

On Windows D3D11, browser Preview can join a running Spout Screen and read the
Slime state the Screen already advanced. Golden's native attachment check confirms
that a new readback can join the same GPU submission as its peer without replacing
the device or clock. [Windows Preview test](../../apps/mapgyver/tests/headless/recorder-slime.mjs)

Windows Recorder now uses the same live D3D11 renderer as Screen and Preview.
The desktop Spout and headless tests recorded the already-advanced Slime state
from both the Screen and direct Media tracks. A resized take restored the seed
after an explicit reset. Linux wgpu passed the same checks in the headless and
X11 desktop hosts. [Shared recording test](../../apps/mapgyver/tests/headless/recorder-slime.mjs)

- [ ] Verify shared Screen, Preview and Recorder submissions during a sustained Windows take.
- [ ] Verify device recovery and representative native desktop editing on Windows and a portable platform.

### Windows Screen rendering

- [ ] Bring sustained 4× anti-aliasing into budget on NVIDIA 4K and Intel 1080p and 4K. [Timing evidence](mapgyver-m14-antialiasing.md)

## Next

- [ ] Measure Drawing and Slime at 1080p60. Compare SDK and direct GPU submission using the same workload and adapter.
- [ ] Finish Sequence and Web Media qualification. Verify published Web runtimes and native macOS and Linux playback. [Sequence](mapgyver-ledger.md#sequence-media) · [Web Media](mapgyver-ledger.md#web-media)
- [ ] Qualify sustained Video, Recorder and solid particle throughput. Verify Shared Texture recovery, Video overlap on device loss, and physical audio routing and reconnect.
- [ ] Run controlled Windows desktop checks for physical pointer input, Explorer drops, native New and external-display defaults, cadence and reconnect.
- [ ] Verify physical display output on macOS, Linux and Raspberry Pi. Finish interactive Windows ARM64 authoring, Media Preview and output recovery.
- [ ] Qualify NDI with an independent LAN peer and clean install, ShaderToy with a live API key, and signed desktop updates.
- [ ] Resolve the 32-bit App Control retirement case and reconcile the retained Video, Matrix and tool fixtures before the final Windows app and installer regression.

[Implementation plan](../plan/MapGyver_Implementation_Plan.md) · [Remaining gates and return conditions](mapgyver-ledger.md#execution-board-and-return-queue)
