import { defineExtension } from '@golden/sdk';

export default defineExtension({
	id: 'studio.equivalent-color',
	name: 'Equivalent Generator Color',
	version: '1.0.0',
	requires: [{ id: 'mapgyver.media.prepared-color', major: 1, minMinor: 0 }],
	permissions: [],
	contributes: [
		{ id: 'identity', contract: 'mapgyver.media.prepared-color', major: 1, kind: 'replace', handler: 'identity' }
	],
	activate(ctx) {
		ctx.features.bind('identity', (rgba) => rgba);
	}
});
