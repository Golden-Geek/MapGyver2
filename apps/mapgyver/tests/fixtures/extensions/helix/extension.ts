import { defineExtension } from '@golden/sdk';
export default defineExtension({
	id: 'examples.helix',
	name: 'Helix',
	version: '1.0.0',
	description: 'Procedural sprite helix',
	assets: ['points.wasm', 'spiral.json'],
	requires: [
		{ id: 'mapgyver.media.source', major: 1, minMinor: 1 },
		{ id: 'mapgyver.scene.sprites', major: 1, minMinor: 0 }
	],
	permissions: [{ kind: 'gpu', scope: 'sprites', required: true }],
	authoredTypes: [
		{
			id: 'examples.helix:controls',
			schema: 1,
			label: 'Spiral',
			help: '',
			fields: [
				{
					id: 'width',
					label: 'Width',
					help: '',
					required: true,
					definition: {
						kind: 'parameter',
						default: { Float: 2 },
						constraints: { policy: 'Reject' }
					}
				},
				{
					id: 'diameter',
					label: 'Diameter',
					help: '',
					required: true,
					definition: {
						kind: 'parameter',
						default: { Float: 9 },
						constraints: { policy: 'Reject' }
					}
				},
				{
					id: 'offset',
					label: 'Offset',
					help: '',
					required: true,
					definition: {
						kind: 'parameter',
						default: { Vec3: [0, 0, 0] },
						constraints: { policy: 'Reject' }
					}
				}
			]
		}
	],
	views: [
		{
			id: 'guide',
			label: '3D Editor',
			target: 'examples.helix:controls',
			module: 'ui/help.js',
			category: '3D'
		}
	],
	ui: [{ entry: 'help.ts', path: 'ui/help.js' }],
	contributes: [
		{
			id: 'spiral',
			contract: 'mapgyver.media.source',
			major: 1,
			kind: 'contribute',
			data: {
				label: 'Helix',
				category: 'generators',
				icon: 'media',
				settings: 'examples.helix:controls',
				output: 'sprites',
				renderer: 'dots',
				editor: 'guide'
			}
		},
		{
			id: 'dots',
			contract: 'mapgyver.scene.sprites',
			major: 1,
			kind: 'contribute',
			execution: 'video',
			permissions: [{ kind: 'gpu', scope: 'sprites' }],
			data: { program: 'spiral.json' }
		}
	]
});
