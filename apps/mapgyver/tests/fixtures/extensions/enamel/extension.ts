import { defineExtension } from '@golden/sdk';

const gpu = { kind: 'gpu', scope: 'triangles' } as const;
const settings = 'studio.enamel:settings';

export default defineExtension({
	id: 'studio.enamel',
	name: 'Enamel tiles',
	description: 'Overlapping tiles with a separate depth channel.',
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
			label: 'Enamel tiles',
			help: '',
			fields: [
				{
					id: 'tiles',
					label: 'Tiles',
					required: true,
					help: '',
					definition: {
						kind: 'collection',
						minRows: 1,
						maxRows: 32,
						fields: [
							{
								id: 'z',
								label: 'Depth',
								required: true,
								help: '',
								definition: {
									kind: 'parameter',
									default: { Float: 0.25 },
									constraints: { policy: 'Reject', range: { kind: 'uniform', min: 0, max: 1 } }
								}
							},
							{
								id: 'paint',
								label: 'Paint',
								required: true,
								help: '',
								definition: {
									kind: 'parameter',
									default: { Color: [1, 0, 0, 1] },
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
				label: 'Enamel tiles',
				category: 'generators',
				icon: 'media',
				settings: settings,
				renderer: 'draw',
				output: 'triangles',
				geometry: {
					views: [
						{ id: 'beauty', label: 'Color', enabled: true },
						{ id: 'distance', label: 'Depth', enabled: false }
					],
					uniforms: [],
					collection: ['tiles'],
					fields: [['z'], ['paint']],
					instancesPerRow: 2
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
