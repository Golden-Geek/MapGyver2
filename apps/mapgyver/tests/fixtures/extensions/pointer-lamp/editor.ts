import type { ExtensionViewportRenderer } from '@golden/sdk';

const render: ExtensionViewportRenderer = () => ({
  text: 'Hold to aim the lamp.',
  aspect: 1,
  defaultTool: 'direct-light',
  tools: [{ id: 'direct-light', label: 'Aim Lamp', delivery: 'latest', hit: { x: 0, y: 0, width: 1, height: 1 } }],
  overlays: [],
});

export default render;
