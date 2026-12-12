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

Drawing and Slime passed packaged authoring, pressure input, undo, duplication,
reload, and mapped Screen previews in the Windows WebView2 workbench and the
Linux desktop host with wgpu. D3D11 recovered compute and both readbacks after
an injected loss. [Qualification ledger](mapgyver-ledger.md#m20-media-extension-sdk)

At 1080p60, Drawing GPU p95 was **0.36 ms SDK / 0.38 ms direct** and Slime was
**0.16 ms / 0.16 ms** for the same Screen plans. With the Window, Browser Preview
and Recorder attached, all accepted outputs used matching GPU submissions.
Slime's encoded take reported 42 repeats. [Timing evidence](evidence/mapgyver-m20-1080p60.json)

- [ ] Keep the simulation step count unchanged when a live Screen gains Preview or Recorder consumers at different frame rates.

### Windows Screen rendering

- [ ] Bring sustained 4× anti-aliasing into budget on NVIDIA 4K and Intel 1080p and 4K. [Timing evidence](mapgyver-m14-antialiasing.md)

## Next

- [ ] Finish Sequence and Web Media qualification. Verify published Web runtimes and native macOS and Linux playback. [Sequence](mapgyver-ledger.md#sequence-media) · [Web Media](mapgyver-ledger.md#web-media)
- [ ] Qualify sustained Video, Recorder and solid particle throughput. Verify Shared Texture recovery, Video overlap on device loss, and physical audio routing and reconnect.
- [ ] Run controlled Windows desktop checks for physical pointer input, Explorer drops, native New and external-display defaults, cadence and reconnect.
- [ ] Verify physical display output on macOS, Linux and Raspberry Pi. Finish interactive Windows ARM64 authoring, Media Preview and output recovery.
- [ ] Qualify NDI with an independent LAN peer and clean install, ShaderToy with a live API key, and signed desktop updates.
- [ ] Resolve the 32-bit App Control retirement case and reconcile the retained Video, Matrix and tool fixtures before the final Windows app and installer regression.

[Implementation plan](../plan/MapGyver_Implementation_Plan.md) · [Remaining gates and return conditions](mapgyver-ledger.md#execution-board-and-return-queue)
