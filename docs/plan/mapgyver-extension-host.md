# Extension host and system integration plan

## What belongs in the host

Golden owns extension discovery, package identity, version negotiation,
permissions, process supervision, and the workbench contribution APIs. MapGyver
owns its media, render graph, Timeline, and output contracts. Each application
exposes the capabilities that make sense for its own model. Packages own their
behavior, schemas, presentation, and integration code.

The renderer accepts shader programs, bounded inputs, and GPU media textures.
The host provides the native viewport and can place a sandboxed package panel
beside or over it. A package decides how to encode and use its transient input.
An author can distribute HTML, JavaScript, and WGSL in one archive and install
it in an existing build of MapGyver.

## System integrations

Use an optional platform component inside the same archive for integrations
that need operating-system APIs or a vendor SDK. Run that component out of
process. Define its handshake and messaging independently from the MapGyver
build. Let packages publish platform support and required capabilities so the
Extension Manager can show what it can activate on the current system.

- Design a versioned host protocol with lifecycle and capability discovery,
  request cancellation, backpressure, errors, and service registration.
- Define install-time permissions for network access, devices, files,
  process launch, and GPU texture sharing. The manager should show the exact
  capability requested, the package identity, and any permission changes on
  update. Specify the enforcement and the trust shown to users on each OS.
- Establish explicit surfaces for control messages, authored edits, service
  discovery, device events, and media streams. Use native GPU handles and
  synchronization primitives for GPU interop where available. Keep resource
  ownership and retirement in the host.
- Define package activation, upgrade, disable, crash recovery, removal, and
  project reopen when the platform component is unavailable. Establish
  distribution rules for platform binaries and vendor dependencies.
- Publish a self-contained author SDK and verify two unrelated integrations
  from outside the product checkout. Use one device or service connector and
  one GPU producer with a native editor. Exercise installation, permissions,
  updates, crash recovery, and removing the extension in the app.

The system integration work starts after the permission model and platform
host protocol have been reviewed. The Slime and Drawing packages can serve
as in-app contract tests while that design is reviewed.
