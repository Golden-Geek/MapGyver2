# Matrix presets

Golden owns preset groups, member options, typed captured state, recall history
and the Preset Matrix workbench. MapGyver owns Matrix coordinates, hierarchy,
configuration and playback.

## Opening earlier projects

Matrix Configurations were retired when MapGyver adopted Golden Presets. The
project loader accepts the old empty intrinsic Configurations collection and
drops that record before restoring the declared tree. It rejects authored
configurations, configuration members and retired configuration commands
before the project can replace the active document. The same check applies
when opening with recovery enabled.

Use the original MapGyver version to remove retired configurations and
commands from a project before opening it with Golden Presets. New captures
use the shared Preset Manager and its ordinary authoring operations.

## Capture and recall

Matrix media can capture sibling order, authored enablement, transitions,
appearance and additional parameters independently. Order recall sorts the
captured rows and Columns within their current parents while retaining the
slots of uncaptured siblings. The shared recall transaction records authored
changes in Golden's history.

Loaded state is opt-in. It captures the desired Column, individual Cell
destinations and stopped Layers. A scoped recall keeps independent playback
outside the selected scope. MapGyver applies these destinations through the
Matrix playback transaction after Golden commits the authored recall.

The Loaded state transition option uses Matrix settings, cuts immediately or
uses the Golden preset's duration and curve. Audio and video evaluate the
same prepared envelope. The Matrix workbench uses a sampled preview of the
curve for its playback indicators. Opening a project still follows Play at
Load, and history replay changes only the authored settings.

## Matrix enablement

Enabled state is ordinary node metadata. Disabling a Column suppresses its
rendered Cell contributions, including outgoing retained sources, without
changing authored Cell identity, playback requests, transport position or
application-demand policy. Re-enabling resumes the current logical mix.

Column Groups apply inherited enablement to their Columns. Runtime projection
caches this state on authoring changes. Each retained clip binding remembers
its last observed Column visibility independently of its pinned Cell source.

The [desktop preset fixture](../../apps/mapgyver/tests/browser/native-matrix-presets.mjs)
exercises the shared Preset Manager against normal MapGyver startup. It checks
authored order, playback recall, history, stable Cell identities and reopening.
Its results are recorded in the [qualification evidence](../progress/evidence/presets-p7-validation.json).
