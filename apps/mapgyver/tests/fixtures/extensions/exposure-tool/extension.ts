import { defineExtension } from '@golden/sdk';

const settings = 'studio.exposure-tool:settings';
const cue = 'studio.exposure-tool:cue';
const layer = 'studio.exposure-tool:layer';
const clip = 'studio.exposure-tool:clip';
const view = 'exposure';

export default defineExtension({
	id: 'studio.exposure-tool',
	name: 'Exposure Tool',
	version: '1.0.0',
	requires: [
		{ id: 'mapgyver.media.source', major: 2, minMinor: 7 },
		{ id: 'mapgyver.media.render-color', major: 1, minMinor: 0 }
	],
	permissions: [
		{ kind: 'projectRead', scope: view, required: false },
		{ kind: 'command', scope: view, required: false },
		{ kind: 'projectWrite', scope: view, required: false }
	],
	authoredTypes: [
		{
			id: settings,
			schema: 1,
			label: 'Exposure Settings',
			help: '',
			fields: [
				{
					id: 'exposure',
					label: 'Exposure',
					help: '',
					required: true,
					definition: {
						kind: 'parameter',
						default: { Float: 0.25 },
						constraints: { policy: 'Reject' }
					}
				}
			]
		},
		{ id: cue, schema: 1, label: 'Exposure Cue', help: '', fields: [] },
		{ id: layer, schema: 1, label: 'Exposure Layer', help: '', fields: [] },
		{
			id: clip,
			schema: 1,
			label: 'Exposure Clip',
			help: '',
			fields: [
				{
					id: 'knobs',
					label: 'Knobs',
					help: '',
					required: true,
					definition: {
						kind: 'collection',
						minRows: 0,
						maxRows: 8,
						fields: [
							{
								id: 'gain',
								label: 'Gain',
								help: '',
								required: true,
								definition: {
									kind: 'parameter',
									default: { Float: 0.1 },
									constraints: { policy: 'Reject' }
								}
							}
						]
					}
				}
			]
		}
	],
	ui: [{ entry: 'editor.ts', path: 'ui/exposure.js' }],
	views: [{ id: view, label: 'Exposure Controls', target: settings, module: 'ui/exposure.js' }],
	contributes: [
		{
			id: 'source',
			contract: 'mapgyver.media.source',
			major: 2,
			kind: 'contribute',
			data: {
				label: 'Exposure',
				category: 'generators',
				icon: 'color',
				settings,
				output: 'linear-rgba',
				renderer: 'exposure',
				editor: view,
				timeline: { cue, layer, clip, tracks: 'knobs' },
				proposals: {
					roots: ['settings', 'clip'],
					operations: ['create', 'bind'],
					tools: [{ view, id: 'add-knob', label: 'Add linked exposure knob' }]
				}
			}
		},
		{
			id: 'exposure',
			contract: 'mapgyver.media.render-color',
			major: 1,
			kind: 'provide',
			handler: 'exposure'
		}
	],
	activate(context) {
		context.features.bind('exposure', (controls) => {
			const exposure = controls.find(({ id }) => id === 'exposure');
			if (exposure?.kind !== 'number') throw new Error('Exposure needs a number control');
			return [exposure.value, exposure.value, exposure.value, 1];
		});
	}
});
