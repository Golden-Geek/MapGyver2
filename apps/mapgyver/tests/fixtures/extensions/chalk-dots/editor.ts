import type { ExtensionViewportRenderer } from '@golden/sdk';

const board: ExtensionViewportRenderer = ({ interactions }) => {
  const sample = interactions.at(-1);
  return {
    text: '',
    aspect: 16 / 9,
    defaultTool: 'scatter',
    tools: [{ id: 'scatter', label: 'Scatter', hit: { x: 0, y: 0, width: 1, height: 1 }, delivery: 'stroke' }],
    overlays: sample && (sample.phase === 'begin' || sample.phase === 'move') ? [{
      tone: 'accent', bounds: { x: Math.min(0.98, sample.x), y: Math.min(0.98, sample.y), width: 0.02, height: 0.02 },
    }] : [],
  };
};

export default board;
