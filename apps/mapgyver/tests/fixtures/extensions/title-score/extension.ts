import { defineExtension } from '@golden/sdk';

export default defineExtension({
	id: 'studio.title-score',
	name: 'Title Score',
	version: '1.0.0',
	requires: [
		{ id: 'mapgyver.media.source', major: 1, minMinor: 2 },
		{ id: 'mapgyver.media.render-color', major: 1, minMinor: 0 }
	],
	permissions: [],
	authoredTypes: [
		{
			id: 'studio.title-score:settings',
			schema: 1,
			label: 'Background',
			help: '',
			fields: [
				{
					id: 'color',
					label: 'Color',
					help: '',
					required: true,
					definition: {
						kind: 'parameter',
						default: { Color: [0.1, 0.4, 0.8, 1] },
						constraints: { policy: 'Reject' }
					}
				}
			]
		},
		{
			id: 'studio.title-score:cue',
			schema: 1,
			label: 'Direction',
			help: '',
			fields: [
				{
					id: 'caption',
					label: 'Caption',
					help: '',
					required: true,
					definition: {
						kind: 'parameter',
						default: { Str: 'Opening' },
						constraints: { policy: 'Reject' }
					}
				}
			]
		},
		{
			id: 'studio.title-score:layer',
			schema: 1,
			label: 'Caption Layer',
			help: '',
			fields: [
				{
					id: 'baseline',
					label: 'Baseline',
					help: '',
					required: true,
					definition: {
						kind: 'parameter',
						default: { Float: 0.75 },
						constraints: { policy: 'Reject' }
					}
				}
			]
		},
		{
			id: 'studio.title-score:clip',
			schema: 1,
			label: 'Tracks',
			help: '',
			fields: [
				{
					id: 'words',
					label: 'Words',
					help: '',
					required: true,
					definition: {
						kind: 'collection',
						minRows: 1,
						maxRows: 8,
						fields: [
							{
								id: 'position',
								label: 'Position',
								help: '',
								required: true,
								definition: {
									kind: 'parameter',
									default: { Vec2: [0.5, 0.5] },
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
				label: 'Title Score',
				category: 'generators',
				icon: 'media',
				settings: 'studio.title-score:settings',
				output: 'linear-rgba',
				renderer: 'render',
				timeline: {
					cue: 'studio.title-score:cue',
					layer: 'studio.title-score:layer',
					clip: 'studio.title-score:clip',
					tracks: 'words'
				}
			}
		},
		{
			id: 'render',
			contract: 'mapgyver.media.render-color',
			major: 1,
			kind: 'provide',
			handler: 'render'
		}
	],
	activate(context) {
		context.features.bind('render', (controls) => {
			const color = controls[0];
			if (color.kind !== 'color') throw new Error('Expected background color');
			return color.value;
		});
	}
});
