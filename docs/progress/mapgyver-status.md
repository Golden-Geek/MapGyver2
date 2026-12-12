# MapGyver status

Updated 12 December 2026. Progress is based on accepted gates.

| Scope | Progress | Accepted |
| --- | --- | --- |
| Overall delivery | `████████░░` **85%** | 133 / 156 gates |
| Phase completion | `████░░░░░░` **43%** | 9 / 21 phases |
| Media Extension SDK · M20 | `██████░░░░` **60%** | 3 / 5 gates |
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

Drawing is installable and uses Golden's typed stroke records and shared canvas.
Windows checks verified mouse and pen input, undo and redo, and Preview, Composition,
and mapped Screen pixels with the editor open and closed. Saved drawings replay after reload.
[Drawing package](../../apps/mapgyver/examples/extensions/drawing/README.md)

Slime installs from a Golden archive and runs package-provided WGSL on Windows D3D11.
Mouse and pen seeds, typed settings, undo and redo, simulation, and seed replay after
reload passed. Preview, Composition and mapped Screen pixels passed with the editor
open and closed. [Slime package](../../apps/mapgyver/examples/extensions/slime/README.md)

- [ ] Show host-rendered frames beneath the live gesture overlay in both editors.
- [ ] Qualify both packages on a portable runtime and finish mapped Screen and device recovery checks.

### Windows Screen rendering

- [ ] Bring sustained 4× anti-aliasing into budget on NVIDIA 4K and Intel 1080p and 4K. [Timing evidence](mapgyver-m14-antialiasing.md)

## Next

- [ ] Run Drawing and Slime at 1080p60. Compare SDK and direct GPU submission and verify that Preview and Recorder share the Screen's simulation tick.
- [ ] Finish Sequence and Web Media qualification. Verify published Web runtimes and native macOS and Linux playback. [Sequence](mapgyver-ledger.md#sequence-media) · [Web Media](mapgyver-ledger.md#web-media)
- [ ] Qualify sustained Video, Recorder and solid particle throughput. Verify Shared Texture recovery, Video overlap on device loss, and physical audio routing and reconnect.
- [ ] Run controlled Windows desktop checks for physical pointer input, Explorer drops, native New and external-display defaults, cadence and reconnect.
- [ ] Verify physical display output on macOS, Linux and Raspberry Pi. Finish interactive Windows ARM64 authoring, Media Preview and output recovery.
- [ ] Qualify NDI with an independent LAN peer and clean install, ShaderToy with a live API key, and signed desktop updates.
- [ ] Resolve the 32-bit App Control retirement case and reconcile the retained Video, Matrix and tool fixtures before the final Windows app and installer regression.

[Implementation plan](../plan/MapGyver_Implementation_Plan.md) · [Remaining gates and return conditions](mapgyver-ledger.md#execution-board-and-return-queue)
