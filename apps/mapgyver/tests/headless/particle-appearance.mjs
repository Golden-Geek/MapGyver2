// Check the common particle raster through ordinary startup, Golden edits and rendered pixels.
import assert from 'node:assert/strict';
import { directChildren, particleChild } from '../particle-graph.mjs';
import { spawnSync } from 'node:child_process';
import { mkdtemp } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openInitialScreenHeadless } from './initial-screen-host.mjs';

const directory = await mkdtemp(path.join(tmpdir(), 'mapgyver-particle-appearance-'));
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
			...(token && { Authorization: `Bearer ${token}` })
		},
		body: JSON.stringify(body),
		signal: AbortSignal.timeout(8000)
	});
	assert(response.ok, `${route}: ${response.status} ${response.ok ? '' : await response.text()}`);
	return response;
}
const post = async (route, body) => (await request(route, body)).json();
async function intent(body) {
	const ack = await post('intent', body);
	assert(ack.success, JSON.stringify(ack));
	return ack.result?.value;
}
let graph;
const snapshot = async () => (graph = (await post('snapshot', { scope: 'wholeGraph' })).nodes);
function child(parent, key) {
	const node = particleChild(graph, parent, key);
	assert(node, `missing ${key} on ${parent.node_type}`);
	return node;
}
const set = (parent, key, value) =>
	intent({ kind: 'setParam', node: child(parent, key).node_id, value, behaviour: 'Append' });
const toggle = (node, enabled) =>
	intent({ kind: 'patchMeta', node: node.node_id, patch: { enabled } });

function measure(jpeg) {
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
		{ input: jpeg, timeout: 5000 }
	);
	assert.ifError(image.error);
	assert.equal(image.status, 0, String(image.stderr));
	assert.equal(image.stdout.length, 640 * 360 * 3);
	let count = 0,
		xSum = 0,
		ySum = 0,
		peak = 0,
		top = 360,
		bottom = -1;
	for (let i = 0; i < image.stdout.length; i += 3) {
		const r = image.stdout[i],
			g = image.stdout[i + 1],
			b = image.stdout[i + 2];
		if (r < 45 || r < Math.max(g, b) + 32) continue;
		count++;
		peak = Math.max(peak, r);
		const y = Math.floor(i / (3 * 640));
		xSum += (i / 3) % 640;
		ySum += y;
		top = Math.min(top, y);
		bottom = Math.max(bottom, y);
	}
	const sample = (x, y) => image.stdout[(y * 640 + x) * 3];
	return {
		count,
		peak,
		height: count ? bottom - top + 1 : 0,
		x: xSum / count,
		y: ySum / count,
		// Profile probes for the centered isolated particle in the lens-style test.
		shoulder: sample(344, 180),
		rimX: sample(353, 180),
		rimY: sample(320, 213)
	};
}

try {
	token = (await post('session', {})).token;
	const { reference } = await intent({
		kind: 'invokeAppOperation',
		namespace: 'mapgyver.media',
		operation: 'edit',
		payload: { kind: 'CreateMedia', media_kind: 'ParticleSystem', label: 'Particle Appearance' }
	});
	await snapshot();
	const scene = child(
		graph.find((node) => node.uuid === reference.media),
		'particle_scene'
	);
	const particles = child(scene, 'particles');
	const camera = child(scene, 'camera');
	const emitter = child(scene, 'emitter');
	const [x, y, z] = child(camera, 'position').data.param.value.Vec3;
	const edge = child(particles, 'soft_edge');
	const dof = child(camera, 'depth_of_field');
	const blurParam = child(camera, 'max_blur');
	assert.equal(edge.meta.label, 'Soft Edge');
	assert.equal(edge.meta.enabled, false);
	assert.deepEqual(edge.data.param.value, { Float: 0.5 });
	assert.deepEqual(dof.data.param.value, { Bool: false });
	const folder = (owner, key) => {
		const group = directChildren(graph, owner).find((node) => node.decl_id === key);
		assert.equal(group?.node_type, 'folder', `${key} is a standard Golden folder`);
		return group;
	};
	const appearance = folder(particles, 'appearance');
	assert(appearance.children.includes(child(particles, 'blend_mode').node_id));
	assert.deepEqual(child(particles, 'blend_mode').data.param.value, { Enum: 'Additive' });
	assert.deepEqual(child(particles, 'color_boost').data.param.value, { Float: 1 });
	assert(folder(particles, 'simulation').children.includes(child(particles, 'capacity').node_id));
	assert(folder(emitter, 'emission').children.includes(child(emitter, 'rate').node_id));
	assert(folder(camera, 'positioning').children.includes(child(camera, 'target_position').node_id));
	assert(folder(camera, 'animation').children.includes(child(camera, 'pan_speed').node_id));
	const lens = folder(camera, 'depth_of_field');
	for (const [key, value] of [
		['blur_style', { Enum: 'Soft' }],
		['blur_brightness', { Float: 1 }]
	]) {
		const parameter = child(camera, key);
		assert(lens.children.includes(parameter.node_id));
		assert.deepEqual(parameter.data.param.value, value);
	}

	const source = JSON.stringify({ kind: 'Channel', reference });
	async function frame(label, accepts) {
		const deadline = Date.now() + 10000;
		let metrics;
		while (Date.now() < deadline) {
			const response = await request('browser-preview', { source, quality: 'high', refresh: true });
			if (response.status === 200) {
				metrics = measure(Buffer.from(await response.arrayBuffer()));
				if (accepts(metrics)) return metrics;
			}
			await delay(80);
		}
		assert.fail(`${label}: ${JSON.stringify(metrics)}\n${host.log()}`);
	}

	await set(particles, 'paused', { Bool: true });
	await set(particles, 'point_size', { Float: 96 });
	await set(particles, 'appearance', { Enum: 'Square' });
	await set(particles, 'fade', { Float: 0 });
	// One stationary particle keeps overlapping alpha from masking the edge falloff.
	await set(emitter, 'position', { Vec3: [x, y, 0] });
	await set(emitter, 'speed', { Float: 0 });
	await set(emitter, 'rate', { Float: 1 });
	await set(emitter, 'lifetime', { Float: 1 });
	await set(emitter, 'birth_color', { Color: [1, 0, 0, 1] });
	await set(camera, 'projection', { Enum: 'Orthographic' });
	await set(particles, 'reset', { Trigger: [] });
	const ortho = await frame(
		'orthographic hard square',
		({ height }) => height >= 30 && height <= 36
	);
	await set(camera, 'projection', { Enum: 'Perspective' });
	await set(camera, 'position', { Vec3: [x, y, z / 2] });
	const near = await frame('perspective near', ({ height }) => height > ortho.height * 1.8);
	await set(camera, 'position', { Vec3: [x, y, z * 2] });
	const far = await frame(
		'perspective far',
		({ height }) => height > 10 && height < ortho.height * 0.65
	);
	await set(camera, 'projection', { Enum: 'Orthographic' });
	await frame(
		'orthographic depth invariance',
		({ height, count }) => height === ortho.height && count === ortho.count
	);

	const focus = Math.abs(z);
	await set(camera, 'depth_of_field', { Bool: true });
	await set(camera, 'focus_distance', { Float: focus });
	await set(camera, 'max_blur', { Float: 48 });
	const sharp =
		(reference) =>
		({ height, count, peak }) =>
			height === reference.height && count === reference.count && peak === reference.peak;
	const blurred =
		(reference) =>
		({ height, peak }) =>
			height > reference.height + 4 && peak < reference.peak - 12 && peak > 45;
	const behind = await frame('orthographic behind focus', blurred(ortho));
	await set(camera, 'position', { Vec3: [x, y, z] });
	await frame('orthographic focus plane', sharp(ortho));
	await set(camera, 'position', { Vec3: [x, y, z / 2] });
	const inFront = await frame('orthographic in front of focus', blurred(ortho));
	assert(behind.height > inFront.height, 'the farther defocus has a wider spread');
	const perspectiveDefocused = (metrics) => metrics.height < ortho.height && blurred(far)(metrics);
	await set(camera, 'position', { Vec3: [x, y, z * 2] });
	await set(camera, 'projection', { Enum: 'Perspective' });
	const perspectiveBlurred = await frame('perspective behind focus', perspectiveDefocused);
	await set(camera, 'focus_distance', { Float: focus * 2 });
	await frame('perspective refocused at the larger distance', sharp(far));
	await intent({ kind: 'undo' });
	await frame('undo refocus', perspectiveDefocused);
	await intent({ kind: 'redo' });
	await frame('redo refocus', sharp(far));
	await set(camera, 'focus_distance', { Float: focus });
	await frame('perspective defocus restored', perspectiveDefocused);
	await set(camera, 'max_blur', { Float: 0 });
	await frame('zero blur bypass', sharp(far));
	await set(camera, 'max_blur', { Float: 48 });
	await frame('blur radius restored', perspectiveDefocused);
	await set(camera, 'depth_of_field', { Bool: false });
	await frame('depth of field off', sharp(far));
	const bypassedCamera = (await snapshot()).find((node) => node.uuid === camera.uuid);
	assert.equal(child(bypassedCamera, 'max_blur').uuid, blurParam.uuid);
	assert.deepEqual(child(bypassedCamera, 'max_blur').data.param.value, { Float: 48 });
	await set(camera, 'projection', { Enum: 'Orthographic' });
	await frame('original orthographic size', sharp(ortho));

	// Compare profiles for the same held particle and maximum lens radius.
	await set(camera, 'depth_of_field', { Bool: true });
	await set(camera, 'max_blur', { Float: 64 });
	const softBlur = await frame('original Soft look at high blur', blurred(ortho));
	await set(camera, 'blur_style', { Enum: 'Fast' });
	const fastBlur = await frame(
		'Fast falloff has a broader shoulder than Soft',
		({ shoulder }) => shoulder > softBlur.shoulder + 15
	);
	await set(camera, 'blur_style', { Enum: 'Gaussian' });
	const gaussian = await frame(
		'Gaussian concentrates light in the core',
		({ peak, shoulder }) => peak > 70 && shoulder < fastBlur.shoulder - 20 && peak > shoulder + 35
	);
	await set(camera, 'blur_style', { Enum: 'Bokeh' });
	const bokeh = await frame(
		'Bokeh shows a flatter shoulder and a directional rim from its hexagonal aperture',
		({ shoulder, rimX, rimY }) => shoulder > gaussian.shoulder + 25 && rimX > rimY + 25
	);
	await set(camera, 'blur_brightness', { Float: 4 });
	const brighterBlur = await frame(
		'Blur Brightness adds light to the high defocus',
		({ peak, rimX, rimY }) => peak > bokeh.peak + 55 && rimX > rimY + 25
	);
	await intent({ kind: 'undo' });
	await frame('undo Blur Brightness', sharp(bokeh));
	await intent({ kind: 'redo' });
	await frame('redo Blur Brightness', sharp(brighterBlur));
	await set(camera, 'focus_distance', { Float: focus * 2 });
	await frame('Bokeh and Blur Brightness leave the focus plane sharp', sharp(ortho));
	await set(camera, 'depth_of_field', { Bool: false });
	await set(camera, 'max_blur', { Float: 48 });
	await set(camera, 'blur_style', { Enum: 'Soft' });
	await set(camera, 'blur_brightness', { Float: 1 });

	await toggle(edge, true);
	await set(particles, 'soft_edge', { Float: 1 });
	const soft = await frame('soft square', ({ count }) => count > 0 && count < ortho.count * 0.8);
	await set(particles, 'soft_edge', { Float: 0 });
	await frame('hard square override', ({ count }) => count === ortho.count);
	await set(particles, 'appearance', { Enum: 'Soft Disc' });
	const hardDisc = await frame(
		'hard disc override',
		({ count }) => count < ortho.count * 0.9 && count > ortho.count * 0.65
	);
	await toggle(edge, false);
	await frame('soft disc preset', ({ count }) => count > 0 && count < hardDisc.count * 0.9);

	await toggle(edge, true);
	await set(particles, 'soft_edge', { Float: 0.75 });
	const softEdge = async () => (await snapshot()).find((node) => node.uuid === edge.uuid);
	await intent({ kind: 'undo' });
	assert.deepEqual((await softEdge()).data.param.value, { Float: 0 });
	await intent({ kind: 'redo' });
	assert.deepEqual((await softEdge()).data.param.value, { Float: 0.75 });
	await set(camera, 'depth_of_field', { Bool: true });
	await set(camera, 'focus_distance', { Float: focus * 2 });

	// Use a motionless overlapping population so changing blend/boost can be measured
	// independently of emission, camera motion, and the previous style checks.
	await set(camera, 'depth_of_field', { Bool: false });
	await set(camera, 'position', { Vec3: [0, 0.5, -6] });
	await set(camera, 'target_position', { Vec3: [0, 0.5, 0] });
	await set(particles, 'appearance', { Enum: 'Square' });
	await set(particles, 'soft_edge', { Float: 0 });
	await set(particles, 'blend_mode', { Enum: 'Alpha' });
	await set(emitter, 'position', { Vec3: [0.85, 1.15, 0.35] });
	await set(emitter, 'birth_color', { Color: [0.16, 0, 0, 0.4] });
	await set(emitter, 'rate', { Float: 100 });
	await set(emitter, 'lifetime', { Float: 20 });
	await set(particles, 'paused', { Bool: false });
	await set(particles, 'reset', { Trigger: [] });
	const alpha = await frame(
		'multiple overlapping particles, alpha',
		({ peak }) => peak > 85 && peak < 140
	);
	await set(particles, 'paused', { Bool: true });
	await set(particles, 'blend_mode', { Enum: 'Additive' });
	const additive = await frame(
		'additive is brighter than alpha on held particles',
		({ peak }) => peak > alpha.peak + 35
	);
	await set(particles, 'blend_mode', { Enum: 'Alpha' });
	await set(particles, 'color_boost', { Float: 4 });
	const boosted = await frame(
		'color boost is live even when paused',
		({ peak }) => peak > alpha.peak + 50 && peak < 245
	);
	await set(camera, 'pan', { Float: 50 });
	const panned = await frame(
		'pan rotates the held scene around the target',
		({ x }) => Math.abs(x - boosted.x) > 15
	);
	await set(camera, 'tilt', { Float: 40 });
	const tilted = await frame(
		'tilt rotates the held scene around the target',
		({ y }) => Math.abs(y - panned.y) > 7
	);
	await set(camera, 'pan_speed', { Float: 95 });
	await frame('automatic pan moves the held scene', ({ x }) => Math.abs(x - tilted.x) > 15);
	await set(camera, 'pan_speed', { Float: 0 });
	await frame(
		'stopping pan returns to the authored pose',
		({ x, y }) => Math.abs(x - tilted.x) < 2 && Math.abs(y - tilted.y) < 2
	);
	await set(camera, 'tilt_speed', { Float: 95 });
	await frame('automatic tilt moves the held scene', ({ y }) => Math.abs(y - tilted.y) > 7);
	await set(camera, 'tilt_speed', { Float: 0 });
	await set(particles, 'soft_edge', { Float: 0.75 });
	await set(camera, 'depth_of_field', { Bool: true });
	await set(camera, 'blur_style', { Enum: 'Gaussian' });
	await set(camera, 'blur_brightness', { Float: 3.5 });
	const saved = path.join(directory, 'appearance.mapgyver');
	assert((await post('project-save', { path: saved })).ok);
	assert((await post('project-new', {})).ok);
	assert.equal((await post('project-load', { path: saved })).path, saved);
	const restored = await softEdge();
	assert.equal(restored.meta.enabled, true);
	assert.deepEqual(restored.data.param.value, { Float: 0.75 });
	const restoredCamera = graph.find((node) => node.uuid === camera.uuid);
	assert.deepEqual(child(restoredCamera, 'depth_of_field').data.param.value, { Bool: true });
	assert.deepEqual(child(restoredCamera, 'focus_distance').data.param.value, { Float: focus * 2 });
	assert.deepEqual(child(restoredCamera, 'max_blur').data.param.value, { Float: 48 });
	assert.deepEqual(child(restoredCamera, 'blur_style').data.param.value, { Enum: 'Gaussian' });
	assert.deepEqual(child(restoredCamera, 'blur_brightness').data.param.value, { Float: 3.5 });
	assert.deepEqual(child(restoredCamera, 'pan').data.param.value, { Float: 50 });
	assert.deepEqual(child(restoredCamera, 'tilt').data.param.value, { Float: 40 });
	const restoredParticles = graph.find((node) => node.uuid === particles.uuid);
	assert.deepEqual(child(restoredParticles, 'blend_mode').data.param.value, { Enum: 'Alpha' });
	assert.deepEqual(child(restoredParticles, 'color_boost').data.param.value, { Float: 4 });

	const legacyPath = path.resolve('apps/mapgyver/tests/fixtures/particle-phase3.mapgyver');
	assert.equal((await post('project-load', { path: legacyPath })).path, legacyPath);
	const legacyScene = (await snapshot()).find(
		(node) => node.node_type === 'mapgyver.particle.scene'
	);
	const legacyEdge = child(child(legacyScene, 'particles'), 'soft_edge');
	assert.equal(legacyEdge.meta.enabled, false);
	assert.deepEqual(legacyEdge.data.param.value, { Float: 0.5 });
	assert.deepEqual(child(child(legacyScene, 'camera'), 'depth_of_field').data.param.value, {
		Bool: false
	});
	console.log(
		JSON.stringify({
			near,
			far,
			ortho,
			soft,
			inFront,
			behind,
			perspectiveBlurred,
			lensStyles: { softBlur, fastBlur, gaussian, bokeh, brighterBlur },
			alpha,
			additive,
			boosted,
			panned,
			tilted,
			undoRedoAndReload: true,
			legacyDefault: true
		})
	);
} finally {
	await host.close();
}
