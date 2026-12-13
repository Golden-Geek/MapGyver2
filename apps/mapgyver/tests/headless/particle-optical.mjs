// Ordinary startup, authored texture references and actual particle output pixels.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdtemp } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { directChildren, particleChild } from '../particle-graph.mjs';
import { openInitialScreenHeadless } from './initial-screen-host.mjs';

const directory = await mkdtemp(path.join(tmpdir(), 'mapgyver-optical-particles-'));
const movie = path.join(directory, 'rightward.mp4');
const project = path.join(directory, 'optical.mapgyver');
const ffmpeg = (args, input) => {
	const result = spawnSync(process.env.MAPGYVER_TEST_FFMPEG ?? 'ffmpeg', ['-v', 'error', ...args], {
		input,
		timeout: 20000,
		maxBuffer: 8 * 1024 * 1024
	});
	assert.ifError(result.error);
	assert.equal(result.status, 0, String(result.stderr));
	return result.stdout;
};
// A textured 2D image translates only to the right. Multiple frequencies and diagonal
// detail disambiguate motion from exposure and from a single uniform edge.
const expression = '125+47*sin((X-1.6*N)*0.20)+39*cos((X-1.6*N+Y)*0.26)+29*sin((X-1.6*N-2*Y)*0.41)';
ffmpeg([
	'-f',
	'lavfi',
	'-i',
	'nullsrc=s=320x180:r=60:d=15',
	'-vf',
	`geq=lum='${expression}':cb=128:cr=128`,
	'-an',
	'-c:v',
	'libx264',
	'-preset',
	'ultrafast',
	'-pix_fmt',
	'yuv420p',
	'-threads',
	'2',
	movie
]);
process.env.MAPGYVER_TEST_BINARY ??= path.resolve(
	'target/debug',
	process.platform === 'win32' ? 'MapGyver.exe' : 'MapGyver'
);
const host = await openInitialScreenHeadless(directory, {
	environment: { MAPGYVER_AUTOMATION_DISABLE_DISPLAY_OUTPUTS: '1' }
});
let token, graph;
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
async function intent(body, expected = true) {
	const ack = await post('intent', body);
	assert.equal(ack.success, expected, JSON.stringify(ack));
	return ack;
}
const edit = async (payload) =>
	(
		await intent({
			kind: 'invokeAppOperation',
			namespace: 'mapgyver.media',
			operation: 'edit',
			payload
		})
	).result.value;
const media = async (media_kind, label) =>
	(await edit({ kind: 'CreateMedia', media_kind, label })).reference;
const snapshot = async () => (graph = (await post('snapshot', { scope: 'wholeGraph' })).nodes);
const lookup = (uuid) => graph.find((node) => node.uuid === uuid);
function child(parent, key) {
	const found = particleChild(graph, parent, key);
	assert(found, `missing ${key} on ${parent.node_type}`);
	return found;
}
const set = (parent, key, value) =>
	intent({ kind: 'setParam', node: child(parent, key).node_id, value, behaviour: 'Append' });
const toggle = (object, enabled) =>
	intent({ kind: 'patchMeta', node: object.node_id, patch: { enabled } });
const ref = (uuid) => ({ Reference: { uuid } });
const number = (value) => ({ Float: value });
const mode = (value) => ({ Enum: value });

async function waitFor(reference, label, check, duration = 12000) {
	const end = Date.now() + duration;
	let result;
	while (Date.now() < end) {
		const frame = await request('browser-preview', {
			source: JSON.stringify({ kind: 'Channel', reference }),
			quality: 'high',
			refresh: true
		});
		if (frame.status === 200) {
			const rgb = ffmpeg(
				[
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
				Buffer.from(await frame.arrayBuffer())
			);
			assert.equal(rgb.length, 640 * 360 * 3);
			let count = 0,
				sx = 0,
				sy = 0,
				left = 640,
				right = -1;
			for (let i = 0; i < rgb.length; i += 3) {
				if (rgb[i] < 55 || rgb[i] < Math.max(rgb[i + 1], rgb[i + 2]) + 35) continue;
				count++;
				const x = (i / 3) % 640;
				sx += x;
				left = Math.min(left, x);
				right = Math.max(right, x);
				sy += Math.floor(i / (3 * 640));
			}
			result = { count, x: sx / count, y: sy / count, width: count ? right - left + 1 : 0 };
			if (check(result)) return result;
		}
		await delay(60);
	}
	assert.fail(`${label}: ${JSON.stringify(result)}\n${host.log()}`);
}

try {
	token = (await post('session', {})).token;
	const sceneRef = await media('ParticleSystem', 'Optical particles');
	const video = await media('Video', 'Rightward');
	await edit({ kind: 'ConfigureVideoFile', reference: video, file: movie });
	const depth = await media('SolidColor', 'White depth map');
	await edit({
		kind: 'ConfigureChannel',
		reference: depth,
		source: { kind: 'SolidColor', rgba: [1, 1, 1, 1] }
	});
	await waitFor(depth, 'control preview is ready', () => true);
	await snapshot();
	const scene = child(lookup(sceneRef.media), 'particle_scene');
	async function add(label, initial_params = []) {
		const item = scene.creatable_user_items.find((entry) => entry.label === label);
		assert(item, label);
		return (
			await intent({
				kind: 'createUserItem',
				parent: scene.node_id,
				node_type: item.node_type,
				label,
				initial_params
			})
		).created_node;
	}
	const addedEmitter = await add('Optical Emitter');
	const addedForce = await add('Optical Flow Force');
	await snapshot();
	const emitter = lookup(addedEmitter.uuid);
	const force = lookup(addedForce.uuid);
	const original = child(scene, 'emitter');
	const settings = child(scene, 'particles');
	const camera = child(scene, 'camera');
	const pause = (value) => set(settings, 'paused', { Bool: value });
	const reset = () => set(settings, 'reset', { Trigger: [] });
	await pause(true);
	await toggle(original, false);
	await toggle(force, false);
	await set(settings, 'capacity', { Int: 2048 });
	await set(settings, 'point_size', number(30));
	await set(settings, 'fade', number(0));
	await set(camera, 'lens_type', mode('Orthographic'));
	await set(camera, 'position', { Vec3: [0, 0, -6] });
	await set(camera, 'target_position', { Vec3: [0, 0, 0] });
	await set(camera, 'view_height', number(5));
	await set(emitter, 'birth_color', { Color: [1, 0, 0, 1] });
	await set(emitter, 'rate', number(1500));
	await set(emitter, 'motion_strength', number(0));
	await set(emitter, 'sensitivity', number(1));
	for (const node of [emitter, force]) {
		const flow = directChildren(graph, node).find((child) => child.decl_id === 'flow');
		assert.equal(flow?.node_type, 'folder');
		assert.equal(flow.meta.can_be_disabled, false);
	}
	await set(emitter, 'texture', ref(depth.media));
	await reset();
	await pause(false);
	await waitFor(sceneRef, 'static source renders no births', ({ count }) => count === 0, 90000);
	await delay(500);
	await waitFor(sceneRef, 'static source remains quiet', ({ count }) => count === 0);

	await set(emitter, 'texture', ref(video.media));
	await edit({ kind: 'Video', media: video.media, edit: { kind: 'Play' } });
	const moving = await waitFor(sceneRef, 'moving input spawns', ({ count }) => count > 300);
	await pause(true);
	await set(emitter, 'rotation', { Vec3: [0, 90, 0] });
	await set(emitter, 'depth_texture', ref(depth.channel));
	await reset();
	await pause(false);
	const flat = await waitFor(
		sceneRef,
		'edge-on 2D births stay on the plane',
		({ x, count, width }) => count > 80 && width < 24 && Math.abs(x - 320) < 12
	);
	await pause(true);
	await set(emitter, 'mode', mode('3D'));
	await set(emitter, 'depth_factor', number(1.7));
	await reset();
	await pause(false);
	const layered = await waitFor(
		sceneRef,
		'depth shifts the birth plane',
		({ x, count, width }) => count > 80 && width < 24 && Math.abs(x - flat.x) > 85
	);

	await pause(true);
	await set(emitter, 'mode', mode('2D'));
	await set(emitter, 'mode', mode('3D'));
	await toggle(emitter, false);
	await toggle(original, true);
	await toggle(force, true);
	await set(original, 'position', { Vec3: [0, 0, 1.5] });
	await set(original, 'speed', number(0));
	await set(original, 'birth_color', { Color: [1, 0, 0, 1] });
	await set(original, 'rate', number(40));
	await set(original, 'lifetime', number(1.2));
	await set(force, 'texture', ref(video.channel));
	await set(force, 'sensitivity', number(1));
	await set(force, 'motion_strength', number(16));
	await set(force, 'plane_size', { Vec2: [8, 4] });
	await set(force, 'local_force', { Bool: true });
	await set(force, 'falloff', number(0.5));
	await reset();
	await pause(false);
	const local = await waitFor(
		sceneRef,
		'local force fades out before z=1.5',
		({ x, count }) => count > 30 && Math.abs(x - 320) < 5
	);
	await delay(500);
	const localHeld = await waitFor(
		sceneRef,
		'local force stays at the center',
		({ x, count }) => count > 30 && Math.abs(x - local.x) < 2
	);
	await set(force, 'local_force', { Bool: false });
	const global = await waitFor(
		sceneRef,
		'global force follows motion along the full axis',
		({ x, count }) => count > 50 && x > localHeld.x + 22
	);

	await intent({ kind: 'undo' });
	await snapshot();
	assert.deepEqual(child(lookup(force.uuid), 'local_force').data.param.value, { Bool: true });
	await intent({ kind: 'redo' });

	await pause(true);
	const blockers = [];
	for (let index = 0; index < 4; index++) {
		const group = await add('Force Group', [{ decl_id: 'pattern/count', value: { Int: 8 } }]);
		await snapshot();
		const groupNode = lookup(group.uuid);
		const sharedForce = child(groupNode, 'template');
		await set(sharedForce, 'strength', number(0.0001));
		await intent({
			kind: 'moveNode',
			node: groupNode.node_id,
			new_parent: scene.node_id,
			new_prev_sibling: camera.node_id
		});
		blockers.push({ group, sharedForce });
	}
	await reset();
	await pause(false);
	await waitFor(
		sceneRef,
		'four earlier eight-member groups take all 32 force slots',
		({ x, count }) => count > 30 && Math.abs(x - 320) < 5
	);
	await delay(500);
	const bypassed = await waitFor(
		sceneRef,
		'the bypassed optical force leaves particles at the center',
		({ x, count }) => count > 30 && Math.abs(x - 320) < 5
	);
	await set(blockers[0].sharedForce, 'strength', number(0));
	const restored = await waitFor(
		sceneRef,
		'zero strength frees slots for the optical force in the extended table',
		({ x, count }) => count > 50 && x > bypassed.x + 22
	);
	await set(original, 'active', { Bool: false });
	await waitFor(sceneRef, 'particles from the extended optical test expire', ({ count }) => count === 0);
	for (const { sharedForce } of blockers.slice(1)) {
		await set(sharedForce, 'strength', number(0));
	}
	await set(original, 'active', { Bool: true });
	const inline = await waitFor(
		sceneRef,
		'the optical force keeps acting after returning to the inline layout',
		({ x, count }) => count > 50 && x > bypassed.x + 22
	);

	await set(original, 'active', { Bool: false });
	await waitFor(sceneRef, 'particles from the inline test expire', ({ count }) => count === 0);
	await pause(true);
	await toggle(force, false);
	const localGroup = blockers[0].sharedForce;
	// Only the member at +X reaches the emitter after the template moves to -X.
	await set(localGroup, 'field', { Enum: 'Directional' });
	await set(localGroup, 'position', { Vec3: [-2, 0, 1.5] });
	await set(localGroup, 'rotation', { Vec3: [0, 90, 0] });
	await set(localGroup, 'radius', number(0.65));
	await set(localGroup, 'strength', number(24));
	for (const { sharedForce } of blockers.slice(1)) {
		await set(sharedForce, 'strength', number(0.0001));
	}
	await set(original, 'active', { Bool: true });
	await pause(false);
	const localMembers = await waitFor(
		sceneRef,
		'a positioned local member applies its force in the 32-slot table',
		({ x, count }) => count > 50 && Math.abs(x - bypassed.x) > 22
	);
	for (const { sharedForce } of blockers) {
		await set(sharedForce, 'strength', number(0));
	}
	await toggle(force, true);

	assert.equal((await post('project-save', { path: project })).ok, true);
	assert.equal((await post('project-new', {})).ok, true);
	assert.equal((await post('project-load', { path: project })).path, project);
	await snapshot();
	for (const { group } of blockers) {
		assert.equal(lookup(group.uuid).meta.enabled, true);
		assert.deepEqual(child(lookup(group.uuid), 'force_active').data.param.value, { Bool: false });
	}
	assert.equal(
		child(lookup(emitter.uuid), 'depth_texture').data.param.value.Reference.uuid,
		depth.channel
	);
	assert.deepEqual(child(lookup(emitter.uuid), 'mode').data.param.value, mode('3D'));
	assert.deepEqual(child(lookup(emitter.uuid), 'depth_factor').data.param.value, number(1.7));
	assert.equal(child(lookup(force.uuid), 'texture').data.param.value.Reference.uuid, video.channel);
	assert.deepEqual(child(lookup(force.uuid), 'local_force').data.param.value, { Bool: false });
	console.log(JSON.stringify({ moving, flat, layered, local: localHeld, global, bypassed, restored, inline, localMembers }));
} finally {
	await host.close();
}
