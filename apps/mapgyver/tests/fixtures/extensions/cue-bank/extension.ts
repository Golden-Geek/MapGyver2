import { defineExtension, schema } from '@golden/sdk';

const id = 'studio.cue-bank';
const level = schema.document(schema.record([schema.field('level', schema.number(0, 20))]));

export default defineExtension({
	id,
	name: 'Cue Bank',
	version: '1.0.0',
	publishes: [
		{
			owner: id,
			key: 'studio.cue-bank.accent@1',
			minor: 0,
			documentation: 'Adjust a cue level.',
			input: level,
			output: level,
			contribution: null,
			participation: ['provide'],
			cardinality: 'single',
			selection: 'project',
			classes: ['quickJs'],
			permissions: [],
			budget: { maxInputBytes: 128, maxOutputBytes: 128, timeoutMs: 200 },
			defaultImplementation: 'studio.cue-bank:straight',
			fallback: 'rejectInvocation',
			preparation: 'prepare',
			retirement: 'cancel'
		}
	],
	publishesServices: [
		{
			owner: id,
			key: 'studio.cue-bank.index@1',
			minor: 0,
			effect: 'readOnly',
			cancellation: 'cancel',
			methods: [
				{
					id: 'contains',
					handler: 'find-cue',
					scope: 'cue-read',
					input: schema.document(schema.string(24)),
					output: schema.document(schema.boolean()),
					budget: { maxInputBytes: 64, maxOutputBytes: 32, timeoutMs: 200 }
				}
			]
		}
	],
	contributes: [
		{
			id: 'straight',
			contract: 'studio.cue-bank.accent',
			major: 1,
			kind: 'provide',
			handler: 'straight'
		}
	],
	activate(ctx) {
		ctx.features.bind('straight', ({ level }) => ({ level }));
		ctx.services.bind('find-cue', (name) => name === 'opening');
	}
});
