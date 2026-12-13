# Golden Extensions — A unified extensibility architecture

## 1. Design direction

Make extensions a fundamental part of how Golden applications are built. **An extension author should be able to participate in the same architecture that application developers use to implement features.**

The current implementation provides valuable foundations. Golden already supports package discovery, typed extension nodes, isolated panels, WebAssembly operations and GPU execution. Its principal limitation is that each new category of behavior still requires specialized host implementation. Discovery also happens once at startup.

The redesign establishes three layers of extensibility.

| Layer | Responsibility |
|---|---|
| **Golden** | Extension lifecycle, nodes, parameters, events, transactions, commands, services, workbench, permissions and development tools. |
| **Golden modules** | Optional capabilities published by Golden Video, Audio, Timeline, Graph and other reusable libraries. |
| **Applications and extensions** | Domain-specific features, behavior, editors, policies and additional public extension points. |

Every layer can consume capabilities and publish new ones. An extension can itself become a platform for other extensions.

Keep the existing optimized Rust implementations of built-in features. Progressively expose them through the same public contracts available to extension authors.

## 2. One SDK and one development experience

An author starts with **Create Extension** in the application or the equivalent CLI command.

```text
my-extension/
    extension.ts
    package.json
    assets/
    tests/
```

`extension.ts` is the single entry point. Authors can organize larger projects into additional files as needed.

The proposed public API has this general shape.

```ts
import { defineExtension } from "@golden/sdk"

export default defineExtension({
    id: "studio.my-extension",
    name: "My Extension",
    version: "1.0.0",

    requires: [],
    contributes: [],

    activate(ctx) {
        // Register behavior and interact with Golden.
    }
})
```

The SDK generates the manifest, binding declarations, compatibility metadata and distributable archive. Installation can inspect these declarations without executing package code.

The extension context provides a consistent, discoverable API.

| API | Provides |
|---|---|
| `ctx.project` | Traversal, typed queries, references, observation and project lifecycle |
| `ctx.nodes` | Node definitions, parameters, factories and instance behavior |
| `ctx.edit` | Transactions, grouped gestures, history and validated mutations |
| `ctx.events` | Filtered subscriptions, lifecycle events and custom events |
| `ctx.commands` | Callable actions, shortcuts, menus and automation |
| `ctx.ui` | Inspector integration, panels, controls, overlays and interactions |
| `ctx.services` | Discovering, consuming and publishing typed services |
| `ctx.resources` | Files, network, devices and external integrations |
| `ctx.features` | Capabilities supplied by installed Golden modules, applications and extensions |

The installed application exports its complete SDK description. The development tools use it to generate autocomplete, documentation, types and compatibility checks.

Extend the existing `golden_extension` executable into one authoring tool with `create`, `dev`, `inspect`, `test`, `validate` and `pack` commands.

Authors can develop outside the application repository, using their preferred editor, without compiling Golden or installing Rust for ordinary TypeScript development.

## 3. Make behavior genuinely extensible

Replace the existing static capability lists and application-specific contribution parsing with a shared, versioned registry of **feature contracts**.

A feature contract defines what a feature accepts, what it produces, how implementations participate, its lifecycle and its execution constraints.

Support six fundamental ways of extending an application.

| Mechanism | What an extension can do |
|---|---|
| **Contribute** | Introduce new types, functionality and user-facing choices |
| **Observe** | React to changes and application activity |
| **Modify** | Transform inputs, proposals or results through an ordered chain |
| **Provide** | Supply an implementation of a requested capability |
| **Replace** | Become the selected implementation of an existing behavior |
| **Publish** | Define new contracts and services for other extensions |

### Application architecture

Introduce a public Rust registration API through Golden's application lifecycle. Applications and reusable modules register their contracts, built-in implementations and default policies through it.

Each contract specifies whether it accepts multiple contributions, ordered modifiers, a selected provider or a single replacement. Golden handles discovery, ordering, activation and conflict reporting.

New application features should expose reusable decisions and operations through these contracts. Existing features should migrate incrementally, prioritizing shared infrastructure with the greatest reach.

This is the most important architectural investment. An application must expose a decision before an extension can influence it. Once exposed, entirely new implementations can ship independently of application releases.

### Golden document integration

- Extension-defined objects participate in ordinary Golden item creation, hierarchy, references, duplication, persistence, scripting and automation.
- All authored settings use individually typed Golden parameters and real Folder nodes.
- Extensions can attach behavior to existing objects without taking ownership of their implementation.
- All authored mutations pass through Golden's existing authoritative transaction and application validation mechanisms.
- Subscriptions receive committed changes with origin information, revision tracking and protection against recursive feedback.
- Behavior runs independently of whether a panel is visible.

### User control and composition

Enabling an extension makes its additional features available. Changing existing behavior requires an explicit, reversible user choice.

Project-affecting choices persist with the document. Editor preferences remain local. Installation and trust decisions always remain local.

Extensions can declare required and optional dependencies, publish typed services and expose their own contribution points. Golden resolves compatible versions, rejects dependency cycles and reports unavailable capabilities before activation.

## 4. One authoring model, multiple execution environments

Authors should encounter additional execution capabilities only when their feature requires them. Everything remains part of the same extension project, lifecycle and distribution package.

| Execution | Intended use | Implementation |
|---|---|---|
| TypeScript | General behavior, automation, coordination and services | Isolated, persistent QuickJS workers |
| Workbench | Custom presentation and interaction | Golden controls and isolated web content |
| Compiled CPU | Intensive computation and bounded custom evaluation | WebAssembly through Wasmtime |
| GPU | Rendering, computation and resource processing | Golden Video programs and host-managed GPU resources |
| Native | External SDKs and unrestricted operating-system integration | Explicitly trusted, supervised helper processes |

Reuse Golden's existing script and worker infrastructure, including [QuickJS execution limits](https://bellard.org/quickjs/quickjs.html) and [Wasmtime execution controls](https://docs.wasmtime.dev/examples-interrupting-wasm.html).

**The public SDK remains unified across these environments.** Generated bindings handle communication, resource references, cancellation and ownership. Authors do not implement transport protocols or separate installation mechanisms.

### Performance-sensitive behavior

Every feature contract declares its execution requirements.

- Ordinary behavior runs asynchronously against immutable observations.
- Interactive decisions use locally available state, prepared behavior or bounded evaluation.
- Real-time operations consume prepared execution plans with explicit resource and timing limits.
- Heavy processing uses bounded workers or GPU execution.

The control actor, rendering thread and audio callback never wait for arbitrary extension JavaScript or native process responses.

Golden Video exposes reusable GPU resources, typed bindings, ordered passes, synchronization and resource lifetime management. Application-specific rendering semantics remain in the application. Extensions can participate in the existing processing graph without sending pixels through the control protocol.

### Native integrations and permissions

Common external access is available through permission-controlled Golden APIs.

For integrations requiring arbitrary native libraries, the SDK can add a platform-specific helper to the same package. Golden launches and supervises it using a versioned, language-independent communication protocol.

Provide generated native bindings, request cancellation, backpressure, service discovery, shared-memory streams and negotiated GPU sharing where supported.

Native helpers require explicit trust because they can operate with the user's operating-system privileges. Display that distinction clearly during installation and updates. Extend Golden's existing process ownership infrastructure to cover supported platforms.

Exclude third-party native libraries loaded directly into the application process.

## 5. Live development and production updates

Replace startup-only discovery with a persistent extension manager shared by desktop and headless hosts.

Each active package has a generation that owns its registrations, workers, subscriptions, UI, services and runtime resources.

A reload follows a coordinated sequence.

1. Build and validate the candidate package while the existing generation continues running.
2. Resolve dependencies, permissions and compatibility.
3. Prepare the replacement runtime, resources and registrations.
4. Transfer compatible transient state and validate any required authored-data migration.
5. Switch affected registrations together at a safe execution boundary.
6. Retire the previous generation once outstanding work and resources have finished.

A failed preparation leaves the previous version operational. Reject callbacks belonging to retired generations.

**Development mode** watches source changes, rebuilds affected components and reloads automatically. Preserve authored objects, identities, open editors and selection. Provide source-mapped errors, logging, performance inspection and a live registry explorer.

**Production mode** lets users install, update, disable and remove extensions without restarting the application wherever compatible. Users explicitly activate prepared updates. Defer disruptive handoffs involving exclusive devices or incompatible active state until a safe transition is available.

Missing extensions preserve their authored data and references. Display unavailable functionality and allow restoration after installation.

## 6. Implementation and qualification

| Phase | Deliverable |
|---|---|
| **1. Foundation** | Golden contract registry, generated SDK descriptions, dependency resolution, permissions and registration ownership |
| **2. Runtime** | Persistent TypeScript behavior, event subscriptions, transactions, services and coordinated live reload |
| **3. Author experience** | Single-entry SDK, CLI, automatic packaging, documentation, development connection and diagnostics |
| **4. Workbench** | Unified contribution APIs for commands, controls, editors, interactions and replaceable behavior |
| **5. Specialized execution** | Optional compiled CPU, GPU and native integration facilities behind the same SDK |
| **6. Application adoption** | Migrate shared Golden modules and MapGyver feature families to public contracts, with built-ins registered as default implementations |
| **7. Qualification** | Independent authoring, lifecycle, interoperability, compatibility, performance and failure-recovery testing |

### Acceptance criteria

- An independent author can create, develop, package and install an extension using only the public SDK.
- The same package can run across compatible Golden applications and discover their additional capabilities.
- Third-party implementations can participate alongside built-ins, modify behavior and become selected replacements.
- One extension can introduce a capability that another independently developed extension consumes.
- Development reload preserves document state and unrelated runtime activity. Target under one second for ordinary warm TypeScript edits.
- Invalid updates, execution failures, dependency loss and helper crashes remain contained.
- Repeated installation, reload and removal release registrations, processes, subscriptions and GPU resources.
- Identical authored operations behave consistently through desktop, headless, scripting and automation entry points.

Use contract-level conformance tests and independently authored packages with previously unseen combinations of capabilities. Measure performance against equivalent built-in execution. Run pinned, locked software checks before native qualification.

### Migration decision

Adopt a clean break from the current extension SDK. Retain proven Golden infrastructure, introduce a new package and authored-extension format, and port existing packages to the redesigned public API. Preserve ordinary application projects and prevent unsupported legacy extension data from being silently discarded.

Keep shared mechanisms and generated contracts in Golden. Publish and verify the Golden revision before updating MapGyver's pin.

**The ultimate design criterion is that extending Golden becomes an ordinary way of developing Golden software.** Application developers, module developers and extension authors share the same feature architecture, while users encounter one coherent extension system.
