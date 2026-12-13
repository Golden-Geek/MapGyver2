# MapGyver status

Updated 13 December 2026. Only accepted gates count toward delivery.

| Scope | Progress | Accepted |
| --- | --- | --- |
| [Golden Presets](../../Preset%20Plan.md) | `███░░░░░░░` **29%** | 2 / 7 phases |
| P1 Golden model, storage and provider API | `██████████` **100%** | 1 / 1 gate |
| P2 capture, inheritance, conflict resolution and queries | `██████████` **100%** | 1 / 1 gate |
| P3 recall and transition runtime | `░░░░░░░░░░` **0%** | 0 / 1 gate |

## Past

The earlier implementation plan, qualification ledger and test evidence are available in the
[13 December 2026 archive](https://github.com/Golden-Geek/MapGyver2/tree/f06e4f924fd7b0d2c8809232fac5d9ca897cc8fc/docs).

### Golden Presets · P1 accepted

Golden's catalog creates preset groups, members and nested presets. Group settings use
real Folders, typed Parameters and a normalized Custom Curve. Native providers declare and
capture typed state, compare and resolve it, and prepare recall actions. The built-in
parameter provider captures enablement and authored controllers, including nested animation
settings. Eleven preset checks passed, covering those features, Undo and Redo, save
captures and group duplication. The 15 sparse-engine checks, 16 engine persistence checks,
16 Golden persistence checks, Golden Core all-features check, locked MapGyver library check
and MapGyver UI check passed.
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/62646241ab56cce9338b0e86b9681da80d08c939) ·
[Preset tests](https://github.com/Golden-Geek/GoldenCore/tree/62646241ab56cce9338b0e86b9681da80d08c939/crates/golden_core/engine/src/presets/tests)

Three project runs each wrote, saved and verified **1,000,000** typed Float entries across
100 presets and 10,000 live targets. Median fixture setup was **7.31 s**. Writing all states
took **653 ms**, building and encoding the application document took **2.17 s**, and decoding
and loading it took **2.62 s**. The pretty-printed document was **515,114,628 bytes** and the
highest sampled process working set was **1.18 GiB**, with the encoded document in memory.
Runs used Windows 11, an Intel Core Ultra 9 275HX and Rust 1.97.0 MSVC with the Golden engine
test crate at optimization level zero. The measurement covered persistence through memory.

### Golden Presets · P2 accepted

Golden resolves nested presets independently per target and tracks the originating preset,
member and captured slot. At equal depth an explicit parameter wins, then the earliest
member. Conflicts report the remaining members at that depth. Resolved exclusions,
missing sources and the independent duration and curve overrides are available through
native queries. Member and preset hierarchy queries and stored or resolved state queries
support bounded pages.

Native Include All, Changed Only, Manual Selection and Update operations validate a
capture before writing one history edit. Changed Only compares expanded targets with the
resolved parent and declared defaults. Update refreshes existing local and pinned values.
Bulk capture preserves exclusions, and an explicitly selected slot can be captured again.

Member timing and provider settings can now be overridden independently through sparse
typed Parameters. Capture and resolution use the selected branch's settings. Removing a
membership through the standard node workflow removes its stored cells and override rows,
and a single Undo restores all three.

Branch queries reuse a bounded resolution cache. The engine invalidates affected branches
when their inputs change, including provider dependencies and missing target identities.
Reverse lookups for local member and target addresses update from changed pages and seek
after a preset UUID.

The locked Golden engine suite passed **735 tests**, including 25 preset tests. A
separate project save and reload restored **1,000,000** typed states with the reverse
index enabled. Golden Core's all-features check, the locked MapGyver library check,
the MapGyver UI check and both repositories' formatting checks passed.
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/779e211824cd540abadb484efb66550ac84662c7) ·
[Resolution, capture, member authoring and cache tests](https://github.com/Golden-Geek/GoldenCore/tree/779e211824cd540abadb484efb66550ac84662c7/crates/golden_core/engine/src/presets/tests/project) ·
[Million-state project check](https://github.com/Golden-Geek/GoldenCore/blob/779e211824cd540abadb484efb66550ac84662c7/crates/golden_core/engine/src/presets/tests/project.rs)

## Current

### Golden Presets · P3 recall and transition runtime

The phase starts from the published capture and resolution APIs.

## Next

- [ ] Implement native recall preflight, one authored destination transaction and live
  transition tracks. Verify controller blending, interruption, Undo and the 10,000-target
  acceptance benchmark before publishing P3.
- [Golden Extensions redesign](../../Extension%20Redesign%20PLAN.md) tracks the extension work.
