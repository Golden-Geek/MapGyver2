import { defineExtension } from '@golden/sdk';

const gpu = { kind: 'gpu', scope: 'compute' } as const;
const unit = { policy: 'Reject', range: { kind: 'uniform', min: 0, max: 1 } } as const;

export default defineExtension({
  id: 'studio.trail-field',
  name: 'Trail Field',
  version: '1.0.0',
  assets: ['trail.json', 'trail.wgsl'],
  requires: [
    { id: 'mapgyver.media.source', major: 1, minMinor: 0 },
    { id: 'golden.video.compute', major: 1, minMinor: 0 },
  ],
  permissions: [
    { kind: 'gpu', scope: 'compute', required: true },
    { kind: 'command', scope: 'editor', required: false },
  ],
  ui: [{ entry: 'editor.ts', path: 'ui/editor.js' }],
  views: [{
    id: 'editor', label: 'Trail Field', target: 'studio.trail-field:settings',
    module: 'ui/editor.js', surface: 'viewport',
    actions: [{ kind: 'pointer', id: 'attract' }],
  }],
  authoredTypes: [{
    id: 'studio.trail-field:settings',
    schema: 1,
    label: 'Field Settings',
    help: '',
    fields: [
      {
        id: 'gain', label: 'Gain', help: '', required: true,
        definition: { kind: 'parameter', default: { Float: 1 }, constraints: unit },
      },
      {
        id: 'decay', label: 'Decay', help: '', required: true,
        definition: { kind: 'parameter', default: { Float: 0.94 }, constraints: unit },
      },
      {
        id: 'tint', label: 'Tint', help: '', required: true,
        definition: { kind: 'parameter', default: { Color: [1, 0, 0, 1] }, constraints: { policy: 'Reject' } },
      },
      {
        id: 'texture', label: 'Texture', help: 'The green channel adds to the trail intensity.', required: true,
        definition: {
          kind: 'parameter', default: { Reference: { uuid: '00000000-0000-0000-0000-000000000000' } },
          constraints: { policy: 'Reject', reference: {
            root: 'EngineRoot', target_kind: 'AnyNode',
            allowed_node_types: ['mapgyver.media', 'mapgyver.media.reference', 'mapgyver.media.channel'],
          } },
        },
      },
    ],
  }],
  contributes: [
    {
      id: 'source', contract: 'mapgyver.media.source', major: 1, kind: 'contribute',
      data: {
        label: 'Trail Field', category: 'generators', icon: 'media',
        settings: 'studio.trail-field:settings', output: 'gpu-field', editor: 'editor', renderer: 'field',
      },
    },
    {
      id: 'field', contract: 'golden.video.compute', major: 1, kind: 'contribute',
      execution: 'video', permissions: [gpu], data: { program: 'trail.json' },
    },
  ],
});
