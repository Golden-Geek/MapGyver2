# MapGyver status

**Updated 3 December 2026 · `█████████░` 86% accepted (130/151 checks, 9/20 phases complete)**

**Latest delivered:** Windows 4× anti-aliasing saves 126.6 MiB per tested 1080p or 4K Screen
generation. Pixel, allocation and retirement checks passed on Intel and NVIDIA.
[Checks](mapgyver-m14-antialiasing.md#direct-source-over-compositing--2026-11-25)

**Now:** For 4× anti-aliasing, NVIDIA 1080p still meets the timing budget. NVIDIA 4K and both
Intel sizes improved and still exceed it. Further rendering optimization and physical recovery
verification remain.
[Timing](mapgyver-m14-antialiasing.md#sustained-comparison--2026-11-25)

**Manual action needed now:** None.

[Implementation plan](../plan/MapGyver_Implementation_Plan.md) · [Detailed progress and evidence](mapgyver-ledger.md)

## Sequence audio continuity, 9 December 2026

Layer gain, block volume and envelope edits ramp into playback over 10 ms without discarding
queued sound. Moving a different clip or collapsing an Inspector section no longer restarts
the audio queue. The audio producer keeps rendering while the project actor handles editor work.

## Matrix styling, 9 December 2026

Layers, Columns and populated Cells use the Sequence Timeline's rounded cards and soft shadows.
Tinted Group panels wrap their members on both axes. Empty slots stay subdued, and Cell
controls remain readable over bright thumbnails. Selection and playback have separate cues.
[Workbench check](../../apps/mapgyver/tests/browser/native-matrix-grid-colors.mjs)

## First media on a Screen, 9 December 2026

Creating the first media in Medias assigns it to the first Screen's first Surface if that Surface
has no source. If the Screen has no Surface, MapGyver adds one. Creating media never creates a
Screen or replaces an existing source. Undo removes the media and its automatic assignment together.
[Workbench check](../../apps/mapgyver/tests/browser/first-media-screen.mjs)

## Native preview switching, 9 December 2026

Screen Warping returns to a live local Video without repeatedly opening the decoder on quick tab
changes. The workbench checks frame installation as soon as the native window accepts the frame.
Matrix Layers and Media Preview keep showing the previous image while a newly selected source
prepares. The Windows fixture sampled the actual composited window, including switches to a
cold decoder. Screen Warping shows a notice when its Screen is disabled and clears it when
the Screen is enabled again.
[Workbench pixel check](../../apps/mapgyver/tests/browser/preview-tab-handoff.mjs)
[Disabled Screen check](../../apps/mapgyver/tests/browser/screen-disabled-preview.mjs)

## Empty media editors, 9 December 2026

When no media is open, the Matrix, Sequence and Composition editors offer **Add a new Matrix**,
**Add a new Sequence** or **Add a new Composition**. The button adds the media to Medias and
opens it in the editor. Undo removes the new media in one step.
[Workbench check](../../apps/mapgyver/tests/browser/empty-media-editors.mjs)

## Sequence Media, 9 December 2026

Select Sequence media to edit its Timeline node in the standard Inspector. Set FPS there
(whole numbers from 1 to 1000, default 60). The playhead, cue and trigger times, curve keys and block timing use its frame grid.
Open the docked Sequence Editor for track editing. Press Space in the focused timeline to toggle
playback. Press F to frame selected blocks, cues, triggers or curve keys, and H to fit the full
Sequence. Drag its blue overview horizontally to pan or downward to zoom in. Double-click or
right-click the overview to reset. Right-drag on either bar to select a range and zoom to it.
Scroll over either bar to zoom smoothly, or Shift-scroll to pan.
Scrub on the numbered ruler or drag the current time to scrub in frames. Hold Shift to snap to
cues, triggers, curve keys and clip edges. Right-click the numbered ruler without dragging and
choose **Set end here** to change the Sequence duration. Playback holds while the pointer is down
and resumes on release only if it was playing. The Magnet icon turns gray
when snapping is off. Drag the total time to adjust duration in frames, or double-click either
clock to type a value. Duration, clip timing and fades, cues, and trigger flags update their
Inspector parameters while you drag. Each completed drag is one Undo step. Both clocks use
fixed-width digits for hours, minutes, seconds and milliseconds.
Double-click the cue bar or a trigger lane to place a marker. Cues have rounded labels with soft
shadows. Pause and jump cues keep distinct icons and colors. The taller cue bar leaves room to show
each jump's destination with a thicker arrow. Double-click the name of a cue, trigger, layer, or
group to rename it in place.
Select a Media or Audio Block and press F2 to rename it. Each trigger has a full-height pole and a rounded flag.
Drag horizontally to retime it or vertically to move its label along the pole. Edit curve keys
directly in the layer. Click a layer card or empty lane to select it in the Inspector. Drag from
either area to reorder the layer, or onto the center of a group to nest it. Drop below the group's
last child to move a layer out, even when the group is the last row. Clips, markers, and resize
handles keep their own gestures. Right-click a label for its node menu. Layer groups keep their
inset layer cards and soft shadows inside one tinted panel. Resize dividers thicken and fade back on hover.
Compact mode animates the row height, shows only timing lines for triggers and diamonds for curve
keys, and hides a group's children. Use the layer's padlock to prevent Timeline edits without
affecting playback. Locking a group also locks its child lanes. Right-click a Media Layer lane
to add media at the pointer, or double-click an empty spot to choose a file in the desktop app.
Double-click a Video block to replace its file in place. Replacing a linked Video leaves the
library Video unchanged. Double-clicking other Media Blocks leaves them unchanged. Video blocks
show frames sampled along the clip. A new Video clip fits its source when the duration
is known. New Video and Audio clips fitted to a file extend Total Time if their end would
otherwise run past it. Replacing the file shortens the clip if its current trim no longer fits.
A longer file leaves the clip length unchanged. Sources with a known duration limit block trims.
The pointer preview stops at the source or Sequence boundary. Moving preserves the clip's
length, offset and fades. A trim updates its related timing fields together. Striped borders
show which source edges were trimmed. Double-click a striped edge to restore that end of the
source as far as the Sequence bounds allow, keeping the opposite edge fixed.
New clip-owned Videos use the clip's Block Timing controls
for trims. Existing source crops and reusable Video crops remain editable. Nested Sequence timing
is unchanged.
Filmstrip requests yield during playback. Moving another clip leaves loaded frames alone, and
zooming reuses existing frames until finer ones are ready. Thumbnails keep the full picture,
with perforated borders for movies and a readable name and media icon on each sourced clip.
Shader strips sample Sequence time. Other renderable media reuse a still. Fade handles
highlight under the pointer with a resize cursor. The diagonal meets the rounded grip at
its tip, inset from the clip border. Dark triangles show each manual fade and diagonal
stripes show where clips overlap, including as you drag. A Shader clip uses its
Sequence's playhead for shader time, including on seeks, pauses and loops. The same
Shader opened on its own still uses the renderer's clock.
The Windows workbench
check exercises pointer gestures, undo, cue navigation and nested rows. Drag a Media
or Channel onto a Media Layer to reference it. Alt-drag copies its media and preserves the
selected output. The workbench check reads the crossfade pixels from Media Preview and
a mapped Screen, then follows that Screen through a pause cue and repeated loops with
the editor hidden. Two overlapping blocks can play the same movie at different offsets, including
through a nested Sequence and Composition. The library movie keeps its own playhead.
Sequences prepare the next nearby Video before the cut when a decoder slot is available. The
clip stays hidden until its authored start and uses the prepared decoder when it becomes visible.
During a scrub or cue jump, the playhead responds immediately. Media Preview and Screen
rendering keep the last complete Sequence image while the destination video decodes.
Playing jumps keep running on the Sequence clock and discard completed frames that no longer
match the requested source time. An authored gap still clears the output.
The Windows pixel regression covers cold cuts, backward seeks and a cue jump while playing.
The reported project showed no black frames in 20 paused jumps across 720p, 1080p and 4K
Sequence canvases at 24–120 FPS. Cold files can still take time to reach the exact requested frame.
Cues live under Timeline → Cues. The Jump to Cue picker is scoped to that container.
Embedded movie audio follows block offsets, fades, overlap weights, the Video source's Audio
setting and Sequence loops. Audio Layers share the Media Layer's move, trim, fade, overlap and
trim-reset gestures. Double-click empty space in an Audio Layer to choose a file, or double-click
an Audio Block to replace it. The block Inspector exposes Audio File, Volume and left/right
virtual outputs. The layer Inspector has its own Gain. Audio Blocks show the waveform for the
visible part of the source, including after a trim or file replacement.
Right-click a clip and choose **Edit Envelope** to add or move keys, or use the curve button to
edit all clip envelopes. The editor marks 0 dB (unity), attenuation, and silence. Press Escape
while focused on the editor or click its close button to return to the clip. Curve Inspectors
use the standard header without a key count or a shortcut to select the node.
Envelope positions are relative to the clip's current length. A trim rescales the curve to the
new length, and moving the clip keeps its shape. Playback combines the curve with clip volume,
layer gain and timing fades.
Block Timing lives under Parameters, next to Positioning on Media Blocks.
Media Layers have Positioning too. Both start with a centered, full-size box in Fit mode.
Select a Sequence, layer or clip and open the Composition panel to move, resize or rotate
layers and clips in 2D. Undo also restores the values shown in the Inspector.
Curve layers publish their sampled value and trigger layers fire when playback crosses a flag,
including through loops and cue jumps. Each layer's Seek Behavior controls how it responds
to scrubbing. Dedicated App Control layers, layer/group blending and channel exposure,
and external timecode remain open.
Each docked Sequence Editor remembers its last Sequence on UI reload and when reopening the saved
project. Use the tab's content lock to keep it on that Sequence while selecting another one.
[Editor workflow check](../../apps/mapgyver/tests/browser/sequence-editor-workflow.mjs)
[Audio Layer workflow check](../../apps/mapgyver/tests/browser/sequence-audio-layer.mjs)
[Layer reorder check](../../apps/mapgyver/tests/browser/sequence-row-drag.mjs)
[Compact rows and layer locks check](../../apps/mapgyver/tests/browser/sequence-layer-locks.mjs)
[Workbench check](../../apps/mapgyver/tests/browser/timeline.mjs)
[Native Video cut check](../../apps/mapgyver/tests/browser/native-sequence-video-cut.mjs)
[Native Video seek check](../../apps/mapgyver/tests/browser/native-sequence-video-seek.mjs)
[Transport shortcut check](../../apps/mapgyver/tests/browser/sequence-transport-keyboard.mjs)
[2D positioning check](../../apps/mapgyver/tests/browser/sequence-positioning.mjs)

## OMT video, 8 December 2026

Windows x64 adds OMT as a Media kind and a Screen target. Media can pick a discovered sender
or enter a direct address. Screens publish composed opaque video with the authored name,
resolution and frame rate. OMT audio routing is not included.
Independent OMT peers verified the composed pixels at 128×72 and 24 FPS before and after a
project reopen on the Windows workbench. Silent installer qualification remains pending.
[Usage and SDK setup](../architecture/mapgyver-omt.md) ·
[Native round-trip check](../../apps/mapgyver/tests/browser/omt-roundtrip.mjs)

## Media authoring, 8 December 2026

The Medias root no longer shows Commands, Import Picture, or Scripts in its Inspector.
Picture files still use the Medias add menu, drag and drop, or the media's File parameter.
Existing scripts and commands remain available through the project Outliner.
[Inspector check](../../apps/mapgyver/tests/browser/catalogs.mjs)

The standard Golden Inspector shows Channels above Media Parameters. Matrix sections use names
such as Cell Parameters, Layer Parameters, and Column Parameters. Creating Video or Picture in
the desktop workbench opens the file picker, including from a Matrix Cell. Cancelling leaves
the new media unconfigured. MapGyver now uses unversioned node types and does not upgrade
projects saved with the previous versioned types.
The workbench check exercises both creation paths, cancellation and Save/New/Load with a
stand-in for the native dialog.
[File-picker check](../../apps/mapgyver/tests/browser/create-media-file.mjs)

## Matrix follow-up, 8 December 2026

With Cell Size disabled, Fit Mode uses the full Layer canvas as its destination. New visual
media keeps its aspect ratio by default. Removing media in the Matrix clears the Cell and its
parameters in one undoable edit. The Add Media menu offers **Audio Only** below the visual
types, with a file picker in the desktop workbench.
[Cell placement](../architecture/mapgyver-cell-placement.md) ·
[Workbench check](../../apps/mapgyver/tests/browser/create-media-file.mjs)

Matrix-level App Control follows the media's active use across Column changes. Play at Load
is optional and selects the first enabled Column when a project opens. Video Cells show
contrasting position and loop fills above the thumbnail. Column and Group navigation triggers
remain available in the Inspector and through automation without occupying the grid headers.
[App lifetime check](../../apps/mapgyver/tests/browser/matrix-app-lifecycle.mjs) ·
[Cell progress and reopen check](../../apps/mapgyver/tests/browser/matrix-video-progress.mjs)

Video and loop fills now move between transport updates in both playback directions.
Pauses and loop wraps still show the exact position, and reduced motion disables the animation.

Video feedback no longer invalidates an owned Cell's source binding during a relaunch.
The regression checks the advancing transport and the actual rendered pixels through an
exposed Group after both Cuts and timed launches.
[Matrix Video relaunch check](../../apps/mapgyver/tests/browser/matrix-video-relaunch.mjs)

Reloading the Windows workbench no longer lets Matrix thumbnail decoding take ownership of
live Video frames. An independent Rectangle capture and Screen Warping pixel checks passed
three reloads with the same Matrix launch still playing.
[Video UI reload check](../../apps/mapgyver/tests/browser/matrix-video-ui-reload.mjs)

App Control's Window setting now offers Minimized. The Windows launch test verifies a
minimized, visible window without activation alongside the unchanged Normal and Hidden modes.

Unrelated Inspector edits no longer lock Matrix or Screen Warping controls while their editor
views refresh. Matrix playback uses live trigger availability, while edits that depend on changed
geometry still wait for it to be current.
[Windows control availability check](../../apps/mapgyver/tests/browser/editor-control-availability.mjs)

Matrix Prev/Next pairs follow the authored Column Group depth and align at the right of
each header row, with a permanent pair for flattened Columns. Middle rows step past whole
Groups and visit Columns that aren't inside a Group at that depth.
[Matrix navigation check](../../apps/mapgyver/tests/browser/matrix-triggers.mjs)

Default folder accents distinguish Media (green), Matrix elements (lavender), Screens and
Warping (blue), App Control and OSCQuery (amber), Audio (teal), and organization (slate).
They preserve existing custom colors and collapsed sections on project reopen.
[Folder palette check](../../apps/mapgyver/tests/browser/folder-colors.mjs)

The Matrix owns the default Transition Time. Layer, Column and Cell overrides retain their
typed values. Navigation follows the level of its header, and Column/Group wait policy can
inherit from the Matrix. App Control neighbors respect group depth. Exposed Layer and Group
names appear in source choices, and Matrix Cells show the configured sender or media filename.

Saved OSCQuery Parameter Controls can wait for discovery after a managed app starts. Scope
applies and restores readable remote values as the playhead moves. Unity App Control exposes
`fullState` alongside the relative state, and Kill App force-stops the owned tree without
restarting it on the current demand. The existing Unity player export and MapGyver installer
were not replaced.
[Playback contract](../architecture/mapgyver-matrix-controls.md) ·
[OSCQuery scope and state checks](../../apps/mapgyver/tests/headless/matrix-oscquery-transport.mjs) ·
[Managed restart and late catalog checks](../../apps/mapgyver/tests/headless/matrix-oscquery-managed.mjs)

## Matrix Cell Inspector and App Control

App Control exposes a read-only State Parameter with Offline, Launching, Running, Connected
and Quitting. The Matrix shows Launching and Quitting as icons and keeps short starts visible.
OSCQuery's separate Connected feedback is unchanged. The orange
connection warning only appears after an app has run for three seconds without a connection.
[App state and warning check](../../apps/mapgyver/tests/browser/matrix-app-lifecycle.mjs)

Selecting a Matrix Cell shows its owned Media or Media Reference first in the Inspector.
App Control checks for an OSCQuery connection after the App file is set, even if the
Column or Column Group was created earlier. **Connected** is read-only Golden feedback in
the OSCQuery section and drives the status icons in the Inspector and Matrix headers.
The Port field can be edited only in **Local Port** mode. **Server** is editable only in
**Select Server** mode. In **Auto**, it shows the connected server name or the expected
name in angle brackets, such as `<Fixture Player>`, until connected.
MapGyver retries disconnected OSCQuery endpoints automatically.
Readable App Control fields and parameters targeted by Parameter Controls follow live
value changes from OSCQuery servers that advertise LISTEN, including Unity OSCQuery.
[Cell Inspector check](../../apps/mapgyver/tests/browser/matrix-owned-media.mjs) ·
[OSCQuery workbench check](../../apps/mapgyver/tests/browser/matrix-oscquery.mjs)

## Media FX

The Media Inspector's **FX** manager runs Shader Media in order at the parent output's
resolution. Add a shader or copy an existing single-channel Shader Media into the stack.
Texture 0 starts with the media image and takes the preceding effect's output thereafter.
Each effect can be inspected and previewed in the Shader Editor. Use the enable and reorder
controls to bypass or rearrange effects.

The Windows workbench and an independent Spout receiver checked ordered output across two
channels, an individual stage, live resize, bypass, Undo/Redo, removal and project reload.
Matrix Final and exposed Layers each received the stack once.
[Workbench pixel check](../../apps/mapgyver/tests/browser/native-media-fx.mjs)

## Screen masks

The Screens list stacks from top to bottom. New Surfaces and Masks appear at the top. Add a
Rectangle, Circle or Bézier Mask from a Screen's add menu. Each mask affects the Surfaces below it.
**Subtract** removes the shape,
**Intersect** keeps the overlap, and **Add** starts an aperture or restores an area cut by lower
masks. **Reverse** uses the area outside the shape. Select a Mask in Screen Warping by clicking its
outline or interior. **Show masks** displays all yellow guides. Drag handles to update coverage
as you move. Rotate Rectangles and Circles with the rotation handle. The Circle's X and Y scale
handles turn it into an ellipse.

Bézier anchors are edited in Screen Warping and hidden from the Screens list. Double-click the
outline to insert an anchor while preserving the curve. Double-click an anchor to remove it.
Select an anchor to expose its tangent handles. Drag a tangent to rotate both linked handles,
Alt-drag to unlink them, and double-click a tangent to link them again. Mask settings, anchor
positions, tangent offsets and linking are Golden Inspector parameters.

Mask compositing uses the Windows native renderer.
[Workbench pixel check](../../apps/mapgyver/tests/browser/screen-masks.mjs) ·
[Native input check](../../apps/mapgyver/tests/browser/native-screen-masks.mjs) ·
[History and persistence check](../../apps/mapgyver/tests/screen_masks.rs)

## Desktop updates

MapGyver checks for newer releases in the background. **Update available** opens the changelog,
and **File → Check for Updates** checks on demand. The Windows workbench passed tests for
download progress, cancellation, retry, browser fallback and protecting unsaved work.
Release signing is configured for beta 7. Windows and macOS still need an installed
upgrade check between signed releases. Debian packages use the browser download.
[Release signing setup](../../apps/mapgyver/README.md#desktop-update-signing)

## Matrix Column Group navigation

**Previous/Next Column Group** steps through top-level Columns and Groups in document order.
Each Group counts as one step and launches its first enabled Column.
Group headers highlight while a descendant Column is active. The Windows workbench verified both
navigation directions and that the highlight follows playback through nested Groups.
[Transport check](../../apps/mapgyver/tests/browser/matrix-triggers.mjs)

## Matrix Cell extensions

Hover over a media Cell to reveal its resize arrow. Once extended, the arrow moves to the last
Cell of the span. Drag it to preview a new endpoint and any occupied Cells along the way.
The grid scrolls as you drag near an edge. Escape cancels, and the arrow keys adjust the span
while the handle has focus. You can also set **Extend** in the Cell's Inspector.
The grid identifies the original and its continuations. A covered Cell with its own media
shows a warning and plays its own media. The span still applies to later unoccupied Cells.
Browser automation verified hover visibility, following the preview endpoint, resizing from
the last Cell with the original offscreen, conflict warnings, keyboard focus and Undo/Redo.
[Workbench check](../../apps/mapgyver/tests/browser/matrix-cell-extend.mjs)

## Webcam Media

Webcam channels use Windows Media Foundation on native Windows builds. Select a camera
and a device-reported mode by resolution, frame rate and format. The Inspector exposes
the driver's writable camera controls with their ranges and available automatic modes.
The Media's Resolution and Fit Mode also work with cameras that offer a single capture mode.
Project files retain the device, mode and control overrides.
Windows browser automation verified live preview from the integrated camera at 2560 × 1440,
a 640 × 480 media output, live brightness changes, and project reload.
[Checks](../../apps/mapgyver/tests/browser/webcam.mjs)

## Kinect v2 Media

Windows x64 Kinect v2 channels can show RGB, Depth, IR, or User Masks. RGB has brightness,
contrast, and saturation. Depth has near and far clipping in millimeters and five gradients.
User masks have colored and white modes with a transparent background. Channel settings are
independent and persist with the project. Live capture uses Kinect for Windows Runtime 2.0.
Grading, clipping, and palette edits use the current frame and retain the active sensor session.

## Web Media in development

The WebGL and WebGPU fixtures render changing frame numbers and respond visibly to pointer and
keyboard input in standalone Edge. Golden's sandboxed Windows CEF helper rendered WebGL and
WebGPU on an NVIDIA GeForce RTX 5080 Laptop GPU. The smoke test copied browser textures across
processes through D3D11, clicked and entered Unicode text, resized the viewport, and closed the
page and helper. A separate D3D11 test checked exact copied pixels and bounded storage.

MapGyver can author Web channels on Windows and render HTTP(S) pages in its existing Screen
and preview pipeline with a staged helper. An independent Spout receiver verified the original
viewport, a Golden Click at a normalized pointer position, and reflow at a new resolution.
The same Screen test opened the dockable Web Interaction panel in the Windows workbench
and verified dragging, wheel input, double-clicks, Unicode text with a keyboard shortcut, and
retention of the page's state after the panel closed.
The browser workbench also drove the same Screen at 2× device pixel ratio with pointer
input and a keyboard shortcut.

The first Golden click now opens a configured page before it has a visual consumer.
Windows desktop and headless tests verified that the page received the input while frame
publication was paused. The desktop Screen picked up the same page and showed its updated
pixels. After the last visual consumer closed, the page still accepted input and resumed
from the same state when a Screen requested it again.

On Windows, the independent Screen receiver also verified local HTML playback from inside
and outside the project, with WebGPU and sibling assets served from the channel's HTTPS origin.
The fixture checked that requests outside the mounted directory were rejected, including through a
junction. Reload preserved the live tab's session storage. Reopening the project restored only
the original channel's cookie and local storage, and the duplicate kept its own profile.

The development machine has a verified helper in the normal per-user runtime directory.
MapGyver loaded the Golden Geek particle page, Google France, and the Golden Geek home page
through that runtime and received GPU textures for each.

Windows x64 first-use provisioning passed with the staged 189 MB CEF archive and a test pin.
An unused Web channel stayed idle. First interaction triggered the download. An interrupted
transfer left no installed package, the retry showed percentage progress in the browser
workbench, and the installed helper recovered from forced termination without another download.
A fresh MapGyver process opened the cached runtime with the archive server offline.
[First-use fixture](../../apps/mapgyver/tests/headless/web-runtime-provisioning.mjs)

On Windows, a page can opt in to typed controls that authors add as Golden Parameters from
the Web Interaction panel. Independent Screen pixels verified Inspector edits, automation,
and restoration after reload and project reopening. A replacement page declaring the same
IDs started with its own values, and an Add addressed to the previous document was rejected.
Dragging an exposed numeric parameter updates the running page while its Screen output continues.
[Page author API](../web-media-controls.md)
[Screen fixture](../../apps/mapgyver/tests/browser/native-web-controls.mjs)

Web pages can also declare a `point2d` control as a Golden Vec2 Parameter. The Windows
development build added two independent hand positions from the Web Interaction panel. Golden
automation changed Screen pixels for each hand, and the authored positions survived reload and
project reopening. [Screen fixture](../../apps/mapgyver/tests/browser/native-web-controls.mjs)

Web Channels have a **Texture Input** picker for a Media or another Channel. The embedded page
receives a live 96 × 64 image. An independent Windows Screen capture verified live source edits,
project reopening, and clearing the input after removing the binding or selecting a feedback
route. The updated Windows helper is staged in the default development runtime.
[Page API](../web-media-controls.md#live-texture-input)
[Screen fixture](../../apps/mapgyver/tests/browser/native-web-texture.mjs)

The Web Interaction panel forwards physical key positions alongside logical keys. The helper
uses the platform's native codes and releases held keys when the panel loses focus.
Committed text uses a separate text input path. Windows Screen pixels verified the keypad
shortcut from both workbenches, and the page observed Right Shift release on panel close.

On the Windows x64 NVIDIA GeForce RTX 5080 Laptop GPU, two-minute 1080p60 development
samples with the preview editors closed missed 14.41% of WebGL and 3.24% of WebGPU page
frames at the independent Spout Screen receiver. Both exceeded the 0.1% delivery budget.
WebGPU's whole-cohort source-to-receiver p95 upper bound was 25.37 ms, within the 50 ms
budget. WebGL dropped too many frames to bound its whole-cohort p95. Installed-app and
physical-output timing remain open. The renderer trace showed that its 60 Hz sampling could
repeat one page frame and skip the next even when both reached the GPU stream.
[Measurement details](mapgyver-ledger.md)

Golden's Linux helper now has an EGL/GBM copy path and a private socket for handing off owned
DMA-BUFs. WSL tests verified plane metadata, descriptor ownership across a child process, and
backpressure. The verified Linux x64 archive launched under Xvfb with the distro's NSS and NSPR
libraries. Golden's portable renderer now admits leased DMA-BUF sources and binds them to its
Vulkan device generation. MapGyver connects the Linux x64 and ARM64 Web worker to the portable
Screen and channel preview renderer, including routes through Composition and Matrix. On Mesa
llvmpipe in WSL, headless input reported the missing GPU capability, the X11 Screen kept a healthy
layer visible through the derived route, and browser previews followed live edits. Golden Video
passed pixel checks for all four blend modes and a timed Matrix-style crossfade. Live Web pixels
and the 1080p60 timing measurement still need a Linux DRM render node.

The macOS helper and Golden receiver now have an IOSurface handoff. The helper copies each
CEF paint into its own Metal-backed surface and waits for the copy to complete. The receiver
checks the helper process ID with the kernel's audit token. The Metal renderer imports the
surface and keeps its slot leased through GPU completion. MapGyver routes the source to Screens,
Composition, Matrix, and previews. Golden's importer and tests type-check for Apple silicon
and Intel. The macOS runtime now has a bundle stager and separate sandbox startup for CEF
subprocesses. The Apple silicon and Intel frameworks passed archive installation and offline
reuse with test executables. Native startup and pixel checks remain open.
[Native browser renderer fixture](../../golden/crates/golden_video/tests/web_renderer.rs)

Project round-trip tests verified that the source settings and resolution persist and pointer
state resets. Published runtime packages and release pins, macOS playback, Linux playback,
and installed 1080p60 qualification remain open.

## Cross-platform progress

Both Mac architectures passed relocated bundles and actual Rectangle and Fullscreen
pixel checks. Physical recovery and cadence still need a Mac with an external monitor.
Ubuntu 26.04 amd64 packages passed clean installs, X11 workbench readiness, H.264 playback
and Screen Warping. The Linux development build passed X11 output checks. Weston verified
Wayland Fullscreen live color and repeated retargeting at matching and mixed 1×/2× scales.
Xorg and Sway verified automatic output recovery for the open project and for a project
reopened with the selected connector offline. The Ubuntu 24.04 and 26.04 release
packages passed clean installation and all local desktop, media and virtual display
recovery checks. The updated hosted Ubuntu 24.04 job also passed the installed desktop
suite in clean Ubuntu.
Physical Linux display recovery and cadence need an external monitor. The native
Debian 13 ARM64 package also passed clean install, authoring, workbench, media and
virtual display recovery. On-device build and Screen output still need a Raspberry Pi.
The armhf package built and passed clean install and project authoring in emulated
Debian 13, including in the [standalone repository](https://github.com/Golden-Geek/MapGyver2/actions/runs/45798526146/job/139835340893).
Hosted WebKit did not load the workbench, and local emulated Solid Color preview aborted.
Run the Linux ARM workflow manually to repeat the QEMU desktop check. Desktop, media and
output qualification requires a 32-bit Pi.
The Windows ARM64 app and FFmpeg SDK built natively. The installer passed silent
install, embedded-workbench startup in headless mode and silent uninstall. Installed
headless authoring, history, Save/New/Load and release WebView2 startup passed.
The app loaded all five FFmpeg DLLs from its installed directory. The hosted Screen
opened at the authored bounds, and a Windows system window covered the sample point
even after moving the workbench. Hosted CI verified installed H.264 Screen output through
an independent native Spout receiver. Physical output and recovery require an
unoccluded ARM64 desktop. Interactive authoring, Media Preview and native NDI
remain open.
[macOS pixel checks](https://github.com/Golden-Geek/Chataigne2/actions/runs/45019118144) ·
[Ubuntu 24.04 package CI](https://github.com/Golden-Geek/Chataigne2/actions/runs/45035873220/job/137249983856) ·
[Debian 13 ARM64 package CI](https://github.com/Golden-Geek/Chataigne2/actions/runs/45041349161/job/137266298921) ·
[Debian 13 armhf package CI](https://github.com/Golden-Geek/Chataigne2/actions/runs/45041349161/job/137266299198) ·
[Windows ARM64 installer and Spout CI](https://github.com/Golden-Geek/Chataigne2/actions/runs/45692693008/job/139484347947)

## Done in normal use

- **Editor recovery.** A Source drag is one Undo step after reconnect. New protects the
  replacement project from old edits. Screen, Source and Matrix recovery passed on Intel
  and NVIDIA. [Checks](mapgyver-m14-editor-recovery.md)
- **Live editor feedback.** Screen Warping, Surface Source, Composition and Matrix draw smooth
  hover and selection feedback. Keyboard focus is clear, reduced motion is respected, and
  switching Matrix Cells passed on Intel and NVIDIA. [Checks](mapgyver-m15-editor-feedback.md)
- **Smooth Frame/Home.** Screen Warping, Surface Source, Composition and both Matrix layout
  views kept the rendered image aligned with its controls on Intel and NVIDIA. Includes
  resizing during animation and navigating to a selection beyond the first Matrix page.
  [Checks](mapgyver-m14-navigation.md#second-pass-verification--2026-11-20)
- **Video time crop.** Media Preview and Spout showed the same complete forward and reverse frame sequences on Intel and NVIDIA. Short-channel hold, live replacement, and crop recovery passed. [Checks](evidence/mapgyver-m10-time-crop-2026-11-18.json)
- **Auto-Smooth Loop.** Forward and reverse blends, mixed channel lengths, live file recovery, and output cleanup on New passed on Intel and NVIDIA. [Checks](evidence/mapgyver-m10-fade-loop-2026-11-18.json)
- **Per-channel subtitles.** Independent captions stay aligned during playback, reverse, loop wraps, and live file replacement. Media Preview and output passed on Intel and NVIDIA. [Checks](evidence/mapgyver-m10-channel-subtitles-2026-11-18.json)
- **Fading Layer Stop.** Fade timing, override precedence and process cleanup passed on Intel and NVIDIA. Other Layers keep playing. [Checks](mapgyver-m14-layer-stop.md#second-pass-verification-2026-11-20)
- **Matrix enablement.** Layer and Cell visibility, inactive editing and exact reload passed on Intel and NVIDIA. [Checks](mapgyver-m14-matrix-enabled.md#second-pass-verification-2026-11-20)

- **Browser Media Preview.** Standalone Chromium showed moving textures and stopped the renderer when the panel was hidden. [Checks](evidence/mapgyver-m18-browser-media-preview-2026-11-20.json)
- **Browser preview quality.** Disabled, Auto, Forced Low Quality and Forced High Quality passed in Media Preview. Auto switched down on a constrained connection and switched back when bandwidth returned. [Checks](evidence/mapgyver-m18-browser-quality-2026-11-20.json)
- **Browser Screen editors.** Screen Warping shows live warped imagery and respects the calibration crop. Surface Source shows the full image with aligned crop controls. [Checks](evidence/mapgyver-m18-browser-screen-editors-2026-11-20.json)
- **Browser Composition and Matrix.** Composition follows a held drag. Matrix loads still thumbnails for visible Cells and shows the selected Cell live in its editor. Closing the tab releases preview demand. [Original browser checks](evidence/mapgyver-m18-browser-spatial-2026-11-20.json)
- **Startup display.** Fresh projects prefer the lowest available external Windows display
  number. The current build selected RTK FHD HDR with the Optoma projector also active.
  The installed Start menu beta `1.0.0b7` predates this fix. Saved projects retain their
  Screen targets. Automated browser tests leave physical outputs off by default.
  [Checks](mapgyver-m14-screen-defaults.md#numbered-display-feedback)
- **Physical RTK tests.** Startup and File → New displayed the expected image on RTK on Intel
  and NVIDIA. The restricted test mode opened zero Optoma windows.
  [Checks](mapgyver-m14-screen-defaults.md#physical-rtk-startup-and-new)
- **Clear a Fullscreen display.** Choose **No display selected** in the Screen Inspector.
  The Screen stays unconfigured after reopening. Undo and Redo passed with both displays connected.
  [Checks](mapgyver-m14-screen-defaults.md#clearing-a-fullscreen-target)
- **Shader Editor.** Edit embedded GLSL beside its preview or select a file that reloads on change.
  Windows output passed for applied edits, file replacement, recovery and saved-project reload.
  [Checks](evidence/mapgyver-m18-embedded-glsl-2026-11-19.json)
- **Shader formats.** The Format selector plays procedural ShaderToy Image shaders and
  single-pass ISF generators. ISF uses metadata defaults. Saving in File mode preserves
  embedded code. [Checks](evidence/mapgyver-m18-shader-formats-2026-11-19.json)
- **Shader texture inputs.** Pick up to four Media or Channels in the Shader Editor.
  Live changes, removal, Undo and project reload passed. [Checks](evidence/mapgyver-m18-shader-textures-2026-11-19.json)
- **ISF multipass.** Ordered passes can sample earlier named temporary textures at different sizes
  and float precision. Live Media input, file replacement and project reload passed.
  [Checks](evidence/mapgyver-m18-isf-multipass-2026-11-19.json)
- **ISF previous-frame buffers.** Persistent targets accumulate across frames and survive
  compatible input edits. History resets on a buffer resize, source change or project reopen.
  [Checks](evidence/mapgyver-m18-isf-history-2026-11-19.json)
- **ShaderToy Buffer passes.** Saved JSON effects run Common, Buffer and Image code with live
  Media inputs and previous-frame feedback. Project reopen and file reload passed.
  [Checks](evidence/mapgyver-m18-shadertoy-buffers-2026-11-19.json)
- **Embedded ISF uniforms.** Add typed inputs from the Channel Inspector or Shader Editor.
  Exposed inputs appear as Golden Parameters in the channel's **Shader Parameters** folder.
  Live edits, Undo/Redo
  and project reopen passed. [Checks](evidence/mapgyver-m18-isf-uniforms-2026-11-19.json)
- **GLSL and ShaderToy uniforms.** Add individual declarations or choose Add All. FragCoord
  defaults and ranges, live edits, shared ShaderToy Common values and project reopen passed.
  [Checks](evidence/mapgyver-m18-glsl-uniforms-2026-11-20.json)
- **File-mode uniforms.** Discover inputs in the Channel Inspector without opening a preview.
  Replacing an external shader refreshes the discovered inputs.
  Matching values survive the change and project reopen.
  [Checks](evidence/mapgyver-m18-file-uniforms-2026-11-20.json)
- **Local Shader Library.** Browse the project folder and drag GLSL, ISF or ShaderToy files
  into Medias. Windows verified all three formats, Undo/Redo and project reopen.
  [Checks](evidence/mapgyver-m18-local-shader-library-2026-11-20.json)
- **Online ISF Library.** Choose ISF (VIDVOX), search, and drag into Medias or a folder.
  The shader is embedded. Windows verified Undo/Redo, rendered output and reopen.
  [Checks](evidence/mapgyver-m18-online-isf-library-2026-11-20.json)
- **FragCoord.XYZ.** Browse and search the gallery, then drag a licensed GLSL shader into
  Medias. Main and Common source, attribution and license are embedded. Windows verified
  Undo/Redo, rendered output and reopen. [Checks](evidence/mapgyver-m18-fragcoord-library-2026-11-20.json)
- **Inspector selection.** Adding a Channel keeps the parent Media inspected. Adding or
  dropping Media into a Matrix Cell inspects the Cell. You can still inspect either child
  from its context menu. [Checks](evidence/mapgyver-m18-creation-selection-2026-11-20.json)
- **File Explorer.** Browse the project folder or a saved override with file-type icons.
  Tree View shares Outliner keyboard navigation. Thumbnail View has folder breadcrumbs
  and image previews. [Checks](../../apps/mapgyver/tests/browser/native-file-explorer.mjs)
- **Project Settings.** Open from File or the top bar. The Project Folder is saved
  with each project. The separate Preferences button opens app-wide settings. Switching
  projects and restarting MapGyver passed. [Checks](evidence/mapgyver-m18-project-settings-2026-11-19.json)
- **File drops.** Import into Medias, Screen Warping, Surface Source, Composition and Matrix.
  HTML and HTM files create local Web Media. Drop an `.exe` onto a Matrix Column,
  Column Group or Cell to set its App Control file.
  [Windows workbench checks](../../apps/mapgyver/tests/browser/native-file-drop.mjs)
- **Workbench and projects.** Save/load, Undo/Redo, copies, managers and folders, shared
  selection and Inspector, editor targeting/locking, safe parameter controls, custom colors,
  and reusable Gradients with Color animation.
- **Screens, Surfaces and Composition.** Automatic startup Screen and Surface, native output,
  calibration, warping and crop, related Surface views, linked handles, alignment guides,
  Composition media, transforms and stacking, and display reconnect and rearrangement in
  the tested setups.
- **Inner Surface warping.** The Surface Inspector shows grid settings in Grid mode and a Warp
  Points folder in Custom Points mode. Double-click to add or remove a source anchor, and drag to
  reposition it. Switch between Corners and Inner in Screen Warping. The border stays visible in
  both, and grid corners can move independently of the perspective corners. Double-click a warp
  handle to reset it. Grid guides follow the pointer during a drag.
  Golden nodes and parameters store the curved grid and crop-relative custom points under
  the four-corner perspective transform.
  [Workbench check](../../apps/mapgyver/tests/browser/inner-warp.mjs)
- **Matrix.** Layers, Columns, Cells and Groups, media drops and References, crossfades and mix
  indicators, navigation and Stop, Layer Auto Next loops with Cell overrides, wait modes, presets,
  compact controls, and nested Group and selection styling.
- **Media.** Picture (including WebP), Solid Color, Shared Texture with reconnect and seamless
  preview switching, and Video playback, seeking, cropping and smooth or separate-file loops.
  Local Video checks include common H.264, HEVC, ProRes and HAP, plus tested DXV and MKV
  variants, per-channel track selection, subtitles and file replacement.
- **Audio, App Control and OSCQuery.** Virtual audio outputs, Video and Matrix Cell routing,
  ordinary 64-bit App Control, and OSCQuery browsing, edits, LAN discovery, feedback and
  address copying.
- **Matrix OSCQuery App Control.** Column and Cell actions and automatic Column Group
  state passed packet checks through desktop and headless startup. The Windows managed-process
  fixture verified late startup, reload, the terminal state and process retirement.
  The Matrix and OSCQuery Rust run passed 190 tests. The App Control suite passed 27 tests.
  [Playback contract](../architecture/mapgyver-matrix-controls.md#oscquery-app-control)
- **NDI with audio.** Available from first launch in the Windows x64 package, with the NDI
  runtime included. If the bundled DLL fails, MapGyver tries a compatible configured or installed
  runtime automatically. Media picture, gain and reconnect passed using the fallback. Saved
  Screen outputs resumed after restart and project reload. [Startup checks](evidence/mapgyver-m17-ndi-startup-2026-11-19.json)
- **NDI runtime guidance.** An affected Media or Screen shows how to restore NDI if no compatible
  runtime can load. Ordinary Shared Texture output kept running in both tests.
  [Checks](evidence/mapgyver-m17-ndi-startup-2026-11-19.json)
- **Concurrent NDI Screens.** Both delivered picture and stereo audio while minimized. Audio route
  changes kept the renderer running. A live format change rebuilt it and the peer receiver recovered.
  [Checks](evidence/mapgyver-m17-ndi-screen-audio-2026-11-19.json)
- **NDI device and project recovery.** Routed audio kept sending with the selected local audio
  device missing. New withdrew both senders. Opening the saved project restored them in the same app.
  [Checks](evidence/mapgyver-m17-ndi-screen-audio-2026-11-19.json)
- **4× anti-aliasing memory.** Two Surfaces fit the 4K cap. Intel and NVIDIA passed pixel,
  memory pressure and cleanup checks. [Checks](mapgyver-m14-antialiasing.md#4k-scratch-allocation--2026-11-20)

## Next, in order

1. **4× anti-aliasing.** Reduce GPU render cost for NVIDIA 4K and Intel 1080p/4K (M14/8).
2. **Display qualification.** Verify simultaneous multi-display output, hot-plug and native Ctrl+N (M14/6).
3. **Retained qualification.** Complete the open checks below before the final Windows app and installer validation.

## Qualify later

- **ShaderToy Library.** App-key entry, search, import, Undo/Redo and reopened output passed
  with a local API fixture. Live verification needs a reachable ShaderToy API and a valid app key.
  [Checks](evidence/mapgyver-m18-shadertoy-library-2026-11-20.json)

### Needs a physical setup or direct input

- **Editor pointer input.** OS-level input and same-frame hit verification need a desktop session with Computer Use or hands-on input. [Checks](mapgyver-m14-editor-recovery.md)
- **Auto-Smooth Loop device loss.** An elevated Windows test session is needed to verify GPU recovery during an active blend. Wider shared-consumer and storage checks are still pending. [Checks](evidence/mapgyver-m10-fade-loop-2026-11-18.json)
- **File drops.** Direct Windows File Explorer drags need hands-on input or a desktop session
  that can drag between apps. Verify the supported targets, rejection, Undo and reload.
  [Cases](evidence/mapgyver-m18-matrix-app-drop-2026-11-19.json)
- **Displays.** Verify output defaults with one and two external monitors, occupied destinations
  and the native New shortcut. Finish mixed-display timing and high-refresh interaction checks.
  [Display checks](mapgyver-m14-screen-defaults.md)
- **Video audio.** Capture the routed physical output and disconnect and reconnect that endpoint
  during playback. [Audio checks](evidence/mapgyver-m16-video-audio-2026-11-18.json)
- **NDI.** Use an independent LAN sender and receiver for A/V sync, drift and recovery. Verify a
  clean Windows installation and the remaining lifecycle cases on that setup.
  [NDI gates](mapgyver-ledger.md#execution-board-and-return-queue)
- **Shared Texture.** Finish NVIDIA/D3D9, adapter loss and remaining format/allocation cases
  when matching sender and hardware are available. [Compatibility checks](evidence/mapgyver-m13-app-catalog-2026-11-07.json)

### Engineering and release checks

- **Beta 9 Windows GPU startup.** The local fix lets Automatic render on the exact live GPU when
  persistent identity is unavailable. Reporter hardware and an updated installer still need a retest.
  [GPU startup notes](mapgyver-m11-gpu.md)
- **Editor and Matrix.** Finish wider shared-consumer retirement and Matrix stress.
  [Recovery cases](evidence/mapgyver-request-lifetime-deferred-2026-11-17.json)
- **Video, GPU and long-run resources.** Finish device recovery, sustained codec and
  shared-consumer timing, 4× anti-aliasing cost and recovery, and peak-memory growth. **Extended formats are deferred
  until requested.** DXV and MKV still have open 4K timing, profile and recovery checks.
  [Qualification queue](mapgyver-ledger.md#execution-board-and-return-queue)
- **32-bit App Control.** Fix and verify the remaining WOW64 retirement case.
  [Retirement checks](mapgyver-m08-retirement.md)
- **Matrix OSCQuery Windows x64 installer.** The unsigned local NSIS bundle was built without
  bundled NDI. The extracted executable passed the desktop Inspector, headless transport, and
  Windows managed-process fixtures, and all five FFmpeg DLLs matched their pins. The silent
  install and uninstall check awaits a Windows profile without an existing MapGyver installation.
- **Final Windows app and installer.** After the retained checks, fix the known parallel Video
  and older Matrix/tool-fixture failures, then run the full app and installer regression.
  [Final qualification](../plan/MapGyver_Implementation_Plan.md#m09--qualify-the-actual-app-and-windows-artifact)
