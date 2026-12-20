# Slime

Slime is a MapGyver GPU generator. Agents sample the trail ahead and to both
sides, turn, and leave deposits. Trails spread and fade at the full media
resolution. Agents and trails wrap across opposite edges.

![Concentrated blue trails brighten toward white](assets/blue-glow.jpg)

## Install

In **File → Manage Extensions**, select **Install from File** and choose
[Slime 1.1.1](dist/Slime-1.1.1.golden-extension). Confirm the GPU compute permission
to install and activate it. Add **Generators → Slime** in
Medias and select it to edit **Media Parameters**. Use a MapGyver build that
supports extension presentation metadata and `golden.video.compute@1` minor 2.

Version 1.1.1 keeps the settings schema from 1.1.0. If upgrading from 1.0,
save your project and switch to an empty project before installing the update.
Create a new Slime source to use the new controls. Keep version 1.0 available
for projects with older sources.

## Controls

- **General** applies to the whole image. Agent Count starts at 180,000 and
  ranges from 0 to 2,000,000. Background Color defaults to transparent.
  Additive Rendering blends continuously from normal alpha (0) to additive
  light (1). At full strength, overlapping agents accumulate light across
  frames. Sparse trails retain their tint and dense cores turn white. Reduce
  Agent Opacity or increase Evaporation if too much of the field turns white.
- **Main** sets the baseline. Agent Size is the deposit diameter in pixels.
  Agent Opacity sets the strength of new deposits. Agent Speed is in pixels
  per step. Sensor Angle and Rotate Angle are in degrees. Sensor Distance is
  in pixels. Color includes trail alpha. Evaporation removes a fraction of
  the existing trail each step. Blur spreads the previous trail before agents
  add fresh, sharp marks. The spread builds over time and affects what agents
  sense on the next step. At 1, the filter reaches 16 pixels per axis per
  step. At 0, spreading stops and existing trails keep their current shape.
  With Evaporation at 1 there is no history to blur.
- **Texture Influence** takes a media or channel reference and a choice of
  Luminance or Alpha. The chosen value blends each Main control toward its
  counterpart here. Black in luminance mode or zero alpha gives Main. White
  or full alpha gives Texture Influence at full **Weight**. Lower Weight to
  fade out all texture effects, including tint and path steering. **Texture
  Color Weight** mixes in the input's visible RGB within the mask.
  **Path Weight** at zero leaves agents following their own trails. Raise it
  to one with Weight at one to prioritize the brightest or most opaque path
  the sensors detect. In flat areas the agents continue following their trails.
  For narrow paths, reduce Sensor Distance so sensors stay near the line.

For a cutout, set Background Color alpha to zero and leave Additive Rendering
at zero. For light over a lower layer, keep that transparent background and
raise Additive Rendering. MapGyver discards RGB at zero alpha, so fully
additive lit pixels retain one 8-bit step of coverage. Empty pixels stay clear.

## Build and verify

Run from the repository root with the Golden author CLI on PATH. The desktop
test uses a separate temporary profile and a fresh evidence directory.

```powershell
$env:MAPGYVER_TEST_BINARY = (Resolve-Path ./target/debug/MapGyver.exe).Path
& $env:MAPGYVER_TEST_BINARY --export-extension-sdk ./host-sdk
golden_extension pack extensions/slime --host ./host-sdk/sdk.json --out ./Slime-1.1.1.golden-extension
node extensions/slime/tests/native.mjs ./Slime-1.1.1.golden-extension ./slime-evidence
```

The program reserves 24,000,000 bytes for agent state, 160 bytes for uniforms
and 12 bytes per pixel for the trail and two RGBA8 textures. It fits within
the host's 128 MiB program budget at 3840 × 2160. Larger agents cover more
pixels per step and cost more GPU time.

## Artwork

The previews are native MapGyver captures. The [package icon](assets/icon.png)
was generated with the built-in image generation tool using this prompt.

> Square icon for Slime, a mycelium simulation. A single bold filled organic glyph of icy periwinkle blue slime branching into five rounded lobes with a few round satellite spores. Luminous white core, liquid curves, deep midnight navy full-bleed background. Centered and legible at 32 px, 12% padding, no outlines, text, frame or mockup.
