import { defineExtension } from '@golden/sdk';
import { render } from './behavior.js';

export default defineExtension({
  id: 'studio.two-color',
  name: 'Two Color Generator',
  description: 'Adds a Two Color generator under Medias → Generators. Adjust First Color, Second Color, and Mix in the Inspector to blend between the colors.',
  version: '1.0.0',
  requires: [
    { id: 'mapgyver.media.source', major: 1, minMinor: 0 },
    { id: 'mapgyver.media.render-color', major: 1, minMinor: 0 },
  ],
  permissions: [],
  authoredTypes: [{
    id: 'studio.two-color:settings', schema: 1, label: 'Generator Settings', help: '',
    fields: [
      {
        id: 'first', label: 'First Color', help: '', required: true,
        definition: { kind: 'parameter', default: { Color: [1, 0, 0, 1] }, constraints: { policy: 'Reject' } },
      },
      {
        id: 'second', label: 'Second Color', help: '', required: true,
        definition: { kind: 'parameter', default: { Color: [0, 0, 1, 1] }, constraints: { policy: 'Reject' } },
      },
      {
        id: 'mix', label: 'Mix', help: '', required: true,
        definition: {
          kind: 'parameter', default: { Float: 0 },
          constraints: { policy: 'Reject', range: { kind: 'uniform', min: 0, max: 1 } },
        },
      },
    ],
  }],
  contributes: [
    {
      id: 'source', contract: 'mapgyver.media.source', major: 1, kind: 'contribute',
      data: {
        label: 'Two Color', category: 'generators', icon: 'color',
        settings: 'studio.two-color:settings', output: 'linear-rgba', renderer: 'render',
      },
    },
    { id: 'render', contract: 'mapgyver.media.render-color', major: 1, kind: 'provide', handler: 'render' },
  ],
  activate(context) {
    context.features.bind('render', render);
  },
});
