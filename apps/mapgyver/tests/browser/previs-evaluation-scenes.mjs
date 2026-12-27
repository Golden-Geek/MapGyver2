import assert from 'node:assert/strict';
import { isDeepStrictEqual } from 'node:util';

const zero = [0, 0, 0];
const angular = (property) => property === 'rotation';
const id = (value) =>
	value
		.toLowerCase()
		.replace(/[^a-z0-9]+/g, '-')
		.replace(/^-|-$/g, '');
const close = (actual, expected) =>
	typeof expected === 'number'
		? typeof actual === 'number' &&
			Math.abs(actual - expected) <= 1e-5 * Math.max(1, Math.abs(expected))
		: Array.isArray(expected)
			? Array.isArray(actual) &&
				actual.length === expected.length &&
				expected.every((value, index) => close(actual[index], value))
			: actual === expected;

const sparseFields = {
	sky: ['world', 'background', 'top'],
	fov: ['camera', 'fov'],
	endpoint: ['to_vector']
};
const literal = (kind, value) => ({ kind, value });
const addedParts = (test) =>
	test.parts.filter(({ label }) => !test.additions || test.additions.includes(label));

const authoredItems = ({ items }) => items.map(({ effectiveEnabled, ...item }) => item);

export function authoredEntities(children, parent) {
	return children(parent).flatMap((node) =>
		node.user_role === 'itemRoot' ? [node, ...authoredEntities(children, node)] : []
	);
}

function scene(snapshot) {
	const items = new Map(snapshot.items.map((row) => [row.handle, row]));
	const fields = new Map(snapshot.fields.map((field) => [addressKey(field.at), field.value]));
	const settings = snapshot.items.find(({ root }) => root === 'settings').handle;
	const rows = (parent, name) =>
		snapshot.items.filter((item) => {
			if (item.branch !== 'row') return false;
			let next = item.parent;
			while (next && !next.fields.length && items.get(next.handle)?.branch !== 'root')
				next = items.get(next.handle).parent;
			return next?.handle === parent && next.fields.join('/') === name;
		});
	const value = (handle, ...fieldsPath) =>
		fields.get(addressKey({ handle, fields: fieldsPath }))?.value;
	const link = (handle, ...fieldsPath) =>
		fields.get(addressKey({ handle, fields: fieldsPath }))?.target?.handle;
	const tracks = snapshot.items
		.filter(({ root }) => root === 'clip')
		.flatMap((clip) => rows(clip.handle, 'tracks').map((track) => ({ ...track, clip })));
	return { items, settings, fields, value, link, tracks, rows: (name) => rows(settings, name) };
}

const addressKey = ({ handle, fields }) => [handle, ...fields].join('/');

function sparseTarget(data, sparse) {
	if (sparse.kind !== 'endpoint') return data.settings;
	return data.tracks.find(
		({ handle }) =>
			data.items.get(data.link(handle, 'target'))?.label === sparse.label &&
			data.value(handle, 'property') === 'rotation'
	)?.handle;
}

export function scoreRevision(test, review) {
	const issues = [];
	const expect = (actual, expected, field) => {
		if (!close(actual, expected)) issues.push({ field, expected, actual });
	};
	if (!review.canApply) issues.push({ field: 'canApply', expected: true, actual: false });
	const data = scene(review.after);
	if (test.sparse) {
		const before = scene(review.before);
		if (test.componentRows !== undefined)
			expect(
				['entities', 'surfaces', 'geometries', 'materials'].flatMap(before.rows).length,
				test.componentRows,
				'seeded scene component rows'
			);
		const target = sparseTarget(before, test.sparse);
		const path = sparseFields[test.sparse.kind];
		const key = addressKey({ handle: target, fields: path });
		expect(data.value(target, ...path), test.sparse.value, path.join('/'));
		if (!isDeepStrictEqual(authoredItems(review.before), authoredItems(review.after)))
			issues.push({ field: 'item identities, labels, folders and enablement' });
		for (const field of new Set([...before.fields.keys(), ...data.fields.keys()])) {
			if (field !== key && !isDeepStrictEqual(before.fields.get(field), data.fields.get(field)))
				issues.push({ field, expected: before.fields.get(field), actual: data.fields.get(field) });
		}
		return issues;
	}
	if (test.additions) {
		const afterItems = new Map(authoredItems(review.after).map((item) => [item.handle, item]));
		for (const item of authoredItems(review.before)) {
			if (!isDeepStrictEqual(afterItems.get(item.handle), item))
				issues.push({ field: 'Retained item ' + item.handle, expected: item });
		}
		for (const [field, value] of scene(review.before).fields) {
			if (!isDeepStrictEqual(data.fields.get(field), value))
				issues.push({ field, expected: value, actual: data.fields.get(field) });
		}
	}

	const surfaces = data
		.rows('surfaces')
		.filter((row) => (row.effectiveEnabled ?? row.enabled) && data.value(row.handle, 'visible'));
	if (test.surfaces !== undefined) expect(surfaces.length, test.surfaces, 'visible surfaces');
	const objects = new Map((review.pose?.objects ?? []).map((object) => [object.handle, object]));
	const metresPerUnit = data.value(data.settings, 'world', 'meters_per_unit');
	const metres = (coordinates, scale = 1) =>
		coordinates?.map((coordinate) => coordinate * metresPerUnit * scale);
	const find = (label) => {
		const expected = label.toLowerCase();
		return surfaces.filter(({ handle }) => {
			const name = data.items.get(data.link(handle, 'entity'))?.label.toLowerCase();
			return (
				name === expected ||
				(test.repeat && name?.startsWith(expected) && /^ \d+$/.test(name.slice(expected.length)))
			);
		});
	};
	if (test.formation) {
		const [part] = test.parts;
		if (surfaces.length < 3)
			issues.push({
				field: 'distinguishable formation',
				expected: 'at least three members',
				actual: surfaces.length
			});
		const members = surfaces
			.map(({ handle }) => {
				const object = objects.get(data.link(handle, 'entity'));
				const geometry = data.link(handle, 'geometry');
				expect(data.value(geometry, 'shape'), part.shape, 'drone geometry');
				expect(
					object && metres(data.value(handle, 'dimensions'), object.scale),
					part.size,
					'drone physical dimensions'
				);
				return metres(object?.origin);
			})
			.filter(Boolean)
			.sort(([a], [b]) => a - b);
		for (const [index, position] of members.entries()) {
			expect(position.slice(1), test.formation.plane, 'drone formation height and depth');
			if (index)
				expect(position[0] - members[index - 1][0], test.formation.spacing, 'formation spacing');
		}
		if (members.length) expect((members[0][0] + members.at(-1)[0]) / 2, 0, 'formation center');
	}
	for (const part of test.formation ? [] : test.parts) {
		const found = find(part.label);
		expect(found.length, test.repeat?.count ?? 1, part.label + ' visible copies');
		if (!found.length) continue;
		if (test.repeat && !part.parent) {
			const alongStep = (surface) => {
				const origin = objects.get(data.link(surface.handle, 'entity'))?.origin;
				return test.repeat.step.reduce((sum, step, axis) => sum + step * (origin?.[axis] ?? 0), 0);
			};
			found.sort((a, b) => alongStep(a) - alongStep(b));
		}
		for (const [index, surface] of found.entries()) {
			const entity = data.link(surface.handle, 'entity');
			const geometry = data.link(surface.handle, 'geometry');
			const object = objects.get(entity);
			expect(data.value(geometry, 'shape'), part.shape, part.label + ' shape');
			if (part.wallThickness !== undefined)
				expect(
					data.value(geometry, 'thickness') * metresPerUnit,
					part.wallThickness,
					part.label + ' wall thickness'
				);
			expect(
				object && metres(data.value(surface.handle, 'dimensions'), object.scale),
				part.size,
				part.label + ' physical dimensions'
			);
			if (part.parent || !part.pivot) {
				const position =
					test.repeat && !part.parent
						? part.position.map((lane, axis) => lane + index * test.repeat.step[axis])
						: part.position;
				const actual = part.parent ? data.value(entity, 'position') : object?.origin;
				expect(metres(actual), position, part.label + ' position');
			}
			if (part.parent) {
				const instanceSuffix = test.repeat
					? data.items.get(entity).label.slice(part.label.length)
					: '';
				expect(
					data.items.get(data.items.get(entity)?.parent?.handle)?.label,
					part.parent + instanceSuffix,
					part.label + ' parent'
				);
			}
			if (part.rotation)
				expect(data.value(entity, 'rotation'), part.rotation, part.label + ' local rotation');
			if (part.pivot)
				expect(metres(data.value(entity, 'pivot')), part.pivot, part.label + ' left-edge pivot');
		}
	}
	const tracks = data.tracks.filter(({ enabled, effectiveEnabled }) => effectiveEnabled ?? enabled);
	expect(tracks.length, test.tracks?.length ?? 0, 'active tracks');
	for (const motion of test.tracks ?? []) {
		const track = tracks.find(
			({ handle }) =>
				data.items.get(data.link(handle, 'target'))?.label === motion.label &&
				data.value(handle, 'property') === motion.property
		);
		const label = motion.label + ' ' + motion.property;
		if (!track) {
			issues.push({ field: label, expected: 'authored track' });
			continue;
		}
		expect(Number(track.clip.startNs) / 1e9, motion.startS, label + ' start');
		expect(
			(Number(track.clip.startNs) + Number(track.clip.lengthNs)) / 1e9,
			motion.endS,
			label + ' end'
		);
		expect(data.value(track.handle, 'space'), 'local', label + ' space');
		expect(data.value(track.handle, 'from_vector'), motion.from, label + ' start value');
		expect(data.value(track.handle, 'to_vector'), motion.to, label + ' end value');
	}
	for (const field of test.off ?? [])
		expect(data.value(data.settings, 'world', field, 'enabled'), false, field);
	if (test.background) {
		expect(data.value(data.settings, 'world', 'background', 'kind'), 'gradient', 'background kind');
		expect(data.value(data.settings, 'world', 'background', 'enabled'), true, 'background enabled');
		for (const [field, value] of Object.entries(test.background))
			expect(data.value(data.settings, 'world', 'background', field), value, 'background ' + field);
	}
	if (test.camera)
		for (const [field, expected] of Object.entries(test.camera))
			expect(data.value(data.settings, 'camera', field), expected, 'camera ' + field);
	if (test.cameraFollow) {
		for (const field of ['eye_parent', 'target_parent']) {
			const target = data.link(data.settings, 'camera', field);
			expect(data.items.get(target)?.label, test.cameraFollow, 'camera ' + field);
		}
	}
	if (test.control) {
		const control = data.rows('controls').find((row) => row.label === test.control.label);
		expect(data.rows('controls').length, 1, 'live control count');
		expect(
			data.items.get(data.link(control?.handle, 'target'))?.label,
			test.control.target,
			'control target'
		);
		expect(data.value(control?.handle, 'property'), test.control.property, 'control property');
		expect(data.value(control?.handle, 'mode'), 'live', 'control binding');
		expect(data.value(control?.handle, 'minimum'), test.control.min, 'control minimum');
		expect(data.value(control?.handle, 'maximum'), test.control.max, 'control maximum');
	}
	return issues;
}

export function scorePoseSamples(checks, frames, labels) {
	return checks.map(({ label, timeMs, ...expected }) => {
		const actual = frames.get(timeMs).find(({ id }) => labels.get(id) === label);
		const fields = Object.keys(expected);
		const observed = Object.fromEntries(fields.map((field) => [field, actual?.[field]]));
		const passed = fields.every((field) => {
			if (field === 'rotation' && observed.rotation?.length === 4) {
				const alignment = expected.rotation.reduce(
					(dot, value, index) => dot + value * observed.rotation[index],
					0
				);
				return close(Math.abs(alignment), 1);
			}
			return close(observed[field], expected[field]);
		});
		return { label, timeMs, expected, observed, passed };
	});
}

function motionEdits(emit, root, { property, startS, endS, from, to }, owner) {
	const axis = angular(property);
	emit(root, ['start_s'], 'float', startS);
	emit(root, ['end_s'], 'float', endS);
	emit(root, ['property'], 'str', property);
	emit(root, ['channel'], 'enum', axis ? 'rotation' : 'vector');
	emit(root, ['unit'], 'enum', axis ? 'deg' : 'm');
	emit(root, ['interpolation'], 'enum', axis ? 'angular' : 'linear');
	emit(root, ['from_vector'], 'vec3', from);
	emit(root, ['to_vector'], 'vec3', to);
	emit(root, ['target'], 'reference', owner);
}

// Use the ordinary manual proposal API with independently authored typed rows.
export function manualScene(test, snapshot, fps) {
	const captured = scene(snapshot);
	const settings = captured.settings;
	const changes = [];
	const timelineAppend = [];
	const put = (handle, fields, kind, value) => {
		const at = { handle, fields };
		changes.push(
			kind === 'reference'
				? { kind, at, target: { handle: value, fields: [] } }
				: { kind: 'set', at, value: literal(kind, value) }
		);
	};
	const create = (handle, parent, fields, label) => {
		changes.push({
			kind: 'create',
			handle,
			parent: { handle: parent, fields },
			branch: 'row',
			label
		});
		return handle;
	};
	if (test.sparse) {
		const target = sparseTarget(captured, test.sparse);
		const { kind, value } = test.sparse;
		put(
			target,
			sparseFields[kind],
			kind === 'fov' ? 'float' : kind === 'sky' ? 'color' : 'vec3',
			value
		);
		return { changes };
	}
	const labels = new Map();
	const sourceParts = addedParts(test);
	const root = sourceParts.length
		? create('authored-root', settings, ['entities'], test.id)
		: undefined;
	const parts = test.repeat
		? Array.from({ length: test.repeat.count }, (_, index) =>
				sourceParts.map((part) =>
					part.parent
						? part
						: {
								...part,
								position: part.position.map((lane, axis) => lane + index * test.repeat.step[axis])
							}
				)
			).flat()
		: sourceParts;
	for (const [index, part] of parts.entries()) {
		const parent = part.parent ? labels.get(part.parent) : root;
		assert(parent, 'Missing authored parent for ' + part.label);
		const entity = create('entity' + index, parent, [], part.label);
		labels.set(part.label, entity);
		put(entity, ['position'], 'vec3', part.position);
		if (part.rotation) put(entity, ['rotation'], 'vec3', part.rotation);
		if (part.pivot) put(entity, ['pivot'], 'vec3', part.pivot);
		const shape = create('shape' + index, settings, ['geometries'], part.label);
		put(shape, ['shape'], 'enum', part.shape);
		put(shape, ['size'], 'vec3', part.size);
		if (part.wallThickness !== undefined) put(shape, ['thickness'], 'float', part.wallThickness);
		const material = create('material' + index, settings, ['materials'], part.label);
		put(material, ['color'], 'color', part.color);
		const surface = create('surface' + index, settings, ['surfaces'], part.label);
		put(surface, ['entity'], 'reference', entity);
		put(surface, ['geometry'], 'reference', shape);
		put(surface, ['material'], 'reference', material);
		put(surface, ['dimensions'], 'vec3', part.size);
		if (part.disabled)
			changes.push({ kind: 'enable', at: { handle: entity, fields: [] }, enabled: false });
	}
	if (test.origin) {
		const origin = create('retained-origin', settings, ['origins'], 'Retained supplier');
		put(origin, ['key'], 'str', 'retained-supplier');
		put(origin, ['implementation'], 'str', 'lab.archived:fixture');
		put(origin, ['contract'], 'str', 'studio.previs.recipe@1');
		put(origin, ['version'], 'str', '1.0.0');
		put(origin, ['revision'], 'str', 'b'.repeat(64));
		const member = labels.get(test.origin);
		put(member, ['key'], 'str', 'retained-supplier/body');
		put(member, ['origin'], 'reference', origin);
		const output = create('retained-origin-output', origin, ['outputs'], 'body');
		put(output, ['key'], 'str', 'retained-supplier/body');
		put(output, ['member'], 'reference', member);
	}
	for (const field of test.off ?? []) put(settings, ['world', field, 'enabled'], 'bool', false);
	if (test.background) {
		put(settings, ['world', 'background', 'enabled'], 'bool', true);
		put(settings, ['world', 'background', 'kind'], 'enum', 'gradient');
		for (const [field, value] of Object.entries(test.background))
			put(settings, ['world', 'background', field], 'color', value);
	}
	for (const [field, value] of Object.entries(test.camera ?? {}))
		put(settings, ['camera', field], field === 'fov' ? 'float' : 'vec3', value);
	if (test.cameraFollow) {
		for (const field of ['eye_parent', 'target_parent'])
			put(settings, ['camera', field], 'reference', labels.get(test.cameraFollow));
	}
	if (test.control) {
		const control = create('relay-control', settings, ['controls'], test.control.label);
		put(control, ['target'], 'reference', labels.get(test.control.target));
		put(control, ['type'], 'enum', 'number');
		put(control, ['unit'], 'enum', 'scalar');
		put(control, ['property'], 'str', test.control.property);
		put(control, ['minimum'], 'float', test.control.min);
		put(control, ['maximum'], 'float', test.control.max);
		put(control, ['number_value'], 'float', 1);
		changes.push({
			kind: 'bind',
			anchor: { handle: control, fields: ['number_value'] },
			member: { handle: labels.get(test.control.target), fields: ['scale'] }
		});
	}
	for (const [index, track] of (test.tracks ?? [])
		.filter(({ label }) => labels.has(label))
		.entries()) {
		const clip = 'manual-clip' + index;
		const row = create('motion' + index, clip, ['tracks'], track.label);
		motionEdits(put, row, track, labels.get(track.label));
		timelineAppend.push({
			handle: 'manual-layer' + index,
			label: track.label,
			clips: [
				{
					handle: clip,
					label: track.label,
					startFrame: Math.round(track.startS * fps),
					endFrame: Math.round(track.endS * fps)
				}
			]
		});
	}
	return { changes, ...(timelineAppend.length ? { timelineAppend } : {}) };
}

export function vaneBank() {
	const labels = [
		'Flight',
		'Left vane',
		'Right vane',
		...Array.from({ length: 13 }, (_, index) => 'Sheet ' + index)
	];
	return {
		id: 'Vane rack',
		parts: labels.map((label, index) => ({
			label,
			shape: 'box',
			size: [1, 0.28, 0.18],
			position: [index % 4, Math.floor(index / 4), 0],
			color: [0.26, 0.48, 0.73, 1],
			...(index === 1 || index === 2 ? { parent: 'Flight' } : {}),
			...(index === labels.length - 1 ? { disabled: true } : {})
		})),
		control: { target: 'Flight', label: 'Flight scale', property: 'scale', min: 0.5, max: 2 },
		tracks: labels.slice(0, 3).map((label, index) => ({
			label,
			property: index === 0 ? 'position' : 'rotation',
			startS: 0,
			endS: 1,
			from: zero,
			to: index === 0 ? [4, 0, 0] : [0, index === 1 ? 45 : -45, 0]
		}))
	};
}

export function fixtureReply(test, prompt) {
	const { sparse } = test;
	const distance = (coordinates) => ({ coordinates, unit: 'm' });
	let operations = [];
	if (sparse?.kind === 'endpoint') {
		const targets = prompt.revisionTargets ?? [];
		const entity = targets.find(({ type, label }) => type === 'entity' && label === sparse.label);
		assert(entity, `Missing fixture entity ${sparse.label}`);
		const tracks = targets.filter(
			({ type, editable, target, property }) =>
				type === 'track' && editable && target === entity.alias && property === 'rotation'
		);
		assert.equal(tracks.length, 1, `Expected one editable rotation track for ${sparse.label}`);
		operations = [
			{
				kind: 'track-endpoint',
				key: 'revision',
				target: tracks[0].alias,
				end: 'to',
				value: { type: 'vector', value: sparse.value }
			}
		];
	} else if (!test.conflict && !sparse) {
		const source = test.infeasible
			? {
					parts: [
						{
							label: 'Panel',
							position: zero,
							size: [1, 1, 0.05],
							shape: 'box',
							color: [1, 1, 1, 1]
						}
					],
					tracks: [
						{ label: 'Panel', property: 'rotation', startS: 0, endS: 2, from: zero, to: [0, 90, 0] }
					]
				}
			: test;
		const parts = addedParts(source);
		operations = parts.length
			? [
					{
						kind: 'assembly',
						key: 'subject',
						assemblyLabel: test.id,
						assemblyPlacement: { frame: 'world' },
						copies: test.repeat ? [{ ...test.repeat, step: distance(test.repeat.step) }] : [],
						parts: parts.map(
							({ label, shape, size, position, color, rotation, pivot, parent, wallThickness }) => {
								const track = source.tracks?.find((track) => track.label === label);
								const motion = track && {
									channel: track.property,
									startS: track.startS,
									endS: track.endS,
									from: track.property === 'position' ? distance(track.from) : track.from,
									to: track.property === 'position' ? distance(track.to) : track.to
								};
								const control = test.control?.target === label ? test.control : undefined;
								return {
									id: id(label),
									partLabel: label,
									shape,
									size: distance(size),
									position: distance(position),
									color,
									rotation: rotation ?? zero,
									parent: parent ? [id(parent)] : [],
									pivot: pivot ? [distance(pivot)] : [],
									wallThickness:
										wallThickness === undefined ? [] : [{ value: wallThickness, unit: 'm' }],
									motion: motion ? [motion] : [],
									controls: control
										? [
												[
													{
														label: control.label,
														property: control.property,
														min: control.min,
														max: control.max,
														...(control.property === 'scale' ? { initial: [] } : {})
													}
												]
											]
										: []
								};
							}
						)
					}
				]
			: [];
	}
	const camera = test.camera ?? (sparse?.kind === 'fov' ? { fov: sparse.value } : undefined);
	const background =
		test.background ?? (sparse?.kind === 'sky' ? { top: sparse.value } : undefined);
	const one = (value) => (value === undefined ? [] : [value]);
	const result = {
		authoring: operations.length
			? {
					kind: 'scene',
					operations: operations.map(({ kind, ...operation }) => ({ ...operation, action: kind }))
				}
			: { kind: 'settings-only' },
		interpretation: test.id,
		blockingConflict: test.conflict ? [test.conflict] : [],
		limitations: [],
		reviewChecks: [],
		counts: [],
		backgroundGradient: background
			? [{ top: one(background.top), bottom: one(background.bottom) }]
			: [],
		cameraView: camera
			? [
					{
						eye: one(camera.eye).map(distance),
						aim: one(camera.target).map(distance),
						fov: one(camera.fov),
						timelineCuts: [],
						follow: test.cameraFollow ? [{ source: 'part', target: test.cameraFollow }] : []
					}
				]
			: [],
		outline: []
	};
	if (prompt.stage !== 'outline') return result;
	if (test.conflict) return { decision: { kind: 'conflict', reason: test.conflict } };
	return {
		decision: {
			kind: 'outline',
			summary: test.id,
			items: [
				...operations.map(({ kind, key, assemblyLabel }) => ({
					action: kind,
					key,
					label: assemblyLabel ?? key,
					description: test.id
				})),
				...(background
					? [
							{
								action: 'background',
								label: 'Background',
								description: 'Sky gradient'
							}
						]
					: []),
				...(camera
					? [
							{
								action: 'camera',
								label: 'Output camera',
								description: 'Set the requested view'
							}
						]
					: [])
			]
		}
	};
}
