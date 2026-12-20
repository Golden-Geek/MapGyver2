import { defineExtension, schema } from '@golden/sdk';
import type { ProjectObservation } from '@golden/sdk';

const id = 'studio.cue-controller';
const accentId = 'studio.cue-bank.accent';
const transformId = 'fixture.level.transform';
const accent = {
	id: accentId,
	owner: 'studio.cue-bank',
	major: 1,
	minMinor: 0
} as const;
const transform = { id: transformId, major: 1, minMinor: 0 } as const;
const index = 'studio.cue-bank.index@1';
const state = 'studio.cue-controller.state@1';
const commandTurn = 'studio.cue-controller.command-turn@1';
const markCommand = 'studio.cue-bank:mark';
const advanceCommand = 'studio.cue-controller:advance';
const accentKey = 'studio.cue-bank.accent@1';
const commandContract = 'studio.cue-controller.advance';
const commandType = 'studio.cue-controller:cue-state';
const floatValue = schema.record([schema.field('Float', schema.number(0, 20))]);
const cueValues = schema.document(
	schema.record([schema.field('value', floatValue), schema.field('witness', floatValue)])
);

function levelValue(value: ProjectObservation['snapshot']['values'][string] | undefined) {
	if (!value || !('Float' in value)) throw new Error('Value must be a Float');
	return value.Float;
}

function errorCode(error: unknown) {
	return error && typeof error === 'object' && 'code' in error && typeof error.code === 'string'
		? error.code
		: 'unknown';
}

export default defineExtension({
	id,
	name: 'Cue Controller',
	version: '1.0.0',
	dependencies: [{ id: 'studio.cue-bank', range: '^1', optional: true }],
	optional: [accent, transform],
	permissions: [
		{ kind: 'service', scope: 'cue-read', required: false },
		{ kind: 'service', scope: 'controller-read', required: false },
		{ kind: 'projectRead', scope: 'levels', required: false },
		{ kind: 'projectObserve', scope: 'levels', required: false },
		{ kind: 'command', scope: 'advance', required: false },
		{ kind: 'projectRead', scope: 'advance', required: false },
		{ kind: 'projectWrite', scope: 'advance', required: false },
		{ kind: 'projectRead', scope: 'cue-state', required: false },
		{ kind: 'projectObserve', scope: 'cue-state', required: false },
		{ kind: 'command', scope: 'bank-mark', required: false },
		{ kind: 'command', scope: 'self-advance', required: false }
	],
	authoredTypes: [{
		id: commandType, schema: 1, label: 'Cue State', help: '',
		fields: [
			{ id: 'value', label: 'Level', help: '', required: true,
				definition: {
					kind: 'parameter', default: { Float: 3 },
					constraints: { range: { kind: 'uniform', min: 0, max: 10 }, policy: 'Reject' }
				} },
			{ id: 'witness', label: 'Advances', help: '', required: true,
				definition: {
					kind: 'parameter', default: { Float: 0 },
					constraints: { range: { kind: 'uniform', min: 0, max: 10 }, policy: 'Reject' }
				} }
		]
	}],
	commands: [{
		id: 'advance', label: 'Advance Cue', contract: 'studio.cue-controller.advance@1',
		target: commandType, read: ['value', 'witness'], write: ['value', 'witness'],
		placements: ['menu', 'toolbar', 'nodeContext']
	}],
	usesCommands: [
		{ id: markCommand, scope: 'bank-mark' },
		{ id: advanceCommand, scope: 'self-advance' }
	],
	publishes: [{
		owner: id, key: 'studio.cue-controller.advance@1', minor: 0,
		documentation: 'Advance the cue level and update its advance count.',
		input: cueValues, output: cueValues, contribution: null,
		participation: ['provide'], cardinality: 'single', selection: 'none',
		classes: ['quickJs'], permissions: [],
		budget: { maxInputBytes: 128, maxOutputBytes: 128, timeoutMs: 200 },
		defaultImplementation: 'studio.cue-controller:advance-provider',
		fallback: 'rejectInvocation', preparation: 'prepare', retirement: 'cancel'
	}],
	usesServices: [
		{ owner: 'studio.cue-bank', key: index, minMinor: 0, optional: true, methods: ['contains'] },
		{ owner: id, key: state, minMinor: 0, optional: false, methods: ['check', 'observe', 'availability'] },
		{ owner: id, key: commandTurn, minMinor: 0, optional: false, methods: ['apply'] }
	],
	publishesServices: [
		{
			owner: id, key: commandTurn, minor: 0, effect: 'projectCommand', cancellation: 'cancel',
			methods: [{
				id: 'apply', handler: 'apply-command', scope: 'controller-read',
				input: schema.document(schema.record([
					schema.field('command', schema.enum(['mark', 'advance'])),
					schema.field('target', schema.uuid()),
					schema.field('twice', schema.boolean())
				])),
				output: schema.document(schema.record([
					schema.field('level', schema.number(-1, 20)),
					schema.field('origin', schema.string(80)),
					schema.field('implementation', schema.string(96)),
					schema.field('generation', schema.string(20)),
					schema.field('diagnostic', schema.string(48))
				])),
				budget: { maxInputBytes: 192, maxOutputBytes: 384, timeoutMs: 1500 }
			}]
		},
		{
			owner: id,
			key: state,
			minor: 0,
			effect: 'readOnly',
			cancellation: 'cancel',
			methods: [
				{
					id: 'availability', handler: 'check-commands', scope: 'controller-read',
					input: schema.document(schema.boolean()),
					output: schema.document(schema.string(32)),
					budget: { maxInputBytes: 16, maxOutputBytes: 32, timeoutMs: 300 }
				},
				{
					id: 'check',
					handler: 'check-cue',
					scope: 'controller-read',
					input: schema.document(schema.string(24)),
					output: schema.document(
						schema.record([
							schema.field('observed', schema.boolean()),
							schema.field('found', schema.boolean()),
							schema.field('accent', schema.number(0, 20)),
							schema.field('diagnostic', schema.string(48))
						])
					),
					budget: { maxInputBytes: 64, maxOutputBytes: 128, timeoutMs: 300 }
				},
				{
					id: 'observe',
					handler: 'observe-level',
					scope: 'controller-read',
					input: schema.document(
						schema.record([
							schema.field(
								'op',
								schema.enum(['open', 'poll', 'resnapshot', 'dispose', 'concurrent', 'abandon'])
							),
							schema.field('target', schema.uuid()),
							schema.field('scope', schema.enum(['levels', 'cue-state'])),
							schema.field('field', schema.string(32))
						])
					),
					output: schema.document(
						schema.record([
							schema.field('value', schema.number(-1, 20)),
							schema.field('changes', schema.list(
								schema.record([
									schema.field('field', schema.string(32)),
									schema.field('from', schema.number(0, 20)),
									schema.field('to', schema.number(0, 20))
								]), 64
							)),
							schema.field('diagnostic', schema.string(48))
						])
					),
					budget: { maxInputBytes: 160, maxOutputBytes: 4096, timeoutMs: 500 }
				}
			]
		}
	],
	contributes: [
		{
			id: 'advance-provider', contract: commandContract, major: 1,
			kind: 'provide', handler: 'advance-cue'
		},
		{
			id: 'emphasis',
			contract: accentId,
			major: 1,
			kind: 'provide',
			handler: 'emphasize',
			gatedBy: { id: accentId, major: 1 }
		},
		{
			id: 'cue-level',
			contract: transformId,
			major: 1,
			kind: 'provide',
			handler: 'apply-cue',
			gatedBy: { id: transformId, major: 1 }
		}
	],
	activate(ctx) {
		let observed = false;
		let commandAvailability: 'available' | 'unavailable' | 'permissionDenied' = 'unavailable';
		let observation: ProjectObservation | undefined;
		ctx.commands.onAvailability((entries) => {
			commandAvailability = entries.find(({ id }) => id === markCommand)?.status.kind ?? 'unavailable';
		});
		ctx.services.bind('check-commands', () => commandAvailability);
		ctx.services.bind('apply-command', async ({ command, target, twice }, { commands }) => {
			const selected = command === 'mark' ? markCommand : advanceCommand;
			const result = { level: -1, origin: '', implementation: '', generation: '', diagnostic: '' };
			try {
				const receipt = await commands.invoke(selected, target);
				if (receipt.command !== selected) throw new Error('Unexpected command receipt');
				result.level = levelValue(receipt.output.value);
				result.origin = receipt.origin;
				result.implementation = receipt.implementation;
				result.generation = receipt.projectGeneration;
				if (twice) await commands.invoke(selected, target);
			} catch (error) {
				result.diagnostic = errorCode(error);
			}
			return result;
		});
		ctx.services.onAvailability((entries) => {
			observed = entries.some(({ key, status }) => key === index && status.kind === 'available');
		});
		ctx.features.bind('apply-cue', ({ value }) => ({ value: value + (observed ? 4 : 1) }));
		ctx.features.bind('advance-cue', ({ value, witness }) => ({
			value: { Float: value.Float === 7 ? 8 : value.Float + (observed ? 4 : 1) },
			witness: { Float: value.Float === 7 ? 12 : witness.Float + 1 }
		}));
		ctx.features.bind('emphasize', ({ level }) => ({ level: Math.min(20, level * 2) }));
		ctx.services.bind('check-cue', async (name, { services, features }) => {
			if (name === 'cycle' || name === 'missing' || name === 'invalid' || name === 'unknown') {
				try {
					const implementation = name === 'cycle'
						? 'studio.cue-controller:emphasis'
						: name === 'unknown' ? 'studio.cue-bank:missing' : undefined;
					await features.invoke(accentKey, { level: name === 'invalid' ? 21 : 3 }, implementation);
					return { observed, found: false, accent: 0, diagnostic: 'unexpected_success' };
				} catch (error) {
					return { observed, found: false, accent: 0, diagnostic: errorCode(error) };
				}
			}
			if (name === 'exact') {
				const { level } = await features.invoke(accentKey, { level: 4 }, 'studio.cue-bank:straight');
				return { observed, found: true, accent: level, diagnostic: '' };
			}
			const contains = services.resolve(index, 'contains');
			const found = contains ? await contains(name) : false;
			const accent = found ? (await features.invoke(accentKey, { level: 3 })).level : 0;
			return { observed, found, accent, diagnostic: '' };
		});
		ctx.services.bind('observe-level', async ({ op, target, scope, field }, { events }) => {
			const empty = { value: -1, changes: [], diagnostic: '' };
			try {
				if (op === 'open') {
					const opened = await events.subscribe(scope, target, [field]);
					observation?.dispose();
					observation = opened;
					return { ...empty, value: levelValue(opened.snapshot.values[field]) };
				}
				if (!observation) return { ...empty, diagnostic: 'closed' };
				if (op === 'dispose') {
					observation.dispose();
					return empty;
				}
				if (op === 'resnapshot') {
					const snapshot = await observation.resnapshot();
					return { ...empty, value: levelValue(snapshot.values[field]) };
				}
				if (op === 'abandon') {
					void observation.poll();
					return empty;
				}
				if (op === 'concurrent') {
					const [page, again] = await Promise.allSettled([observation.poll(), observation.poll()]);
					if (page.status === 'rejected') throw page.reason;
					return { ...empty, diagnostic: again.status === 'rejected' ? errorCode(again.reason) : 'unexpected_success' };
				}
				const page = await observation.poll();
				const changes = page.changes.map(({ field, oldValue, newValue }) => ({
					field, from: levelValue(oldValue), to: levelValue(newValue)
				}));
				return { ...empty, changes };
			} catch (error) {
				if (error instanceof TypeError && error.message === 'project observation is disposed') {
					return { ...empty, diagnostic: 'disposed' };
				}
				return { ...empty, diagnostic: errorCode(error) };
			}
		});
	}
});
