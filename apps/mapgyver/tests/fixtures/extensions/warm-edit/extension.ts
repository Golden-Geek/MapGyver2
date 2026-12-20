import { defineExtension, schema } from '@golden/sdk';
import { revision } from './revision';

const id = 'studio.warm-edit';
const state = 'studio.warm-edit:state';
const contract = 'studio.warm-edit.sample';
const value = schema.document(schema.record([
	schema.field('value', schema.record([schema.field('Float', schema.number(0, 1000))]))
]));

export default defineExtension({
	id,
	name: 'Warm Edit Meter',
	version: '1.0.0',
	permissions: [
		{ kind: 'command', scope: 'sample', required: false },
		{ kind: 'projectRead', scope: 'sample', required: false },
		{ kind: 'projectWrite', scope: 'sample', required: false },
		{ kind: 'projectRead', scope: 'meter', required: false }
	],
	authoredTypes: [{
		id: state, label: 'Warm Edit State', help: '', schema: 1,
		fields: [{
			id: 'value', label: 'Sample', help: '', required: true,
			definition: {
				kind: 'parameter', default: { Float: 0 }, constraints: { policy: 'Reject' }
			}
		}]
	}],
	commands: [{
		id: 'sample', label: 'Sample Revision', contract: 'studio.warm-edit.sample@1',
		target: state, read: ['value'], write: ['value'], placements: ['menu']
	}],
	ui: [{ entry: 'meter.ts', path: 'ui/meter.js' }],
	views: [{
		id: 'meter', label: 'Warm Edit Meter', target: state, module: 'ui/meter.js',
		surface: 'viewport', fields: ['value']
	}],
	publishes: [{
		owner: id, key: 'studio.warm-edit.sample@1', minor: 0, documentation: 'Return the edited revision.',
		input: value, output: value, contribution: null, participation: ['provide'],
		cardinality: 'single', selection: 'none', classes: ['quickJs'], permissions: [],
		budget: { maxInputBytes: 128, maxOutputBytes: 128, timeoutMs: 200 },
		defaultImplementation: 'studio.warm-edit:read-revision',
		fallback: 'rejectInvocation', preparation: 'prepare', retirement: 'cancel'
	}],
	contributes: [{ id: 'read-revision', contract, major: 1, kind: 'provide', handler: 'read-revision' }],
	activate(ctx) {
		ctx.features.bind('read-revision', () => ({ value: { Float: revision } }));
	}
});
