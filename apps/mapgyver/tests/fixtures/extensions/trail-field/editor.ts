import type { ExtensionViewportRenderer } from '@golden/sdk';

const render: ExtensionViewportRenderer = ({ interactions }) => {
  const sample = interactions.at(-1);
  const active = sample?.phase === 'begin' || sample?.phase === 'move';
  return {
    text: 'Drag to use the brush. Brush Mode and Brush Size are in Media Parameters.',
    aspect: 16 / 9,
    defaultTool: 'paint-trail',
    tools: [{
      id: 'paint-trail', label: 'Brush', delivery: 'latest',
      hit: { x: 0, y: 0, width: 1, height: 1 },
    }],
    overlays: active ? [{
      tone: 'accent',
      bounds: {
        x: Math.max(0, Math.min(0.98, sample.x - 0.01)),
        y: Math.max(0, Math.min(0.96, sample.y - 0.02)),
        width: 0.02,
        height: 0.04,
      },
    }] : [],
  };
};

export default render;
