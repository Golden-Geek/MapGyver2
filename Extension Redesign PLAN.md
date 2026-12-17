# Golden Extensions implementation plan

**Status — design for implementation. No work package is claimed complete here.**

**Decision — start fresh.** The current Golden and MapGyver extension implementations were experiments. Delete or replace them freely. Spend **zero effort** supporting, translating, importing, migrating, recognizing, preserving or testing their archives, manifests, authored extension data, settings, package IDs, scripts, editors, command lines or examples. There is no transition period, dual reader, compatibility mode or porting milestone. This applies to Drawing, Slime and Counter too.

This is the implementation authority for the redesign. The [MapGyver plan, M20](https://github.com/Golden-Geek/MapGyver2/blob/f06e4f924fd7b0d2c8809232fac5d9ca897cc8fc/docs/plan/MapGyver_Implementation_Plan.md), [product status](docs/progress/mapgyver-status.md), [host notes](https://github.com/Golden-Geek/MapGyver2/blob/f06e4f924fd7b0d2c8809232fac5d9ca897cc8fc/docs/plan/mapgyver-extension-host.md) and [Golden application contracts](golden/docs/architecture/application-contracts.md) provide product and runtime context. Where the old plans assume prototype deliverables, use the new proofs below. Leave unrelated application features, user files and normal Golden authoring intact. Never clean a user's installed packages or rewrite their projects as a development step.

## 1. Start here

> **Task to give the implementing agent**
>
> Implement Golden Extensions from this file. Read both repositories' AGENTS.md, sections 1–3, then the relevant design sections and the first unfinished work package in section 12. Work in order through complete, tested increments within the requested scope. Treat the specified behaviors and failure cases as requirements. Use project conventions for private names and file splits. Write the failing proof first. Exercise the real host, update the evidence log, then continue. Do not spend a session rewriting this plan. Do not preserve the extension experiment or create a second runtime, document model, inspector, history, or renderer. If a dependency is genuinely unavailable, record the exact blocker, keep that gate open and work on independent steps. Never claim a pass from compilation, a mock, a skipped test or a screenshot alone.

| To implement | Read |
|---|---|
| Repository boundaries and deletion | [2](#2-product-boundary) and [3](#3-code-map-and-deletion-order) |
| Host registration, selection, dependency resolution | [4](#4-feature-contracts) |
| Package format, SDK, CLI and author experience | [5](#5-authoring-and-distribution) |
| Access, quotas and failures | [6](#6-authority-and-limits) |
| Golden authoring, events, behavior and services | [7](#7-project-and-behavior) |
| Activation, hot reload, update and removal | [8](#8-manager-and-live-reload) |
| Workbench and interaction | [9](#9-workbench) |
| Wasm, video, audio and native | [10](#10-specialized-execution) |
| Product adoption and proof scenarios | [11](#11-application-adoption) |
| Ordered implementation and acceptance | [12](#12-work-packages), [13](#13-qualification) and [14](#14-verification-and-handoff) |

### What success looks like

An author on a clean machine creates a TypeScript extension from the installed app, adds a typed item and a command, observes another item with the editor closed, and ships one archive. A second author publishes a feature that the first can implement without editing the host. A user can select that implementation, inspect the choice, undo it where it affects the project and return to the built-in. A developer edits a function while a project is playing. New behavior takes effect without reopening the project, losing selection, disturbing unrelated output or allowing the old function to write again.

A Golden module or application author exposes a **decision once**. Adding another implementation of that decision takes no host change. If an extension wants a genuinely new decision inside an existing Rust path, its owner must first expose that seam. Never promise arbitrary access to private application internals.

### Package independence is an acceptance requirement

Every extension ships independently of Golden and MapGyver, including first-party
packages and qualification fixtures. A package owns its schema, behavior, shaders,
resource layout, tool actions, editors and assets. The host can route typed
parameters, media references, input and diagnostics through public contracts.
Production code may use package identity for generic lifecycle and routing.
Do not branch on a package identity, field name, tool ID, or resource slot to
implement package behavior.

If authors lack a capability, define the reusable public contract in its owning
layer and verify it as platform work. Then build and install two independently
authored packages using that capability against the same unchanged host binary.
Vary the authored names, inputs and resource layouts where relevant. Exercise the
normal install, authoring, editing and output paths with the published SDK. A
fixture that needs another host edit fails acceptance.

### Package independence audit

| Scope | Follow-through |
|---|---|
| X20 color generators and effects | Verify Two Color and Invert Color through the existing typed color contracts on the unchanged host. Their fixture IDs are used in tests. |
| X21 ordered marks | Open. The [canvas adapter](apps/mapgyver/src/media/extensions/canvas.rs) and [viewport dispatch](apps/mapgyver/src/media/extensions.rs) require Pressure Marks' brush and stroke hierarchy, field names, and brush/clear actions. Express the authored data, gesture edits and renderer inputs in the package. Evaluate generic Golden viewport edits and Wasm bindings before adding any public contract. Re-run gesture, undo, clear and closed-editor rendering qualification. |
| X22 GPU fields | [Trail Field](apps/mapgyver/tests/fixtures/extensions/trail-field/README.md) and [Pointer Lamp](apps/mapgyver/tests/fixtures/extensions/pointer-lamp/README.md) passed their Windows desktop tests on the same executable. They declare different shader layouts, authored paths and pointer tools through the same public binding contract. |
| X23 independent authoring | Audit all sample categories, including extension views, behaviors, media and helpers. Search production host code for dependencies on their IDs, schemas, shader layouts, tool IDs and presentation. Record remaining coupling and keep package independence open until the host runs the fixtures without those dependencies. |

### First proof and explicit limits

Build one end-to-end loop before generalizing. A non-media Golden fixture exposes a typed numeric transform with a Rust default. A package contributes an alternative. A user chooses it and invokes a command against an ordinary parameter. Undo, disable, reload, failed reload and a delayed old reply all have observable results. Section 11 specifies the numbers. Build this with the production facade and a small hand-built **new-format test artifact** before investing in CLI polish, advanced UI, GPU or native support.

No marketplace, remote dependency download, automatic background updates, package migration, authored schema conversion, full Rust plugin ABI, in-process third-party library loading, UI framework fork or rewrite of every built-in. Do not implement speculative APIs to complete a catalog. Register a capability only when its execution and refusal paths work. A clean break does not relax lifecycle correctness for packages created by this new system.

## 2. Product boundary

| Owner | Owns | Must stay outside |
|---|---|---|
| Golden package and contract libraries | Portable schemas, IDs, archive validation, descriptor export, dependency graph, ordering, diagnostics, conformance fixtures | App types, engine instances, UI, device ownership |
| Golden engine and production facade | Registration API, immutable active registry, actor admission, typed factories, lifecycle, history, subscriptions, runtime leases | Package-specific branches, filesystem watches, process waits, arbitrary guest execution on the actor |
| Golden runtime owners | Isolated QuickJS, bounded Wasmtime, queues, cancellation, owned processes, permission brokers | Direct tree mutation or interpreting MapGyver media |
| Golden hosts and UI | One manager per running host, store and local grants, desktop and headless adapters, generated protocol, workbench, isolated views, dev tools | Independent activation decisions in UI, transport or an app |
| Golden Video, Audio, Timeline, Graph and other modules | Opt-in reusable descriptors, typed plans, backend limits, scheduling, resources and retirement | App composition, Matrix, Screen or show policy |
| MapGyver | Media creation and ownership, channels, composition, Matrix, sequence semantics, output policy, specialized editors, selected built-ins | Private Golden access, duplicate package parser, registry, SDK compiler, worker supervisor or permission model |
| Package | Declarations, behavior, presentation, optional programs/helpers, own published contracts, assets, tests | Direct engine, renderer, native window or host session access |

**Layering rule.** Golden provides mechanisms. The owner of a feature defines its schema, semantics, validation, execution class, default, safe fallback and integration call site. A reusable module registers through the same public builder as the app. A package can publish a data-described contract backed by the bounded execution surfaces it already has. Publishing it creates no new host privilege.

**Four separate kinds of state**

1. Project state is authored through real Golden nodes, parameters, references and ordered children. Save only stable type/contract identities and authored choices. Use existing project settings where global to the document. Save no worker heap, callback, binary, grant, active generation or device handle.
2. Editor preferences are local Golden preferences and ordinary workbench layout. Restore dock identity, target and display choices by stable ID. A local preference cannot change authored or rendered results.
3. Installation, enabled packages, pinned archive digests, approved scopes and native trust belong to the local profile outside the document. They are never undo history. Opening a document cannot install, enable, fetch, trust or grant.
4. Live runtime state belongs to one owner and lifetime. State transfer is optional, bounded and exact-layout only. Safe reset is the default. No migration functions.

### Decisions an implementer must keep

- A built-in is the initial default. Enabling a package may add items, commands and passive observers. Modifying existing behavior, taking a shortcut, changing output, running autonomous edits or replacing a provider requires a visible, reversible user choice. Installing alone never does it.
- Caller paths converge on the same host operation. UI, headless, automation, scripts, menus and other packages receive the same validation, results and history semantics within their granted scopes.
- Reads use immutable, bounded snapshots. Mutations are explicit proposals. Only Golden commits. Fast paths consume prepared data. No arbitrary JavaScript, process response, blocking join, app-data I/O or shader compilation on the actor, render submission path or audio callback.
- A package generation owns everything it creates. Revocation is immediate at admission. Physical cleanup can finish later under a bounded retirement owner.
- Treat all numeric defaults labeled **initial** as implementation starting values. Tighten to existing stricter platform limits. Record a measured reason and regression test before changing a budget. A host may advertise less. It may never silently exceed its public limits.

## 3. Code map and deletion order

Survey baseline from MapGyver `046da8545` and Golden `8e42c373a`. Check current heads before editing. Names here locate the work and confer no compatibility obligation. Paths under `golden/` refer to the separate Golden checkout.

| Starting point | Action |
|---|---|
| `golden/crates/golden_extensions/src/{manifest,package,store}.rs` and `src/bin/golden_extension.rs` | Convenient homes for the new pure contracts, package reader and CLI. Delete the old format, static `HostCapabilities` and startup catalog. Keep a utility only if it meets the new tests. |
| `golden/crates/golden_core/engine/src/app/lifecycle.rs` and `golden/crates/golden_core/src/lib.rs` | Replace the opt-in `ProjectLifecycle::extension_capabilities` pattern with a registration hook and public facade. Apps with no registrations keep ordinary startup. |
| `engine/src/{engine/mod,application,extensions,extensions/records,ui_sync/snapshot}.rs` under `golden_core` | Remove the frozen discovery, experiment node adapter and availability assumptions. Use normal factories, typed data, snapshots and change publication. |
| `engine/src/application/{app_operations,script_operations,extension_operations,project_replacement}.rs` | Keep authoritative edit and project lifetimes. Remove prototype dispatch shortcuts and worker capture at runtime construction. Add typed manager requests and effects with stale-result checks. |
| `golden_core/hosts/transport/src/ui_server/{mod,extensions,extension_panels}.rs`, `project_host/mod.rs` under the transport source, `golden_core/hosts/desktop/src/{desktop,extensions}.rs` | Replace startup-only asset/catalog capture and disk-only management. New/Open and every adapter read the same committed registry. |
| `golden_core/runtime/{script,io}`, `golden/crates/golden_extension_runtime`, `golden/crates/golden_video` | Use existing QuickJS binding, worker/retirement infrastructure, Wasmtime and video backends where useful. Remove coupling to experiment packages. Keep ordinary project scripts independent. |
| `golden_core/services/protocol`, `golden_core/support/codegen`, `golden/packages/golden-ui/extensions` | Generate DTOs in Golden. Replace prototype panel-only bridge and lifetime assumptions. Share ordinary workbench controls. |
| `apps/mapgyver/src/app/mod.rs` and `src/media/{creation,authoring,media_node,extensions,protocol,structure}.rs` under the app | Remove the second catalog, `Registry::new` scan, one-time `configure`, special operation/menu cases and obsolete variants. Route all item creation through the new public registrations. |
| `apps/mapgyver/src/media/extensions/{canvas,compute}.rs`, `media/sequence/preset_layers.rs`, `media/{capture,rendering}` | Retire format-specific parsing, packets and caches. Separate reusable video facilities from product binding. Inspect generation invalidation of captures, simulation and live input. |
| `apps/mapgyver/ui/src/lib/media/extension-editors.svelte.ts` | Replace one-shot editor/menu load and index actions with registry observation and qualified command IDs. |
| `apps/mapgyver/examples/extensions`, old SDK builders, Golden starters, tests, generated files, docs, CI and release scripts | Remove obsolete distributions, fixtures and assertions along with their callers. Create fresh proofs. Use code generation for generated files. No requirement to make an old example build. |

**Find callers before deleting providers.** At X00 run these searches from the MapGyver root. They are an inventory, never a deletion script. Check test harnesses that use experimental assets indirectly, such as `apps/mapgyver/tests/headless/recorder-slime.mjs`. Preserve coverage of the unrelated Recorder using an ordinary built-in source.

```powershell
git grep -n -E 'ExtensionNode|extension_capabilities|extension_discovery|golden_extension_runtime|MediaKind::Extension|extension_library' -- apps tools Cargo.toml
git grep -n -E 'golden-extension|examples/extensions|TEST_(DRAWING|SLIME)_PACKAGE|extension-editors' -- apps tools .github
git -C golden grep -n -E 'ExtensionDiscovery|HostCapabilities|extension-operations|extension_library|extension_panels|extension-workbench' -- crates packages .github
```

**Avoid false matches.** `apps/mapgyver/src/matrix/extensions.rs` indexes extended cell spans. Leave it alone. File suffix handling, unrelated native presentation hooks, ordinary scripts, process ownership and built-in GPU paths are independent features. Inspect references before deleting. Never delete by filename pattern.

**Order across repositories.** Detach MapGyver's experimental consumers first against the currently pinned public APIs. Keep a normal app build green with the experimental UI removed. Then retire obsolete providers in Golden, retaining stable non-extension infrastructure. Run Golden-only increments in its own workspace on `main`. Publish and verify the tested Golden revision before changing the recorded MapGyver gitlink. Reconnect MapGyver through public APIs after the required Golden slice is available. If publishing is outside the task, keep changes local, leave the recorded pin alone and report the unpublished dependency. No temporary compatibility adapters to span commits.

## 4. Feature contracts

### 4.1 Identity and schema

Use one canonical representation at each boundary. Encode IDs as strings on the wire and validated newtypes internally. Use host-issued decimal strings for 64-bit counters in JavaScript. Never compare counters as floating-point values.

| Value | Rule | Example |
|---|---|---|
| Package ID | Lowercase dotted namespace, at least two segments. Each segment matches `[a-z][a-z0-9_-]{0,63}`. Total at most 120 ASCII bytes. Reserve `golden.*` and the app namespace for their owners. | `studio.levels` |
| Local ID | One segment. Unique within its declaration kind and package. Stable across labels and releases. | `double` |
| Contract ID | Owned namespace plus dotted local path. Resolve by the declared owner, never longest-prefix guessing. Duplicate claims rejected. | `fixture.level.transform` |
| Contract key | Contract ID plus positive major. Descriptor also carries minor. A requirement pins major and minimum minor. | `fixture.level.transform@1` |
| Implementation | Qualified `owner:local` within one contract key. This pair is the complete selection key. | `studio.levels:double` |
| Package release | SemVer. Explicitly selected local artifact plus digest. A release number alone never establishes trust. | `1.0.0` |
| Authored type | Qualified node type plus positive schema integer and canonical structural fingerprint. Exclude labels/help, include declaration paths, types, domains, defaults, required structure and reference rules. | `studio.levels:meter` |
| Live identity | Session, package, monotonic generation, and where relevant project generation, attached instance lifetime and request ID. Never reuse a retired lifetime. | Same UUID after undo gets a new attachment. |

Golden owns a compact, closed schema vocabulary for extension-defined payloads. Support Boolean, bounded integer, finite number, bounded string, enum with stable keys, UUID/reference, named record with required and optional fields, tagged union, bounded list and opaque resource reference. Reject unknown keys, non-finite numbers, invalid references, recursive definitions and unbounded structures. Use Golden's actual `ParamValue` and constraint/reference types for document data. These wire schemas do not replace Golden parameter declarations.

Rust-owned types are the source for built-in descriptors, protocol and generated TypeScript. Generate machine-readable schemas from the same typed declaration or checked builder that supplies validation. Use explicit constraints for rules a type generator cannot infer. A package publishing its own point uses the SDK schema builder, encoded into the same validated descriptor format. Generate consumer declarations from the exported descriptor. No hand-maintained TypeScript mirror or arbitrary executable validation callback during inspection.

Canonicalize descriptor data with sorted object keys, preserved array order, explicit defaults, finite normalized numbers and deterministic UTF-8 bytes. Use one Golden implementation and fixture digests for every tool. Hash with SHA-256. A descriptor hash identifies exact tooling inputs. **Resolve** by contract version and declared shape, never by requiring an entire host export to have the same hash. A major change is a distinct key. Never infer a converter, coerce a payload to fit or implement downgrade shims.

### 4.2 Rust registration and dispatch

Add an opt-in `ProjectLifecycle::register_extensions(builder: &mut ExtensionBuilder<Self>)` or the nearest equivalent supported by the trait. Default is empty. Expose via `golden_core::extensions`. Keep portable descriptor and resolver types independent of the app node type. No global mutable singleton. Use a typed handle per decision at the call site.

```rust
// Target shape, not an existing API. Register once while composing the host.
let transform = builder.decision::<LevelInput, LevelOutput>(
    descriptor("fixture.level.transform", 1, 0)
        .selected("fixture.core:identity")
        .project_choice()
        .async_proposal()
        .on_failure(RejectInvocation),
)?;
builder.builtin(transform, "fixture.core:identity", identity)?;
```

1. Compose Golden core contracts, explicitly enabled module contracts and app contracts in that order. Validate owner, schema, required rights, execution class, fallback and defaults before accepting packages. A broken built-in registration fails that host configuration with a precise error.
2. Keep the public serializable descriptor separate from Rust callables. Store compiled adapters behind typed handles. Decode and validate package declarations once during preparation. The app supplies semantic binding, such as whether a reference points to a permissible channel. Do not scatter `serde_json::Value` parsing across consumers.
3. Each feature declares owner, ID, version, documentation, input, output and contribution schemas, participation mode, cardinality, selection scope, supported execution classes, budget, permission needs, fallback, preparation and retirement policy. Reject an incomplete contract during registration.
4. The owner calls the decision at the real feature boundary. Fetch one immutable registry snapshot for the operation. Resolve policy and liveness once, run the prevalidated plan, validate output and recheck admission before effects. Built-ins retain native fast paths with the same semantic checks. No JSON round trip in Rust-only paths.
5. The host export lists what a build and current platform can actually do, with unavailable reasons separated from usable contracts. Publishing a descriptor alone does not count as adoption. Test that selecting a package changes a real result.

**Concrete objects to build.** Keep these responsibilities distinct even when implemented in a single module.

| Object | Contents and permitted references | Lifetime |
|---|---|---|
| `HostDescription` | Frozen serializable contracts, supported classes, budgets, SDK ABI, docs and platform availability. No callbacks. | One host configuration |
| `PackageArtifact` | Validated manifest, immutable file index and bytes, digest. No engine references. | Store or staged content |
| `ResolutionPlan` | Exact artifact selections, topological order, effective bindings, denied entries, impact set and diagnostics. Pure output of section 4.4. | One candidate |
| `PreparedGeneration` | Private workers, compiled handles, reserved quotas, disposables, binding tables and a cancellation source. Discard must work after any preparation step. | Candidate until consumed or discarded |
| `RegistrySnapshot` | Epoch, immutable typed dispatch tables, selected routes, instance availability, UI catalog and resource leases. No mutable engine access. | Current epoch and admitted readers |
| `InvocationTicket` | Host-stamped guards, causal root, method, request ID, deadline, reserved terminal reply and revocation signal. | Exactly one terminal outcome |
| `Retirement` | Old owner, outstanding jobs, handles awaiting completion and cleanup proof. | Revocation through last verified release |

Use the engine as the sole writer for registry publication and project policy. Expensive preparation sees immutable inputs, never `&mut Engine`. A snapshot reference keeps bytes alive but does not confer authority to act. A registry epoch change invalidates lookups. Reject an in-flight result only when its own binding, relevant policy, target, owner, project or other required guard actually changed. Reloading an unrelated package must not cancel it.

### 4.3 Composition rules

| Mechanism | Cardinality and order | When unavailable or invalid |
|---|---|---|
| Contribute | Add distinct named entries. Stable qualified-ID order within explicit display groups. Selection/creation is explicit. | Do not expose a failed entry. Existing authored objects keep identity. |
| Observe | Many filtered subscribers after commit. Registration order cannot influence the committing result. | Report a gap or disconnected observer. Never roll back the committed edit. |
| Modify | Explicitly enabled chain per decision. Each receives the last validated proposal. Order by declared `before`/`after` edges, then user order among ready entries, then qualified ID. | Reject cycles before publication. A failing enabled modifier aborts this proposal. No partial apply. |
| Provide | Many candidates. A keyed lookup chooses one explicit available key. A selected lookup resolves the stored choice or declared default. | Missing explicit keyed request returns `unavailable`. Never elect the first installed package. |
| Replace | One selected implementation at a specifically replaceable call site. The original remains addressable as the default. No recursive call through the same selected route. | Show requested and effective choice. Apply only the contract's declared safe fallback. |
| Publish | One owner per contract key or service definition. Many consumers can depend on it. | Remove from discovery at retirement. Revoke handles and resolve affected consumers again. |

For a composed operation specify the stages explicitly. Use `validate input → enabled input modifiers → selected implementation → output validation → enabled output modifiers → final app validation → optional atomic commit → observers`. Skip undeclared stages. Every modifier is a pure proposal. An error discards the entire proposal. No side effects during speculative evaluation. A side-effecting command may fail after dispatch. Never replay it through a fallback or report that an external effect was undone.

**Selection storage.** Project-wide choices go under real Project Settings folders. Per-item choices live on their owner. Store requested provider as a stable typed key and enabled modifier order as ordered Golden items with individual fields. Use an ordinary choice UI backed by stable IDs that can show a missing value. Keep the effective provider, health and explanation as runtime projection. Editor-only choices use preferences. When a requested package disappears, retain the requested key. For pure project decisions with a declared default, use it and show the fallback. For output/device actions fail closed. For an in-flight invocation that fails, return its error. Never silently change the requested key or create an undo step on availability change.

### 4.4 Deterministic resolution

- Input is a snapshot of built-ins, available platform limits, installed revisions, exact enabled selections, local approvals, explicitly attached dev roots and candidate bytes. One selected revision per package ID per host. Never search the network, guess a compatible older release or let directory enumeration choose a winner.
- Required and optional dependencies are explicit. Use SemVer ranges for packages and `{id, major, minMinor}` for features/services. Include owning package for third-party definitions. Built-ins are resolved from the host export. Resolve all declarations first so file and manifest order do not matter.
- Reject duplicate owners and ambiguous dev roots. An explicit development attachment can shadow an installed package only for that session after a local choice. Keep its grants and store separate. Disconnect restores the selected installed revision through normal preparation.
- Build directed edges from consumer to dependency, including consumed published definitions. Contributing to a point depends on its owner. The publisher enumerating contributions creates no reverse dependency. Missing optional requirements produce typed absence. Do not register an entry gated by an absent optional requirement. Undeclared access is denied.
- Reject required strongly connected components including self-edges with a cycle path. Consider optional edges in sorted order and omit those closing a cycle with a diagnostic. Topologically prepare dependencies first, tie by package ID. Retire consumers first. Compute modifier order separately. Missing hard order references reject the proposed chain. Only explicitly optional references may be ignored.
- At startup isolate invalid packages and block only required dependents. On change, prepare the changed owner and transitive consumers whose bindings change, including optional presence changes. A failed candidate leaves the old graph intact. Explicit disable/removal shows affected dependents first, then deactivates the required closure as one operation. Keep their desired enablement for later resolution. Grant revocation must still take effect if a replacement cannot prepare.
- Produce structured diagnostics including phase, code, package and declaration ID, dependency chain, expected vs actual, source location when available, recovery action and affected choices. Emit deterministic order. Exercise shuffled inputs, missing optionals, tied order, cycles, duplicate IDs and independent healthy packages.

## 5. Authoring and distribution

### 5.1 Author-facing surface

One public package `@golden/sdk`. A starter contains `extension.ts`, `package.json`, a lockfile, `assets/` and `tests/`. Additional source files, views, Wasm, WGSL and native helpers are optional. One entry, one build, one archive, one activation lifecycle. No hand-authored second manifest.

```ts
import { defineExtension } from "@golden/sdk"

export default defineExtension({
  id: "studio.levels",
  name: "Levels",
  version: "1.0.0",
  requires: [
    { id: "fixture.level.transform", major: 1, minMinor: 0 }
  ],
  permissions: [],
  contributes: [
    { id: "double", contract: "fixture.level.transform", major: 1,
      kind: "provide", handler: "double" }
  ],
  activate(ctx) {
    ctx.features.bind("double", ({ value }) => ({ value: value * 2 }))
  }
})
```

This is the first executable SDK example to freeze in a compiler test. `double` receives data and returns a proposal. It needs no project-write grant. The caller owns any subsequent edit. A second starter introduces a typed node, command and filtered subscription. Do not make a new author learn IPC, host internals, generated file paths, a package registry or Rust.

| Context | Minimum shipped path | Return/lifetime |
|---|---|---|
| `ctx.project` | Bounded typed query, resolve UUID/reference, inspect selected fields and lifecycle | Immutable snapshot with project generation, revision and cursor |
| `ctx.nodes` | Bind declared factory, attach/detach per-instance behavior, declare typed fields/collections | Instance scoped to actual attachment |
| `ctx.edit` | Submit atomic proposal, begin/update/end gesture via host | Authoritative receipt or structured rejection |
| `ctx.events` | Filtered committed changes, project and custom typed events | Disposable subscription with sequence/gap handling |
| `ctx.commands` | Bind declared action, invoke by ID, observe availability | Bounded async result, cancellation and origin |
| `ctx.ui` | Bind controls, panel, overlay and interaction declarations | Host session/target lease, availability in headless |
| `ctx.services` | Publish, resolve, call, watch availability | Typed revocable proxy with cancellation |
| `ctx.resources` | Request brokered file/device/network access and host-managed streams | Scoped resource with explicit close |
| `ctx.features` | Enumerate compatible points, bind implementations, publish own point and invoke it | Typed descriptor and bounded result |

The context exposes only approved declarations and effective rights. Bindings must correspond to declared handlers exactly once. Define activation as registration, with no external effects. Deliver a separate ready notification after commit. Return disposables from subscriptions and registrations, support explicit disposal and always reclaim centrally. Use `AbortSignal` or a generated equivalent for deadlines and retirement. Headless never requires a DOM for logic.

### 5.2 Compiler, inspection and archive

1. Generate a host SDK description, declarations, reference docs and example payloads from the actual registered contracts. Provide a host export command and a local manager action. Include owners, versions, limits, availability, capabilities, schema docs and host build identity. Exclude live project data, file paths and local grants. Allow an independent publisher to export its definitions for offline consumers.
2. Ship the CLI with a pinned Node-based TypeScript compiler/bundler tool payload and SDK, usable outside both repositories. Use the TypeScript AST for a deliberately static `defineExtension` metadata subset. Permit literal objects, arrays, primitive values, local immutable literal constants and recognized schema helpers. Reject computed keys, environment reads, arbitrary function calls, cycles and imports with executable metadata. Give file, line, column and a suggested literal form. Behavior can import ordinary bundled source. Never execute the extension to discover declarations.
3. Strictly type-check against the selected host export. Treat handler bodies as runtime code, bundle them to the supported QuickJS target with a fixed SDK bridge, and bundle isolated UI separately for browsers. Disallow unresolved runtime imports. Keep debug maps in development. Build twice from different directories and compare archive bytes. No timestamps, absolute paths or random IDs in output.
4. Use a fresh `.golden-extension` archive with a single UTF-8 `manifest.json`, `behavior.js` when present and only declared relative asset paths. Use deterministic ZIP with stored entries, lexicographic paths, fixed metadata and no executable extraction by default. Require a format discriminator `golden.package/1`. The extension suffix is a product choice. Do not implement any reader for the experiment.
5. Manifest contains format, ID, display name, release, SDK ABI, required/optional contracts, package dependencies, permissions, published schemas, contributions, handler references, optional platform variants and a file table of length and SHA-256 for each payload excluding the manifest. Hash the entire final archive externally as its installation identity. For dev builds stage the same canonical bytes. The local store selects immutable content by digest.
6. Both CLI and host call the same Rust parser. Enforce unique normalized portable relative paths, bounded counts and byte totals, regular files, supported encoding, exact file table, valid references and immutable byte snapshots. Reject links, ambiguous paths, unsupported entries, duplicates, unknown fields, missing files, digest mismatch or over-budget data before publication. Do not run package scripts, invoke helper binaries or import JS during install, inspect or validation. Verify package-specific semantics once the actual host binds it.
7. Distinguish structural validation, compatibility against an export, and actual host preparation. Label each result. A successful type check does not imply a compatible device or local grant. A byte digest establishes content identity only.

**First fixture manifest.** Freeze this pair as an executable test vector in X04. The only payload file is `behavior.js`, an ES module with this exact ASCII line and one trailing LF, no BOM. The worker loads its default export during private activation. Package inspection reads metadata only. In X12 the compiler produces the same interface from section 5.1 and computes the byte length and digest of its actual output. Bundler formatting may differ from this hand-built fixture.

```js
export default {activate(ctx){ctx.features.bind("double",({value})=>({value:value*2}))}}
```

```json
{
  "format": "golden.package/1",
  "sdkAbi": 1,
  "id": "studio.levels",
  "name": "Levels",
  "version": "1.0.0",
  "requires": [{ "id": "fixture.level.transform", "major": 1, "minMinor": 0 }],
  "permissions": [],
  "contributes": [{
    "id": "double",
    "contract": "fixture.level.transform",
    "major": 1,
    "kind": "provide",
    "handler": "double"
  }],
  "behavior": "behavior.js",
  "files": [{
    "path": "behavior.js",
    "bytes": 89,
    "sha256": "7861bacc86803e6c480d42869043a942c363989b068f2adef6870f047520d0b8"
  }]
}
```

The authoring compiler derives `format`, `sdkAbi`, `behavior` and `files`. Use `optional` for optional feature requirements, `dependencies` for package requirements with `id`, `range` and `optional`, `publishes` for owned descriptors and `variants` for helper targets. Default omitted optional arrays to empty. A required binding must name a declared requirement or local published point. Every optional contribution declares its gating requirement. Check schema and handler references without executing behavior. Check that the actual runtime binds the declared functions during private activation. Compare normalized declarations across X04, X08 and X12. Host-export hashes belong to the build report. They do not pin a package to one host.

### 5.3 CLI and app parity

The syntax below is the new public target. Ship `--help`, stable nonzero exit codes and `--json` diagnostics with the same codes as the manager. The app's **Create Extension** and CLI call the same generator. Keep tools usable offline with the supplied payload.

```text
golden_extension create levels --id studio.levels --host sdk.json
golden_extension dev levels --connect <local-session>
golden_extension inspect levels --host sdk.json
golden_extension test levels --host sdk.json
golden_extension validate levels --host sdk.json
golden_extension pack levels --out levels.golden-extension --host sdk.json
golden_extension validate levels.golden-extension --host sdk.json
```

- `create` refuses to overwrite an existing nonempty directory. Generate a working point supported by the selected host, defaulting to a Golden command starter. Provide a fixture template for the transform example.
- `dev` requires an explicitly enabled local development session. Watch the source dependency graph with an initial 75 ms debounce. Coalesce to newest candidate, cancel superseded work and send staged bytes through the manager. Keep the installed version intact. Reconnect uses a fresh lifetime. Do not expose production management through an ordinary project session.
- `inspect` prints normalized declarations, resolved versions, permissions, selected providers, size and unsupported features without executing code. `test` runs only on explicit author request in a disposable profile with a deterministic clock and the real bounded runner. `pack` validates before publishing, verifies by reopening and never replaces an existing output after a failed build.
- Ship an exported SDK, quick start, API reference, diagnostic catalog, lifecycle and permissions guides, optional execution guides and examples. Package the actual CLI and generated bindings for each supported platform. Verify the docs verbatim outside the source tree.

## 6. Authority and limits

### 6.1 Permission decisions

Effective access is the intersection of host policy, declared requests, local approval, the current user action or configured automation, feature scope and live target lifetime. The host supplies identity. Ignore guest claims of caller, origin, generation, trust or grant. Check at submission and again immediately before mutation, publication or external effect.

| Capability | Default and enforcement |
|---|---|
| Pure bounded handler, own packaged assets | Available after enablement within the declared binding. Receives only input fields. |
| Project read, observe, write or attach | Separate rights scoped by feature, type, target and allowed fields/operations. Subscriptions filter before delivery. No write permission inferred from a visible control. |
| Commands, cross-package services and events | Declare direction, ID and schema. Validate caller and provider. Publication never delegates the provider's general grants. |
| Autonomous behavior | Explicit per-behavior enablement plus relevant local rights. A passive observer cannot unilaterally start editing an existing project. |
| Files, network and devices | Host broker for specific user-chosen roots and modes, endpoints and device identities. No ambient operating-system access in QuickJS, Wasm or panel bridge. Each broker owns cancellation, limits and revocation. |
| GPU use, shared streams, external handles | Feature grant plus backend admission and live resource lease. Interprocess sharing is separate from ordinary GPU execution. |
| Native helper | Separate explicit approval for exact package bytes, platform binary and declared privileges. Show that it can act with the user's OS privileges. Broker restrictions do not sandbox a trusted executable. |
| Install, grants, dev mode, native trust | Local administrative UI or explicit local launch operation only. No package, project, script, remote editor or panel can approve itself. |

Store decisions per local profile, package identity, content digest and normalized scopes. For production updates show old/new version, origin, digest change, permission diff and required dependent impact. Require explicit Apply. Never expand rights automatically. Renew native trust on changed executable or package bytes. Development grants are temporary, bound to the explicitly attached source and approved scope. Allow automatic ordinary TypeScript reload within that scope. Stop for greater rights or changed native code. A missing required right blocks activation. A denied optional right disables its gated entry with an explanation. Headless never prompts or presumes consent.

### 6.2 Initial limits and overload behavior

Implement limits in one host-owned policy and export effective values. Count queued **and in-flight** items and retained bytes. Reserve reply capacity before accepting work. Enforce per-owner and host totals. A package cannot raise limits. Use monotonic time. Make clocks, small budgets and lifecycle barriers injectable in tests.

| Resource | Initial maximum | Exhaustion |
|---|---|---|
| Archive | 512 regular files, 32 MiB payload, 1 MiB manifest, 36 MiB archive | Reject before running code or replacing store selection |
| Schema and declarations | 12 nesting levels, 4096 fields across a package, 256 registrations | Reject with offending path |
| Control request or response | 256 KiB UTF-8, 16 levels, 4096 values | Reject before enqueue. Bulk data uses resource APIs |
| Pending requests | 64 or 2 MiB per generation, 512 or 16 MiB host-wide | Return `busy` without side effect |
| Observer mailbox | 256 entries or 1 MiB per generation | Reserve a gap signal, invalidate cursor and require resync |
| QuickJS | 32 MiB heap and 512 KiB stack per runtime, 16 live including preparing and retiring, 512 MiB aggregate heap limit | Deny admission or interrupt, fail only the owner |
| Guest execution | 20 ms uninterrupted handler slice, 250 ms activation JS, 2 s end-to-end ordinary request, 5 s preparation | Interrupt loops, bound promise jobs, expire waits and reject late results |
| Feedback and nested calls | 8 causal hops, 64 edits per root event across descendants, 8 nested service calls | Reject repeated route or excess with causal trace |
| State transfer | 64 KiB validated plain data per package | Reset if optional, defer if required |
| Manager operations | One commit at a time, one newest queued candidate per package, two retiring generations per package | Coalesce superseded dev work, defer new preparations when retirement is full |

Bound total event delivery and retained snapshots too. Use one immutable source plus bounded per-owner projections. Avoid retaining a complete document per subscriber. Reserve a control lane for cancellation, revocation and cleanup even under overload. Never depend on a busy guest to release the last host-owned resource.

**Common errors.** Return a discriminated result with `code`, `phase`, `owner`, optional `declaration`, `requestId`, `retryable`, safe message and structured details. At minimum distinguish `invalid_package`, `invalid_contract`, `dependency_missing`, `cycle`, `conflict`, `unsupported`, `permission_denied`, `unavailable`, `busy`, `stale_project`, `stale_generation`, `stale_target`, `revision_conflict`, `rejected`, `cancelled`, `timeout`, `guest_fault` and `deferred`. Use the same error on every route. Never retry a mutating request automatically. Bound and redact logs.

## 7. Project and behavior

### 7.1 Authored model

Use the usual `UserCreatableItem`, `NodeTree`, `Folder`, typed `Parameter`, constraints, `DeclId`, UUID, reference and normal project codec. A shared type carrier may persist the stable qualified type and schema identity. All authored values live in ordinary individually typed children. The generic carrier must decode the new format's typed tree without package code. No serialized settings object, shadow tree or Inspector-only grouping.

- Register allowed parent and factory through normal item management. Build a detached typed tree from a validated declaration. Validate uniqueness, parent rules, bounded rows, defaults, constraints and references before insertion. Attach behavior only after successful commit. Duplicate through ordinary Golden duplication including reference remapping and fresh lifetimes.
- Use real folders for groups, collection roots and rows. Organizational groups cannot be disabled. Set `can_be_disabled = true` only when the container and contents should stop together and use built-in `enabled`. A feature or signal switch is a typed Boolean. No empty folder just to carry a toggle.
- Resolve persisted references by UUID and stable declaration IDs. Process-local `NodeId` and array indices cannot cross a lifetime. On move, delete, undo, redo, duplicate, project replacement and reattach, verify actual ownership and attachment. Destroy releases behavior even if a panel remains open.
- A missing **new-system** package makes its instances unavailable. Keep its ordinary typed tree, UUIDs, links and choices. Permit normal structural operations allowed by the app. Disable unavailable behavior and guarded edits, expose a reason and keep unrelated editing functional. Reinstall the exact compatible definition to rebind without project rewrite. Do not execute code during decode.
- Require exact authored schema identity and fingerprint for binding. Changed shape with the same version is an error. For a changed schema with live incompatible instances, defer the update. A different schema on open stays unavailable. Use a new type ID for a separately usable new shape. No converters, upgrade hooks, imported blobs or fallback to prototype layouts.

### 7.2 Execution and proposals

Use a persistent isolated QuickJS runtime per enabled behavior generation, owned by a bounded worker. Reuse Golden's script infrastructure for binding, limits and scheduling, with a restricted bootstrap specific to the extension SDK. Do not expose the ordinary project script globals, engine handles or host environment. Pure declarative packages need no JS worker. A package can continue working with all its panels closed.

1. The host captures the narrowest immutable observation needed. Include project generation, registry epoch, document revision, attachment lifetime, package generation and opaque request ID where relevant. A shared host can serve many packages. One package cannot choose another's lease.
2. Run guest work off the actor. Serialize JS turns per runtime. Await host promises by suspending that invocation and pumping bounded jobs. Never block the worker waiting on its own callback. Bound pending promises, timers, event dispatch and logging. A timeout interrupts active JS and invalidates unresolved requests. A fatal guest failure stops admission and disposes that generation.
3. A handler returns a typed result or submits an edit proposal. For a decision, give it only declared inputs and a pure context. Validate returned output before the caller can use it. A command that requests edits does so in a separate explicit edit context. Do not hold an open transaction across `await`.
4. Compose an atomic request with user-facing label, target UUIDs, expected project and attachment lifetimes, observed revision, typed operations and cancellation token. Derive origin and permissions on the host. For read-dependent proposals use strict revision equality initially. Reject a conflict and let the caller re-read. Do not replay. For simple direct edits use the same validated intent rules as ordinary UI.
5. On the actor recheck live owner, binding, target, rights, policy and revision. Use the same `ProductionRuntime` transaction and app validation path as `UiEditIntent` and app operations. Settle and validate the **whole** batch before success. If existing lower-level APIs permit an applied prefix, put the batch inside the existing atomic boundary. A bad last edit restores graph, history, activation and event publication. Never implement rollback by requesting Undo.
6. Return the authoritative receipt from the committing turn, including revision/history identity or structured rejection. One successful authored batch creates one undo step. Reads, no-ops, preview data, grants, reload and failures create none. Events are post-commit. An observer failure cannot rewrite a successful receipt.
7. For gestures use Golden's existing edit-session ownership and lease. Begin once, stream bounded updates and end once. On panel loss or retirement, finalize the admitted prefix according to Golden's disconnect contract. Uncommitted previews disappear. Test undo, interruption and delayed cleanup after a new gesture begins.

**First invocation trace.** Put the calculation in the fixture owner. The guest has no write permission for this example. The actor entry and completion below are two different turns. Only the second may open the edit boundary.

```text
Apply(targetUuid)
  actor     resolve live Level, read value and revision, resolve selected route
            reserve reply, issue guarded ticket, finish turn
  worker    invoke selected pure transform once on {value}
            validate finite numeric result, enqueue completion
  actor     reject cancelled / retired / changed route / changed target / conflict
            validate target domain and normal app policy
            apply one atomic SetParam or return unchanged
            publish committed observation and reply from that turn
```

The decision wire result is a finite number inside `{value}`. The **parameter** imposes 0–10. This distinction makes 12 a valid handler return and a rejected authored edit. An old reply rejected before validation must never enter history. A command initiated from a package carries only its approved authority. Calling another package or invoking a host command cannot confer the authority of an interactive user.

### 7.3 Observation, recursion and services

- Subscribe by event kind, target, type and declared fields. Atomically capture snapshot plus sequence watermark, then deliver later committed changes in order. If a sequence gap occurs, stop deltas and require a new snapshot. Coalesce only signals declared latest-value. Never silently lose ordered edits, edges or terminal events.
- Carry runtime-only source and causal metadata separately from authored DTOs. Respect Golden's direct parameter-change attribution. Do not infer the original producer from the last writer on a parameter. Undo/redo is a fresh cause. Drop own echo by default. Propagate the host-issued root through async calls and descendant edits. Reject repeated subscription/target routes and enforce depth and total-work limits even across packages.
- On project replacement invalidate old project tickets, subscriptions, instance bindings, cached observations and deferred commands. Rebind the active package against the new project only after commit. A failed Open leaves the current project bindings authoritative subject to the existing runtime pause rules.
- A service descriptor includes owner, version, method schemas, effect classification, deadline, cancellation and authorization. Resolve an immutable handle bound to both generations. Calls pass through host validation, never direct shared JS objects. Reject cyclic calls before dispatch. A late reply cannot follow a provider change. Notify availability, require a new handle and never implicitly replay. New published contracts and services must be usable without an app-specific parser.

## 8. Manager and live reload

### 8.1 State and ownership

Keep separate `installed`, `desiredEnabled`, `active`, `candidate` and `retiring` records. A pending candidate may fail while an older generation remains healthy. Display them independently. A manager instance lives across New/Open. A project does not start a second manager. Use immutable registry snapshots plus a single serialized commit authority on the production actor. Never hold a manager lock across an actor call, guest invocation or device wait.

| State | Visible effects | Exit |
|---|---|---|
| Staged | Validated immutable bytes, no execution | Incompatible, awaiting approval, disabled or preparing |
| Preparing | Private registrations, preflight resources, no public events/edits/output | Ready, failed, superseded or deferred |
| Ready | All fallible preparation finished, old generation authoritative | Recheck and commit or discard |
| Active | One effective generation accepting work per package ID | Disable, replace, revoke, fault or shutdown |
| Retiring | No new work, all result leases revoked | Drain, release, verify, then dispose |
| Blocked/failed/deferred | Actionable reason and unchanged active selection for failed preparation | Explicit retry, changed dependency, permission or safe boundary |

Maintain an ownership ledger for registrations, handler routes, command bindings, subscriptions, timers, promises, views, asset routes, service handles, CPU jobs, GPU plans, input endpoints, memory mappings and helper processes. Every allocation gets an owner before publication. Cleanup is idempotent and runs even when guest shutdown throws. Counters for live and retiring objects are testable.

### 8.2 Exact handoff

1. **Stage.** Read and validate immutable bytes off the actor. Save candidate serial, base registry epoch, active versions, project generation and any input revisions used to prepare. Resolve the affected graph, approval diff and compatibility. Reject an older completion when a newer edit arrived.
2. **Prepare.** Build a private snapshot with all affected bindings, workers, UI descriptors, asset routes, plans and disposables. Run registration-only activation under restricted authority. Bind existing typed instances by exact schema. Validate that all required handlers are present. No public registration, authored edit, network/device output or project command during preparation.
3. **Coordinate.** Capture bounded transient state only for identical declared layouts and matching owners. Reuse compatible host-owned simulation resources by lease at cutover. No raw handles or heap serialization. Preserve selected UUIDs, dock slots and target identities independently of guest state. If old and new exclusive ownership cannot overlap safely, stay deferred until idle or explicit stop. Never stop working output just to try a candidate.
4. **Fence.** Preallocate publication and retirement capacity. Prepare renderer/audio boundary acknowledgements off the actor. Serialize against project replacement through the existing facade. If the project, registry, approval, target, required dependency or prepared input changed, discard or reprepare against fresh inputs. Do not block unrelated edits while building. For a busy document track only dependencies actually read during preparation.
5. **Commit.** In one bounded actor turn publish the new registry epoch, affected instance bindings, effective policy, availability, dispatch routes, view descriptors and versioned render/audio plan references together. Invalidate old admission in that same turn. Consumers acquire one complete epoch per operation/frame/block. Already submitted GPU work may finish using its pinned resources. Do not mix old and new bindings in one operation. Send one registry-change notification after publication. No project reopen, history reset, dirty flag or project generation increment.
6. **Retire.** Cancel unresolved requests, reject queued stale writes, detach views and subscriptions, close endpoints, drain jobs, fence GPU retirement and verify helper exit off the actor. Release object and byte reservations only after completion. Shutdown uses the same path. Exhausted retirement capacity defers another reload.
7. **Recover.** Before the commit, any failure disposes only candidate resources. After commit, a fatal runtime fault quarantines that owner, invalidates the dependent bindings and exposes the declared safe fallback. A user can explicitly reactivate the previous approved artifact as a fresh generation if compatible. Never revive retired callbacks or undo already committed edits.

**Disk transaction.** Stage under a private temporary directory, verify bytes, then publish immutable digest-addressed content. Serialize local store writers. Keep a last-confirmed selection and pending update journal. Confirm selection durably off actor after runtime commit and acknowledge Apply only after confirmation. A crash before confirmation restarts the last confirmed approved selection. A confirmation error reports active-but-unsaved status, retains previous bytes and offers retry. Persist revocation/disable intent before acknowledging it, fail closed on indeterminate approval and never restart a revoked owner. Garbage collect only unreferenced managed content after retirement. Never delete author source.

**Production operations.** Install stages a disabled package. Enable asks for declared scopes and prepares. Update validates alongside the old version and waits for Apply. Disable keeps installed bytes and project nodes. Remove disables first, then releases the local selection and managed bytes after retirement. Development changes auto-apply only while the explicit session is live and scope and layout permit. On ongoing failure show the last good version, failed stage and next action.

### 8.3 Mandatory race tests

Use controlled barriers, no sleep-based assertions. Pause preparation, actor admission, dispatch completion, publication and retirement independently.

| Interleaving | Required observation |
|---|---|
| Candidate B starts, C starts, C finishes first | Only C can replace A. B releases all reservations. |
| Invalid code, missing binding, denied permission or failed GPU preparation | A still serves commands, views and output. No public candidate entry. |
| A's callback arrives after B commits with identical IDs | `stale_generation`, no edit, no event and no cache update |
| Node removed then undone before old result | Same UUID, different lifetime. `stale_target` |
| Open/New or save during reload | No old-project edit, no hybrid document, no history reset by reload. Save contains only a valid authored revision. |
| Grant revoked while guest awaits response | No new effect. Quarantine does not wait for guest acknowledgement. |
| Dependency update with two consumers, second fails prepare | All three previous bindings stay authoritative. Unrelated packages do not restart. |
| View or helper closes during gesture | One finalized accepted prefix, no orphan lease or duplicate effect |
| Old frame in flight, next frame starts | Each frame sees a whole plan. Old resource freed only after completion. |
| Full queues and stalled retirement | Bounded `busy` or `deferred`, responsive control path, eventual cleanup |

## 9. Workbench

Use existing Golden workbench, dock, Inspector, Outliner, menu, shortcut, command and interaction conventions. Use filled glyphs. Golden owns shared controls, interaction arbitration and isolation. The application owns the meaning of its specialized editors. Presentation is optional for every behavior that can run headless.

1. **Commands first.** A typed command has qualified ID, input/result, scope, target rules, availability, grant and effect. Menus, buttons, shortcuts, automation and scripts dispatch the same command. Check availability again on invocation. A menu item index is never an identity. Preserve existing shortcuts until the user resolves a conflict explicitly.
2. **Real controls.** Render standard controls from typed Golden nodes and ordinary item operations. An extension may supply a custom view or alternate editor for a declared target. It cannot replace validation or maintain separate persisted values. Nonmatching targets show an unavailable reason. Attachments to existing types do not take over ownership.
3. **Isolated content.** Use opaque-origin sandboxed content and narrowly scoped package assets. Separate asset access from command authority. Bind each bridge channel to the actual frame, package generation, target lifetime and approved operations. No Golden session credentials, general transport proxy, direct native window API or ambient network. Validate messages, schema, bounds and live target at the host. A stale frame cannot control a replacement.
4. **Viewport and interactions.** Golden provides host-owned viewport composition, coordinates, input capture, focus, selection, cancel and release. A package can supply controls, overlays and prepared hit-test/interaction rules. Arbitrary JS can update the next prepared state asynchronously. It never stalls pointer dispatch. Prioritize existing capture, then user-selected tool, then default. Route Escape, target deletion, focus loss and retirement to cancellation. Dense transient input uses bounded latest-value slots or ordered stroke samples according to semantics.
5. **Reload UX.** Key views by stable panel ID, target UUID and workbench instance. Preserve tab position, visibility, selection, focus where possible and host-managed view state. Swap the bridge only after successful activation. Remove dead asset URLs and refresh editor catalogs upon registry change. Offer a placeholder with an explanation if unavailable. Opening a second panel must not duplicate behavior or simulation.
6. **Manager UX.** Show Installed, Enabled, Active version, Pending version, source, requested grants, native trust, dependents, failure and retry. Support Create, Install, Review/Apply, Enable/Disable, Remove, Start/Stop Development and SDK export. Expose a registry inspector listing owners, contracts, candidates, effective choices, ordering, timings, queue drops and live/retiring counters. Show source-mapped build and runtime errors. Ordinary users need a short reason and recovery action. Keep technical detail expandable.

Prove the same command through a button, keyboard, automation and script. Include conflict resolution and undo. Open two views on different instances. Reload only one owning package, change selection, delete a target during a drag and restore its project. Verify one behavior per attachment, no stale write, correct focus and zero leaked views. Repeat project logic with no frontend.

## 10. Specialized execution

Every contract declares exactly which execution classes it accepts. Validate at both binding and invocation. A package may combine classes through generated SDK bindings without introducing another installer or manually writing a transport.

| Class | Allowed work | Deadline/fallback |
|---|---|---|
| Async control | Persistent JS, services, commands, observations, I/O requests | Deadline and cancellation. Return result later. |
| Prepared interaction | Immutable lookup or host-validated finite rule set | Current event consumes local state. Fall back to the default interaction. |
| Bounded CPU | Wasmtime operation on a worker with typed input and output | Expire, cancel or reject. No partial output. |
| Frame/block plan | Admitted Golden Video or Audio operations over stable resource handles | Consume ready plan at the next boundary. Use declared empty, silent or still-valid previous result. |
| Native service | Approved supervised process via bounded asynchronous protocol | Time out, disconnect and retire. No waiting on a real-time path. |

A faster execution class never grants more authority. Declare data formats, execution owner, maximum retained bytes, admission limits and disposal proof. A ready result may be reused only for a matching live owner and valid input/layout key. Stop output on revocation.

### 10.1 Compiled CPU

- Start with a pure core Wasm module, one 32-bit memory, no ambient imports or WASI, SDK-generated typed bindings and a fresh instance per invocation. Use Wasmtime fuel, memory/stack and deadline interruption from initialization through output. Cache only compiled code keyed by validated bytes and runtime settings under a byte/count cap.
- Define the initial generated guest ABI as exported `memory`, `alloc(len:i32) -> i32` and `run(ptr:i32,len:i32) -> i64`. High 32 bits of result are offset, low 32 bits length. Validate all spans with checked arithmetic before copying. Use canonical UTF-8 schema payloads for structured calls and explicitly declared packed little-endian arrays for bulk numeric calls. Never interpret returned bytes as an authored edit without normal proposal validation.
- Initial caps are 2 MiB module, 16 MiB guest memory, 1 MiB per binary direction, eight compiled entries and 64 MiB retained compiled code. Use the tighter control cap for JSON. Establish and publish a finite fuel schedule with a conformance workload before enabling. Exercise initialization loop, timeout, invalid span, oversize result, trap, cancellation, successful next invocation and shutdown.
- Compile and run away from capture and rendering. Produce an immutable prepared result. A cache miss triggers preparation. Do not copy the prototype's synchronous guest invocation on a layer cache miss.

### 10.2 Golden Video and Audio

1. Golden Video owns typed resource declarations, extents, pixel/alpha/color semantics, usage, persistent versus frame allocations, buffers, texture references, uniforms, validated WGSL, canvas primitives, instanced draws, compute and ordered passes. MapGyver owns channel resolution, composition, timing and output choices.
2. Validate bindings, resource layouts, shader interfaces, producer-before-consumer order, explicit previous-frame feedback, pass count, dispatch limits and total resident/retiring memory before publication. Reject unsupported backend features with exact reasons. Never promise a hard shader execution deadline solely from source validation. Require backend admission and local GPU approval.
3. Publish immutable plans at a render boundary. Use host-owned resource handles with owner, generation, adapter, layout and lifetime. Content keys include program digest, instance, relevant parameters, resource layout and input revisions. A behavior-only reload may preserve an unchanged simulation allocation by explicit lease transfer. A changed layout starts fresh after safe preparation. Device loss retires invalid handles and triggers controlled rebuild or unavailable output.
4. Advance simulation once per source instance and scheduler tick. Preview, Composition, mapped Screen and Recorder read the same result, including at different extents. Resample at the consumer. No pixel payloads over the control channel, CPU readback for ordinary delivery, or simulation keyed by panel visibility. Invalidate cached output on owner change even if the ordinary media revision is unchanged.
5. For Audio, prepare bounded plans off the audio callback. Exchange immutable prepared state at a block boundary. No guest calls, locks, heap allocation, waits or final destruction in the callback. Use existing module-owned real-time operations. Start with one tested gain/control binding. Silent fallback must be explicit. No arbitrary native DSP ABI.
6. Prove portable wgpu and Windows D3D11 independently. Check invalid programs, pressure on budgets, changed inputs, multiple consumers, adapter loss and retirement while frames are in flight. Use an actual synthetic signal for Audio and verify samples, block boundary and no callback waits. Unsupported builds omit capabilities.

### 10.3 Native integrations

Before launching third-party code, review the permission matrix, platform supervision design and protocol against the [system integration brief](https://github.com/Golden-Geek/MapGyver2/blob/f06e4f924fd7b0d2c8809232fac5d9ca897cc8fc/docs/plan/mapgyver-extension-host.md). Record the review and supported platform matrix. Development of other classes continues independently. No in-process third-party binaries.

- Bundle explicit OS/architecture variants and private declared dependencies in the same archive. Verify selected files, size and digest before launch. Expose exactly one approved entry per matching variant. Publish distribution requirements and notices. Decline unsupported variants. Reuse Golden IO's owned-process infrastructure and its proof of retirement. At the surveyed revision the implementation is Windows-specific. Add and qualify Linux and macOS ownership independently before advertising them.
- Use an inherited private duplex channel with length-prefixed UTF-8 control frames, a 32-bit little-endian byte length and the control limits in section 6. Define versioned messages for hello/accept, services, request, response, event, cancel, credit, heartbeat, stream open/close, error and shutdown. Host stamps identity. Negotiate protocol major, minor, schemas, quotas and transport features before ready. Unknown required features fail preparation.
- Generate host and helper bindings from one Golden protocol description. Ship at least one typed helper library and a language-neutral wire fixture. A request has a unique ID, method key, bounded payload, remaining timeout and exactly one terminal outcome. Enforce credits in both directions. Retire on malformed frames or protocol violation. Cancellation releases user-facing work immediately and retains resources until completion proof.
- Use a separate bounded shared-memory stream for bulk data with negotiated format, capacity, sequence, slot ownership, ready/release, overflow policy and shutdown acknowledgement. GPU sharing requires backend-specific handle import, adapter match, explicit synchronization and release. If negotiation fails, use only a separately advertised acceptable data path or report unavailable.
- Initial timing is 5 s handshake, heartbeat each second, unhealthy after three missed heartbeats, 2 s graceful shutdown then owned termination. Crash closes routes, fails pending calls once, revokes leases and marks the provider unavailable. No automatic replay or restart loop. Offer explicit retry after verified cleanup. A stuck owner occupies its slot and blocks replacement.
- Qualify two independent external packages. One must deliver actual service or device events. One must produce GPU frames with a native editor. Test trust refusal, changed-binary update, unsupported target, disconnect under load, helper crash, grant revocation and exit with outstanding streams. Confirm no surviving descendants, open mappings, imported textures or late edits.

## 11. Application adoption

### 11.1 First vertical proof in Golden

Create a fresh non-media fixture under Golden tests using the real `ProjectLifecycle`, `ProductionRuntime`, desktop and headless hosts. Instrument handler, transaction, subscription, generation and lease counts. Use barriers for deterministic scheduling. This is the first acceptance oracle.

| Step | Action | Exact result |
|---|---|---|
| 1 | Create a Level item with a Float `value` of 3, range 0–10, rejection policy. Run Apply with the default identity. | Value 3. No history entry for unchanged output. |
| 2 | Enable `studio.levels:double` from section 5. Invoke again before selecting it. | Still 3. Both candidates listed, default effective. |
| 3 | Choose Double as a project setting. Invoke Apply through the host command. | Choice is its own undoable edit. Command writes 6 in exactly one further edit. One committed value event. |
| 4 | Invoke again at 6. | Proposed 12 rejected. Still 6. Same history position and event count. |
| 5 | Undo the successful command. Save at 3. Close all panels and invoke headless. | Same selection and result 6. Undo to 3 before the next step. |
| 6 | Hold an old invocation at reply. Reload implementation to triple without changing ID or schema. Release old reply. | Old result rejected. Value remains 3. Next invocation yields 9. UUID, selection and undo chain survive. |
| 7 | Undo to 3. Attempt a broken replacement, then invoke. | Triple is still active and returns 9. Failed generation owns nothing. |
| 8 | Undo to 3. Disable the package. Save and reopen. | Requested key remains, effective identity gives 3 and a visible fallback. No activation from the project. |
| 9 | Re-enable the approved triple package. Invoke again. | Same UUID and requested choice, value 9, no duplicated registration or event. |

**Composition oracle.** Reset to 2 with Double selected. Enable input modifiers plus-one then times-two. Result would be 12 and must reject atomically. Reverse to times-two then plus-one and obtain 10. Disable both and obtain 4 from input 2. Add contradictory ordering edges and verify the previous chain stays effective. Run each case from a known starting snapshot.

**Publisher oracle.** Package A publishes a new typed `studio.palette.mix` feature and read-only service. Separately built B consumes its declarations and contributes an implementation. A queries registered entries without a package dependency on B. C optionally consumes the service. Start in shuffled order. Remove A, check B blocked and C still usable, restore A, then try a bad update and a cyclic call. Verify no app source changes, no stale proxy and no partial activation. Add an unrelated package and assert its generation and counters stay stable.

### 11.2 MapGyver proof

Adopt only after the Golden loop works. Use **new** packages. The following workloads define behavior to prove. They do not specify ports, retained IDs or code reuse.

1. **Media factory.** Expose a typed MapGyver media-source contribution with label, category, filled icon, settings declaration, output descriptor, optional editor and prepared render binding. Bind one existing simple built-in solid-color source through the public registration and call path while retaining its normal authored model and optimized implementation. Add an external two-color generator with typed colors and a mix parameter. Verify resulting linear color numerically at 0, 0.5 and 1.
2. **Owned instances.** Use the same catalog, item validation and factory for Add Media, a media folder, Composition, Matrix and Sequence ownership. Verify ordinary item creation, applicable `CreateMediaByType`, `CreateCellMediaByType` and `CreateSequenceMedia` paths, script factories and automation. Verify Final channel, routing, duplication, reference remapping, parent restrictions, delete, undo/redo and save/reopen. No app switch statement keyed by package ID.
3. **Real replacement.** Expose a pure selected media operation at the calculation that derives a generator's prepared color from its inputs. Built-in identity is the default. Bind a package-supplied inversion of RGB with unchanged alpha. Prepare when input changes, never per render callback. Demonstrate visible output change through selection, undo, missing-provider fallback and re-enable. Keep app validation of output format and channel ownership.
4. **Ordered records and CPU.** Author a pressure-sensitive mark editor with brush fields, ordered strokes and typed sample rows. One stroke is one atomic edit. Clear is one command and one undo step. Validate nested limits and a bad last sample. A bounded Wasm operation turns a snapshot into validated Golden Video canvas primitives. Check save, undo and identical rendered result with the editor closed.
5. **GPU and timing.** Author a stateful trail or particle field with persistent resources, ordered compute and draw, texture references and transient pointer input. Add a typed sequence preset targeting a subset of its parameters. Verify target association, overlapping preset interpolation, recomputation on scrub and restoration of base values. A preset is not a permanent rewrite of its media. Test one simulation tick shared by all consumers.
6. **Workbench.** Open a specialized editor with a real viewport, standard typed controls, overlay and context command. Check pressure, capture, target switch, close, reopen and reload during playback. Confirm Inspector, Outliner, scripts and automation agree on the same values. No runtime dependence on a visible panel.

**Additional module adoption.** Golden Video owns general canvas, instance and GPU plans, including reusable camera/navigation and gizmo helpers demonstrated in a 3D fixture. Audio proves the block-safe gain path. Timeline exposes one prepared typed sampling operation. Graph exposes one typed evaluator using its public execution model. For each register an actual built-in, one alternative, an invalid binding, a fallback and a no-module host test. Give each a separate work increment. Do not add a package requirement to applications that do not use that module.

## 12. Work packages

Use these IDs in commits, test reports and handoffs. They are **planned**, never evidence of completion. Start at X00. Work in table order unless a listed dependency allows independent progress around a recorded blocker. Dependencies are cumulative through the specified IDs. A row is a milestone, not a required commit size. Split large rows at each observable result. Do not mix the next subsystem into an unverified one.

**How to split a session.** For a first bounded assignment, do X00–X01 and stop only if that is the assigned scope. The next useful group is X02–X06, then X07–X11. Keep X12–X15, specialized classes and product adoption separately reviewable. When asked for the whole redesign, continue automatically across verified groups. A green focused test is an intermediate checkpoint.

**Test homes.** Use `golden/crates/golden_extensions/tests/` for descriptor, artifact and resolver vectors. Use `golden/crates/golden_core/engine/tests/` for transactions and races, the transport crate's `tests/` for real server parity, `golden/crates/golden_core/tests/fixtures/` for the new host, `golden/packages/golden-ui/tests/browser/` for workbench verification and `apps/mapgyver/tests/{headless,browser,fixtures}/` for product scenarios. Put guest source used exclusively in tests under those test roots. Independently shipped starters belong to the SDK distribution. Add one command per lane to the evidence log.

### Phase 0 — remove the experiment

| ID | Needs | Implement in order | Exit proof |
|---|---|---|---|
| X00 | — | Read instructions and status. Record heads, gitlink, local changes and tool versions. Locate experiment consumers by symbol and build target. Capture normal startup, a built-in media edit, undo and save/open on an isolated profile. | Evidence log exists. Distinguish unrelated baseline failures. No old package fixtures needed. |
| X01 | X00 | Detach experimental MapGyver features and packaging. Remove obsolete tests with their subjects. Regenerate product DTOs. Verify normal app. Retire Golden prototype registrations, format, examples and obsolete tests. Check other Golden consumers for build fallout. | Both workspaces build independently. Normal project smoke still passes. No obsolete startup hooks, install UI, generated types or CI jobs left dangling. |

### Phase 1 — Golden foundation

| ID | Needs | Implement in order | Exit proof |
|---|---|---|---|
| X02 | X01 | Implement IDs, schemas, canonical bytes, contract descriptors and deterministic diagnostics in the portable layer. Generate Rust-owned DTOs and TypeScript. | Golden vectors for good/bad IDs, nested bounds, schema fingerprints, fixture input and export. Second generation identical. |
| X03 | X02 | Build typed host registration, immutable registry and feature handles. Add the real fixture identity decision and a Rust test alternative. Expose host export without package execution. | Identity and selected alternative reached at the same actual call site. Duplicate default and unsupported execution rejected. Empty app starts. |
| X04 | X02 | Build new archive reader/writer, immutable store and structural inspection. Implement declared grants and offline compatibility report. | Deterministic pack/reopen, byte limits, malformed and incomplete artifacts, denied grant and failed stage leave confirmed selection intact. |
| X05 | X03, X04 | Add dependency solver, modifier order, selection and fallback policies. Implement pure candidate plan and affected closure. | Permuted inputs give identical graph, order and errors. Cycle and preference cases in section 4 pass. |
| X06 | X05 | Introduce the host manager, actor publication, typed status and leases. Wire desktop, transport, New/Open and local store. Begin with a declarative package. | Enable and disable a real catalog entry without restart on both hosts. Recreate project. Verify one registry and unchanged history. |

### Phase 2 — first complete behavior loop

| ID | Needs | Implement in order | Exit proof |
|---|---|---|---|
| X07 | X06 | Implement generic authored type, detached factory, typed fields, collections, choice persistence and missing-definition handling. | Create, duplicate, move, reference, delete, undo/redo and save/reopen with absent then restored new definition. Wrong schema stays unavailable. |
| X08 | X07 | Add one isolated QuickJS execution path, activation binding, pure proposal, command and atomic edit receipt. Use the minimal section 5 package as a new-format test fixture. | Section 11.1 steps 1–5 through production runtime. Infinite loop and invalid result fail without hanging the next unrelated operation. |
| X09 | X08 | Implement observations, causal tracking, attachments, gestures, cancellation and scoped permissions. Add service and contract publishing. | Exact event counts, rollback of bad suffix, A→B→A recursion bound, gap recovery, two independent instances and publisher oracle. |
| X10 | X09 | Implement candidate preparation, one-turn cutover, retirement, rollback before commit, explicit update/disable/remove and durable confirmation. Inject barriers and failures. | Section 11.1 steps 6–9, composition oracle and all applicable section 8.3 races. No reopened project or leaked worker. |
| X11 | X10 | Run the full loop via actual headless startup, scripts and automation. Wire desktop startup to the same facade. Verify software paths first, then smoke the real window on a supported host. Compare receipts and saved values. | Same semantic trace on exercised routes. Record any unavailable native lane for X24. This is the first usable foundation. Do not start specialized execution to work around a failed loop. |

### Phase 3 — public developer experience

| ID | Needs | Implement in order | Exit proof |
|---|---|---|---|
| X12 | X11 | Export host and publisher SDKs, generate declarations/docs, implement static extraction, strict checks, bundling and pack/validate/inspect. | Section 5 source compiles unmodified. Invalid handlers and dynamic metadata fail at source locations. Inspect cannot trigger top-level code. |
| X13 | X12 | Implement create/test/dev, session authorization, watch, diagnostics, source maps, deterministic offline tool distribution and app Create action. | Run quick start from outside the checkout with no Rust. A syntax error leaves the previous package active. A correction applies without restarting. |

### Phase 4 — workbench

| ID | Needs | Implement in order | Exit proof |
|---|---|---|---|
| X14 | X13 | Expose manager, grant review, registry explorer, selectors, command placements, shortcut conflict UI, typed controls and gestures. | Ordinary user can inspect, choose, undo and reset. Headless results match. Missing provider and conflict are visible. |
| X15 | X14 | Add isolated views, editor targeting, viewport, overlays, arbitration, view rebinding and development feedback. | Section 9 interaction suite. Retired views have no routes. Repeated open/close has no effect on behavior count. |

### Phase 5 — execution and modules

| ID | Needs | Implement in order | Exit proof |
|---|---|---|---|
| X16 | X11, X12 | Add optional bounded Wasm calls and generated guest kit. | Section 10.1 suite, including a real worker and subsequent successful call. |
| X17 | X11, X12 | Add Golden Video resource descriptors, program admission, prepared plan, frame handoff and retirement. Test offscreen first. | Valid program and forced preparation failure on supported software paths. One tick for multiple consumers. Native proof tracked separately. |
| X18 | X11, X12 | Implement independent Audio, Timeline and Graph seams one at a time. | Each has one real selected operation, observable result, fallback, rejection and absent-module case. |
| X19 | X13, X14, X17 | Complete brokered resources, documented protocol review, local trust and native lifecycle. Add platform owners, then bounded streams and negotiated GPU sharing with X17. | Fake transport and software tests before OS launch. Two independent integrations and per-platform retirement evidence remain mandatory for native qualification. |

### Phase 6 — product adoption

| ID | Needs | Implement in order | Exit proof |
|---|---|---|---|
| X20 | X15, X17 | Verify published Golden revision and pin. Register MapGyver media factory, real built-in and color decision. Add fresh external generator. | Section 11.2 steps 1–3, including owned creation, scripts, reference and output comparisons. |
| X21 | X20, X16 | Add ordered mark editor and prepared canvas result. | Package-owned brush schema and actions, one history step per stroke, one clear action, correct undo, closed-editor rendering and bounded failure. |
| X22 | X20, X18 | Add GPU field, timeline preset binding, viewport and shared tick. Finish reusable 3D helper fixture. | Section 11.2 steps 5–6 and section 10.2. Package-defined GPU bindings with two independent packages on one binary. No duplicate simulation, stale input or unrelated frame reset. |

### Phase 7 — qualification

| ID | Needs | Implement in order | Exit proof |
|---|---|---|---|
| X23 | X13–X22 software | Run independent author, two-host, lifecycle, interoperability, regression and performance suites. Freeze reproducible test artifacts and docs. | Section 13 software evidence, with all failed and unavailable lanes identified. |
| X24 | X23 software pass | Qualify actual installers, desktop, supported OS helpers, physical devices, display, recorder and GPU backends. Rerun installed SDK examples. | Per-platform evidence and support matrix. Mark incomplete lanes explicitly. No unsupported capability advertised. |

## 13. Qualification

### Proof matrix

| Proof | Exercise | Required result |
|---|---|---|
| Independent author | Export SDK from installed build. Use a clean directory outside both repos. Remove repository paths and Rust from tool lookup. Create, edit, test, pack, install, enable, update and remove via documented paths. | No private import, repo-relative link, hand-edited metadata or app rebuild. Repeated build byte-identical. |
| Cross-host | Same exact Golden-only archive on non-media fixture and MapGyver. Add an optional MapGyver entry, then test a required absent point separately. | Same core behavior. Optional entry absent with explanation. Required absence blocks only the affected package. |
| Extension as platform | Independently build publisher and consumer from exported types. Combine a command, observer, provider and custom point in a combination absent from host fixtures. | Works without a new host parser, hardcoded IDs or matching package filenames. |
| Decision parity | Same starting project, operation and approvals through desktop, headless, automation and script. Include failed last field, read-only target and repeated undo/redo. | Compare normalized graph, references, values, order, rejection code, history delta, event count and effective selection. Ignore generated IDs only via explicit one-to-one mapping. |
| Fault containment | Inject bad build, malformed payload, timeout, lost service, missing optional, queue saturation, revocation, project switch, invalid layout, helper exit and device loss. | Section 8 guarantees hold. Record failure phase, retained active generation and recovery. No partial edits or external replay. |
| Churn | 100 warm reloads alternating valid/invalid, 50 enable/disable cycles, 25 install/remove cycles and 25 New/Open cycles. Repeat with views and pending work. | At quiescence zero retired leases, handlers, active jobs, routes, helpers, mappings and GPU resources attributable to removed packages. Remaining caches within documented caps. Compare memory trend and investigate growth. |
| Determinism | Repeat resolution with ten shuffled input orders, run the same authored trace twice and regenerate bindings twice. | Identical policy, diagnostics, order and generated bytes. Explain any backend numeric tolerance in the fixture. |

### Measurements and release criteria

1. **Warm dev edit.** Measure from the final source write through debounce, compile, validate, prepare and commit to the first successful call demonstrating the new behavior. Use a small TypeScript package, constant layout, one visible editor and unrelated playback. After five warmups time 50 changes. Report p50, p95, max, failures and step breakdown. Target **p95 under 1 second** with zero lost edits, stale writes or unrelated restarts. Report cold startup and native/shader builds separately.
2. **Control health.** Capture actor time, queue high-water marks, worker CPU, memory, guest interruption, gesture latency and dropped events. Force a never-resolving promise and a blocked helper. Unrelated commands, transport and playback continue. Use a deterministic progress signal and a bounded test timeout. No waiting on a guest in a real-time path.
3. **Equivalent work.** For the same workload compare direct built-in, registered built-in with no enabled packages and external implementation. Fix project, output size, backend, device, timing, random seed, shader/operation and consumer count. Record CPU/GPU timing distributions, allocations, dropped frames, retired bytes and output equality. Separate preparation and steady-state cost. Investigate measurable regression before acceptance.
4. **Media workload.** Use fresh deterministic 1920×1080 at 60 Hz projects for canvas and GPU feedback. Warm 30 s, capture 60 s per case, three runs. Exercise Screen alone, then Preview and Recorder together, editor closed/open and a live edit. Compare exact CPU samples and stable pixel probes with declared tolerances for backend differences. Assert one advance per scheduled source tick, no simulation reset for compatible edits, no duplicate work from additional consumers and correct output at every destination. Record missed deadlines separately from displayed frames. Follow the [product qualification contract](https://github.com/Golden-Geek/MapGyver2/blob/f06e4f924fd7b0d2c8809232fac5d9ca897cc8fc/docs/progress/mapgyver-qualification-contract.md) for native claims.
5. **Isolation of evidence.** Label unit, software, headless, browser, native desktop, real GPU, physical device, installer and independent author runs separately. A mocked crash proves state handling only. A successful offscreen render does not prove display cadence. A single supported OS does not qualify another. Record OS, architecture, toolchains, binary hashes, adapter/driver, backend, commands, fixture digest, traces, expected/observed and verdict.

## 14. Verification and handoff

### Commands and working directories

Read [MapGyver bootstrap](tools/bootstrap/README.md), [FFmpeg setup](tools/mapgyver/ffmpeg/README.md), [Golden README](golden/README.md) and each checkout's CI before running. At the surveyed revision the pins are Rust 1.97.0, Node 26.5.0 and npm 11.17.0. Use the checkout's pins if they advance. Install with `npm ci` per workspace when needed. Keep Rust tests and fixtures under `tests/`. Use isolated temporary app profiles and never install test artifacts into the user's profile.

From MapGyver root before changes, record the starting state.

```powershell
git status --short --branch
git rev-parse HEAD
git submodule status
git -C golden status --short --branch
git -C golden rev-parse HEAD
rustc --version
node --version
npm --version
```

From `golden/`, run focused tests for each changed crate and relevant UI suite. Baseline names below are existing workspaces. Adjust a removed crate's command to the owner of its replacement and record it. Run the broader checks before a shared handoff.

```powershell
cargo fmt --all
cargo fmt --all -- --check
cargo check --locked --workspace
cargo test --locked -p golden_extensions
cargo test --locked -p golden_engine -p golden_transport_server -- --test-threads=1
npm run codegen
npm run check
npm test
cargo test --locked --workspace -- --test-threads=1
git diff --check
```

Integrate SDK generation into Golden codegen. Run `npm run codegen` twice, comparing generated file lists and bytes after each pass, including untracked files. Commit generated contracts with source when committing is in scope. Cover both enabled and omitted optional modules. Add explicit test runners for the new host fixture, browser and native lanes. Record the exact commands when created.

From MapGyver root on Windows, with pinned platform setup, run the relevant product checks. Run the media generator when those DTOs change. Use platform equivalents from the repository on other systems.

```powershell
cargo fmt --all
cargo fmt --all -- --check
& ./tools/mapgyver/ffmpeg/with-ffmpeg.ps1 run --locked -p MapGyver --features protocol-codegen --bin generate_media_protocol -- apps/mapgyver/ui/src/lib/media/generated
npm run check
npm run build:mapgyver
& ./tools/mapgyver/ffmpeg/with-ffmpeg.ps1 check --locked -p MapGyver
& ./tools/mapgyver/ffmpeg/with-ffmpeg.ps1 test --locked -p MapGyver -- --test-threads=1
& ./tools/mapgyver/ffmpeg/with-ffmpeg.ps1 build --locked -p MapGyver --bin MapGyver
node apps/mapgyver/tests/headless/media.mjs --workbench-ui
git diff --check
```

The workbench command needs the bundled frontend and browser setup described in the [product README](apps/mapgyver/README.md). Run it before and after the experimental removal. Exercise the built executable through normal startup, `--headless` and the existing automation routes. Use `MAPGYVER_TEST_BINARY` for the intended build where the harness supports it. Use [the existing MCP smoke](apps/mapgyver/tests/headless/mcp.mjs) for ordinary non-extension regression after its documented dependencies are installed. Create dedicated new-system headless and browser tests for section 11 under `apps/mapgyver/tests/`. Do not depend on deleted experiment tests or test-only startup modes. Verify that a filtered test command ran a nonzero expected number of tests.

### Completion ledger

Create `docs/progress/extension-redesign.md` at X00. Keep the main roadmap acceptance counts unchanged until their own gates pass. Each work package gets a short entry. Update it when work stops or a test result changes. Include exact rerun commands, including new CLI syntax, rather than marking commands in this design as already available.

```text
X__   pending | in progress | blocked | verified
MapGyver HEAD / Golden HEAD / recorded gitlink / dirty paths
Behavior delivered and public entry point
Tests and commands, cwd, feature set, count, actual result
Failure or race exercised and observed postcondition
Evidence paths, measurements, OS and hardware when applicable
Unverified lanes and precise blocker
Any deviation, why the specified approach failed, replacement proof
Next smallest unverified action and owning files
```

Keep Golden on `main` unless a branch is needed. When publishing is authorized, verify the tested Golden commit is reachable from the published remote branch before recording the MapGyver pin. Re-run consumer checks at that revision. If pushing a beta or committing and pushing all changes, follow the repository's cleanup instructions after final checks, preserving evidence and artifacts outside disposable targets. Report deferred cleanup. This plan alone does not authorize publication.

### Final review

- Can another author add a provider and another contract without either checkout?
- Does selecting it change an actual application decision while installation alone leaves existing behavior alone?
- Does every authored change use typed Golden data and the authoritative edit path?
- Can the exact caller see why a request failed, which implementation ran and how to restore the default?
- Can an older generation do anything observable after retirement except finish already-submitted work and release resources?
- Are all SDK promises backed by runnable examples and measured tests on each advertised target?
- Is any implementation effort still devoted to the discarded extension experiment? Remove it.

The redesign is complete when these answers are demonstrated by the evidence, including independent authoring, real application adoption and failure recovery.
