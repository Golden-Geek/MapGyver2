import { defineExtension } from '@golden/sdk';

const gpu = { kind: 'gpu', scope: 'compute' } as const;
const settings = 'fixture.pointer-lamp:state';

export default defineExtension({
  id: 'fixture.pointer-lamp',
  name: 'Pointer Lamp',
  version: '1.0.0',
  assets: ['lamp.json', 'lamp.wgsl'],
  requires: [
    { id: 'mapgyver.media.source', major: 1, minMinor: 0 },
    { id: 'golden.video.compute', major: 1, minMinor: 2 },
  ],
  permissions: [{ kind: 'gpu', scope: 'compute', required: true }, { kind: 'command', scope: 'aim', required: false }],
  ui: [{ entry: 'editor.ts', path: 'ui/editor.js' }],
  views: [{
    id: 'aim', label: 'Aim Lamp', target: settings, module: 'ui/editor.js',
    surface: 'viewport', actions: [{ kind: 'pointer', id: 'direct-light' }],
  }],
  authoredTypes: [{
    id: settings, schema: 1, label: 'Lamp Settings', help: '', fields: [{
      id: 'appearance', label: 'Appearance', help: '', required: true,
      definition: { kind: 'folder', canBeDisabled: false, fields: [{
        id: 'light', label: 'Light Color', help: '', required: true,
        definition: { kind: 'parameter', default: { Color: [1, 0, 0, 1] }, constraints: { policy: 'Reject' } },
      }] },
    }],
  }],
  contributes: [
    {
      id: 'lamp', contract: 'mapgyver.media.source', major: 1, kind: 'contribute',
      data: { label: 'Pointer Lamp', category: 'generators', icon: 'media', output: 'gpu-field',
        renderer: 'render', settings, editor: 'aim' },
    },
    {
      id: 'render', contract: 'golden.video.compute', major: 1, kind: 'contribute',
      execution: 'video', permissions: [gpu], data: { program: 'lamp.json' },
    },
  ],
});
