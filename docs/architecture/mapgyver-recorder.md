# Recorder

The red-dotted gear beside the top-bar Record button opens the **Recorder** track outliner
and its settings in the Inspector. The outliner is docked with Medias and Screens by default.
Select a Media, Channel or Screen, then use **Add selected source as a track**, or use **Add video track** to
make a blank track and assign its Source in the Inspector. Selecting a Media follows its primary
output. Selecting a Channel records that output
explicitly. A Screen track records the composed and warped MapGyver Screen, including Surface
and mask rendering on supported renderers. It does not record the desktop or other apps over it.

Click a track to inspect it. Click the outliner's background or its **Video tracks** heading to
return to Recorder settings. Set the destination, resolution, frame rate and video format there.
All video tracks in a take share those settings. Up to eight tracks can be authored. The renderer
also checks the combined pixel budget and GPU texture limits. H.264
and H.265 use MP4. ProRes 422 and Hap use MOV. Video is opaque. The Recorder scales the entire
source to the selected dimensions, so match the aspect ratio if you want to avoid stretching.

Video encoding uses a separate **FFmpeg executable** available on the host's PATH. To select a
specific build, set `MAPGYVER_RECORDER_FFMPEG` to its absolute executable path before starting
MapGyver. That build must provide `libx264`, `libx265`, `prores_ks` or `hap` for the format in
use. The Recorder checks the encoder before it starts a take or fires any show actions.
MapGyver's bundled playback libraries do not provide this executable. On Windows, the
[FFmpeg full build](https://www.gyan.dev/ffmpeg/builds/#release-builds) includes the dependency
needed for Hap encoding. The Essentials build can omit it.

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

Use **Stop recording** to finalize. A take gets a fresh folder under the output directory.
Relative paths are resolved beside the saved project, or against MapGyver's working directory
for an unsaved project. The folder contains one file per video track, any audio stem and a
`take.json` manifest. The files start at the same take time and use an equal duration, rounded
to the common video frame grid. The Recorder reports repeated video frames when the GPU
cannot supply a new image by a deadline. An interrupted or failed write can leave a
`.partial` folder for inspection. It is never presented as a successfully saved take.

After saving a video take, use the Recorder panel's folder button to select the file in your
file manager, or use the play button to open it in your default player. Both buttons use the
first video track of the latest saved video take in the current project session. The Logger
records when takes prepare, start, stop, save, cancel, or fail.

## Runtime and authoring

- One typed Recorder node and real Track children persist in the project. The workbench and
  automation use the same Golden settings and history. Starting and stopping are transient.
- Record-only source demand does not depend on a visible editor or a physical output window.
  The recorder uses the existing media and Screen renderer and gathers the requested tracks
  in one GPU frame. A bounded BGRA readback is split into the output tracks on the host worker.
- The take uses one monotonic origin. A missed video readback repeats the entire prior visual
  frame set. The Golden Audio tap supplies timestamped samples from the same clock domain.
  Samples are aligned to the take origin and trimmed or padded to the take duration.
- A take snapshots its source identities and format on Record. Subsequent project settings
  changes apply to the next take. Live changes to the chosen sources can still appear in the
  current take. Project replacement fences off the old take's render and audio feeds.
- When two full render plans for a particle edit would exceed the recorder's GPU budget, it
  can hold the particle simulation while retiring the old plan and installing the edit. The
  last rendered video frame fills any capture ticks occupied by the swap.
- The Windows native and portable routes use their existing source support. A source
  unsupported by the active renderer is not made available by the Recorder.
