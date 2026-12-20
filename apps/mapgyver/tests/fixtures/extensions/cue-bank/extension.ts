import { defineExtension, schema } from '@golden/sdk';

const id = 'studio.cue-bank';
const level = schema.document(schema.record([schema.field('level', schema.number(0, 20))]));
const mark = schema.document(schema.record([
	schema.field('value', schema.record([schema.field('Float', schema.number(0, 20))]))
]));

export default defineExtension({
	id,
	name: 'Cue Bank',
	version: '1.0.0',
	permissions: [
		{ kind: 'command', scope: 'mark', required: false },
		{ kind: 'projectRead', scope: 'mark', required: false },
		{ kind: 'projectWrite', scope: 'mark', required: false }
	],
	authoredTypes: [{
		id: 'studio.cue-bank:cue-mark', schema: 1, label: 'Cue Mark', help: '',
		fields: [{
			id: 'value', label: 'Mark Level', help: '', required: true,
			definition: {
				kind: 'parameter', default: { Float: 2 },
				constraints: { range: { kind: 'uniform', min: 0, max: 20 }, policy: 'Reject' }
			}
		}]
	}],
	commands: [{
		id: 'mark', label: 'Mark Cue', contract: 'studio.cue-bank.mark@1',
		target: 'studio.cue-bank:cue-mark', read: ['value'], write: ['value'], placements: ['menu']
	}],
	publishes: [
		{
			owner: id, key: 'studio.cue-bank.mark@1', minor: 0, documentation: 'Add a cue mark.',
			input: mark, output: mark, contribution: null, participation: ['provide'],
			cardinality: 'single', selection: 'none', classes: ['quickJs'], permissions: [],
			budget: { maxInputBytes: 128, maxOutputBytes: 128, timeoutMs: 200 },
			defaultImplementation: 'studio.cue-bank:add-mark',
			fallback: 'rejectInvocation', preparation: 'prepare', retirement: 'cancel'
		},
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
		{ id: 'add-mark', contract: 'studio.cue-bank.mark', major: 1, kind: 'provide', handler: 'add-mark' },
		{
			id: 'straight',
			contract: 'studio.cue-bank.accent',
			major: 1,
			kind: 'provide',
			handler: 'straight'
		}
	],
	activate(ctx) {
		ctx.features.bind('add-mark', ({ value }) => ({ value: { Float: Math.min(20, value.Float + 3) } }));
		ctx.features.bind('straight', ({ level }) => ({ level }));
		ctx.services.bind('find-cue', (name) => name === 'opening');
	}
});
