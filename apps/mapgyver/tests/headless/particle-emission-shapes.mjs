import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdtemp, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { particleChild } from '../particle-graph.mjs';
import { openInitialScreenHeadless } from './initial-screen-host.mjs';

const directory = await mkdtemp(path.join(tmpdir(), 'mapgyver-emission-shapes-'));
const maskFile = path.join(directory, 'mask.png');
const alphaFile = path.join(directory, 'alpha.png');
const meshFile = path.join(directory, 'pyramid.obj');
const project = path.join(directory, 'emission-shapes.mapgyver');
const ffmpeg = (args, input) => {
	const result = spawnSync(process.env.MAPGYVER_TEST_FFMPEG ?? 'ffmpeg', ['-v', 'error', ...args], {
		input,
		timeout: 10000
	});
	assert.ifError(result.error);
	assert.equal(result.status, 0, String(result.stderr));
	return result.stdout;
};
for (const [file, leftAlpha] of [
	[maskFile, 255],
	[alphaFile, 0]
]) {
	const pixels = Buffer.alloc(64 * 64 * 4);
	for (let i = 0; i < pixels.length; i += 4) {
		pixels.set((i / 4) % 64 < 32 ? [255, 0, 0, leftAlpha] : [0, 255, 0, 255], i);
	}
	ffmpeg(
		[
			'-f',
			'rawvideo',
			'-pixel_format',
			'rgba',
			'-video_size',
			'64x64',
			'-i',
			'pipe:0',
			'-frames:v',
			'1',
			'-threads',
			'1',
			file
		],
		pixels
	);
}
await writeFile(
	meshFile,
	[
		'v -1 -1 -1',
		'v 1 -1 -1',
		'v 1 -1 1',
		'v -1 -1 1',
		'v 0 1 0',
		'f 1 2 3 4',
		'f 1 5 2',
		'f 2 5 3',
		'f 3 5 4',
		'f 4 5 1'
	].join('\n') + '\n'
);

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
async function intent(body) {
	const ack = await post('intent', body);
	assert(ack.success, JSON.stringify(ack));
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
const createMedia = async (media_kind, label) =>
	(await edit({ kind: 'CreateMedia', media_kind, label })).reference;
const snapshot = async () => (graph = (await post('snapshot', { scope: 'wholeGraph' })).nodes);
const lookup = (uuid) => graph.find((node) => node.uuid === uuid);
function child(parent, key) {
	const node = particleChild(graph, lookup(parent.uuid), key);
	assert(node, `missing ${key} on ${parent.node_type}`);
	return node;
}
async function set(parent, key, value) {
	await snapshot();
	return intent({ kind: 'setParam', node: child(parent, key).node_id, value, behaviour: 'Append' });
}
const choice = (value) => ({ Enum: value });
const number = (value) => ({ Float: value });
const ref = (uuid) => ({ Reference: { uuid } });

async function waitFor(reference, label, check) {
	const deadline = Date.now() + 45000;
	const settled = Date.now() + 800;
	let result;
	while (Date.now() < deadline) {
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
			result = { left: 0, right: 0, center: 0, outer: 0, offBand: 0, count: 0 };
			for (let i = 0; i < rgb.length; i += 3) {
				if (rgb[i] < 55 || rgb[i] < Math.max(rgb[i + 1], rgb[i + 2]) + 35) continue;
				const x = (i / 3) % 640;
				const y = Math.floor(i / 1920);
				if (y < 125 || y > 235) result.offBand++;
				if (x < 304) result.left++;
				if (x > 336) result.right++;
				if (Math.abs(x - 320) < 28 && Math.abs(y - 180) < 24) result.center++;
				if (Math.abs(x - 320) > 40 || Math.abs(y - 180) > 40) result.outer++;
				result.count++;
			}
			if (Date.now() >= settled && check(result)) return result;
		}
		await delay(80);
	}
	assert.fail(`${label}: ${JSON.stringify(result)}\n${host.log()}`);
}

try {
	token = (await post('session', {})).token;
	const sceneRef = await createMedia('ParticleSystem', 'Emission shapes');
	const mask = await createMedia('Picture', 'Mask');
	await edit({ kind: 'ConfigurePictureFile', reference: mask, file: maskFile });
	await snapshot();
	const scene = child(lookup(sceneRef.media), 'particle_scene');
	for (const item of scene.creatable_user_items) {
		if (item.label.includes('Emitter')) assert.deepEqual(item.menu_path, ['Emitters']);
		if (item.label.includes('Force') || item.label === 'Vortex')
			assert.deepEqual(item.menu_path, ['Forces']);
	}
	const settings = child(scene, 'particles');
	const camera = child(scene, 'camera');
	const emitter = child(scene, 'emitter');
	const reset = () => set(settings, 'reset', { Trigger: [] });
	await set(settings, 'capacity', { Int: 8192 });
	await set(settings, 'point_size', number(9));
	await set(settings, 'fade', number(0));
	await set(camera, 'lens_type', choice('Orthographic'));
	await set(camera, 'position', { Vec3: [0, 0, -6] });
	await set(camera, 'target_position', { Vec3: [0, 0, 0] });
	await set(camera, 'view_height', number(4));
	await set(emitter, 'shape', choice('Plane'));
	await set(emitter, 'position', { Vec3: [0, 0, 0] });
	await set(emitter, 'rotation', { Vec3: [0, 0, 0] });
	await set(emitter, 'birth_color', { Color: [1, 0, 0, 1] });
	await set(emitter, 'speed', number(0));
	await set(emitter, 'rate', number(5000));
	await set(emitter, 'lifetime', number(0.65));
	await reset();
	await waitFor(
		sceneRef,
		'an empty mask emits across the plane',
		({ left, right }) => Math.min(left, right) > 1000
	);
	await set(emitter, 'media_mask', ref(mask.media));
	const masked = {};
	const leftOnly = ({ left, right }) => left > 800 && right < 30;
	const rightOnly = ({ left, right }) => right > 800 && left < 30;
	for (const [source, condition] of [
		['Red', leftOnly],
		['Green', rightOnly],
		['Brightness', ({ left, right }) => left > 400 && right > 1.5 * left],
		[
			'Saturation',
			({ left, right }) =>
				Math.min(left, right) > 1000 && Math.max(left, right) < 1.25 * Math.min(left, right)
		],
		['Blue', ({ count }) => count === 0]
	]) {
		await set(emitter, 'mask_source', choice(source));
		await reset();
		masked[source] = await waitFor(sceneRef, source, condition);
	}
	await set(emitter, 'media_mask', ref(mask.channel));
	await set(emitter, 'mask_source', choice('Alpha'));
	await edit({ kind: 'ConfigurePictureFile', reference: mask, file: alphaFile });
	await reset();
	masked.Alpha = await waitFor(sceneRef, 'Alpha', rightOnly);

	await set(emitter, 'shape', choice('Mesh'));
	await set(emitter, 'mesh_type', choice('Custom'));
	await set(emitter, 'mesh_file', { File: meshFile });
	await set(emitter, 'rotation', { Vec3: [90, 0, 0] });
	const meshes = {};
	for (const [mode, condition] of [
		[
			'Vertices',
			({ count, outer, center }) => count > 10 && count < 450 && outer > 8 && center === 0
		],
		[
			'Edges',
			({ count, outer, center }) => count > 450 && count < 4000 && outer > 200 && center < 500
		],
		['Surface', ({ count, outer, center }) => count > 2500 && outer > 400 && center > 350],
		['Volume', ({ count, outer, center }) => count > 2400 && outer > 200 && center > 350]
	]) {
		await set(emitter, 'mesh_emission', choice(mode));
		await reset();
		meshes[mode] = await waitFor(sceneRef, mode, condition);
	}
	await set(emitter, 'mesh_type', choice('Torus'));
	await set(emitter, 'rotation', { Vec3: [0, 0, 0] });
	await reset();
	const ring = await waitFor(
		sceneRef,
		'procedural torus volume preserves the hole',
		({ outer, center, offBand }) => outer > 400 && center === 0 && offBand > 200
	);
	await set(emitter, 'mesh_type', choice('Custom'));
	await intent({ kind: 'undo' });
	await snapshot();
	assert.deepEqual(child(lookup(emitter.uuid), 'mesh_type').data.param.value, choice('Torus'));
	await intent({ kind: 'redo' });
	assert((await post('project-save', { path: project })).ok);
	await set(emitter, 'mesh_file', { File: path.basename(meshFile) });
	const groupItem = scene.creatable_user_items.find(({ label }) => label === 'Emitter Group');
	const { created_node: group } = await intent({
		kind: 'createUserItem',
		parent: scene.node_id,
		node_type: groupItem.node_type,
		label: groupItem.label
	});
	await snapshot();
	const groupNode = lookup(group.uuid);
	const template = child(groupNode, 'template');
	const pattern = child(groupNode, 'pattern');
	await set(pattern, 'size', number(1.25));
	await set(template, 'shape', choice('Plane'));
	await set(template, 'position', { Vec3: [0, 0, 0] });
	await set(template, 'rotation', { Vec3: [0, 0, 0] });
	await set(template, 'speed', number(0));
	await set(template, 'rate', number(2500));
	await set(template, 'birth_color', { Color: [1, 0, 0, 1] });
	await set(template, 'plane_size', { Vec2: [1, 1] });
	await set(template, 'media_mask', ref(mask.channel));
	await set(template, 'mask_source', choice('Alpha'));
	await intent({ kind: 'patchMeta', node: emitter.node_id, patch: { enabled: false } });
	await reset();
	const grouped = await waitFor(
		sceneRef,
		'both group members use the template mask',
		({ left, right, center, offBand }) => left > 500 && right > 500 && center === 0 && offBand < 5
	);
	await intent({ kind: 'patchMeta', node: groupNode.node_id, patch: { enabled: false } });
	await intent({ kind: 'patchMeta', node: emitter.node_id, patch: { enabled: true } });
	assert((await post('project-save', { path: project })).ok);
	assert((await post('project-new', {})).ok);
	assert.equal((await post('project-load', { path: project })).path, project);
	await snapshot();
	const restored = lookup(emitter.uuid);
	assert.deepEqual(child(restored, 'mesh_emission').data.param.value, choice('Volume'));
	assert.deepEqual(child(restored, 'mesh_file').data.param.value, {
		File: path.basename(meshFile)
	});
	await waitFor(
		sceneRef,
		'reopened project resolves the relative mesh file',
		({ count, outer }) => count > 2400 && outer > 200
	);
	await set(restored, 'shape', choice('Plane'));
	await snapshot();
	assert.equal(child(restored, 'media_mask').data.param.value.Reference.uuid, mask.channel);
	console.log(JSON.stringify({ result: 'pass', masked, meshes, ring, grouped }));
} finally {
	await host.close();
}
