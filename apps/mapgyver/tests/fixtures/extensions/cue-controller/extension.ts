import { defineExtension, schema } from '@golden/sdk';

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
		{ kind: 'projectObserve', scope: 'levels', required: false }
	],
	usesServices: [
		{ owner: 'studio.cue-bank', key: index, minMinor: 0, optional: true, methods: ['contains'] },
		{ owner: id, key: state, minMinor: 0, optional: false, methods: ['check'] }
	],
	publishesServices: [
		{
			owner: id,
			key: state,
			minor: 0,
			effect: 'readOnly',
			cancellation: 'cancel',
			methods: [
				{
					id: 'check',
					handler: 'check-cue',
					scope: 'controller-read',
					input: schema.document(schema.string(24)),
					output: schema.document(
						schema.record([
							schema.field('observed', schema.boolean()),
							schema.field('found', schema.boolean())
						])
					),
					budget: { maxInputBytes: 64, maxOutputBytes: 128, timeoutMs: 300 }
				}
			]
		}
	],
	contributes: [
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
		ctx.services.onAvailability((entries) => {
			observed = entries.some(({ key, status }) => key === index && status.kind === 'available');
		});
		ctx.features.bind('apply-cue', ({ value }) => ({ value: value + (observed ? 4 : 1) }));
		ctx.features.bind('emphasize', ({ level }) => ({ level: Math.min(20, level * 2) }));
		ctx.services.bind('check-cue', async (name, { services }) => {
			const contains = services.resolve(index, 'contains');
			return { observed, found: contains ? await contains(name) : false };
		});
	}
});
