# Sequence Media

Select Sequence media to edit its Timeline node in the standard Inspector. Set FPS there
(whole numbers from 1 to 1000, default 60). The playhead, cue and trigger times, curve keys and block timing use its frame grid.
Open the docked Sequence Editor for track editing. Press Space in the focused timeline to toggle
playback. Press F to frame selected blocks, cues, triggers or curve keys, and H to fit the full
Sequence. Both shortcuts smoothly pan and zoom unless reduced motion is enabled.
Drag its blue overview horizontally to pan or downward to zoom in. Double-click or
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
Shader strips sample Sequence time. Other renderable media reuse a still. The circular fade
handles turn yellow under the pointer with a resize cursor. The diagonal meets the center
of the grip, inset from the clip border. Dark triangles show each manual fade and diagonal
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
Right-click a Media or Audio Block and choose **Animate**. The menu follows the parameter
hierarchy and opens an animation lane below the track. Every Media Block can animate its
opacity and positioning. The menu also includes supported controls on the chosen source,
such as Solid Color's color, Shader uniforms, Composition placement, and built-in visual FX.
Source files, device routing and transport settings are not clip animation targets.
Numbers use curves, vectors use a curve per axis, colors use gradients, and switches and
choices use stepped keys. Double-click to add a key or color stop. Right-click a curve segment
to change its easing, or right-click empty curve space to change all segment easings. For a
stepped lane, select a key to change its value or its position within the clip.
The menu marks animated parameters as visible or hidden and offers a trash action to remove
their animation. Press Escape or use the lane's close button to hide it without changing
playback. Choose the parameter again to reopen it. Drag a lane's bottom divider or focus it
and press Up or Down to resize. Lane visibility and height are local to the editor.

On an Audio Block, choose **Animate → Gain Envelope**. Its curve marks 0 dB (unity),
attenuation, and silence. Playback combines it with clip volume, layer gain and timing fades.
Existing projects keep their authored gain curves.

Animations are saved with the block and evaluated at its playhead position. Moving the clip
preserves the shape, trimming rescales it to the new length, and the source offset does not
shift the animation. Animating a linked media parameter changes only that clip's playback,
including on a seek or pause. The library media and its other clips keep their own values.

Add a **Preset Layer**, then drag a saved preset from the Preset Manager into its lane.
Drop onto an existing Preset Block to replace its preset at the same time and length.
The block shows its assigned preset name. The block Inspector also has a **Preset** picker.
Set the layer's **Base Preset** in the Inspector to establish the settings between blocks
and underneath their fades. Without a Base Preset, the layer uses the current media settings.
Overlapping blocks transition across the overlap. At open ends, Fade In and Fade Out
transition to or from the base. A block entirely inside another transitions in over its
first half and back over its second half.
Each preset member's **Load Mode** determines how its values change during these transitions.
**Interpolate** blends continuous values and switches discrete states halfway through.
**Set at Start**, **Set at End** and **Set at %** switch at the corresponding point in the
fade or overlap. **Disabled** skips the member's saved values.
Seek, scrub or play a Sequence to drive the preset targets across the project. A Sequence
can control a Particle System or other project parameter with a Preset Layer as its only
layer. The most recently operated Sequence with a Preset Layer supplies the live values.
Pausing holds the sample at the playhead. Disabling the Preset Layer releases its values.
The sample affects the live parameter and enabled state, while project saves retain the
authored settings. File and reference routing and provider recall actions use ordinary
preset recall. Nested render instances and frame export evaluate local preset samples
at their own time.
The renderer samples the transport clock directly. Explicit seeks and authoring edits
invalidate pending frames. Playhead feedback updates the editor while frames continue
to install.

Block Timing lives under Parameters, next to Positioning on Media Blocks.
Media Layers have Positioning too. Both start with a centered, full-size box in Fit mode.
Select a Media Layer or Layer Group and turn on **Expose Channel** in the Inspector to
route that row separately. **Final** still shows the whole Sequence. A Layer channel
shows only that layer, and a Group channel shows its descendant Media Layers in timeline
order. The outputs use the Sequence canvas and transport, including layer positioning.
They appear under Channels and in Media Preview, Reference and Screen channel pickers.
Exposure is off by default. Hiding an output keeps its existing bindings for when you
expose it again.
Select a Sequence, layer or clip and open the Composition panel to move, resize or rotate
layers and clips in 2D. Undo also restores the values shown in the Inspector.
Curve layers publish their sampled value and trigger layers fire when playback crosses a flag,
including through loops and cue jumps. Each layer's Seek Behavior controls how it responds
to scrubbing. See the implementation plan
for planned capabilities.
Each docked Sequence Editor remembers its last Sequence on UI reload and when reopening the saved
project. Use the tab's content lock to keep it on that Sequence while selecting another one.
[Editor workflow check](../../apps/mapgyver/tests/browser/sequence-editor-workflow.mjs)
[Audio Layer workflow check](../../apps/mapgyver/tests/browser/sequence-audio-layer.mjs)
[Clip animation workflow check](../../apps/mapgyver/tests/browser/sequence-animation.mjs)
[Layer reorder check](../../apps/mapgyver/tests/browser/sequence-row-drag.mjs)
[Compact rows and layer locks check](../../apps/mapgyver/tests/browser/sequence-layer-locks.mjs)
[Workbench check](../../apps/mapgyver/tests/browser/timeline.mjs)
[Native Video cut check](../../apps/mapgyver/tests/browser/native-sequence-video-cut.mjs)
[Native Video seek check](../../apps/mapgyver/tests/browser/native-sequence-video-seek.mjs)
[Transport shortcut check](../../apps/mapgyver/tests/browser/sequence-transport-keyboard.mjs)
[2D positioning check](../../apps/mapgyver/tests/browser/sequence-positioning.mjs)
[Channel exposure check](../../apps/mapgyver/tests/browser/sequence-output-exposure.mjs)
[Preset Layer workflow and rendered output check](../../apps/mapgyver/tests/browser/sequence-preset-layer.mjs)
