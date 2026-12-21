import { defineExtension, schema } from '@golden/sdk';

const owner = 'studio.word-count';
const key = 'studio.word-count.create@1';
const text = schema.string(256);
const scope = 'create';
const budget = { maxInputBytes: 1024, maxOutputBytes: 1024, timeoutMs: 200 };

export default defineExtension({
	id: owner,
	name: 'Word Count',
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
					input: schema.document(schema.record([schema.field('words', schema.integer(0, 64))])),
					output: schema.document(text)
				}
			]
		}
	],
	activate(ctx) {
		ctx.services.bind('prepare', (input) => ({
			instructions: 'Count the words in the supplied text. Each space separates two words.',
			input
		}));
		ctx.services.bind('finish', ({ words }) => (words === 1 ? 'singular' : 'plural'));
	}
});
