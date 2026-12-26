import { defineExtension, schema } from '@golden/sdk';

const owner = 'studio.word-count';
const key = 'studio.word-count.create@1';
const batch = 'studio.word-count.batch@1';
const counts = schema.list(schema.integer(0, 64), 8192);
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
	usesServices: [
		{ owner, key, methods: ['prepare', 'finish'] },
		{ owner, key: batch, methods: ['prepare', 'finish'] }
	],
	publishesServices: [
		{
			owner,
			key: batch,
			minor: 0,
			effect: 'readOnly',
			cancellation: 'cancel',
			methods: [
				{
					id: 'prepare',
					handler: 'prepare-batch',
					scope,
					budget,
					input: schema.document(text),
					output: schema.document(
						schema.record([
							schema.field('instructions', text),
							schema.field('input', text),
							schema.field(
								'finishConstraints',
								schema.list(
									schema.record([
										schema.field('kind', schema.enum(['max-items'])),
										schema.field('path', schema.list(text, 1, 1)),
										schema.field('max', schema.integer(1, 8192))
									]),
									1,
									1
								),
								false
							)
						])
					)
				},
				{
					id: 'finish',
					handler: 'finish-batch',
					scope,
					budget: { maxInputBytes: 32768, maxOutputBytes: 32768, timeoutMs: 200 },
					input: schema.document(schema.record([schema.field('counts', counts)])),
					output: schema.document(counts)
				}
			]
		},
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
		ctx.services.bind('prepare-batch', (input) => ({
			instructions: 'Return the word count for each row in the batch.',
			input,
			...(input.includes('\n') && {
				finishConstraints: [
					{ kind: 'max-items' as const, path: ['counts'], max: input.split('\n').length }
				]
			})
		}));
		ctx.services.bind('finish-batch', ({ counts }) => counts);
		ctx.services.bind('prepare', (input) => ({
			instructions: 'Count the words in the supplied text. Each space separates two words.',
			input
		}));
		ctx.services.bind('finish', ({ words }) => (words === 1 ? 'singular' : 'plural'));
	}
});
