import type { ExtensionViewportRenderer } from '@golden/sdk';
import { revision } from './revision';

const meter: ExtensionViewportRenderer = ({ fields }) => ({
	text: `Revision ${revision} · Sample ${fields.value && 'Float' in fields.value ? fields.value.Float : 'unavailable'}`,
	aspect: 1.6,
	defaultTool: null,
	overlays: [],
	tools: []
});

export default meter;
