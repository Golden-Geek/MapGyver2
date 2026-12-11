// Ordinary startup and Golden automation for Particle System authoring and persistence.
import assert from 'node:assert/strict';
import { leafName, parameterChildren, particleChild } from '../particle-graph.mjs';
import { spawnSync } from 'node:child_process';
import { createHash, randomUUID } from 'node:crypto';
import { mkdtemp, readFile, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { verifyParticlePatterns } from '../browser/native-particle-patterns.mjs';
import { openInitialScreenHeadless } from './initial-screen-host.mjs';

const directory = await mkdtemp(path.join(tmpdir(), 'mapgyver-particle-patterns-'));
const saved = path.join(directory, 'pattern.mapgyver');
process.env.MAPGYVER_TEST_BINARY ??= path.resolve(
	'target/debug',
	process.platform === 'win32' ? 'MapGyver.exe' : 'MapGyver'
);
const host = await openInitialScreenHeadless(directory, {
	environment: { MAPGYVER_AUTOMATION_DISABLE_DISPLAY_OUTPUTS: '1' }
});
let token;
async function request(route, body) {
	const response = await fetch(`${host.base}/api/ui/${route}`, {
		method: 'POST',
		headers: {
			'Content-Type': 'application/json',
			...(token ? { Authorization: `Bearer ${token}` } : {})
		},
		body: JSON.stringify(body),
		signal: AbortSignal.timeout(8000)
	});
	if (!response.ok) assert.fail(`${route}: ${response.status} ${await response.text()}`);
	return response;
}
const post = async (route, body) => (await request(route, body)).json();

async function intent(request, expected = true) {
	const ack = await post('intent', request);
	assert.equal(ack.success, expected, JSON.stringify(ack));
	return ack;
}
const graph = async () => (await post('snapshot', { scope: 'wholeGraph' })).nodes;
const subtree = (nodes, node) => nodes.filter(({ node_id }) => node.children?.includes(node_id));
function child(nodes, node, key) {
	const result = particleChild(nodes, node, key);
	assert(result, `missing ${key} on ${node.node_type}`);
	return result;
}
const write = (node, value, expected = true) =>
	intent({ kind: 'setParam', node: node.node_id, value, behaviour: 'Append' }, expected);
const value = (nodes, node, key) => child(nodes, node, key).data.param.value;
const scope = 'mapgyver.particle.';
const create = async (scene, item, expected = true) =>
	(
		await intent(
			{
				kind: 'createUserItem',
				parent: scene.node_id,
				node_type: item.node_type,
				label: item.label,
				initial_params: item.initial_params ?? []
			},
			expected
		)
	).created_node;
const duplicate = (source, newParent, expected = true) =>
	intent({ kind: 'duplicateNode', source, new_parent: newParent }, expected);

async function createMedia() {
	const { result } = await intent({
		kind: 'invokeAppOperation',
		namespace: 'mapgyver.media',
		operation: 'edit',
		payload: { kind: 'CreateMedia', media_kind: 'ParticleSystem', label: 'Patterns' }
	});
	return result.value.reference;
}

async function capturePortable(reference) {
	const end = Date.now() + 7000;
	while (Date.now() < end) {
		const response = await request('browser-preview', {
			source: JSON.stringify({ kind: 'Channel', reference }),
			quality: 'high',
			refresh: true
		});
		if (response.status === 200) {
			const image = spawnSync(
				process.env.MAPGYVER_TEST_FFMPEG ?? 'ffmpeg',
				[
					'-v',
					'error',
					'-threads',
					'1',
					'-i',
					'pipe:0',
					'-vf',
					'scale=640:360',
					'-f',
					'rawvideo',
					'-pix_fmt',
					'rgb24',
					'-threads',
					'1',
					'pipe:1'
				],
				{ input: Buffer.from(await response.arrayBuffer()), timeout: 5000 }
			);
			assert.ifError(image.error);
			assert.equal(image.status, 0, String(image.stderr));
			assert.equal(image.stdout.length, 640 * 360 * 3);
			let count = 0,
				greenCount = 0,
				center = 0,
				sumX = 0,
				sumY = 0,
				top = 360,
				bottom = -1;
			for (let i = 0; i < image.stdout.length; i += 3) {
				const r = image.stdout[i],
					g = image.stdout[i + 1],
					b = image.stdout[i + 2];
				if (g >= 45 && g > Math.max(r, b) + 32) greenCount++;
				if (r < 45 || r < Math.max(g, b) + 32) continue;
				count++;
				const x = (i / 3) % 640;
				sumX += x;
				const y = Math.floor(i / 3 / 640);
				sumY += y;
				if (Math.abs(x - 320) < 32 && Math.abs(y - 180) < 18) center++;
				top = Math.min(top, y);
				bottom = Math.max(bottom, y);
			}
			return {
				red: {
					count,
					x: sumX / count,
					y: sumY / count,
					height: count ? bottom - top + 1 : 0,
					center
				},
				green: { count: greenCount },
				rgbaHash: createHash('sha256').update(image.stdout).digest('hex')
			};
		}
		await delay(80);
	}
	assert.fail(`Portable preview did not deliver pixels.\n${host.log()}`);
}

try {
	token = (await post('session', {})).token;
	const mediaId = (await createMedia()).media;
	await intent({ kind: 'undo' });
	assert(!(await graph()).some(({ uuid }) => uuid === mediaId));
	await intent({ kind: 'redo' });
	let nodes = await graph();
	const sceneOf = (nodes) =>
		child(
			nodes,
			nodes.find(({ uuid }) => uuid === mediaId),
			'particle_scene'
		);
	let scene = sceneOf(nodes);
	const menu = (label) => {
		const item = scene.creatable_user_items.find((item) => item.label === label);
		assert(item, label);
		return item;
	};
	const addGroup = (name, expected = true) => create(scene, menu(`${name} Group`), expected);
	await create(
		scene,
		{
			...menu('Emitter Group'),
			initial_params: [{ decl_id: 'pattern/count', value: { Int: 8 } }]
		},
		false
	);
	const emitter = await addGroup('Emitter');
	const force = await addGroup('Force');
	const fields = new Map();
	for (const type of ['Orthoradial', 'Radial', 'Perlin', 'Curl', 'Axial', 'Orthoaxial']) {
		const created = await create(scene, menu(`${type} Force`));
		nodes = await graph();
		const field = nodes.find(({ uuid }) => uuid === created.uuid);
		assert.deepEqual(value(nodes, field, 'field'), { Enum: type });
		const local = child(nodes, field, 'local_force');
		const positioning = subtree(nodes, field).find(({ decl_id }) => decl_id === 'positioning');
		assert.equal(positioning?.children[0], local.node_id);
		assert.deepEqual(local.data.param.value, { Bool: false });
		fields.set(type, field);
	}
	await create(scene, menu('Vortex'), false);
	await create(scene, menu('Drag Force'), false);
	await intent({ kind: 'removeNode', node: fields.get('Axial').node_id });
	const createdDrag = await create(scene, menu('Drag Force'));
	nodes = await graph();
	const drag = nodes.find(({ uuid }) => uuid === createdDrag.uuid);
	assert.deepEqual(value(nodes, drag, 'field'), { Enum: 'Drag' });
	await post('intent', {
		kind: 'setParam',
		node: child(nodes, drag, 'damping').node_id,
		value: { Float: -1 },
		behaviour: 'Append'
	});
	assert(value(await graph(), drag, 'damping').Float >= 0);
	await write(child(nodes, drag, 'damping'), { Float: 65 });
	await write(child(nodes, drag, 'radius'), { Float: 1500 });
	await intent({ kind: 'patchMeta', node: drag.node_id, patch: { enabled: false } });
	assert.equal((await graph()).find(({ uuid }) => uuid === drag.uuid).meta.enabled, false);
	await intent({ kind: 'undo' });
	assert.equal((await graph()).find(({ uuid }) => uuid === drag.uuid).meta.enabled, true);
	await intent({ kind: 'redo' });
	assert.equal((await graph()).find(({ uuid }) => uuid === drag.uuid).meta.enabled, false);
	for (const name of ['Perlin', 'Curl']) {
		const noise = fields.get(name);
		assert.deepEqual(value(nodes, noise, 'octaves'), { Int: 1 });
		await post('intent', {
			kind: 'setParam',
			node: child(nodes, noise, 'octaves').node_id,
			value: { Int: 6 },
			behaviour: 'Append'
		});
		assert(value(await graph(), noise, 'octaves').Int <= 5);
		await write(child(nodes, noise, 'octaves'), { Int: 3 });
		await write(child(nodes, noise, 'roughness'), { Float: 0.7 });
		await write(child(nodes, noise, 'lacunarity'), { Float: 5 });
		await write(child(nodes, noise, 'frequency'), { Float: 50 });
		await write(child(nodes, noise, 'evolution'), { Float: -25 });
		await write(child(nodes, noise, 'strength'), { Float: -650 });
	}
	const curl = fields.get('Curl');
	await write(child(nodes, curl, 'field'), { Enum: 'Drag' });
	await write(child(nodes, curl, 'field'), { Enum: 'Curl' });
	const noiseGraph = await graph();
	assert.equal(child(noiseGraph, curl, 'roughness').uuid, child(nodes, curl, 'roughness').uuid);
	assert.deepEqual(value(noiseGraph, curl, 'roughness'), { Float: 0.7 });
	scene = sceneOf(nodes);
	const group = nodes.find(({ uuid }) => uuid === emitter.uuid);
	const layout = child(nodes, group, 'pattern');
	const template = child(nodes, group, 'template');
	const count = child(nodes, layout, 'count');
	await write(count, { Int: 8 }, false); // The primary emitter occupies one slot.
	await write(count, { Int: 6 });
	await duplicate(group.node_id, scene.node_id, false);
	await addGroup('Emitter', false);
	await intent({ kind: 'undo' });
	nodes = await graph();
	assert.deepEqual(value(nodes, layout, 'count'), { Int: 2 });
	await duplicate(group.node_id, scene.node_id);
	const copiedNodes = await graph();
	const copy = subtree(copiedNodes, sceneOf(copiedNodes)).find(
		(node) => node.node_type === scope + 'emitter_group' && node.uuid !== group.uuid
	);
	assert(copy);
	assert.deepEqual(value(copiedNodes, child(copiedNodes, copy, 'pattern'), 'count'), { Int: 2 });
	await intent({ kind: 'undo' });
	const sharedRate = child(nodes, template, 'rate');
	await write(sharedRate, { Float: 2_500_000 });
	await write(child(nodes, template, 'lifetime'), { Float: 45 });
	await write(child(nodes, template, 'position'), { Vec3: [1800, -1800, 0] });
	await write(child(nodes, template, 'speed'), { Float: 65 });
	const primary = child(nodes, scene, 'emitter');
	await write(child(nodes, primary, 'shape'), { Enum: 'Plane' });
	await write(child(nodes, template, 'shape'), { Enum: 'Torus' });
	nodes = await graph();
	await write(child(nodes, primary, 'plane_size'), { Vec2: [4, 2] });
	await write(child(nodes, template, 'torus_inner_radius'), { Float: 2.5 });
	await write(child(nodes, template, 'torus_tube_radius'), { Float: 0.6 });
	await write(child(nodes, layout, 'shape'), { Enum: 'Line' });
	const animationSpeed = child(nodes, layout, 'speed');
	assert.equal(particleChild(nodes, layout, 'animation'), undefined);
	assert.equal(animationSpeed.meta.enabled, false);
	assert.equal(animationSpeed.meta.can_be_disabled, true);
	await write(animationSpeed, { Float: -15 });
	await write(child(nodes, layout, 'animation_fade_time'), { Float: 0.41 });
	await intent({ kind: 'patchMeta', node: animationSpeed.node_id, patch: { enabled: true } });
	await write(child(nodes, layout, 'size'), { Float: 1500 });
	await write(child(nodes, layout, 'phase'), { Float: -2.25 });
	await write(child(nodes, layout, 'rotation'), { Vec3: [0, 0, 720] });
	const forceTemplate = child(
		nodes,
		nodes.find(({ uuid }) => uuid === force.uuid),
		'template'
	);
	await write(child(nodes, forceTemplate, 'field'), { Enum: 'Curl' });
	const localForce = child(nodes, forceTemplate, 'local_force');
	assert.deepEqual(localForce.data.param.value, { Bool: true });
	await write(child(nodes, forceTemplate, 'weight_fade'), { Float: 42 });
	await write(child(nodes, forceTemplate, 'inside_factor'), { Float: 0.25 });
	await write(child(nodes, forceTemplate, 'outside_factor'), { Float: 0.8 });
	await write(localForce, { Bool: false });
	assert.deepEqual(value(await graph(), forceTemplate, 'outside_factor'), { Float: 0.8 });
	await write(localForce, { Bool: true });
	await intent({ kind: 'removeNode', node: forceTemplate.node_id }, false);
	const particles = child(nodes, scene, 'particles');
	const orientation = child(nodes, particles, 'orient_particle');
	const stretch = child(nodes, particles, 'particle_stretch');
	assert.deepEqual(orientation.data.param.value, { Enum: 'Face Camera' });
	assert.deepEqual(stretch.data.param.value, { Float: 1 });
	await write(orientation, { Enum: 'Along Velocity' });
	await write(stretch, { Float: 3.5 });
	await intent({ kind: 'undo' });
	assert.deepEqual(value(await graph(), particles, 'particle_stretch'), { Float: 1 });
	await intent({ kind: 'redo' });
	assert.deepEqual(value(await graph(), particles, 'particle_stretch'), { Float: 3.5 });
	const curve = child(nodes, particles, 'size_over_life');
	assert.equal(curve.meta.label, 'Scale Over Life');
	assert.equal(
		subtree(nodes, curve).some(({ node_type }) => node_type === 'animation_curve_range'),
		false
	);
	const byPosition = (nodes, owner, type) =>
		subtree(nodes, owner)
			.filter(({ node_type }) => node_type === type)
			.sort((a, b) => value(nodes, a, 'position').Float - value(nodes, b, 'position').Float);
	const keys = byPosition(nodes, curve, 'animation_curve_key');
	assert.equal(curve.meta.enabled, false);
	assert.deepEqual(
		keys.map((key) => [
			value(nodes, key, 'position').Float,
			value(nodes, key, 'value').Float,
			value(nodes, child(nodes, key, 'easing'), 'kind').Enum
		]),
		[
			[0, 0, 'bezier'],
			[0.13, 0.97, 'linear'],
			[0.88, 0.97, 'bezier'],
			[1, 0, 'linear']
		]
	);
	const life = child(nodes, particles, 'color_over_life');
	const gradient = child(nodes, particles, 'color_over_speed');
	const rgb = (r, g, b) => [r / 255, g / 255, b / 255, 1];
	for (const [effect, expected] of [
		[
			life,
			[
				[0, rgb(82, 224, 79)],
				[0.43, rgb(255, 242, 48)],
				[0.88, rgb(255, 13, 0)],
				[1, rgb(0, 0, 0)]
			]
		],
		[
			gradient,
			[
				[0, rgb(13, 136, 255)],
				[1, rgb(255, 10, 10)]
			]
		]
	]) {
		assert.equal(effect.meta.enabled, false);
		assert.deepEqual(
			byPosition(nodes, effect, 'gradient_stop').map((stop) => [
				value(nodes, stop, 'position').Float,
				value(nodes, stop, 'color').Color
			]),
			expected
		);
	}
	const keyValue = child(nodes, keys[0], 'value');
	await write(keyValue, { Float: 2.5 });
	assert.deepEqual(value(await graph(), keys[0], 'value'), { Float: 1 });
	await write(keyValue, { Float: -2 });
	assert.deepEqual(value(await graph(), keys[0], 'value'), { Float: 0 });
	await write(keyValue, { Float: 0.6 });
	await intent({ kind: 'patchMeta', node: curve.node_id, patch: { enabled: true } });
	const [stop] = byPosition(nodes, gradient, 'gradient_stop');
	await write(child(nodes, stop, 'color'), { Color: [0.2, 0.1, 0.9, 0.7] });
	await intent({ kind: 'patchMeta', node: gradient.node_id, patch: { enabled: true } });
	await intent({ kind: 'undo' });
	assert.equal(child(await graph(), particles, 'color_over_speed').meta.enabled, false);
	await intent({ kind: 'redo' });

	const authored = (nodes) => {
		const scene = sceneOf(nodes);
		const roots = subtree(nodes, scene).sort((left, right) => left.uuid.localeCompare(right.uuid));
		const parameters = (node) =>
			Object.fromEntries(
				parameterChildren(nodes, node)
					.filter(({ data }) => data.kind === 'parameter')
					.map((leaf) => [leafName(leaf), leaf.data.param.value])
			);
		const groups = roots.filter(({ node_type }) =>
			[scope + 'emitter_group', scope + 'force_group'].includes(node_type)
		);
		const particles = child(nodes, scene, 'particles');
		const curve = child(nodes, particles, 'size_over_life');
		const gradient = (key) => {
			const effect = child(nodes, particles, key);
			return {
				enabled: effect.meta.enabled,
				stops: byPosition(nodes, effect, 'gradient_stop').map((stop) => {
					const params = parameters(stop);
					// Project JSON can round normalized RGB components by one floating-point step.
					const color = params.color.Color.map((component) => Number(component.toPrecision(14)));
					return { uuid: stop.uuid, ...params, color };
				})
			};
		};
		return {
			plane: parameters(child(nodes, scene, 'emitter')),
			orientation: value(nodes, particles, 'orient_particle'),
			stretch: value(nodes, particles, 'particle_stretch'),
			enabled: curve.meta.enabled,
			colorOverLife: gradient('color_over_life'),
			colorOverSpeed: gradient('color_over_speed'),
			keys: byPosition(nodes, curve, 'animation_curve_key').map((key) => ({
				uuid: key.uuid,
				...parameters(key),
				easing: parameters(child(nodes, key, 'easing'))
			})),
			groups: groups.map((group) => ({
				uuid: group.uuid,
				pattern: parameters(child(nodes, group, 'pattern')),
				moving: child(nodes, child(nodes, group, 'pattern'), 'speed').meta.enabled,
				template: parameters(child(nodes, group, 'template'))
			})),
			forces: roots
				.filter(({ node_type }) => node_type === scope + 'field_force')
				.map((force) => ({ uuid: force.uuid, enabled: force.meta.enabled, ...parameters(force) }))
		};
	};
	const before = authored(await graph());
	assert.deepEqual(before.orientation, { Enum: 'Along Velocity' });
	assert.deepEqual(before.stretch, { Float: 3.5 });
	const largeEmitter = before.groups.find(({ uuid }) => uuid === group.uuid);
	assert.equal(largeEmitter.template.rate.Float, 2_500_000);
	assert.equal(largeEmitter.template.lifetime.Float, 45);
	assert.deepEqual(largeEmitter.template.position.Vec3, [1800, -1800, 0]);
	assert.deepEqual(before.plane.plane_size, { Vec2: [4, 2] });
	assert.deepEqual(largeEmitter.template.shape, { Enum: 'Torus' });
	assert.deepEqual(largeEmitter.template.torus_inner_radius, { Float: 2.5 });
	assert.deepEqual(largeEmitter.template.torus_tube_radius, { Float: 0.6 });
	const sharedForce = before.groups.find(({ uuid }) => uuid === force.uuid).template;
	assert.deepEqual(sharedForce.local_force, { Bool: true });
	assert.deepEqual(sharedForce.weight_fade, { Float: 42 });
	assert.deepEqual(sharedForce.inside_factor, { Float: 0.25 });
	assert.deepEqual(sharedForce.outside_factor, { Float: 0.8 });
	assert.equal(largeEmitter.pattern.phase.Float, -2.25);
	assert.equal(largeEmitter.pattern.animation_fade_time.Float, 0.41);
	assert.equal(largeEmitter.moving, true);
	assert.deepEqual(largeEmitter.pattern.rotation.Vec3, [0, 0, 720]);
	assert.equal(before.forces.find(({ uuid }) => uuid === drag.uuid).damping.Float, 65);
	const strongNoise = before.forces.find(({ uuid }) => uuid === curl.uuid);
	assert.equal(strongNoise.strength.Float, -650);
	assert.equal(strongNoise.frequency.Float, 50);
	assert.equal(strongNoise.lacunarity.Float, 5);
	assert.equal((await post('project-save', { path: saved })).ok, true);
	assert.equal((await post('project-new', {})).ok, true);
	assert.equal((await post('project-load', { path: saved })).path, saved);
	assert.deepEqual(authored(await graph()), before);

	const globalPath = path.join(directory, 'global-force-group.mapgyver');
	const loaded = await graph();
	const loadedForce = child(
		loaded,
		loaded.find(({ uuid }) => uuid === force.uuid),
		'template'
	);
	await write(child(loaded, loadedForce, 'local_force'), { Bool: false });
	assert.equal((await post('project-save', { path: globalPath })).ok, true);
	assert.equal((await post('project-new', {})).ok, true);
	assert.equal((await post('project-load', { path: globalPath })).path, globalPath);
	const globalNodes = await graph();
	const globalForce = child(
		globalNodes,
		globalNodes.find(({ uuid }) => uuid === force.uuid),
		'template'
	);
	const globalLocal = child(globalNodes, globalForce, 'local_force').data.param;
	assert.deepEqual(globalLocal.value, { Bool: false });
	assert.deepEqual(
		globalLocal.default_value,
		{ Bool: true },
		'Reset to Default stays local after reload'
	);

	const previous = JSON.parse(await readFile(saved, 'utf8'));
	function legacyPattern(node) {
		if (node.type === scope + 'group_pattern') {
			const children = node.children ?? [];
			const speed = children.find((child) => child.meta?.decl_id === 'speed');
			const wasMoving = speed?.meta.enabled === true;
			if (speed) {
				delete speed.meta.enabled;
				delete speed.meta.can_be_disabled;
			}
			node.children = children.filter((child) => child.meta?.decl_id !== 'animation_fade_time');
			if (wasMoving) {
				node.children.push({
					uuid: randomUUID(),
					type: 'enum',
					meta: { decl_id: 'animation' },
					data: { value: { Enum: 'Along Shape' } }
				});
			}
		}
		for (const child of node.children ?? []) legacyPattern(child);
	}
	legacyPattern(previous.root);
	function removeNewParameters(node) {
		const fields =
			node.type === scope + 'field_force'
				? ['damping', 'octaves', 'roughness', 'lacunarity']
				: node.type === scope + 'particles'
					? ['orient_particle', 'particle_stretch']
					: [];
		const retain = (child) => !fields.includes(child.meta?.decl_id?.split('/').at(-1));
		if (fields.length && node.children) {
			node.children = node.children.filter(retain);
			for (const folder of node.children.filter((child) => child.type === 'folder')) {
				if (folder.children) folder.children = folder.children.filter(retain);
			}
		}
		for (const child of node.children ?? []) removeNewParameters(child);
	}
	removeNewParameters(previous.root);
	const previousPath = path.join(directory, 'single-octave.mapgyver');
	await writeFile(previousPath, JSON.stringify(previous));
	assert.equal((await post('project-load', { path: previousPath })).path, previousPath);
	const legacy = authored(await graph());
	assert.deepEqual(legacy.orientation, { Enum: 'Face Camera' });
	assert.deepEqual(legacy.stretch, { Float: 1 });
	const legacyEmitter = legacy.groups.find(({ uuid }) => uuid === group.uuid);
	assert.equal(legacyEmitter.moving, true);
	assert.deepEqual(legacyEmitter.pattern.speed, { Float: -15 });
	assert.deepEqual(legacyEmitter.pattern.animation_fade_time, { Float: 0.75 });
	assert.equal(legacy.groups.find(({ uuid }) => uuid === force.uuid).moving, false);
	const oldNoise = legacy.forces.filter(({ field }) => ['Perlin', 'Curl'].includes(field.Enum));
	assert.equal(oldNoise.length, 2);
	for (const force of oldNoise) {
		assert.deepEqual(force.octaves, { Int: 1 });
		assert.deepEqual(force.roughness, { Float: 0.5 });
		assert.deepEqual(force.lacunarity, { Float: 2 });
	}
	function omitDefaultLegacySpeed(node) {
		if (node.type === scope + 'group_pattern') {
			node.children = (node.children ?? []).filter(({ meta }) => meta?.decl_id !== 'speed');
		}
		for (const child of node.children ?? []) omitDefaultLegacySpeed(child);
	}
	omitDefaultLegacySpeed(previous.root);
	const implicitSpeedPath = path.join(directory, 'legacy-default-pattern-speed.mapgyver');
	await writeFile(implicitSpeedPath, JSON.stringify(previous));
	assert.equal((await post('project-load', { path: implicitSpeedPath })).path, implicitSpeedPath);
	const implicitSpeed = authored(await graph()).groups.find(({ uuid }) => uuid === group.uuid);
	assert.equal(implicitSpeed.moving, true);
	assert.deepEqual(implicitSpeed.pattern.speed, { Float: 0.25 });
	console.log(
		JSON.stringify({
			effectDefaults: true,
			forcePresets: 7,
			groupedLimits: true,
			enableUndoRedo: true,
			roundtrip: true,
			legacyNoiseDefaults: true
		})
	);
	if (process.argv.includes('--motion-pixels')) {
		assert.equal((await post('project-new', {})).ok, true);
		const reference = await createMedia();
		let tree = await graph();
		const owner = child(
			tree,
			tree.find(({ uuid }) => uuid === reference.media),
			'particle_scene'
		);
		const item = owner.creatable_user_items.find(({ label }) => label === 'Emitter Group');
		const added = await create(owner, item);
		tree = await graph();
		const emitterGroup = tree.find(({ uuid }) => uuid === added.uuid);
		const pattern = child(tree, emitterGroup, 'pattern');
		const shared = child(tree, emitterGroup, 'template');
		const particles = child(tree, owner, 'particles');
		const camera = tree.find(({ node_type }) => node_type === scope + 'camera');
		const set = (node, key, value) => write(child(tree, node, key), value);
		const pause = (paused) => set(particles, 'paused', { Bool: paused });
		const animation = (enabled) =>
			intent({
				kind: 'patchMeta',
				node: child(tree, pattern, 'speed').node_id,
				patch: { enabled }
			});
		const phase = async () => {
			const { result } = await intent({
				kind: 'invokeAppOperation',
				namespace: 'mapgyver.media',
				operation: 'edit',
				payload: { kind: 'InspectParticlePatterns', scene: owner.uuid }
			});
			return result.value.preview.phases.find((entry) => entry.pattern === pattern.uuid).offset;
		};
		const capture = async (test) => {
			let frame;
			for (let i = 0; i < 10; i++) {
				frame = await capturePortable(reference);
				if (test(frame.red)) return frame.red;
				await delay(80);
			}
			assert.fail(`Unexpected pattern pixels: ${JSON.stringify(frame)}`);
		};
		await pause(true);
		await set(child(tree, owner, 'emitter'), 'active', { Bool: false });
		await set(particles, 'point_size', { Float: 30 });
		await set(particles, 'fade', { Float: 0 });
		await set(camera, 'lens_type', { Enum: 'Orthographic' });
		await set(camera, 'position', { Vec3: [0, 0.5, -6] });
		await set(camera, 'target_position', { Vec3: [0, 0.5, 0] });
		await set(shared, 'position', { Vec3: [0, 0.5, 0] });
		await set(shared, 'speed', { Float: 0 });
		await set(shared, 'rate', { Float: 2000 });
		await set(shared, 'lifetime', { Float: 0.1 });
		await set(shared, 'birth_color', { Color: [1, 0, 0, 1] });
		await set(pattern, 'speed', { Float: 0.35 });
		await set(pattern, 'animation_fade_time', { Float: 0.4 });
		await animation(true);
		await set(particles, 'reset', { Trigger: [] });
		const atStart = await capture(({ count, height }) => count > 100 && height < 55);
		await pause(false);
		let current = 0;
		for (let i = 0; i < 150 && current < 0.22; i++) {
			await delay(10);
			current = await phase();
		}
		assert(current >= 0.22 && current <= 0.35, `expected quarter turn, got ${current}`);
		await pause(true);
		const atTurn = await capture(({ count, height }) => count > 100 && height > 170);
		const heldPhase = await phase();
		await set(pattern, 'animation_fade_time', { Float: 1.25 });
		await animation(false);
		assert.equal(await phase(), heldPhase, 'disabling while paused retains the held phase');
		await pause(false);
		let carried = heldPhase;
		for (let i = 0; i < 20 && carried <= heldPhase + 0.002; i++) {
			carried = await phase();
			await delay(5);
		}
		assert(carried > heldPhase + 0.002, 'the return initially carries the outgoing phase velocity');
		const deadline = Date.now() + 5000;
		while ((await phase()) !== 0 && Date.now() < deadline) await delay(30);
		assert.equal(await phase(), 0);
		const atReturn = await capture(
			({ count, y, height }) => count > 100 && height < 55 && Math.abs(y - atStart.y) < 6
		);
		console.log(JSON.stringify({ patternPixels: [atStart, atTurn, atReturn] }));
	}
	if (process.argv.includes('--portable-pixels')) {
		assert.equal((await post('project-new', {})).ok, true);
		const reference = await createMedia();
		nodes = await graph();
		const scene = child(
			nodes,
			nodes.find(({ uuid }) => uuid === reference.media),
			'particle_scene'
		);
		const result = await verifyParticlePatterns({
			post,
			scene,
			captureScreen: () => capturePortable(reference),
			setStage: (stage) => console.log(stage)
		});
		console.log(JSON.stringify({ portablePixels: result }));
	}
} finally {
	await host.close();
}
