# Extension release SDK

The standalone [MapGyver Extension SDK](https://github.com/Golden-Geek/MapGyverExtensionSDK)
provides a GitHub template and reusable package and release workflows. Pin its
workflow to a commit to use the host export checked in at that same commit.

## Distribution and dependencies

MapGyver supports remote dependency downloads during user-initiated installation.
This supersedes the earlier extension redesign plan's exclusion of remote downloads.
Choose **Available**, **Install from File** or **Install from Git URL** in the
desktop manager. Inspect the selected versions, sources, digests and permissions
in the combined review before choosing **Install and enable**. Optional dependencies
are opt-in. A project, prompt or extension cannot authorize installation.

Publish a prebuilt `.golden-extension` as an asset on a SemVer-tagged GitHub
Release. Authors can [propose their repository for the Golden Extension Library](https://github.com/Golden-Geek/GoldenExtensionLibrary/issues/new?template=extension.yml)
and declare the apps on which they validated the release.

Declare required packages in `dependencies` with their IDs and version ranges.
An omitted source requests the official catalog. For an off-list publisher, set
`source` to an object such as `{"kind":"git","url":"https://github.com/example/Kit"}`.
Declare host capabilities separately in `requires`. See the [official catalog
guide](../extension-catalog.md) for admission, withdrawal and publication.

## Keep the standalone SDK current

Review the SDK alongside any MapGyver change to public extension contracts,
SDK exports, or author tooling. Cover changes to the starter and reusable
workflows in the same work. Complete these steps for every MapGyver release,
including releases whose SDK export changes only in the build version.

1. Run `MapGyver2.exe --export-extension-sdk <new-directory>` on the exact released Windows x64 host. Sync the full export into `host-sdk/` in the standalone SDK repository and update its README to identify the MapGyver release.
2. Keep the reusable workflow and local setup instructions aligned with the Golden tooling verified for that snapshot. Package the starter against the export and smoke-test the archive on the same host.
3. Push the SDK update to its default branch and verify its hosted package check. Verify the advertised MapGyver version matches the released host before reporting the MapGyver release complete. Extension repositories can adopt the verified SDK commit when updating their pins.

The original MapGyver2 workflow pins use the local snapshot from the Windows
x64 build at `1d40472422c55d2c7c6c5ca46d97ed75b37286ee`. [Windows installer qualification](https://github.com/Golden-Geek/MapGyver2/actions/runs/51177460600)

## Qualify a candidate SDK

Run the release workflow manually on the release commit to build candidate
installers. Once they pass qualification, add `Package-Run: <run ID>` on its
own line in the annotated release tag. The tag workflow verifies the package
run against the tagged commit before reusing its installers.

The Golden author SDK declares the optional `hostPanel` for extension views.
MapGyver's `mapgyver:spatial-editor` capability opens the viewport declared by
the media source. Use the candidate's generated author types and verify that
the package view opens from both the panel picker and its media row.

Current MapGyver packages enable `media-source-v2` by default. To qualify Previs
Scene against the installers, set `previs_archive_run` in `extension-previs` to a
completed `extension-media-source` run. The installer check uses that run's
archive and verifies its Previs source revision against the checkout.

The `extension-media-source` lane of [MapGyver qualification](../../../.github/workflows/mapgyver-qualification.yml)
builds the Windows x64 candidate with `native-video,media-source-v2` and the
portable Golden author toolkit from its pinned Golden revision. The candidate
check exports the complete SDK twice and compares it with the host's raw
capability export. It builds the inspection rig and palette tool in independent
author directories. The motion and clearance providers build against the
inspection rig's exported publisher declarations. The same candidate
executable installs the packages and verifies reviewed bindings in the palette
and exposure tools. The inspection rig copies owner-linked rows, logical
keys and indexed membership through the installed 3D Editor. It also uses
media source 2 minor 11 to verify a typed profile edit updates the bounds of
an owned surface. With minor 12 it reviews new native timeline clips and
typed track endpoints, applies the motion in one history step and checks
that it survives a save and reload. The
[media source contract](../media-source-contract.md#reviewed-timeline-append)
describes the opt-in policy and frame-based tool results.

For minor 13, the qualification also builds Image Window and Image Mixer from
the candidate SDK and installs both on the same host. Their [raster image
bindings](../media-source-contract.md#raster-images) link typed References to
one or more existing media outputs. The images participate in triangle views
and in the optional fullscreen resolve.

Minor 14 qualifies enum uniforms and compatible optional image References.
The installed Previs test packs the previous Scene revision, saves clear and
gradient scenes, then opens the projects with the current package on the same
candidate host. It checks the original settings and the new image binding in
Color, Depth and Freeze Frame.

Minor 15 qualifies numeric uniforms backed by compatible optional authored
settings. The image window fixture edits a color uniform and captures it in
Freeze Frame. Previs uses the same contract for its world scale and checks fog,
Depth and camera clipping on the candidate host.

Minor 16 exposes reviewed tool pose sampling. A scoped tool can use the
selected assemblies' evaluated bounds, resolved camera and actual channel
extent to plan and review a shot. The installed inspection rig checks the
same bounds across a moving hinge on a portrait output.

Minor 17 allows animation outputs to address compatible optional numeric
uniforms and exposes a positive camera focus distance in pose samples.
The installed inspection rig reviews and evaluates focus clips against
the public candidate SDK.

Minor 18 accepts a compatible Boolean in a view's `resolveWhen` path with its
default in `resolveFallback`. The image window and image mixer independently
switch fullscreen resolves on the same candidate, including during Freeze Frame.

Minor 19 supports reviewed package services for authoring tools. The Previs
qualification packs its independent recipe, motion, framing and profile add-ons
against the same SDK and publisher archive. It verifies a nested profile call,
authored geometry and motion, and a rebuild after saving and reopening.
[Previs add-on sources](https://github.com/Golden-Geek/PrevisAddons)

Minor 20 allows generation to read compatible additions in authored settings.
Minor 21 supports outline approval before a generation proposes edits. The
Previs generation check uses an isolated local model fixture to exercise a
still assembly with a live control, a world-only edit, a shot revision, an
installed recipe, a moving hierarchy expanded from an approved outline, and
explicit replacement with a loss preview. The same candidate also reopens a
project saved with the previous Previs archive.

Minor 22 adds staged generation inspection. The inspection rig samples a
proposed hinge track through the candidate host's private scene, reports an
over-limit midpoint, and offers a repair before Apply. See the [media source
contract](../media-source-contract.md#generation-and-review) for the observation
and diagnostic schemas.

Require `mapgyver.media.source` major 2, minor 7 to declare `bind` in a
proposal policy's operations. A binding addresses two writable parameters
inside the captured media. The anchor supplies the initial value after
explicit field edits. Once applied, either parameter can drive the other.
A proposal may bind a parameter on a row it creates in the same transaction.

```json
{
  "kind": "bind",
  "anchor": { "handle": "settings", "fields": ["exposure"] },
  "member": { "handle": "new-knob", "fields": ["gain"] }
}
```

For reviewed generation that opts into both bindings and repairs, include
`bind` alongside the existing variants in the repair input's `changes` list.

To run the check locally, build `golden_extension_archive` and
`golden_extension_test` in the pinned Golden checkout. Package the toolkit
with `npm run pack:extension-tool` from that checkout. Then pass the executable
from the clean MapGyver build checkout, the tool bundle and a fresh output
directory outside the source checkouts.

```sh
node apps/mapgyver/tests/package/candidate-extension-sdk.mjs <executable> <author-tool> <output> <build-checkout>
```

The output includes the host SDK, publisher SDK, standalone source directories,
archives and a report that records the MapGyver and Golden revisions and
the executable, SDK, toolkit and package digests. Use this export with the
matching candidate build. The release procedure updates the public template
with the export from the installer-qualified host.
