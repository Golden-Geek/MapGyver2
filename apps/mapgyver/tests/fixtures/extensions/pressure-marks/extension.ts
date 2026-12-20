import { defineExtension } from '@golden/sdk';

const color = {
  id: 'color', label: 'Color', help: '', required: true,
  definition: { kind: 'parameter', default: { Color: [1, 0, 0, 1] }, constraints: { policy: 'Reject' } },
} as const;
const radius = {
  id: 'radius', label: 'Radius', help: 'Fraction of the canvas height.', required: true,
  definition: {
    kind: 'parameter', default: { Float: 0.1 },
    constraints: { policy: 'Reject', range: { kind: 'uniform', min: 0.001, max: 0.25 } },
  },
} as const;
const hardness = {
  id: 'hardness', label: 'Hardness', help: '', required: true,
  definition: {
    kind: 'parameter', default: { Float: 0.7 },
    constraints: { policy: 'Reject', range: { kind: 'uniform', min: 0, max: 1 } },
  },
} as const;

export default defineExtension({
  id: 'studio.pressure-marks',
  name: 'Pressure Marks',
  version: '1.0.0',
  requires: [
    { id: 'mapgyver.media.source', major: 1, minMinor: 1 },
    { id: 'mapgyver.media.render-canvas', major: 2, minMinor: 0 },
  ],
  permissions: [
    { kind: 'command', scope: 'editor', required: false },
    { kind: 'projectWrite', scope: 'editor', required: false },
  ],
  ui: [{ entry: 'editor.ts', path: 'ui/editor.js' }],
  views: [{
    id: 'editor', label: 'Pressure Marks', target: 'studio.pressure-marks:drawing',
    module: 'ui/editor.js', surface: 'viewport',
    actions: [
      {
        kind: 'stroke', id: 'brush', maxSamples: 32,
        append: {
          collection: ['strokes'], label: 'Stroke',
          copy: { color: ['brush', 'color'], radius: ['brush', 'radius'], hardness: ['brush', 'hardness'] },
          samples: { collection: 'samples', fields: { position: 'position', pressure: 'pressure' } },
        },
      },
      { kind: 'command', id: 'clear', label: 'Clear', clear: ['strokes'] },
    ],
  }],
  authoredTypes: [{
    id: 'studio.pressure-marks:drawing', schema: 1, label: 'Drawing', help: '',
    fields: [
      {
        id: 'brush', label: 'Brush', help: '', required: true,
        definition: { kind: 'folder', canBeDisabled: false, fields: [color, radius, hardness] },
      },
      {
        id: 'strokes', label: 'Strokes', help: '', required: true,
        definition: {
          kind: 'collection', minRows: 0, maxRows: 16,
          fields: [
            color, radius, hardness,
            {
              id: 'samples', label: 'Samples', help: '', required: true,
              definition: {
                kind: 'collection', minRows: 1, maxRows: 32, fields: [
                  {
                    id: 'position', label: 'Position', help: '', required: true,
                    definition: {
                      kind: 'parameter', default: { Vec2: [0.5, 0.5] },
                      constraints: { policy: 'Reject', range: { kind: 'uniform', min: 0, max: 1 } },
                    },
                  },
                  {
                    id: 'pressure', label: 'Pressure', help: '', required: true,
                    definition: {
                      kind: 'parameter', default: { Float: 1 },
                      constraints: { policy: 'Reject', range: { kind: 'uniform', min: 0, max: 1 } },
                    },
                  },
                ],
              },
            },
          ],
        },
      },
    ],
  }],
  contributes: [
    {
      id: 'source', contract: 'mapgyver.media.source', major: 1, kind: 'contribute',
      data: {
        label: 'Pressure Marks', category: 'generators', icon: 'media',
        settings: 'studio.pressure-marks:drawing', output: 'canvas-marks', editor: 'editor', renderer: 'render',
        canvasInput: {
          collections: [['strokes'], ['samples']],
          parameters: [
            { scope: 2, path: ['position'] }, { scope: 2, path: ['pressure'] },
            { scope: 1, path: ['radius'] }, { scope: 1, path: ['hardness'] }, { scope: 1, path: ['color'] },
          ],
        },
      },
    },
    { id: 'render', contract: 'mapgyver.media.render-canvas', major: 2, kind: 'provide', execution: 'wasm', wasm: 'render.wasm' },
  ],
});
