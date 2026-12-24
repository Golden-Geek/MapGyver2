const contract = 'lab.rig.motion@1';

export default {
	activate(ctx) {
		ctx.services.bind('preflight', (input, { features }) => {
			if (typeof input.lensSpeed !== 'number' || typeof input.motorSpeed !== 'number') {
				throw Error('Expected the two declared speed aliases');
			}
			const [option] = features.catalog(contract);
			const motion = input.snapshot.fields.find(
				(field) => field.at.fields[0] === 'target' && field.value.target
			);
			const parent = input.snapshot.fields.find(
				(field) =>
					field.at.fields[0] === 'parent' && field.at.handle === motion?.value.target.handle
			);
			if (!option || !motion || !parent?.value.target)
				throw Error('A rig and motion kit are required');
			return {
				request: {
					hinge: parent.value.target.handle,
					motion: motion.at.handle,
					route: 'kit',
					summary: option.descriptor.summary
				},
				routes: [
					{
						handle: 'kit',
						contract,
						implementation: option.implementation,
						revision: option.revision
					}
				]
			};
		});
		ctx.services.bind('prepare', ({ summary }) => ({
			instructions: 'Return a hinge angle in degrees.',
			input: summary
		}));
		ctx.services.bind('finish', (answer) => answer);
		ctx.services.bind('compose-generation', async ({ request, result }, { features }) => {
			const degrees = await features.invokeApproved(contract, request.route, result.degrees);
			return {
				changes: [
					{
						kind: 'set',
						at: { handle: request.hinge, fields: ['position'] },
						value: { kind: 'vec3', value: [4, 0, 0] }
					},
					{
						kind: 'set',
						at: { handle: request.motion, fields: ['end'] },
						value: { kind: 'vec3', value: [0, degrees, 0] }
					}
				],
				review: {
					diagnostics: [
						{
							code: 'motion-calibrated',
							severity: 'info',
							subjects: [request.motion],
							expected: 'A calibrated angle',
							actual: 'The motion kit calibrated the angle'
						}
					]
				}
			};
		});
	}
};
