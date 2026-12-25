export default function render() {
	return 'Inspect the hinge clearance';
}

export function action({ id, input }) {
	if (id === 'refit') return refit(input);
	if (id === 'clearance') return clearance(input);
	if (id === 'cycle') return cycle(input);
	if (id === 'sample-assembly') return sampleAssembly(input);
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

function sampleAssembly(input) {
	const [handle] = input.selected ?? [];
	const samples = input.poseSamples;
	if (!handle || samples?.length !== 3) throw Error('Select one assembly at the start of the clip.');
	const tracks = new Set(input.items.filter(({ parent }) => parent?.fields[0] === 'tracks').map(({ handle }) => handle));
	if (!tracks.size || input.fields.some(({ at }) => tracks.has(at.handle)))
		throw Error('Expected the projected snapshot to retain track identities and omit their fields.');
	const depths = samples.map(({ selection, camera }) => {
		const [row] = selection;
		if (selection.length !== 1 || row.handle !== handle || !row.bounds || !camera)
			throw Error('Expected only the selected rig and its resolved camera.');
		return (row.bounds.max[2] - row.bounds.min[2]).toFixed(2);
	});
	const frames = samples.map(({ frame }) => frame).join('/');
	const { width, height } = input.extent;
	const { fov } = samples[0].camera;
	return {
		changes: [
			{ kind: 'rename', handle, label: `${width} × ${height} · ${frames} · ${depths.join('/')} · ${fov}°` }
		]
	};
}

function cycle(input) {
	const selected = input.selected?.[0];
	const fps = input.timeline?.fps;
	if (!selected || !Number.isInteger(fps) || fps < 1)
		throw Error('Select a probe on a bound timeline.');
	const clips = [
		{ handle: 'probe-out', label: 'Raise probe', startFrame: 0, endFrame: fps },
		{ handle: 'probe-back', label: 'Return probe', startFrame: fps, endFrame: 2 * fps }
	];
	const changes = [
		{
			kind: 'set',
			at: { handle: 'probe-actions', fields: ['gain'] },
			value: { kind: 'float', value: 0.75 }
		}
	];
	for (const [index, clip] of clips.entries()) {
		const handle = 'probe-track-' + index;
		const focus = 'probe-focus-' + index;
		changes.push(
			{
				kind: 'create',
				handle,
				parent: { handle: clip.handle, fields: ['tracks'] },
				branch: 'row',
				label: index === 0 ? 'Outward rotation' : 'Return rotation'
			},
			{
				kind: 'reference',
				at: { handle, fields: ['target'] },
				target: { handle: selected, fields: [] }
			},
			{
				kind: 'set',
				at: { handle, fields: ['start'] },
				value: { kind: 'vec3', value: [0, index * 25, 0] }
			},
			{
				kind: 'set',
				at: { handle, fields: ['end'] },
				value: { kind: 'vec3', value: [0, (1 - index) * 25, 0] }
			},
			{
				kind: 'create',
				handle: focus,
				parent: { handle: clip.handle, fields: ['tracks'] },
				branch: 'row',
				label: 'Probe focus'
			},
			{
				kind: 'set',
				at: { handle: focus, fields: ['role'] },
				value: { kind: 'enum', value: 'camera' }
			},
			{
				kind: 'set',
				at: { handle: focus, fields: ['property'] },
				value: { kind: 'str', value: 'focus' }
			},
			{
				kind: 'set',
				at: { handle: focus, fields: ['low'] },
				value: { kind: 'float', value: 5 + index * 2 }
			},
			{
				kind: 'set',
				at: { handle: focus, fields: ['high'] },
				value: { kind: 'float', value: 7 - index * 2 }
			}
		);
	}
	return {
		timelineAppend: [{ handle: 'probe-actions', label: 'Probe cycle', clips }],
		changes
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
