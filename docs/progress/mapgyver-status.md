# MapGyver status

Updated 15 December 2026. Only accepted gates count toward delivery.

| Scope | Progress | Accepted |
| --- | --- | --- |
| [Golden Presets](../../Preset%20Plan.md) | `██████████` **100%** | 7 / 7 phases |
| P1 Golden model, storage and provider API | `██████████` **100%** | 1 / 1 gate |
| P2 capture, inheritance, conflict resolution and queries | `██████████` **100%** | 1 / 1 gate |
| P3 recall and transition runtime | `██████████` **100%** | 1 / 1 gate |
| P4 Manager, Inspector, context menus and automation | `██████████` **100%** | 1 / 1 gate |
| P5 bidirectional preview and Preset Matrix | `██████████` **100%** | 1 / 1 gate |
| P6 MapGyver providers and Matrix Configuration removal | `██████████` **100%** | 1 / 1 gate |
| P7 integration and qualification | `██████████` **100%** | 1 / 1 gate |
| [Preset authoring follow-up](evidence/presets-authoring-follow-up-2026-12-14.json) | `██████████` **100%** | 1 / 1 gate |
| [Native preset editors](evidence/presets-native-editor-follow-up-2026-12-14.json) | `██████████` **100%** | 1 / 1 gate |
| [Preset feedback and controls](evidence/presets-feedback-2026-12-14.json) | `██████████` **100%** | 1 / 1 gate |
| [Preset Load Mode defaults](evidence/presets-load-modes-2026-12-14.json) | `██████████` **100%** | 1 / 1 gate |
| [Preset Matrix live members](evidence/presets-matrix-live-2026-12-14.json) | `██████████` **100%** | 1 / 1 gate |
| [Preset progress and Matrix label editing](evidence/presets-progress-labels-2026-12-14.json) | `██████████` **100%** | 1 / 1 gate |
| [Preset branches and pane controls](evidence/presets-branches-pane-2026-12-14.json) | `██████████` **100%** | 1 / 1 gate |
| [Preset Matrix live values and spacing](evidence/presets-matrix-layout-2026-12-14.json) | `██████████` **100%** | 1 / 1 gate |
| [Preset preview labels and precision](evidence/presets-preview-labels-2026-12-14.json) | `██████████` **100%** | 1 / 1 gate |
| [Preset Inherit icon](evidence/presets-inherit-icon-2026-12-14.json) | `██████████` **100%** | 1 / 1 gate |
| [Preset Matrix header load controls](evidence/presets-matrix-header-load-2026-12-14.json) | `██████████` **100%** | 1 / 1 gate |
| [Presets navigation](evidence/presets-navigation-2026-12-14.json) | `██████████` **100%** | 1 / 1 gate |
| [Overlapping preset load progress](evidence/presets-overlap-progress-2026-12-14.json) | `██████████` **100%** | 1 / 1 gate |
| [Matrix preset links and Sequence preset layers](evidence/matrix-sequence-presets-2026-12-15.json) | `██████████` **100%** | 1 / 1 gate |
| [Release CI](#release-ci) | `██████████` **100%** | 3 / 3 gates |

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

### Golden Presets · P3 accepted

Native recall preflight now reads the resolved preset, a membership, or specific target
addresses. It samples live values, resolves inherited timing and prepares the shared curve
for timed recall. Ordinary destinations use Golden's atomic parameter validation.
Preparation reports missing sources and orders provider actions before any handler runs.

Immediate recall now applies parameter values, enablement, controller settings and
provider-authored edits in one Golden history transaction. It reconstructs animation
settings with typed nodes and runs native actions only after the enclosing transaction
commits.

Timed recall now commits authored destinations up front and publishes temporary outputs
on the engine clock. Live bindings supply changing destinations without receiving
intermediate feedback. Tests verify a skipped discrete threshold, save and reload
during interpolation, per-target takeover, manual edits, Undo and Redo, and provider
action interruption on supersession.

The engine blends same-tick expression and oscillator outputs and cancels individual
tracks on manual edits, target removal or Undo. The locked Golden engine suite passed
**749 tests** with the optimized dispatch path. A separate public-API check verified that
a nonmonotone curve eases continuous values while discrete thresholds follow elapsed
time. Golden Core's all-features check, the locked MapGyver library check, the MapGyver
UI check and both repositories' formatting checks passed. The MapGyver library check
used an isolated build directory because another process held the usual output files.

At a simulated 60 Hz with **10,000 live parameters** and **1,000,000 stored states**,
360 engine ticks measured **3.74 ms median**, **4.44 ms p95** and **6.08 ms p99**.
Frames 1 and 2 exceeded the 16.67 ms budget, with a **43.07 ms** maximum. All 358
subsequent frames met the budget, and every target matched at the midpoint and end.
Cold recall took **41.88 ms** and recall with a cached resolution took **30.14 ms**.
The project codec saved the million states in **929.56 ms** and restored them in
**1.00 s**. The benchmark ran on Windows 11 with an Intel Core Ultra 9 275HX and Rust
1.97.0 MSVC, with the Golden engine at optimization level three.
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/29bb457cbeded41adede0233aa1e1e80395f12d5) ·
[Recall tests](https://github.com/Golden-Geek/GoldenCore/blob/29bb457cbeded41adede0233aa1e1e80395f12d5/crates/golden_core/engine/src/presets/tests/project/recall.rs) ·
[Scale fixture](https://github.com/Golden-Geek/GoldenCore/blob/29bb457cbeded41adede0233aa1e1e80395f12d5/crates/golden_core/engine/tests/preset_scale.rs)

### Golden Presets · P4 accepted

Golden's shared application operation route now accepts membership creation, capture,
recall and sparse member option edits. Read operations expose paged resolved targets,
conflict origins, manual capture slots, effective settings and engine-clock progress.
MapGyver opts in to the project-owned Manager for fresh and existing documents.

The shared Preset Manager panel uses the workbench's group selection, nested preset
tree and member list. It supports the three capture modes, Update, immediate and timed
recall, active progress and paged conflict details. The Inspector creates typed member
overrides and can restore inheritance. The shared node menu adds, removes and locates
memberships, and captures, updates or recalls one member in its group's presets.
Preset Command nodes expose typed trigger-driven capture, update, inspect and recall.
Scripts and commands use the same operation service as the workbench.

A locked build of the isolated MapGyver candidate served its bundled workbench through
ordinary headless startup. The browser test covered membership creation and removal,
manual slot capture, scoped update and recall, Inspector overrides, timed progress,
command execution and Undo. Save, New and Load preserved the preset cells restored by
Undo, along with Manager, group, membership, preset and command identities. Golden's
document projection now republishes authored node state on history replay.
[Bundled browser test](../../apps/mapgyver/tests/browser/preset-authoring.mjs) ·
[Browser result](evidence/presets-p4-browser.json)

**750 Golden engine tests**, **3 authoring integration tests** and **439 Golden UI
tests** passed. Golden Core's all-features check, the MapGyver and Golden browser type
checks, and formatting checks passed. Generated TypeScript reproduced the staged
bindings byte for byte. The synthetic Golden node-menu fixture stopped at transport
admission on both the P3 baseline and the P4 candidate.
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/6a55cb1e9b23967cdbfae752536d162960e8e76b) ·
[Public authoring tests](https://github.com/Golden-Geek/GoldenCore/blob/6a55cb1e9b23967cdbfae752536d162960e8e76b/crates/golden_core/engine/tests/preset_authoring.rs) ·
[History persistence regression](https://github.com/Golden-Geek/GoldenCore/blob/6a55cb1e9b23967cdbfae752536d162960e8e76b/crates/golden_core/engine/src/application/project_document/tests/mod.rs)

### Golden Presets · P5 accepted

The shared preview session shows resolved values and provider summaries for
hovered sources and presets. Bounded numeric sliders show the stored
destination alongside the current position. The Inspector, Dashboard and
MapGyver shader editor use the same read-only projection.

The Preset Matrix displays hierarchical preset columns, member rows and
paged provider slot expansions. It shows local, inherited, pinned, excluded,
missing and conflicting state. Typed cell edits, pinning and exclusion write
only the stored preset. Capture and recall use the selected cell's scope.

The bundled MapGyver browser check verified inherited hover previews in the
Inspector and Dashboard, reverse preview, unchanged live values and history,
typed cell edits, pinning, exclusion, inheritance, capture, recall and
project replacement. With 54 member rows and 38 preset columns, the grid
mounted 176 of 2,052 cells at each end and reached the last row and column
with keyboard navigation. The bundled P4 authoring regression also passed.
[Browser fixture](../../apps/mapgyver/tests/browser/preset-matrix.mjs) ·
[Browser results](evidence/presets-p5-browser.json)

The locked Golden engine suite passed 750 tests, with four ignored. All five
public authoring tests and 441 Golden UI tests passed, including inherited
aggregate destinations, competing memberships, scoped recall and stale hover
replies. Golden Core's all-features check, the MapGyver UI check and both
repositories' formatting checks passed. A second generation produced identical
hashes for 256 generated TypeScript files.
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/dd7a320b8d23451a0bfd806c3a57636292b79ab2) ·
[Runtime evidence](https://github.com/Golden-Geek/GoldenCore/blob/dd7a320b8d23451a0bfd806c3a57636292b79ab2/crates/golden_core/engine/tests/preset_authoring.rs) ·
[Session evidence](https://github.com/Golden-Geek/GoldenCore/blob/dd7a320b8d23451a0bfd806c3a57636292b79ab2/packages/golden-ui/store/session/tests/preset-preview.test.ts)

### Golden Presets · P6 accepted

MapGyver removes Matrix Configurations, their Inspector and collection,
their command kinds and script methods, and the associated protocol bindings.
Project admission drops the former empty intrinsic
collection and rejects authored configurations and commands before replacing
the active project, including when recovery is requested.

Composition placements now expose independent Transform and Appearance
capture options through Golden. A scoped recall restores the captured typed
settings while preserving the placement's source and uncaptured settings.

Matrix media exposes separate Ordering, Enablement, Loaded state, Transitions,
Appearance and Additional parameters capture choices. Scoped recall restores
sibling order within each element's current group, retains newly added
sibling slots and skips deleted targets. Loaded state recalls the desired
Column, individual Cell destinations and stopped Layers through the ordinary
playback transaction. It can use Matrix transitions, cut or use the preset
duration and curve. Audio and video share the same prepared envelope, including
through interruption. Undo and Redo replay authored settings. Reopening follows
Play at Load.

Video media captures transport settings, activation policy and playback state
independently. Playback recall seeks before applying the captured mode after
the authored transaction.

The locked native regression run passed 273 Matrix, Composition, Video, media
command and compatibility tests. Golden passed 39 preset tests and two shared
envelope tests, and its D3D11 and wgpu backend checks passed. The MapGyver UI check,
two playback indicator tests and the bundled Preset Matrix regression passed.
The bundled headless host opened empty legacy collections and rejected authored
configurations and commands in standard and recovery modes. Projects saved by the
published P5 build produced the same admission results. Media and preview protocol
generation reproduced 206 and 34 files respectively.
[Phase evidence](evidence/presets-p6-validation.json) ·
[Matrix authoring and loaded-state tests](../../apps/mapgyver/src/matrix/tests/preset_provider.rs) ·
[Shared fade test](../../apps/mapgyver/src/matrix/tests/cell_audio.rs) ·
[Video test](../../apps/mapgyver/src/media/tests/video/presets.rs) ·
[Admission fixture](../../apps/mapgyver/tests/headless/matrix-configuration-compatibility.mjs) ·
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/a4953305345a7860a7492c77b451f0f5d883f922)

### Golden Presets · P7 accepted

The final bundle passed eight native startup checks and the desktop Matrix
preset workflow, including capture, recall, authored-only Undo and Redo,
save and reopen, Play at Load and automation recall. The bundled shared
Preset Manager, node menus, commands and Save/New/Load regression also passed,
along with the Preset Matrix browser test and the headless legacy admission check.
[Native fixture](../../apps/mapgyver/tests/browser/native-matrix-presets.mjs) ·
[Qualification evidence](evidence/presets-p7-validation.json)

The one-minute production actor baseline used 10,000 live parameters and
one million stored states. It measured 14.92 ms median, 19.19 ms p95 and
21.19 ms p99, with 1,231 missed deadlines over 3,600 scheduled ticks.
The engine-only baseline measured 9.37 ms p99. The optimized production
run measured 12.25 ms median, 14.01 ms p95 and 15.55 ms p99 over the same
3,600 scheduled ticks, with four missed deadlines. The UI projection
matched all 10,000 destinations. The codec saved and loaded the million
states at medians of 1.05 s and 1.20 s respectively. The evidence records
cold and cached recall, interruption, capture, preview and peak memory.

The locked checks passed 753 Golden engine tests, five Golden public preset
tests and 273 targeted MapGyver tests. The basic interpolation kernel recorded
zero allocations over 10,000 samples. D3D11 pixel readback passed for linear,
smoothstep and custom fades on Intel Graphics. The MapGyver and Native Probe
UI checks reported zero errors and warnings.
[Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/5ad1524e8186f20d40bb4193b327fc34acaea0aa) ·
[Production scale fixture](https://github.com/Golden-Geek/GoldenCore/blob/5ad1524e8186f20d40bb4193b327fc34acaea0aa/crates/golden_core/engine/tests/preset_scale/qualification.rs)

### Preset authoring follow-up

Golden's Preset Manager now uses one Outliner with an optional member pane. The
group and preset Inspectors share member rows, and node menus support Save to
Preset, Last Loaded and preset or group removal. Full-width parameter previews,
nested member folders and removal with inheritance were verified through bundled
MapGyver startup. The browser Preset Matrix and native Matrix playback regressions
passed alongside 40 preset unit tests, six Golden authoring integration tests
and 441 Golden UI tests.
[Verification evidence](evidence/presets-authoring-follow-up-2026-12-14.json) ·
[Published Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/298ef16860fec7c01c891d918ef07f47f0b61759)

### Native preset editors

Preset Members, load controls, and editable stored values use Golden nodes and
their standard editors in the Inspector, Outliner, and Preset Matrix. The Preset
Manager has compact trigger icons, an always-visible search box, direct add
buttons, a member picker, and a toggle for inherited values. Both Outliners mark
the last loaded preset. Local timing overrides stay visible when inherited
values are hidden. The Matrix follows the last selected preset group, supports
locking from its panel tab, and displays simple parameters on a single row.
Dropping on a group adds membership. Dropping on a preset also saves the current
value. Preview refreshes retain the displayed value while fetching updates.
[Verification evidence](evidence/presets-native-editor-follow-up-2026-12-14.json) ·
[Published Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/9d1175bb502628e04b692d130d7c78c4f1002456)

### Preset feedback and controls

The Preset Manager keeps Load and Direct Load in the Outliner as compact,
transparent icon buttons with hover colors. Their Inspector controls use
Golden's Trigger editor. The Member list uses the ordinary Folder header,
and parameter members use the standard Inspector row with a Load Mode menu.
Preset groups and presets support custom colors. The selected preset and the
last loaded preset have distinct treatments. The last loaded marker also
appears in the Preset Matrix. Numeric hover previews show the captured value in
the slider and field. Loading a parent retires active descendant transitions.
The current load's progress is pink and other active progress is blue.
[Verification evidence](evidence/presets-feedback-2026-12-14.json) ·
[Published Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/253aa3ceb34e26a0e836fd44ddba3e63e6ba1c34)

### Preset Load Mode defaults

Group members default to Interpolate for interpolatable parameters and Set at
Start for discrete parameters. Inherit is available on preset overrides. The
menu separates Inherit and Disabled from the timing choices. The runtime rejects
unsupported mode edits and upgrades the previous automatic group mode to the
source parameter's default.
[Verification evidence](evidence/presets-load-modes-2026-12-14.json) ·
[Published Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/75c377aedca3cd91100b5b1d3aaad4433719406b)

### Preset Matrix live members

The pinned Member column uses Golden's live parameter controls with wider
spacing and a single divider. Editing a live value leaves saved preset entries
intact. The Preset Matrix and Outliner take their last-loaded marker from the
current project runtime. Switching cues moves both markers, a project reopen
clears the previous runtime's marker, and a UI reconnect restores the current one.
[Verification evidence](evidence/presets-matrix-live-2026-12-14.json) ·
[Published Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/3daf715eaa983bf2bac75ffc4e53a0034144a790)

### Preset progress and Matrix label editing

The Preset Outliner and Matrix column headers share one runtime progress
feed. The newest load animates in Golden pink and other active loads animate
in blue. Double-clicking a Matrix column label or pressing F2 on it edits the
preset through Golden's ordinary rename and history flow.
[Verification evidence](evidence/presets-progress-labels-2026-12-14.json) ·
[Published Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/89515f0d98d5c5b948bd89e684ea3440b65661a9)

### Preset branches and pane controls

A parent preset leads a horizontal wrap around its descendants in the Matrix.
Nested parents add inner wraps, and a preset's custom color is used for its
header and its wrap. The header's context menu includes the standard preset
actions and color controls. The Preset Manager saves the size of its Members
pane. Both Outliners show load progress as a tinted row fill with a bright
bottom edge.
[Verification evidence](evidence/presets-branches-pane-2026-12-14.json) ·
[Published Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/d36e20d7d4280bcb5c8cc59b4370713749cbb9d7)

### Preset Matrix live values and spacing

The Matrix keeps its live controls on the source values during preset hover.
The wider Live value column collapses from the Member header and remembers
its visibility. Both pinned columns have bordered backgrounds. Wider preset
columns add space between cards, and compact number fields leave room for
sliders in saved-preset cells.
[Verification evidence](evidence/presets-matrix-layout-2026-12-14.json) ·
[Published Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/135a65c6ab6db802a0688bd15adc01fdbb244bce)

### Preset preview labels and precision

Preset Outliner badges round numeric previews to at most three decimal
places. A slider preview displays the hovered preset's name in the bar,
with the captured value in the value field. Inherited previews name the
hovered preset and identify the source preset in the tooltip.
[Verification evidence](evidence/presets-preview-labels-2026-12-14.json) ·
[Published Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/59c5a8c8b523ac0f2a716b634a084149a21a1fc0)

### Preset Inherit icon

The Load Mode button and menu show a filled hierarchy icon with one parent
and two children for Inherit.
[Verification evidence](evidence/presets-inherit-icon-2026-12-14.json) ·
[Published Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/5291002151a3ef1050aa7383bb1e82d20a00bfc9)

### Preset Matrix header load controls

Preset Matrix headers share the compact Load and Direct Load triggers with
the Preset Outliner. Load starts the preset transition and shows its progress
in the header. Direct Load applies the captured values immediately.
[Verification evidence](evidence/presets-matrix-header-load-2026-12-14.json) ·
[Published Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/ac8a5fe3e47fee88c7ac64c4488fb0e3acaabec0)

### Presets navigation

The Presets node exposes four standard triggers, with matching icons in the
Presets panel. Previous and Next follow the authored Outliner order, including
child presets and group boundaries. Same-level navigation stays among siblings.
The Preset Matrix keeps its active-cell indicator during keyboard navigation
without drawing a focus outline around the viewport.
[Verification evidence](evidence/presets-navigation-2026-12-14.json) ·
[Published Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/ec08e7250faccd195a2c61f0b0b05da4bdfaacce)

## Current

### Matrix preset links and Sequence preset layers

Matrix Columns can link to Golden presets from either the Presets panel or the
Preset Matrix. A Column launch recalls its linked preset with the launch transition
and the configured scope. Sequence Preset Layers sample typed values from a Base
Preset and timed Preset Blocks while the playhead advances. Matrix playback lines
and Cell styling follow the effective mix, including Cell Extend regions.

The focused Windows checks passed for typed preset playback, bidirectional links
and Undo/Redo, Sequence crossfades, Cell Extend, and playback lines with an active
Spout output. The broader Matrix browser checklist still stops at the existing
empty Cell selection expectation. Two app catalog count assertions also failed in
the earlier local Rust test executable.
[Verification evidence](evidence/matrix-sequence-presets-2026-12-15.json)

### Release CI

Beta 15 produced all seven installers. The Windows ARM64 package took 15m 44s.
The separate Spout receiver build took 12m 4s and the runner lost communication
during qualification. Windows x64 ran without a Rust or FFmpeg cache. Its build
step took 43 minutes, including 26 minutes in Cargo. Intel macOS spent 36m 29s
in Cargo with an FFmpeg cache hit.
[Original beta run](https://github.com/Golden-Geek/MapGyver2/actions/runs/49428950958) ·
[ARM64 runner failure](https://github.com/Golden-Geek/MapGyver2/actions/runs/49428950958/job/152149977038)

The beta 15 recovery gate is accepted. A fresh Windows ARM64 runner verified
silent install, runtime integrity, packaged startup and uninstall. The recovery
workflow took 1m 46s and published the original tag with all seven platform
downloads, the FFmpeg source archive, both macOS updater bundles and a signed
manifest for four desktop targets.
[Recovery evidence](https://github.com/Golden-Geek/MapGyver2/actions/runs/49512727901) ·
[Published beta 15](https://github.com/Golden-Geek/MapGyver2/releases/tag/1.0.0b15)

Beta 15 is the regular Latest release with seven direct download links and
file sizes above its notes. The release skill supplies the table and CI renders
its sizes in MiB from the finished packages. The release collection check
reproduced the seven published sizes and rejected notes missing an installer row.

Release packaging now uses only package integrity, installed startup and
updater checks. Feature tests run through the manual qualification workflow.
The independent Windows ARM64 Spout receiver is built and cached during
qualification. A manual run of the release workflow on main exercises the
seven optimized packages and warms the release dependency caches for tag runs.
The workflow definitions passed actionlint, the pinned Cargo metadata and
formatting checks and the MapGyver UI check. The new startup smoke passed
locally with the published beta 15 package in clean Ubuntu 24.04 using pinned
Node. The same package passed the manual authoring, history and Save/New/Load
checks when qualification was enabled.

Hosted Windows ARM64 passed in 12m 05s, with an 18-second install, startup and
uninstall check. It restored the pinned FFmpeg SDK in the eight-second SDK job
and skipped the independent Spout receiver build. Debian arm64 passed in
13m 31s and Debian armhf in 19m 43s, including clean package installation and
startup. The Apple Silicon package passed in 20m 55s after runner assignment,
including a six-second startup check. The cold Windows x64 job passed in
35m 12s and saved its Rust and FFmpeg caches. Intel macOS passed in 49m 10s
with a cold Rust cache, including 44m 20s to build and 13 seconds to check the
relocated bundle and packaged startup. It saved the release Rust cache.
The manual Windows ARM64 job passed the native FFmpeg import check, built
the Spout receiver in 12m 10s and saved it to the cache in three seconds
before starting native fixtures. GitHub reported that the hosted Windows
runner lost communication during the native test step. The revised manual
workflow packaged the installer in 16m 34s and its separate qualification
runner downloaded that installer and the FFmpeg SDK from the same run.
Qualification can be retried independently of packaging. The hardware
particle benchmark has an explicit manual switch. The release package and
smoke steps are identical to the warm run. Actionlint and the PowerShell
parser passed for the revised job.
[Apple Silicon package](https://github.com/Golden-Geek/MapGyver2/actions/runs/49514577650/job/152437795161) ·
[Windows x64 package](https://github.com/Golden-Geek/MapGyver2/actions/runs/49514577650/job/152437795608) ·
[Intel macOS package](https://github.com/Golden-Geek/MapGyver2/actions/runs/49514577650/job/152437795710)

The first Ubuntu x64 job built its package, then hit the clean-container
timeout before install verification produced output. Ubuntu now saves the
package before the separately retryable smoke job. The clean container uses
the runner's Ubuntu mirror list with bounded APT network waits. A local
Ubuntu 24.04 container fell back from a deliberately unavailable first mirror
and then passed package startup, encoder and shutdown checks with beta 15.
The hosted release package gate is accepted. All seven platform packages
passed in 24m 09s from the first runner assignment. The run queued behind
the cache-warming build for 22m 21s. Its final job verified the complete
package set, both macOS updater bundles, the FFmpeg source archive and all
seven rendered download sizes. The tag workflow signs and publishes after
those checks. Beta 15's initial tag run lasted 77m 01s before failing.

| Platform package | Verified job time |
| --- | ---: |
| Intel macOS | 23m 46s |
| Windows x64 | 23m 11s |
| Apple Silicon macOS | 17m 22s |
| Windows ARM64 | 16m 46s |
| Debian armhf | 14m 06s |
| Ubuntu x64 with clean-container verification | 13m 46s |
| Debian arm64 | 13m 47s |

Intel macOS restored its Rust and FFmpeg caches. Windows x64 restored both
caches and verified silent install, startup and uninstall. Windows ARM64
restored the pinned FFmpeg SDK and completed its installer smoke in nine
seconds. The separate Ubuntu installer step downloaded the saved package,
used the runner's Azure mirror and passed in 51 seconds.
[First Ubuntu smoke timeout](https://github.com/Golden-Geek/MapGyver2/actions/runs/49514577650/job/152437795961)
[Corrected package check](https://github.com/Golden-Geek/MapGyver2/actions/runs/49519470998) ·
[Corrected Ubuntu verification](https://github.com/Golden-Geek/MapGyver2/actions/runs/49519470998/job/152476665998) ·
[Verified package collection](https://github.com/Golden-Geek/MapGyver2/actions/runs/49519470998/job/152483561522)

The manual qualification gate is accepted. Its separate Windows ARM64 runner
verified the downloaded SDK's native imports, then built and cached the
independent Spout receiver. In 27 seconds, it verified silent install,
packaged startup, headless authoring and history, WebView2 readiness, real
Spout pixel readback, H.264 Screen pixels and uninstall. GitHub retained the
native evidence artifact. The workflow names evidence by run attempt so a
retry can preserve each attempt's logs. The hardware particle benchmark
remains available as an explicit manual input.
[Separate ARM64 qualification job](https://github.com/Golden-Geek/MapGyver2/actions/runs/49526145383/job/152488424429) ·
[Native evidence artifact](https://github.com/Golden-Geek/MapGyver2/actions/runs/49526145383/artifacts/16877100557)

[Windows ARM64 release smoke](https://github.com/Golden-Geek/MapGyver2/actions/runs/49514577650/job/152437919429)
[Fast package run](https://github.com/Golden-Geek/MapGyver2/actions/runs/49514577650) ·
[Manual ARM64 qualification](https://github.com/Golden-Geek/MapGyver2/actions/runs/49514583664)

### Overlapping preset load progress

Loading another preset takes over shared targets while earlier transitions
continue on their remaining targets. That includes loading a parent while its
child is still transitioning. Presets and the Preset Matrix show the latest
transition in pink and earlier active transitions in blue.
[Verification evidence](evidence/presets-overlap-progress-2026-12-14.json) ·
[Published Golden commit](https://github.com/Golden-Geek/GoldenCore/commit/022e7faeacd7213a44c9fe02b4ebf68061116b04)

The Preset Plan's seven gates are accepted.

## Next

- [Golden Extensions redesign](../../Extension%20Redesign%20PLAN.md) tracks the extension work.
