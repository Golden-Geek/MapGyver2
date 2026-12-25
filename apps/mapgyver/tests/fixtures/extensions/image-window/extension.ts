import { defineExtension } from '@golden/sdk';

export default defineExtension({
	id: 'studio.image-window',
	name: 'Image window',
	version: '1.0.0',
	description: 'Show a referenced image on a screen-filling triangle.',
	assets: ['draw.json', 'draw.wgsl'],
	requires: [
		{ id: 'mapgyver.media.source', major: 2, minMinor: 13 },
		{ id: 'golden.video.triangles', major: 1, minMinor: 2 }
	],
	permissions: [{ kind: 'gpu', scope: 'triangles', required: true }],
	authoredTypes: [
		{
			id: 'studio.image-window:settings',
			label: 'Image window',
			help: '',
			schema: 1,
			fields: [
				{
					id: 'picture',
					label: 'Picture',
					help: '',
					required: true,
					definition: {
						kind: 'parameter',
						default: { Reference: { uuid: '00000000-0000-0000-0000-000000000000' } },
						constraints: { policy: 'Reject' }
					}
				}
			]
		}
	],
	contributes: [
		{
			id: 'source',
			contract: 'mapgyver.media.source',
			major: 2,
			kind: 'contribute',
			data: {
				label: 'Image window',
				category: 'generators',
				icon: 'media',
				settings: 'studio.image-window:settings',
				output: 'triangles',
				renderer: 'window',
				geometry: {
					views: [{ id: 'color', label: 'Color', enabled: true }],
					reviewView: 'color',
					uniforms: [],
					rasterInputs: [['picture']],
					columns: [],
					instancesPerRow: 1
				}
			}
		},
		{
			id: 'window',
			contract: 'golden.video.triangles',
			major: 1,
			kind: 'contribute',
			execution: 'video',
			permissions: [{ kind: 'gpu', scope: 'triangles' }],
			data: { program: 'draw.json' }
		}
	]
});
