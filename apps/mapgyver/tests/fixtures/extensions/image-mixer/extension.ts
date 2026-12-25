import { defineExtension } from '@golden/sdk';

const image = {
	kind: 'parameter',
	default: { Reference: { uuid: '00000000-0000-0000-0000-000000000000' } },
	constraints: { policy: 'Reject' }
} as const;

export default defineExtension({
	id: 'studio.image-mixer',
	name: 'Image mixer',
	version: '1.1.0',
	description: 'Mix two image layers in a fullscreen resolve.',
	assets: ['mix.json', 'mix.wgsl'],
	requires: [
		{ id: 'mapgyver.media.source', major: 2, minMinor: 18 },
		{ id: 'golden.video.triangles', major: 1, minMinor: 2 }
	],
	permissions: [{ kind: 'gpu', scope: 'triangles', required: true }],
	authoredTypes: [
		{
			id: 'studio.image-mixer:layers',
			label: 'Layers',
			help: '',
			schema: 1,
			fields: [
				{ id: 'under', label: 'Under', help: '', required: true, definition: image },
				{ id: 'over', label: 'Over', help: '', required: true, definition: image },
				{
					id: 'mix',
					label: 'Mix',
					help: '',
					required: false,
					compatibleAddition: true,
					definition: {
						kind: 'parameter',
						default: { Bool: true },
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
				label: 'Image mixer',
				category: 'generators',
				icon: 'media',
				settings: 'studio.image-mixer:layers',
				output: 'triangles',
				renderer: 'blend',
				geometry: {
					views: [
						{ id: 'base', label: 'Base', enabled: true },
						{ id: 'mix', label: 'Mix', enabled: true, resolveWhen: ['mix'], resolveFallback: true }
					],
					reviewView: 'mix',
					uniforms: [],
					rasterInputs: [['under'], ['over']],
					columns: [],
					instancesPerRow: 1
				}
			}
		},
		{
			id: 'blend',
			contract: 'golden.video.triangles',
			major: 1,
			kind: 'contribute',
			execution: 'video',
			permissions: [{ kind: 'gpu', scope: 'triangles' }],
			data: { program: 'mix.json' }
		}
	]
});
