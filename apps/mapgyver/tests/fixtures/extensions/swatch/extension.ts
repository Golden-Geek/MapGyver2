import { defineExtension, schema } from '@golden/sdk';

const owner = 'studio.swatch';
const key = 'studio.swatch.create@1';
const text = schema.string(256);
const scope = 'create';
const budget = { maxInputBytes: 1024, maxOutputBytes: 1024, timeoutMs: 200 };

export default defineExtension({
	id: owner,
	name: 'Swatch',
	version: '1.0.0',
	permissions: [
		{ kind: 'service', scope, required: true },
		{ kind: 'aiGeneration', scope, required: true }
	],
	usesServices: [{ owner, key, methods: ['prepare', 'finish'] }],
	publishesServices: [
		{
			owner,
			key,
			minor: 0,
			effect: 'readOnly',
			cancellation: 'cancel',
			methods: [
				{
					id: 'prepare',
					handler: 'prepare',
					scope,
					budget,
					input: schema.document(text),
					output: schema.document(
						schema.record([schema.field('instructions', text), schema.field('input', text)])
					)
				},
				{
					id: 'finish',
					handler: 'finish',
					scope,
					budget,
					input: schema.document(schema.record([schema.field('red', schema.integer(0, 255))])),
					output: schema.document(text)
				}
			]
		}
	],
	activate(ctx) {
		ctx.services.bind('prepare', (input) => ({
			instructions:
				'Return the red channel of the supplied hexadecimal color as an integer from 0 to 255. For an image, classify the dominant color and return 255 for red or 0 for blue.',
			input
		}));
		ctx.services.bind('finish', ({ red }) => 'red=' + red);
	}
});
