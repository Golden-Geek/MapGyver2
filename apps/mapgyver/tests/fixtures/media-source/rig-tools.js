export default function render() {
	return 'Inspect the hinge clearance';
}

export function action({ id, input }) {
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
