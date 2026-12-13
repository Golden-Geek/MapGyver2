# Golden Presets

## 1. Architecture

Implement Presets as a shared Golden Core feature, with reusable Golden UI panels and native Rust APIs for application-specific behavior. MapGyver will be the first application to integrate it.

The fundamental abstraction is that **a preset captures and restores state according to the behavior of each participating node**. Golden owns orchestration, inheritance, timing, storage and presentation. Each node determines what its state means and how to restore it.

### Authored hierarchy

```text
Preset Manager
├── Preset Group
│   ├── Transition
│   │   ├── Duration
│   │   └── Custom Curve
│   ├── Members
│   │   ├── Parameter A
│   │   ├── Parameter B
│   │   └── Matrix Media
│   │       └── Provider-specific options
│   └── Presets
│       ├── Preset 1
│       │   ├── Preset 1.1
│       │   │   └── Preset 1.1.1
│       │   └── Preset 1.2
│       └── Preset 2
└── Preset Group
```

- Use standard Golden nodes, real Folder nodes, typed Parameters, UUID references, item management and history.
- A node may belong to multiple groups with independent settings.
- Each membership owns its capture and interpolation options. Individual presets can override these options sparsely, with inheritance through their descendants.
- Allow arbitrary preset nesting within Golden's hierarchy limits.
- Removing a membership removes its associated stored states in one undoable operation. Deleting the referenced source node preserves unresolved membership and state for recovery.
- Prevent recursive inclusion of the Preset Manager and its authored contents.

## 2. State, capture and resolution

### Native provider API

Introduce a public `PresetProvider` contract in Golden, available through the existing node behavior and application registration mechanisms.

| Responsibility | Provider capability |
|---|---|
| Declaration | Describe supported state, typed options and defaults |
| Capture | Extract relevant state from the live node |
| Comparison | Determine meaningful differences between states |
| Resolution | Expand high-level state into individually addressable targets |
| Preparation | Validate dependencies and prepare interpolation and ordered actions |
| Execution | Apply values, custom interpolation and lifecycle actions |
| Preview | Describe resolved values, affected controls and operation summaries |

Providers can contribute actions at the start, during, at a normalized time, at completion and on interruption. They can declare execution dependencies. Golden validates their ordering before recall and rejects dependency cycles.

Providers may own specialized interpolation implementations. Ordinary parameter interpolation uses Golden's optimized shared implementation.

### Built-in parameter provider

Capture typed values, applicable enabled state, control mode and complete authored controller configuration, including expressions, references, bindings, animation settings and curves.

Exclude transient feedback, diagnostics, read-only values and triggers from ordinary capture. Providers may explicitly expose meaningful actions involving those targets.

### Capture workflow

When capturing an empty preset, explicitly indicate that it contains no state and offer three choices.

| Capture mode | Behavior |
|---|---|
| Include All | Capture every eligible group member |
| Changed Only | Compare against the resolved parent, falling back to declared defaults |
| Manual Selection | Choose individual members or provider-exposed state |

For populated presets, **Update** refreshes existing local entries only. The three capture modes remain available separately.

Each stored target supports four authoring states.

- **Inherited** — use the nearest ancestor defining that target.
- **Local** — use the captured value.
- **Pinned** — retain an explicit value even when equal to its inherited value.
- **Excluded** — block inheritance and leave the live target untouched.

### Resolution

Resolve from the root preset toward the selected descendant, independently for each affected target and override.

| Preset | A | B | C |
|---|---:|---:|---:|
| Parent | 1 | 2 | 3 |
| Child | 2 | — | — |
| Grandchild | — | 5 | — |
| **Resolved grandchild** | **2** | **5** | **3** |

Retain the originating preset and member for every resolved target.

When multiple members affect the same target, the nearest preset wins. At equal depth, an explicit parameter wins over an aggregate provider, followed by member order. Display a conflict warning identifying competing members and the winner. Ordinary parent-child inheritance does not generate warnings.

## 3. Recall and interpolation

### Transition settings

Groups provide a default duration and smoothstep easing. Presets can override duration and curve independently, inheriting unspecified settings.

Use Golden's existing Curve node and editor with normalized time and value ranges. Enable disablement specifically for preset transition curves. Disabling the curve restores smoothstep. Default group duration is zero.

Each basic member supports these behaviors.

| Mode | Behavior |
|---|---|
| Disabled | Ignore this target |
| Set at Start | Apply immediately |
| Interpolate | Blend continuously |
| Set at End | Apply when complete |
| Set at % | Apply once at a configurable elapsed percentage |

Numeric values, vectors, colors and compatible CSS values support interpolation. Round integers appropriately. Discrete and incompatible types default to Set at End. Percentage actions use elapsed time independently of easing.

### Execution model

1. Resolve the requested preset and validate the complete operation.
2. Sample current effective values, including any running transitions.
3. Prepare the destination controllers, interpolation tracks and provider actions.
4. Commit authored destinations as one undoable transaction.
5. Execute the transition through Golden's engine clock and runtime value mechanisms.
6. Release completed tracks and hand control to the destination controllers.

Direct recall executes the same operation with zero duration.

Extend Golden's runtime value handling so intermediate samples reach actual node consumers without generating authored edits or history entries per frame. Scheduled discrete changes must also respect their selected timing without prematurely affecting live consumers.

- Blend toward the changing output of destination expressions, animations and bindings. Suppress intermediate binding feedback.
- A new recall takes over only its affected targets, starting from their current live output. Manual edits release only the edited targets.
- Cancel superseded provider actions and prevent stale completion callbacks.
- Saving mid-transition persists the destination. Reopening does not resume a transition.
- Undo restores the previous authored state and retires affected transitions. Redo restores the destination.
- Missing targets generate actionable warnings and are skipped. Invalid present targets or contradictory operations fail preflight before mutation.

## 4. Golden UI

### Preset Manager panel

Provide a group selector, hierarchical preset list, member management, capture/update controls, immediate and timed recall, transition progress and conflict indicators.

Selecting a member or preset exposes its actual Golden parameters in the Inspector, including provider-specific options and inherited overrides.

### Context menus

Extend Golden's shared node context menu contributor system with a **Presets** submenu.

- Add to an existing or new group.
- Remove from a group.
- Capture or update this element in a preset.
- Recall only this element's resolved state.
- Navigate to its membership and associated presets.

Support both individual parameters and participating higher-level nodes.

### Bidirectional preview

Implement a session-scoped, read-only preset preview service shared by Golden widgets and specialized application editors.

**Hovering a parameter or node** highlights relevant presets and displays their resolved values or state summaries in the preset list, including indirect participation through higher-level nodes.

**Hovering a preset**, when preview is enabled, projects its resolved destination directly into visible controls throughout the workbench.

- Solid colored accent for locally controlled values.
- Dashed, distinct accent for inherited values.
- Tooltips identifying the source preset and provider.
- Preserve the live value as a secondary marker where the widget supports it.

Preview must never send edits, trigger playback, evaluate side-effectful actions, change renderer output or enter history. Active gestures take precedence. Clear previews on hover exit, session replacement or target removal.

### Preset Matrix panel

Provide a dedicated, two-axis virtualized grid with group members as rows and hierarchical presets as columns.

- Expand aggregate members into their exposed targets.
- Display local, inherited, pinned, excluded, missing and conflicting states.
- Show resolved values and their origins.
- Support individual cell editing, capture, recall, pinning, exclusion and restoration of inheritance.
- Editing a stored value leaves the live project unchanged.

Use shared Golden parameter widgets and filled icons. Support keyboard navigation and accessible state indicators.

## 5. MapGyver integration

Register the shared manager, panels, providers and automation operations through MapGyver's public Golden integration points.

### Replace Matrix Configurations

Remove the existing Matrix Configuration model, Inspector interface, stored configuration collection, commands, script methods and associated protocol contracts.

**This is an intentional compatibility break.** Existing configurations will not be migrated. Detect retired authored configurations and commands during project admission and report a clear compatibility error instead of silently discarding them. Projects containing only the old empty intrinsic collection should continue to open.

Matrix becomes a high-level preset provider exposing independent capture options.

| Category | Captured state |
|---|---|
| Ordering | Layer, column and group sibling order |
| Enablement | Authored enablement of applicable Matrix elements |
| Loaded state | Desired column, individual layer/cell overrides and stopped states |
| Transitions | Applicable Matrix, layer, column and cell transition settings |
| Appearance | Applicable opacity, blend and placement parameters |
| Additional parameters | Provider-selected layer, cell and column settings |

Preserve current group membership during order recall. New members retain their slots, and missing members are skipped. Never duplicate media content or reconstruct deleted cells.

Loaded-state recall supports Matrix-configured transitions, an immediate cut or synchronization with the preset duration and curve. Extend the existing shared audio/video envelope implementation to support prepared custom curves consistently.

Matrix playback remains temporary. Presets store launch destinations, while project reopening continues to respect Play at Load. Undo affects authored changes without replaying launches.

Also implement Composition placement and Video providers to demonstrate selective parameter capture and ordered playback actions. Keep Sequence preset layers and their temporary timeline semantics independent.

Expose shared preset capture, update, recall and inspection operations to automation, command nodes and scripting.

## 6. Performance architecture

The acceptance workload is **10,000 simultaneously interpolated parameters at 60 Hz with one million stored states**.

Design for that workload from the beginning.

- Store sparse local state only. Use compact, typed, page-backed Golden parameter storage with stable identities, normal history and persistence semantics. Avoid expanding every stored value into a complete settings subtree.
- Maintain incremental indexes for membership, provider dependencies, target-to-preset relationships and inheritance.
- Resolve requested branches lazily. Cache prepared results by revision and invalidate only affected dependencies.
- Compile active transitions into dense, reusable typed buffers. Batch compatible interpolation work and evaluate shared curves once per transition per tick.
- Keep provider discovery, hierarchy traversal, reference resolution and controller compilation outside the interpolation loop.
- Publish runtime changes through Golden's existing value and preview transport planes, scoped to interested views.
- Page stored state and Matrix queries in both dimensions. Keep the million-entry payload out of ordinary workbench bootstrap snapshots.
- Perform no preset-specific periodic work while idle.

Benchmark capture, cold and cached recall, interruption, save/load, memory use, preview latency and sustained interpolation. Record median, p95, p99 and deadline misses on documented hardware. Require sustained 60 Hz with the acceptance workload and no steady-state allocation in the basic interpolation kernel.

## 7. Implementation phases and verification

| Phase | Deliverable | Acceptance |
|---|---|---|
| P1 | Golden model, compact typed storage and provider API | Million-state persistence, identity and memory benchmarks |
| P2 | Capture, inheritance, conflict resolution and queries | Deterministic resolution, sparse overrides, exclusions and history |
| P3 | Recall and transition runtime | Live controller blending, interruption, Undo and 10,000-target benchmark |
| P4 | Manager, Inspector, context menus and automation | Complete ordinary authoring workflow |
| P5 | Bidirectional preview and Preset Matrix | Cross-widget preview, cell editing, virtualization and stale-response tests |
| P6 | MapGyver providers and Matrix Configuration removal | Matrix ordering, playback, custom curves and compatibility tests |
| P7 | Integration and qualification | Production startup, browser automation, sustained performance and regression evidence |

Test specifically for nested inheritance, aggregate conflicts, control-mode restoration, deleted references, duplicated groups, simultaneous recalls, unusual curves, skipped timing thresholds, save during interpolation, and preview isolation.

Run locked Cargo and npm checks with the pinned tools. Regenerate shared Rust/TypeScript contracts and verify deterministic generation. Test Golden independently, publish verified Golden commits before advancing MapGyver's pin, and preserve unrelated existing checkout changes.

Document the shared architecture in Golden and update MapGyver's implementation plan, Matrix documentation and progress ledger with qualification evidence.

## 8. Scope and assumptions

- Golden owns the reusable feature. MapGyver is the first production integration.
- Native Rust providers are included. Third-party extension and user-script provider authoring are deferred.
- Particle-specific options remain an example of future provider capabilities.
- The Preset Matrix supports individual cell editing in this release. Spreadsheet-style range operations are deferred.
- The performance target is an acceptance requirement measured through the production control actor.

## 9. Qualification evidence

The [implementation ledger](docs/progress/mapgyver-status.md) records the
accepted gates and links their verification. The
[integration and performance evidence](docs/progress/evidence/presets-p7-validation.json)
records the desktop workflow, the scheduled 60 Hz production workload,
projection accuracy, deadline misses, memory and operation latency.
