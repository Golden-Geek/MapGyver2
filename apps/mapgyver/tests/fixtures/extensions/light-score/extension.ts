import { defineExtension } from '@golden/sdk';

export default defineExtension({
	id: 'studio.light-score',
	name: 'Lighting Score',
	version: '1.0.0',
	requires: [
		{ id: 'mapgyver.media.source', major: 1, minMinor: 2 },
		{ id: 'mapgyver.media.render-color', major: 1, minMinor: 0 }
	],
	permissions: [],
	authoredTypes: [
		{
			id: 'studio.light-score:settings',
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
						default: { Color: [1, 0.6, 0.2, 1] },
						constraints: { policy: 'Reject' }
					}
				}
			]
		},
		{
			id: 'studio.light-score:cue',
			schema: 1,
			label: 'Direction',
			help: '',
			fields: [
				{
					id: 'blackout',
					label: 'Blackout',
					help: '',
					required: true,
					definition: {
						kind: 'parameter',
						default: { Bool: false },
						constraints: { policy: 'Reject' }
					}
				}
			]
		},
		{
			id: 'studio.light-score:layer',
			schema: 1,
			label: 'Dimmer Layer',
			help: '',
			fields: [
				{
					id: 'circuit',
					label: 'Circuit',
					help: '',
					required: true,
					definition: { kind: 'parameter', default: { Int: 1 }, constraints: { policy: 'Reject' } }
				}
			]
		},
		{
			id: 'studio.light-score:clip',
			schema: 1,
			label: 'Tracks',
			help: '',
			fields: [
				{
					id: 'levels',
					label: 'Levels',
					help: '',
					required: true,
					definition: {
						kind: 'collection',
						minRows: 1,
						maxRows: 8,
						fields: [
							{
								id: 'brightness',
								label: 'Brightness',
								help: '',
								required: true,
								definition: { kind: 'curve', enabled: true, canBeDisabled: false }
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
				label: 'Lighting Score',
				category: 'generators',
				icon: 'media',
				settings: 'studio.light-score:settings',
				output: 'linear-rgba',
				renderer: 'render',
				timeline: {
					cue: 'studio.light-score:cue',
					layer: 'studio.light-score:layer',
					clip: 'studio.light-score:clip',
					tracks: 'levels'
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
