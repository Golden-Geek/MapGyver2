import { defineExtension, type PackageManifest } from '@golden/sdk';

type AuthoredField = PackageManifest['authoredTypes'][number]['fields'][number];

const gpu = { kind: 'gpu', scope: 'compute' } as const;
const unit = { policy: 'Reject', range: { kind: 'uniform', min: 0, max: 1 } } as const;
const brushSettings = 'studio.trail-field:brush-settings';

const gain: AuthoredField = {
    id: 'gain', label: 'Gain', help: '', required: true,
    definition: { kind: 'parameter', default: { Float: 1 }, constraints: unit },
};
const decay: AuthoredField = {
    id: 'decay', label: 'Decay', help: '', required: true,
    definition: { kind: 'parameter', default: { Float: 0.94 }, constraints: unit },
};
const tint: AuthoredField = {
    id: 'tint', label: 'Tint', help: '', required: true,
    definition: { kind: 'parameter', default: { Color: [1, 0, 0, 1] }, constraints: { policy: 'Reject' } },
};
const texture: AuthoredField = {
    id: 'texture', label: 'Texture', help: 'The green channel adds to the trail intensity.', required: true,
    definition: {
      kind: 'parameter', default: { Reference: { uuid: '00000000-0000-0000-0000-000000000000' } },
      constraints: { policy: 'Reject', reference: {
        root: 'EngineRoot', target_kind: 'AnyNode',
        allowed_node_types: ['mapgyver.media', 'mapgyver.media.reference', 'mapgyver.media.channel'],
      } },
    },
};

export default defineExtension({
  id: 'studio.trail-field',
  name: 'Trail Field',
  description: 'Adds a GPU generator and an interactive Trail Field panel. The simulation follows the media resolution. Choose Brush Mode and Brush Size in Media Parameters, then drag in the editor.',
  version: '1.3.0',
  assets: ['trail.json', 'trail.wgsl'],
  requires: [
    { id: 'mapgyver.media.source', major: 1, minMinor: 0 },
    { id: 'golden.video.compute', major: 1, minMinor: 2 },
  ],
  permissions: [
    { kind: 'gpu', scope: 'compute', required: true },
    { kind: 'command', scope: 'brush-editor', required: false },
  ],
  ui: [{ entry: 'editor.ts', path: 'ui/editor.js' }],
  views: [
    { id: 'brush-editor', label: 'Trail Field', target: brushSettings,
      module: 'ui/editor.js', surface: 'viewport', actions: [{ kind: 'pointer', id: 'paint-trail' }] },
  ],
  authoredTypes: [
    { id: 'studio.trail-field:settings', schema: 1, label: 'Previous Field Settings', help: '', fields: [gain, decay, tint, texture] },
    { id: brushSettings, schema: 1, label: 'Field Settings', help: '', fields: [
      gain, decay, tint, texture,
      {
        id: 'brush_mode', label: 'Brush Mode', help: 'Attract adds to the trail. Erase removes it.', required: true,
        definition: { kind: 'parameter', default: { Enum: 'Attract' }, constraints: {
          policy: 'Reject', enum_options: [
            { variant_id: 'attract', label: 'Attract', value: { Enum: 'Attract' } },
            { variant_id: 'erase', label: 'Erase', value: { Enum: 'Erase' } },
          ],
        } },
      },
      {
        id: 'brush_size', label: 'Brush Size', help: 'Brush radius as a fraction of the output height.', required: true,
        definition: { kind: 'parameter', default: { Float: 0.1111111111111111 }, constraints: {
          policy: 'Reject', range: { kind: 'uniform', min: 0.01, max: 0.35 },
        } },
      },
    ] },
  ],
  contributes: [
    {
      id: 'brush_source', contract: 'mapgyver.media.source', major: 1, kind: 'contribute',
      data: { label: 'Trail Field', category: 'generators', icon: 'media', output: 'gpu-field',
        renderer: 'field', settings: brushSettings, editor: 'brush-editor' },
    },
    {
      id: 'field', contract: 'golden.video.compute', major: 1, kind: 'contribute',
      execution: 'video', permissions: [gpu], data: { program: 'trail.json' },
    },
  ],
});
