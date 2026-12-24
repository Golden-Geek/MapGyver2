export default function render() {
	return 'Inspect the hinge clearance';
}

export function action({ id, input }) {
	if (id === 'refit') return refit(input);
	if (id === 'clearance') return clearance(input);
	if (id === 'retire') {
		const probes = input.items.filter(({ label }) =>
			['Spare probe', 'Reserve probe'].includes(label)
		);
		if (probes.length !== 2) throw Error('Add both probes before retiring them.');
		return { changes: probes.map(({ handle }) => ({ kind: 'delete', handle })) };
	}
	if (id !== 'calibrate') throw new Error('Unknown inspection tool');
	const leaf = (field) => field.at.fields.at(-1);
	const parent = input.fields.find((field) => leaf(field) === 'parent' && field.value.target)?.value
		.target.handle;
	const motion = input.fields.find((field) => leaf(field) === 'target' && field.value.target)?.at
		.handle;
	if (!parent || !motion) throw new Error('Add a hinge, sensor and motion track first');
	return {
		changes: [
			{
				kind: 'set',
				at: { handle: parent, fields: ['position'] },
				value: { kind: 'vec3', value: [6, 0, 0] }
			},
			{
				kind: 'set',
				at: { handle: motion, fields: ['end'] },
				value: { kind: 'vec3', value: [0, 60, 0] }
			}
		]
	};
}

function clearance(input) {
	const panel = input.items.find(({ label }) => label === 'Panel');
	const probe = input.items.find(({ label }) => label === 'Spare probe');
	if (!panel || !probe) throw Error('Add the panel and spare probe.');
	return {
		changes: [{ kind: 'rename', handle: panel.handle, label: 'Review panel' }],
		review: {
			diagnostics: [
				{
					code: 'hinge-clearance',
					severity: 'error',
					subjects: [panel.handle, probe.handle],
					time: { startNs: '0', lengthNs: '500000000' },
					expected: 'Clearance of 0.1 m',
					actual: 'Hinge clearance is 0.02 m',
					remedy: 'Move the spare probe outward.'
				}
			]
		}
	};
}

function refit(input) {
	const panel = input.items.find(({ label }) => label === 'Panel');
	const spare = input.items.find(({ label }) => label === 'Spare probe');
	const reserve = input.items.find(({ label }) => label === 'Reserve probe');
	if (!panel || !spare?.parent || !reserve)
		throw Error('The refit needs the panel and both probes.');
	const old = [spare.handle, reserve.handle];
	const tracks = input.fields.filter(
		(field) => field.at.fields.at(-1) === 'target' && old.includes(field.value.target?.handle)
	);
	return {
		changes: [
			{ kind: 'rename', handle: panel.handle, label: 'Sight panel' },
			{
				kind: 'create',
				handle: 'inspection-group',
				parent: panel.parent,
				branch: 'folder',
				label: 'Inspection'
			},
			{ kind: 'move', handle: panel.handle, parent: { handle: 'inspection-group', fields: [] } },
			...tracks.map(({ at }) => ({ kind: 'delete', handle: at.handle })),
			...old.map((handle) => ({ kind: 'delete', handle })),
			{
				kind: 'create',
				handle: 'replacement-probe',
				parent: spare.parent,
				branch: 'row',
				label: spare.label
			}
		],
		review: {
			replacements: [{ removed: spare.handle, added: 'replacement-probe' }],
			overrides: [
				{
					at: { handle: panel.handle, fields: ['position'] },
					decision: 'keep-local'
				}
			]
		}
	};
}
