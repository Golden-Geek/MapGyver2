# Slime Media

Install `slime.golden-extension` through **File → Manage Extensions**, restart,
then choose **Add Media → Simulation → Slime**. Use **Open Slime Editor** to
paint into the running simulation with a mouse or pen. Paint changes the live
field. Reopening the project starts a fresh field with the saved settings.

Slime uses a linear GPU buffer with up to 65,536 agents, so **Agent count** is
the total. **Agent size** is the deposit diameter in field pixels. **Agent
opacity** scales deposited material. **Sensing distance** is in field pixels,
and **Sensing angle** and **Rotate angle** are in degrees. **Blur** sets the
amount of diffusion and **Decay** sets the fraction lost per tick. The normal
render graph supplies the same simulation to Preview, Composition and Screens.

## Influence textures

Use **Add Influence Texture** in the editor and assign a media or output to the
row. The selected linear **Luminance**, **Alpha**, **Red**, **Green**, or **Blue**
channel controls the blend between the current agent settings and that row's
size, opacity, sensing distance, sensing angle, and rotate angle. A value of
zero uses the preceding settings and a value of one applies the row fully.
Rows apply in order. With **Color texture** assigned, the shader blends its
color into the trail using the same mask.

## Timeline presets

Add a Slime clip to a Sequence media layer, then choose **Add Layer → Slime
Presets**. Use **+** on that layer to add a preset at the playhead. Select its
block to edit **Speed**, **Sensing distance**, and **Decay**. Overlapping
blocks crossfade their settings. **Target Media** can limit the presets to
one Slime media.

The [manifest](extension.json) declares the compute resources, parameter
bindings, and the editor controls. The [WGSL shader](slime.wgsl) defines the
simulation, the live brush response, and how the influence textures change
the agents. The standalone SDK packer packages this directory.
