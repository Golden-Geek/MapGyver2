# OSCQuery App Control for Matrix

## Connection and discovery

- Add three connection modes to App Control. **Auto** matches the executable name without its extension against the OSCQuery server name, ignoring case. Prefer a unique local match and show an ambiguity if several candidates remain. **Select Server** saves the identity of an advertised service. **Local Port** queries `127.0.0.1` on the entered port. Auto is the default for existing and new App Controls.
- Put reusable OSCQuery discovery, catalog parsing, value encoding, and transport in Golden Core behind a public client API. Discover `_oscjson._tcp` services, read `HOST_INFO` and the complete parameter tree, and send OSC to the advertised destination. Support UDP and OSC 1.0 size-prefixed TCP. Publish and verify Golden before updating the MapGyver pin. [OSCQuery proposal](https://github.com/Vidvox/OSCQueryProposal) · [OSC 1.0 specification](https://opensoundcontrol.stanford.edu/spec-1_0.html)
- Show the discovered hierarchy in the Inspector, including read-only parameters and unsupported types. Use the advertised path, type, access, and constraints to determine which actions are available. Refresh the catalog after reconnect and on request. Keep saved actions visible when their path disappears or changes type.

## Column and Cell actions

- Add an ordered **OSC Actions** list to the Column and Cell Inspectors. A Column can target its own App Control or any containing Column Group. A Cell can target its effective App Control, its Column, or any containing Column Group. Store exact ancestor references and resolve them against the current hierarchy. Flag a target that becomes invalid after a move.
- Support **Set**, **Trigger**, and **Animate**. Animate takes an end value, duration, and Linear, Ease In, Ease Out, or Ease In Out easing. Use linear and quadratic interpolation for numeric values, including numeric tuples. Start from the current remote value or the sampled value of a running animation being replaced. If neither is available, show why the animation could not run. A Matrix Cut keeps the action’s authored duration.
- Run actions on committed playback. A Column launch runs its actions first, then the actions of participating Cells in Layer order. An independent Cell launch runs that Cell’s actions and can demand its explicitly targeted Column or Group app. A Cell with valid OSC actions can play without media. A later Set or Animate takes over the same destination and path. Each authored Trigger fires once. Persist actions through normal Golden edits, history, duplication, and project save/load.

## Automatic `/AppControl` messages

- Detect the root `AppControl` container, also accepting Golden’s `appControl` spelling. Send each compatible writable field independently to participating Column and Column Group apps. Alongside authored actions, check for `status` (`idle` or `loading`), `currentState` and `previousState` (strings), `currentStateWeight` and `previousStateWeight` (floats from `0` to `1`), and `reloadState` (trigger). Reserve the fields used by automatic messaging on those destinations.
- For a Column app, use the Column label. For a Group app, use labels relative to that group, such as `Child Group.Column`. On a switch between groups, the outgoing group clears `currentState` and reports its outgoing column in `previousState`. The incoming group reports its new column with an empty `previousState`. If several owners share one OSC destination, send one state stream and use the outermost participating group, favoring the incoming scope on a tie.
- Drive weights from the committed Matrix transition using the same timing and easing on desktop and headless. Send `loading` during the transition and `idle` at completion. A Cut publishes the settled weights immediately. On A → B → C during B’s fade-in, report B as `previousState` and fade it out from its sampled weight. Relaunching a fully loaded Column fires `reloadState` once. Independent Cell launches leave the built-in Column state alone.
- Run discovery, retries, and timed writes off the actor and render threads. If a server comes online late, synchronize the current built-in state and run the still-active launch’s pending actions once. Cancel superseded work on replacement or Stop and fence it against project and endpoint changes. Keep outgoing apps available through the terminal update, then release the hold.

## Verification

- Use an OSCQuery fixture to verify name matching, overrides, discovery, typed writes, and partial `/AppControl` support. Assert packets for nested and cross-group transitions, interruption, Cut, reload, Stop, late startup, and shared destinations.
- Exercise Inspector authoring and ordinary script and headless playback with no editor or render consumer. Cover action-only Cells, disabled Cells, reparenting, duplication, Undo/Redo, save/reopen, and stale-work cancellation.
- Run locked Cargo and npm checks with the pinned tools. Run `cargo fmt --all` for MapGyver, check Golden formatting separately, and qualify native App Control and installers after the software checks pass.
