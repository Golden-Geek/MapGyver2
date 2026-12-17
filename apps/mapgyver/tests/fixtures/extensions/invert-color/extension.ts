import { defineExtension } from '@golden/sdk';
import { invert } from './behavior.js';

export default defineExtension({
  id: 'studio.invert-color',
  name: 'Invert Generator Color',
  version: '1.0.0',
  requires: [{ id: 'mapgyver.media.prepared-color', major: 1, minMinor: 0 }],
  permissions: [],
  contributes: [
    { id: 'invert', contract: 'mapgyver.media.prepared-color', major: 1, kind: 'replace', handler: 'invert' },
  ],
  activate(context) {
    context.features.bind('invert', invert);
  },
});
