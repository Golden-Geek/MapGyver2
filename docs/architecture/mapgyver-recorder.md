# Recorder

## Export Media

Right-click a Media or Channel and choose **Export Media**, or select it and use
**Export selected media** in the Recorder panel. A Media uses its primary output. A Channel
exports that output. The dialog starts at the selected output's resolution, adjusted to fit
the encoder's dimension limits. Editing either dimension scales the other to preserve the
source aspect ratio, with rounding for the selected format. Turn on **Allow anamorphic
stretching** to set width and height independently. If the source dimensions are unavailable,
the dialog uses the Recorder's resolution. Frame rate, format, and folder defaults come from
the Recorder, along with folder organization and file naming rules.

- **Automatic** exports the authored duration of a Sequence or an extension timeline, or the
  selected playback range of a video file. For a looping timeline, it exports one cycle.
- **Manual** exports the entered number of seconds. Use it for a shorter take or for any
  media with no fixed duration. The encoder writes one frame for each frame timestamp
  before the requested end, so a duration between frame boundaries rounds up to the
  next output frame.

Export uses a separate renderer. Sources with an export timeline start at time zero. Sources
that supply frames on their own clock, including any used by the selected output, are sampled
at up to the requested frame rate. Other sources advance as soon as the renderer and encoder
are ready. Export saves automatically after the last frame and shows progress and the saved
folder. **Cancel export** discards the unfinished take. Export writes video. Use the Recorder
for virtual audio.

The [Windows export check](../../apps/mapgyver/tests/headless/media-export.mjs) verifies encoded
frame counts and colors for both duration modes and a video file, plus cancellation. Run it
with `--ui` for the two workbench entry points. Set `MAPGYVER_TEST_PREVIS_ARCHIVE` and pass
`--previs` to export the Hinged panel starter with the installed Previs Scene extension.

## Recording a show

The red-dotted gear beside the top-bar Record button opens the **Recorder** track outliner
and its settings in the Inspector. Drag a Media from the list or grid into Recorder to add
a video track with that source assigned. You can also select a Media, Channel or Screen and
use **Add selected source as a track**, or use **Add video track** to make a blank track and
assign its Source in the Inspector. Selecting a Media follows its primary output. Selecting a
Channel records that output explicitly. A Screen track records the composed and warped MapGyver Screen, including Surface
and mask rendering on supported renderers. It does not record the desktop or other apps over it.

Click a track to inspect it. Click the outliner's background or its **Video tracks** heading to
return to Recorder settings. Set the destination, resolution, frame rate and video format there.
**Realtime** is on by default and follows the live show. Turn it off to render and encode one
video frame at a time. Particles, shaders, and animated extension media use the recorder's own
clock. Matrix, Video and Sequence follow their current playback, and Webcam and other live inputs
supply their latest available frame. A take with live sources captures at up to the selected frame rate. A slower
renderer or encoder can make capture take longer than playback. Virtual audio uses Realtime.

For synchronized views of an animated extension, enable each desired Channel and add each
one as a separate video track. Turn **Realtime** off. The Recorder samples the extension
timeline from zero on every track, even when the editor is paused. Looping timelines wrap
at their duration. Other timelines hold their final pose. Recording leaves the editor
playhead alone.

All video tracks in a take share those settings. Up to eight tracks can be authored. The renderer
also checks the combined pixel budget and GPU texture limits. H.264
and H.265 use MP4. ProRes 422 and Hap use MOV. Video is opaque. The Recorder scales the entire
source to the selected dimensions, so match the aspect ratio if you want to avoid stretching.

The Windows installer and macOS app include `mapgyver-ffmpeg`, the Recorder's command-line
encoder. It uses the same bundled FFmpeg libraries as media playback. The Debian package installs
the distribution's FFmpeg command and libraries through the package manager. To select a specific
build, set `MAPGYVER_RECORDER_FFMPEG` to its absolute executable path before starting MapGyver.
That build must provide `libx264`, `libx265`, `prores_ks` or `hap` for the selected format.
The Recorder checks the encoder before starting a take or firing any show actions.

To record audio, enter the virtual output numbers from **Audio Preferences**. Zero disables a
side. One assigned output writes a mono WAV, and two write stereo. These are MapGyver's mixed
virtual outputs, including routed media and Sequence audio. Recording does not require routing
them to a physical speaker. With no video tracks, a take writes WAV without FFmpeg. With video,
**Embed audio in video files** also includes the mix in each video, as AAC in MP4 or PCM in MOV.

Hit **Record** in the top bar. Record stays disabled until you have an enabled video track
or a virtual audio output assigned, and every enabled video track has a source.
After arming, the Recorder can play, restart or stop one
Sequence and launch a Matrix column using its configured launch behavior. **Reset render time
on start** restarts the take renderer's show clock for standalone timed visuals. Use the
Sequence action to change a Sequence's own playhead. Start and Stop are also ordinary Golden
triggers and available to automation.

**Folder organization** uses the local date and time when you request a recording.

- **Per recording** is the default and gives each take a unique folder, such as `2026-12-12_21-45-03.125`.
- **By hour** groups takes in a folder such as `2026-12-12_21`.
- **By day** groups takes in a folder such as `2026-12-12`.
- **Directly in output folder** saves files at the selected path.

Relative paths are resolved beside the saved project, or against MapGyver's working directory
for an unsaved project. When takes share a folder, **If video file exists** controls what
happens for each track. The default **Add suffix** keeps the existing file and adds the first
available number, starting with `-2` before the extension. **Overwrite** replaces a matching
video when the new video is ready to save. Each take's WAV and manifest get unique names in
shared folders. The manifest lists the saved filenames. If a later take overwrites a video,
the original manifest's filename points to the replacement.

Use **Stop recording** to finalize. The files start at the same take time and use an equal
duration, rounded to the common video frame grid. The Recorder reports repeated video frames
when the GPU cannot supply a new image by a deadline. An interrupted or failed write can leave
a `.partial` folder for inspection.

After saving a video take, use the Recorder panel's folder button to select the file in your
file manager, or use the play button to open it in your default player. Both buttons use the
first video track of the latest saved video take in the current project session. The Logger
records when takes prepare, start, stop, save, cancel, or fail.

## Runtime and authoring

- One typed Recorder node and real Track children persist in the project. The workbench and
  automation use the same Golden settings and history. Starting and stopping are transient.
- Record-only source demand does not depend on a visible editor or a physical output window.
  The recorder uses the existing media and Screen renderer and gathers the requested tracks
  in one GPU frame. Where the tiles fit vertically, the encoder queues share contiguous
  track ranges of the BGRA readback.
- Realtime uses one monotonic origin. A bounded buffer keeps the output frame index of each
  sampled image set while the encoders catch up. All tracks advance together. If the buffer fills,
  it retains samples across the buffered interval and repeats the prior image set in gaps.
  Stop fixes the take duration and releases the live output while the encoders drain.
  Frame-perfect capture waits until the current frame set is accepted by the encoders
  before requesting the next sample. The renderer samples Matrix fades on the live clock
  and captures the resulting weights alongside render-clock tracks. The Golden Audio tap
  supplies timestamped samples for Realtime.
  Samples are aligned to the take origin and trimmed or padded to the take duration.
- A take snapshots its source identities and format on Record. Subsequent project settings
  changes apply to the next take. Live changes to the chosen sources can still appear in the
  current take. Project replacement fences off the old take's render and audio feeds.
- The Windows native and portable routes use their existing source support. A source
  unsupported by the active renderer is not made available by the Recorder.
