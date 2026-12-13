# Matrix playback controls

MapGyver owns playback policy under `apps/mapgyver/src/matrix`. Golden owns the real
Parameter nodes, Inspector widgets, script property writes, transport intents and bounded
app-operation dispatch. Controls do not poll the engine or store authored playback booleans.

App Control configuration uses the generic Golden Inspector through MapGyver's
`ApplicationInspector.svelte` for the Matrix, Columns, Cells and Column Groups, including direct
inspection of their real App Control children. The read-only, transient `parameters/state`
enum combines process and OSCQuery feedback as Offline, Launching, Running, Connected or
Quitting. The Matrix reads that Parameter directly and shows Launching and Quitting as icons.
Short starts stay visible briefly without holding playback, and Launching lasts through sender
readiness. Quitting includes managed retirement even when it cannot be verified. The separate OSCQuery
Connected Parameter remains available. A connection warning appears only after three seconds
in Running without a connection, and is cleared by reconnecting or stopping. Process
supervision, demand and callbacks do not depend on mounting an Inspector. See the
[M13/10 acceptance](https://github.com/Golden-Geek/MapGyver2/blob/f06e4f924fd7b0d2c8809232fac5d9ca897cc8fc/docs/progress/evidence/mapgyver-m13-app-control-inspector-2026-11-07.json).

The **Window** setting defaults to Normal. Minimized requests a regular Windows window
started minimized without activation, while Hidden requests a hidden launch. This controls
the initial window state. The launched app can change its own window behavior after startup.

A Matrix-level App Control remains in demand while any Matrix output is consumed or the
Matrix has a committed Column or independent Cell launch. It does not restart when Columns
change. Stop All clears playback but does not stop that app while the output is still in use.
Column and Cell Parameter Controls can select the Matrix app, and its automatic OSCQuery
state includes the current Column path. Preload Before and Keep After are only for subscopes.

**Play at Load** (`parameters/matrix_play_at_load`) is off by default. Opening a project
launches the first enabled Column in document order, including Columns in groups, when the
setting is enabled. Toggling it does not play immediately or author any playback state.

Transition Time is a typed time Parameter. The Matrix supplies the default
(`parameters/matrix_transition_ms`). A Layer, Column or Cell can override it with its own
`parameters/duration_ms` Parameter. Its enabled metadata selects
override versus inheritance. Disabling it preserves the dormant duration and curve. Playback
reads that metadata from the document and invalidates its cached policy on metadata changes;
there is no separate authored override boolean. Configured launches resolve Cell → Column →
Layer → Matrix, with a 250 ms Matrix default. Layer v4 projects preserve non-default Layer
durations as enabled overrides when opened as Layer v5. Smooth is the default curve and maps to the existing
smoothstep interpolation; Linear remains selectable on overrides. Cut still uses zero time.
Older versioned records are unsupported. The generated transition DTO exposes
`Smooth` without an old-name alias. Generic Golden widgets own metadata, entry and history.

Matrix provides these intrinsic Trigger Parameters:

| Owner                 | Declaration                         | Behavior                                                                                         |
| --------------------- | ----------------------------------- | ------------------------------------------------------------------------------------------------ |
| Column                | `parameters/play`, `parameters/cut` | Configured transition or immediate launch of that Column.                                        |
| Column                | `parameters/previous_sibling`, `parameters/next_sibling` | Step from this Column to the nearest playable sibling item at its own hierarchy level. |
| Cell                  | `parameters/play`, `parameters/cut` | Independent launch on its Layer, preserving the Column anchor and other Layers.                  |
| Matrix media          | `parameters/stop_all`               | Immediate Cut to empty across the base Column and every independent Layer request.               |
| Matrix media          | Previous/Next Column and Previous/Next Column Group | Configured launch in document order, stepping through all Columns or through top-level Columns and Groups. |
| Layer                 | `parameters/stop`                   | Fade the complete current mix using resolved Cell → Column → Layer duration/curve; zero cuts.     |
| Layer                 | `parameters/previous_cell`, `parameters/next_cell` | Step between playable Cells on that Layer with the configured transition. |
| Layer Group           | `parameters/stop`                   | Cut every playing clip on its current descendant Layers.                                         |
| Column / Column Group | `parameters/stop`                   | Cut matching Column clips across every Layer, including independent launches and outgoing clips. |
| Column Group          | `parameters/play`, `parameters/previous_child`, `parameters/next_child` | Play its first enabled Column or step among its direct Columns and nested Groups. |
| Cell                  | `parameters/stop`                   | Cut only that Layer/Column address, preserving other outgoing contributions on the Layer.        |

The Matrix header places a Previous/Next pair at the right edge of the corner for each
visible group level and for the Column row. The top group row steps through top-level
Columns and Groups. A deeper row treats each Group at its depth as one item and steps through
individual Columns in the gaps. From inside a Group at that depth, a step starts beyond its
whole span. Entering a Group launches its first enabled Column, while empty or unplayable
Groups are skipped. The bottom row always steps through flattened Columns. The group
controls scroll with their header rows. Scripts can use
`navigateMatrixColumnGroupAtDepth(request, matrix, depth, direction)` with zero-based depth.
The toolbar also has Stop All. Group Previous/Next Child and Column Previous/Next Sibling
remain available in the Inspector and through automation. Compact grid Play and Stop
buttons send Parameter intents to their exact nodes using Golden's declaration-only child
index. Runtime submission markers report frames independently of these triggers.

Thin green lines inside the rounded Cell and Column cards show the Matrix timeline's transport
weights. Incoming lines grow from the left end of the inset rail, and outgoing lines shrink
toward its right end. A Cell follows its Layer's effective mix. A Column displays the highest
incoming or outgoing weight among the Layers
carrying its Column launch. Independent Cell launches affect their Cell lines. On an
interruption, the next envelopes start from the weights sampled by the runtime.

The preview worker publishes immutable envelopes alongside coalesced status changes. The grid
evaluates the envelopes against one local animation clock and uses the current time when a
virtualized Cell mounts. The tiled editor has a metadata-only playback observer so its lines
work when it displays Cell thumbnails without a Final output. A submitted Final plan supplies
its own mix when available, independently of the editor's transport observation.

Video Cells indicate authored Loop even while idle. Active Cells show position within the
cropped media and a separate repeat-window bar when Loop is enabled. These use Video's
shared transport feedback, including trim, overlap, reverse playback and pauses, rather than
estimating media time from transition weights. References resolve to the original Video clock.
The visible fills interpolate between nearby transport samples in either playback direction.
Pauses, loop wraps and larger position jumps snap to the sample. Tooltips and
accessible values always report the sampled position. Reduced motion disables interpolation.

Each visible Layer has a compact Blend Mode selector in its header and a vertical Opacity
slider at the right edge of the editor. The opacity rail follows the same virtualized row
positions as the grid and stays in place during horizontal scrolling. Both controls use the
Layer's typed Parameters and Golden's ordinary edit sessions. Groups expose those Parameters
in the Inspector.

Column navigation follows the document order through nested Column Groups. Group navigation
steps through top-level Columns and Groups in document order. It skips disabled Columns and
Groups without an enabled Column. A Group launches its first enabled descendant Column with the
configured transition. The Matrix's last requested Column anchors both controls. For Group
navigation, a playing descendant anchors to its entire top-level Group. After Stop All, Next
starts from the beginning and Previous starts from the end. Navigation at a boundary holds the
current playback.
Column Group headers highlight when playback is requested for a descendant Column, including
through nested Groups.

Each Layer row header also exposes Previous/Next Cell. These controls start from the Layer’s
requested Cell, or the Matrix Column if the Layer inherits playback. An explicitly stopped Layer
starts at its first or last playable Cell. Navigation walks the existing sparse Cells in Column
order. It skips unconfigured and disabled Cells and disabled Columns. A Cell with an enabled,
configured App Control can play without media. Stepping uses the normal Cell transition and
preserves the Matrix Column anchor and the other Layers. Named scripts use
`navigateMatrixCell(requestId, matrixId, layerId, direction)` with `"Previous"` or `"Next"`.

Column Group headers and the Inspector expose Play and Previous/Next Child. Play launches the
first enabled Column in the Group, recursing through nested Groups in document order. Previous
and Next step through direct children. When the current Column belongs to a nested direct child,
the entire child acts as the anchor. Landing on a nested Group launches its first enabled Column.
Empty or disabled children are skipped. From outside the Group, Next starts at its first eligible
child and Previous starts at the last. At either boundary the current launch continues. The typed
edits `PlayColumnGroup` and `NavigateGroupChild` and named scripts `playMatrixColumnGroup` and
`navigateMatrixGroupChild` fire the same Parameters.

The Matrix and each Layer expose a **Previous/Next Wait** default. Columns and Column Groups
can override it or inherit from the nearest enclosing group, then the Matrix. **Direct**
launches immediately. **First Media End** waits for the earliest active Video boundary,
and **All Media End** waits for every active Video in scope to reach its boundary. A looping
Video reaches its boundary at its next wrap. Each crossing counts once per navigation request.
The Matrix watches all active Layers, a Layer watches its own Cell, and a Column Group watches
active Cells in its subtree. A Column's sibling buttons wait only on active media in that Column.
Outgoing clips and media without a known duration do not enter the wait. A paused
Video remains eligible and can reach its boundary after it resumes. With no eligible Video, the
requested launch happens immediately. Group Play always launches immediately.

A new Previous/Next request replaces the pending request for that Layer or for the shared
Column navigation scope. Stops and playback replacements cancel waits whose original clips
are no longer active. The deadline service checks the original destination again before launch,
so a reorder cannot send a pending request to a different Cell or Column.

Set **Auto Next** in the Layer Inspector and start playback on a filled Cell. The Layer advances
through enabled, playable Cells in column order and wraps to the first. A Layer with a single
playable Cell keeps it active. Cells use **Inherit** by default and can override the Layer's mode
and timing or select **None** to stop advancing at that Cell. A Cell with its own timing can
still advance on a Layer whose Auto Next is **None**, up to the last eligible Cell.

**Specific Time** counts wall time from the committed Cell launch, including when the Matrix
launches a whole Column. **End of Media** follows the active Video's crop-relative transport
and speed. Paused, zero-speed and looping transport does not supply a finite deadline.
**Include Transition Time** subtracts the next Cell's
effective transition from the remaining time, with a floor of zero. The outgoing Video keeps
its ordinary transition lease and transport policy until the fade finishes.

Auto Next uses the same Cell eligibility and per-Layer launch as manual Next Cell. Runtime
requests carry committed launch identities and use Matrix's shared deadline and actor service.
Authoring changes, Video clock revisions and committed replacements cause reevaluation. Stop
or removal cancels the former launch, and an advance leaves the Column anchor, peer Layer
requests and project history in place.

`controls::Pulses` captures an owner UUID and action into Golden's existing bounded operation
service. The service resolves current ownership and rejects missing, disabled or mismatched
owners. Each callback mints a one-use token held by its owner; the internal delivery operation
must consume that token. Transport callers cannot invoke the internal operation directly or
replay a delivery. Weak lifetime tokens cancel queued work on disable/destruction. Readiness guards keep
project reconstruction from replaying pulses. Control callbacks do not invalidate authored
clip bindings or require a prior Matrix inspection. Backend playback still stages requests
behind atomic edit-completion receipts; failed edits cannot publish a new request.

Scope membership comes from the actual owning hierarchy when the backend services the
trigger. A group walk visits its selected axis subtree and stops at Layers/Columns; it never
descends into Cell media or another Matrix. Cell/Layer stops retain the Column anchor.
Column-axis stops clear that anchor only when its selected Column is in the stopped scope.
Affected Cell requests become empty instead of falling back to the Column. Unrelated
contributions retain their original fade weights, curve and deadline.

Direct Layer Stop is resolved in `matrix/stops/layer.rs`, using the latest requested
playback destination on that Layer, including independent Cell launches. If the target
has already been cleared, the most recent retained outgoing launch supplies its Column;
the Layer fallback applies when its authored Column/Cell no longer exists. Current
optional Cell/Column metadata determines precedence. One resolved transition fades all
contributions together from their sampled weights; Inspector selection is not policy.
Repeated Stop reuses the committed empty target and does not restart its deadline.

`matrix/playback/layer_stop.rs` owns receipt-gated stop identities and logical outgoing
application holds. A newer Play or immediate scoped Cut revokes only its affected holds.
The existing Matrix deadline notifier expires headless holds and wakes application
reconciliation; there is no main-thread polling. Rendered fades use shared timeline time,
and renderer plan/final-use holds retain their independent GPU completion fences. Stops
remain runtime state: they do not edit authored Parameters or create Undo entries.

Deferred Cut filters are committed with the playback edit receipt. A private launch order
separates historical clips from a later Play before the next capture. Suppressed targets
prevent a cancelled, uncaptured launch from retargeting unrelated mixes. Filters run before
sampling a newer transition and after materializing pending requests, then drain after the
timeline installs them. Admission accounts for committed cuts, so Stop All recovers a full
interrupted mix immediately. Existing 4096 Layer-request/32 clips-per-Layer bounds remain;
coalesced deferred scope/target entries are bounded at their product, not an event queue.
Inactive configured Layers do not materialize runtime requests when a group stops.

Scoped stops withdraw their playing Cell/application references. A retained Column anchor
can still legitimately demand an application through its own anchor/pre/post input. Stop All
clears those inputs as well as independent playback. Previously captured render/application
plans remain owned until their consumers release them; these controls do not bypass GPU
completion or process retirement barriers.

High-level `LaunchColumn`, `LaunchCell`, `NavigateColumn`, `NavigateColumnGroup`, `NavigateCell` and
`ClearPlayback` resolve and fire those same real Parameters. This also covers grid double-click,
context actions, script and command callers. Named script methods `navigateMatrixColumn` and
`navigateMatrixColumnGroup` take a Matrix ID and `"Previous"` or `"Next"`. `unloadMatrix` fires
Stop All.
Their `MatrixControlInvoked` result identifies the owner and Parameter UUIDs. It acknowledges
the invocation; deferred playback admission and frame submission are separate observations.
Callers inspect playback for applied state; deferred rejection appears as a warning on the
owner. Golden's existing atomic edit fences and bounded post-commit service remain intact.

First Play at a sparse empty address creates one ordinary typed Cell, with no media, in one
authored undo step. Its Parameter owns the pulse. Later Play/Cut pulses are ephemeral and do
not alter project history. Undo/Redo reconstructs the Cell without replaying its original
control. Existing Cells resolve through the bounded address index without rebuilding the
document on every pulse.

M13/6 is [Accepted](https://github.com/Golden-Geek/MapGyver2/blob/f06e4f924fd7b0d2c8809232fac5d9ca897cc8fc/docs/progress/evidence/mapgyver-m13-control-acceptance-2026-11-07.json).
All six scopes pass real transport/script and generic Inspector controls, rapid/history/load
checks, held-completion aggregate process retention and actual both-GPU output/preview pixels
with balanced native retirement. Column Group's app-owned Inspector filter includes its real
Parameters folder alongside App Control; filtering only App Control hid Stop from the Inspector.
Separate interaction timing, source format, WOW64 and production qualification gates remain open.

Project-candidate hierarchy classification keeps each owner's declared App Control root
`Regular`, with non-curated permissions matching its embedded constructor. The typed owner's
handle determines this policy. Promoting those settings to `ItemRoot` during load incorrectly
made Column reparenting validate the embedded control as a new user item in the destination
Group. Correcting the app's classification restores nested grouping after reload without
changing Golden admission or insertion order. The [ownership regression and bundled native
fixture](https://github.com/Golden-Geek/MapGyver2/blob/f06e4f924fd7b0d2c8809232fac5d9ca897cc8fc/docs/progress/evidence/mapgyver-m13-intrinsic-controls-2026-11-07.json) now pass; earlier
native failures remain preserved in the preceding scoped-stop evidence.

## OSCQuery App Control

App Control can match the executable name to a discovered OSCQuery server, select a
specific advertised service, or query a local port. In **Auto**, the read-only **Server**
field shows the connected name or the expected executable stem in angle brackets while
disconnected. Switching to **Select Server** restores the saved manual choice.
The remote hierarchy appears under
**OSCQuery → Remote Parameters** as Golden folders and parameters.
Columns and Cells store ordered **Parameter Control** nodes for Set, Trigger and Animate.
**Target App** lists configured App Controls within the owner's Matrix scope. After choosing an
app, **Target Parameter** opens at its **Remote Parameters** folder and shows its writable
remote parameters.
Changing the app clears the previous parameter selection. A Cell can address its own effective
App Control, its Column, or any ancestor Column Group. A Column can address its own
App Control or any ancestor Column Group. Separate Layer launches can run these actions while
preserving the Matrix's current Column. A Cut still uses each action's authored duration.

For Column and Column Group apps, a root `AppControl` or `appControl` container activates
each compatible automatic field independently. `currentState` and `previousState` use Column
labels and Group-relative paths such as `Child Group.Column`. The corresponding weights follow
the committed Matrix transition. `status` moves from `loading` to `idle`, and a relaunch of a
settled Column fires `reloadState`. The app can provide any subset of these parameters.
`fullState` reports the full incoming path, for example `Parent Group/Child Group/Column`,
even for a receiver whose relative state is blank. It clears with Stop All.

**Scope** applies to Set and Animate. **Until next change** follows the latest eligible change
at or before the playhead. **This Column only** temporarily shadows that value. When a parameter
has no covering action, MapGyver restores its initial readable OSCQuery value. Trigger actions
remain one-shot. MapGyver saves the selected OSC address and type with the app reference, so
an authored action can wait for discovery after a managed executable has started. Existing project
references with a saved OSC declaration also resolve before the remote graph appears.
Installing or refreshing a remote catalog does not revoke a committed Parameter Control.
Authored connection changes and playback replacement still invalidate obsolete work.

**Preload Before** and **Keep After** count neighboring Columns for Column and Cell control.
A Column Group counts each adjacent group at its depth as one step, with individual Columns
filling gaps. **Kill App** force-stops the owned tree without restarting while the current demand
remains active. Consumers sharing one managed process share that stop.

The Matrix publishes OSC work after its normal playback edit commits. Project-scoped host
workers handle discovery, writes and retries for both desktop and headless. A late endpoint
receives the current state and the actions of a launch that is still active. Outgoing apps
with a compatible state stream stay available through the terminal update.
