import { defineExtension } from '@golden/sdk';

const gpu = { kind: 'gpu', scope: 'triangles' } as const;
const settings = 'studio.fold:settings';

export default defineExtension({
	id: 'studio.fold',
	name: 'Paper fold',
	description: 'A folded paper sheet with two independent ink passes.',
	version: '1.0.0',
	assets: ['draw.json', 'draw.wgsl'],
	requires: [
		{ id: 'mapgyver.media.source', major: 1, minMinor: 3 },
		{ id: 'golden.video.triangles', major: 1, minMinor: 0 }
	],
	permissions: [{ kind: 'gpu', scope: 'triangles', required: true }],
	authoredTypes: [
		{
			id: settings,
			schema: 1,
			label: 'Paper fold',
			help: '',
			fields: [
				{
					id: 'paper',
					label: 'Paper',
					required: true,
					help: '',
					definition: {
						kind: 'folder',
						canBeDisabled: false,
						fields: [
							{
								id: 'ink',
								label: 'Ink',
								required: true,
								help: '',
								definition: {
									kind: 'parameter',
									default: { Color: [0, 1, 0, 1] },
									constraints: { policy: 'Reject' }
								}
							}
						]
					}
				}
			]
		}
	],
	contributes: [
		{
			id: 'source',
			contract: 'mapgyver.media.source',
			major: 1,
			kind: 'contribute',
			data: {
				label: 'Paper fold',
				category: 'generators',
				icon: 'media',
				settings: settings,
				renderer: 'draw',
				output: 'triangles',
				geometry: {
					views: [
						{ id: 'front', label: 'Front', enabled: true },
						{ id: 'reverse', label: 'Back', enabled: true }
					],
					uniforms: [['paper', 'ink']],
					fields: [],
					instancesPerRow: 1
				}
			}
		},
		{
			id: 'draw',
			contract: 'golden.video.triangles',
			major: 1,
			kind: 'contribute',
			execution: 'video',
			permissions: [gpu],
			data: { program: 'draw.json' }
		}
	]
});
