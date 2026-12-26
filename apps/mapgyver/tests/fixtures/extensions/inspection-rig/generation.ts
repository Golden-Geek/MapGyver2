import type { CatalogEntry, FeatureContracts, ServiceContracts } from '@golden/sdk';

const motionContract = 'lab.rig.motion@1';
const clearanceContract = 'lab.rig.sensor-clearance@1';

type Plan = ServiceContracts['lab.rig.plan@1'];
type Contract = typeof motionContract | typeof clearanceContract;
type Features = {
	catalog<T extends Contract>(contract: T): readonly CatalogEntry<T>[];
	invokeApproved<T extends Contract>(
		contract: T,
		handle: string,
		input: FeatureContracts[T]['input']
	): Promise<FeatureContracts[T]['output']>;
};
type Composition = Plan['compose-generation']['output'];
type Reports = NonNullable<NonNullable<Composition['review']>['diagnostics']>;

function selection(features: Features, contract: Contract, handle: string) {
	const [option] = features.catalog(contract);
	if (!option) throw Error('Install a provider for ' + contract);
	return {
		handle,
		contract,
		implementation: option.implementation,
		revision: option.revision,
		summary: option.descriptor.summary
	};
}

export function capture(
	input: Plan['preflight']['input'],
	features: Features
): Plan['preflight']['output'] {
	const { fields, items } = input.snapshot;
	const field = (handle: string | undefined, name: string) =>
		fields.find(({ at }) => at.handle === handle && at.fields.length === 1 && at.fields[0] === name)
			?.value;
	const track = fields.find(
		({ at, value }) => at.fields[0] === 'target' && value.kind === 'reference' && value.target
	);
	const panel = track?.value.kind === 'reference' ? track.value.target?.handle : undefined;
	const hingeLink = field(panel, 'parent');
	const hinge = hingeLink?.kind === 'reference' ? hingeLink.target?.handle : undefined;
	const sensor = fields.find(
		({ at, value }) =>
			at.fields[0] === 'parent' && value.kind === 'reference' && value.target?.handle === panel
	)?.at.handle;
	const position = field(sensor, 'position');
	const pivot = field(panel, 'pivot');
	const trackRow = items.find(({ handle }) => handle === track?.at.handle);
	const clip = items.find(({ handle }) => handle === trackRow?.parent?.handle);
	if (
		!track ||
		!hinge ||
		!sensor ||
		!panel ||
		!clip?.startNs ||
		!clip.lengthNs ||
		position?.kind !== 'vec3' ||
		pivot?.kind !== 'vec3'
	) {
		throw Error('Link the inspection hinge, panel and sensor, then bind a panel track.');
	}
	const previousEdit = input.repair?.changes.find(
		(edit) =>
			edit.kind === 'set' && edit.at.handle === track.at.handle && edit.at.fields[0] === 'end'
	);
	const previous =
		previousEdit?.kind === 'set' && previousEdit.value.kind === 'vec3'
			? previousEdit.value.value[1]
			: undefined;
	const end = field(track.at.handle, 'end');
	const { summary: directions, ...motion } = selection(
		features,
		motionContract,
		previous === 90 ? 'changed-kit' : 'kit'
	);
	const { summary: measurement, ...clearance } = selection(features, clearanceContract, 'measure');
	return {
		request: {
			hinge,
			motion: track.at.handle,
			sensor,
			panel,
			midpointNs: String(Number(clip.startNs) + Math.round(Number(clip.lengthNs) / 2)),
			route: motion.handle,
			measureRoute: clearance.handle,
			leverMetres: Math.hypot(
				position.value[0] - pivot.value[0],
				position.value[2] - pivot.value[2]
			),
			limitMetres: input.travelLimit,
			summary: JSON.stringify({
				directions,
				measurement,
				capturedAngle: end?.kind === 'vec3' ? end.value[1] : undefined,
				reviewView: input.snapshot.reviewView,
				lensSpeed: input.lensSpeed,
				motorSpeed: input.motorSpeed,
				cueSpeeds: input.cues.map(({ focusSpeed, travelSpeed }) => [focusSpeed, travelSpeed]),
				repair: input.repair,
				captions: input.references?.map(({ caption }) => caption)
			})
		},
		routes: [motion, clearance]
	};
}

function motionDiagnostics(request: Plan['prepare']['input'], degrees: number): Reports {
	const diagnostics: Reports = [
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
			time: { startNs: '0', lengthNs: String(Math.round((71 - degrees) * 40e6)) },
			expected: 'A settling margin above 70 degrees',
			actual: 'The angle falls within the settling margin'
		});
	}
	return diagnostics;
}

export async function compose(
	{ request, result }: Plan['compose-generation']['input'],
	features: Features
): Promise<Composition> {
	const degrees = await features.invokeApproved(motionContract, request.route, result.degrees);
	const measurement = await features.invokeApproved(clearanceContract, request.measureRoute, {
		angleDegrees: degrees,
		leverMetres: request.leverMetres,
		limitMetres: request.limitMetres
	});
	const diagnostics = motionDiagnostics(request, degrees);
	diagnostics.push({
		code: 'sensor-travel',
		severity: measurement.withinLimit ? 'info' : 'warning',
		constraint: !measurement.withinLimit,
		subjects: [request.sensor, request.motion],
		expected: request.limitMetres.toFixed(3) + ' m of available sensor travel',
		actual: 'Sensor travel ' + measurement.travelMetres.toFixed(3) + ' m',
		...(!measurement.withinLimit && {
			remedy: 'Reduce the angle or move the sensor closer to the hinge.'
		})
	});
	return {
		changes: [
			{
				kind: 'set',
				at: { handle: degrees > 110 ? 'uncaptured-hinge' : request.hinge, fields: ['position'] },
				value: { kind: 'vec3', value: [4, 0, 0] }
			},
			{
				kind: 'set',
				at: { handle: request.motion, fields: ['end'] },
				value: { kind: 'vec3', value: [0, degrees, 0] }
			}
		],
		review: { diagnostics },
		inspection: {
			context: { limitDegrees: 52.5, panel: request.panel, midpointNs: request.midpointNs },
			sampling: { subjects: [request.panel], timesNs: [request.midpointNs] }
		}
	};
}

export function inspect({
	context,
	observations
}: Plan['inspect-generation']['input']): Plan['inspect-generation']['output'] {
	const sample = observations.poseSamples?.[0];
	const panel = sample?.selection[0];
	const angle = panel?.localAngles?.[1];
	if (
		sample?.atNs !== context.midpointNs ||
		panel?.handle !== context.panel ||
		!panel.active ||
		!panel.bounds ||
		angle === undefined ||
		sample.camera?.fov === undefined ||
		observations.reviewView !== 'color'
	) {
		throw Error('The review requires an evaluated panel and its Color camera.');
	}
	const exceeds = Math.abs(angle) > context.limitDegrees + 0.0001;
	return {
		diagnostics: [
			{
				code: 'sampled-hinge-limit',
				severity: exceeds ? 'error' : 'info',
				constraint: exceeds,
				subjects: [context.panel],
				expected: `At most ${context.limitDegrees}° at the sampled midpoint`,
				actual: `Staged panel rotation ${angle.toFixed(2)}° at the midpoint`
			}
		]
	};
}
