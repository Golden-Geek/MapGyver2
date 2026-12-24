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
			const end = input.snapshot.fields.find(
				(field) => field.at.handle === motion.at.handle && field.at.fields[0] === 'end'
			);
			const previous = input.repair?.changes.find(
				(edit) => edit.at?.handle === motion.at.handle && edit.at.fields[0] === 'end'
			)?.value.value[1];
			const route = previous === 90 ? 'changed-kit' : 'kit';
			const summary =
				input.repair || input.references?.length
					? JSON.stringify({
							directions: option.descriptor.summary,
							capturedAngle: end?.value.value[1],
							repair: input.repair,
							captions: input.references?.map(({ caption }) => caption)
						})
					: option.descriptor.summary;
			return {
				request: {
					hinge: parent.value.target.handle,
					motion: motion.at.handle,
					route,
					summary
				},
				routes: [
					{
						handle: route,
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
			const diagnostics = [
				{
					code: 'motion-calibrated',
					severity: 'info',
					subjects: [request.motion],
					expected: 'A calibrated angle',
					actual: 'The motion kit calibrated the angle'
				}
			];
			if (degrees < 65 || degrees >= 90) {
				diagnostics.push({
					code: 'requested-angle-band',
					severity: 'warning',
					constraint: true,
					subjects: [request.motion],
					time: { startNs: '0', lengthNs: '500000000' },
					expected: 'An angle between 65 and 89 degrees',
					actual: 'The angle is outside the requested band'
				});
			} else if (degrees <= 70) {
				diagnostics.push({
					code: 'settling-margin',
					severity: 'warning',
					subjects: [request.motion],
					time: { startNs: '0', lengthNs: '250000000' },
					expected: 'A settling margin above 70 degrees',
					actual: 'The angle falls within the settling margin'
				});
			}
			return {
				changes: [
					{
						kind: 'set',
						at: {
							handle: degrees > 110 ? 'uncaptured-hinge' : request.hinge,
							fields: ['position']
						},
						value: { kind: 'vec3', value: [4, 0, 0] }
					},
					{
						kind: 'set',
						at: { handle: request.motion, fields: ['end'] },
						value: { kind: 'vec3', value: [0, degrees, 0] }
					}
				],
				review: { diagnostics }
			};
		});
	}
};
