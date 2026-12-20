import { defineExtension } from '@golden/sdk';

const target = 'studio.chalk-dots:board';
const scalar = {
  kind: 'parameter', default: { Float: 0.5 },
  constraints: { policy: 'Reject', range: { kind: 'uniform', min: 0, max: 1 } },
} as const;

export default defineExtension({
  id: 'studio.chalk-dots',
  name: 'Chalk Dots',
  version: '1.0.0',
  requires: [
    { id: 'mapgyver.media.source', major: 1, minMinor: 1 },
    { id: 'mapgyver.media.render-canvas', major: 2, minMinor: 0 },
  ],
  permissions: [
    { kind: 'command', scope: 'board', required: false },
    { kind: 'projectWrite', scope: 'board', required: false },
  ],
  ui: [{ entry: 'editor.ts', path: 'ui/board.js' }],
  views: [{
    id: 'board', label: 'Chalk Board', target, surface: 'viewport', module: 'ui/board.js',
    actions: [
      {
        kind: 'stroke', id: 'scatter', maxSamples: 12,
        append: {
          collection: ['ink', 'chains'], label: 'Chain',
          samples: { collection: 'dots', fields: { across: 'x', down: 'y', load: 'pressure' } },
        },
      },
      { kind: 'command', id: 'wipe-board', label: 'Wipe Board', clear: ['ink', 'chains'] },
    ],
  }],
  authoredTypes: [{
    id: target, schema: 1, label: 'Board', help: '', fields: [
      {
        id: 'ink', label: 'Ink', help: '', required: true,
        definition: { kind: 'folder', canBeDisabled: false, fields: [
          {
            id: 'tint', label: 'Tint', help: '', required: true,
            definition: { kind: 'parameter', default: { Color: [0, 1, 0, 1] }, constraints: { policy: 'Reject' } },
          },
          {
            id: 'chains', label: 'Chains', help: '', required: true,
            definition: { kind: 'collection', minRows: 0, maxRows: 6, fields: [
              {
                id: 'dots', label: 'Dots', help: '', required: true,
                definition: { kind: 'collection', minRows: 1, maxRows: 12, fields: [
                  { id: 'across', label: 'Across', required: true, help: '', definition: scalar },
                  { id: 'down', label: 'Down', required: true, help: '', definition: scalar },
                  { id: 'load', label: 'Load', required: true, help: '', definition: scalar },
                ] },
              },
            ] },
          },
        ] },
      },
    ],
  }],
  contributes: [
    {
      id: 'source', contract: 'mapgyver.media.source', major: 1, kind: 'contribute',
      data: {
        label: 'Chalk Dots', category: 'generators', icon: 'media', settings: target,
        output: 'canvas-marks', editor: 'board', renderer: 'shade',
        canvasInput: {
          collections: [['ink', 'chains'], ['dots']],
          parameters: [
            { scope: 0, path: ['ink', 'tint'] }, { scope: 2, path: ['load'] },
            { scope: 2, path: ['down'] }, { scope: 2, path: ['across'] },
          ],
        },
      },
    },
    { id: 'shade', contract: 'mapgyver.media.render-canvas', major: 2, kind: 'provide', execution: 'wasm', wasm: 'chalk.wasm' },
  ],
});
