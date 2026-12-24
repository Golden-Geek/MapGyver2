import { defineExtension } from '@golden/sdk';

const settings = 'studio.palette-tool:settings';

export default defineExtension({
	id: 'studio.palette-tool',
	name: 'Palette Tool',
	version: '1.1.0',
	requires: [
		{ id: 'mapgyver.media.source', major: 2, minMinor: 7 },
		{ id: 'mapgyver.media.render-color', major: 1, minMinor: 0 }
	],
	permissions: [
		{ kind: 'projectRead', scope: 'palette', required: false },
		{ kind: 'command', scope: 'palette', required: false },
		{ kind: 'projectWrite', scope: 'palette', required: false }
	],
	authoredTypes: [
		{
			id: settings,
			schema: 2,
			label: 'Palette Settings',
			help: '',
			fields: [
				{
					id: 'color',
					label: 'Color',
					help: '',
					required: true,
					definition: {
						kind: 'parameter',
						default: { Color: [1, 0, 0, 1] },
						constraints: { policy: 'Reject' }
					}
				},
				{
					id: 'swatch',
					label: 'Swatch',
					help: '',
					required: true,
					definition: {
						kind: 'parameter',
						default: { Color: [1, 0, 0, 1] },
						constraints: { policy: 'Reject' }
					}
				}
			]
		}
	],
	ui: [{ entry: 'editor.ts', path: 'ui/palette.js' }],
	views: [
		{
			id: 'palette',
			label: 'Palette Editor',
			target: settings,
			module: 'ui/palette.js'
		}
	],
	contributes: [
		{
			id: 'palette',
			contract: 'mapgyver.media.source',
			major: 2,
			kind: 'contribute',
			data: {
				label: 'Palette',
				category: 'generators',
				icon: 'color',
				settings,
				output: 'linear-rgba',
				renderer: 'render',
				editor: 'palette',
				proposals: {
					roots: ['settings'],
					operations: ['set', 'bind'],
					tools: [
						{ view: 'palette', id: 'use-blue', label: 'Use blue' },
						{ view: 'palette', id: 'link-swatch', label: 'Link swatch' }
					]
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
			const color = controls.find(({ id }) => id === 'color');
			if (color?.kind !== 'color') throw new Error('Palette needs a color control');
			return color.value;
		});
	}
});
