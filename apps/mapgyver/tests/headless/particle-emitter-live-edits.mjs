import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdir } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { particleChild } from '../particle-graph.mjs';
import { openInitialScreenHeadless } from './initial-screen-host.mjs';

assert(process.argv[2], 'Pass a temporary project directory.');
const directory = path.resolve(process.argv[2]);
await mkdir(directory, { recursive: true });
const host = await openInitialScreenHeadless(directory, {
	environment: { MAPGYVER_AUTOMATION_DISABLE_DISPLAY_OUTPUTS: '1' }
});
let token;
let graph;
let reference;
let after;
const samples = {};

const request = (route, body) =>
	fetch(host.base + '/api/ui/' + route, {
		method: 'POST',
		headers: {
			'content-type': 'application/json',
			...(token && { authorization: 'Bearer ' + token })
		},
		body: JSON.stringify(body),
		signal: AbortSignal.timeout(8000)
	});
async function post(route, body) {
	const response = await request(route, body);
	const result = await response.json();
	assert(response.ok, JSON.stringify(result));
	return result;
}
async function send(intent) {
	const ack = await post('intent', intent);
	assert(ack.success, JSON.stringify(ack));
	return ack;
}
async function snapshot() {
	graph = (await post('snapshot', { scope: 'wholeGraph' })).nodes;
}
const find = (uuid) => graph.find((row) => row.uuid === uuid);
function child(owner, key) {
	const param = particleChild(graph, owner, key);
	assert(param, `Missing ${key} on ${owner.meta.label}`);
	return param;
}
const set = (owner, key, value) =>
	send({ kind: 'setParam', node: child(owner, key).node_id, value, behaviour: 'Append' });
const red = [1, 0, 0, 1];
const green = [0, 1, 0, 1];
const blue = [0, 0, 1, 1];

async function observe(label, accepts) {
	const deadline = Date.now() + 12000;
	let counts;
	do {
		const frame = await request('browser-preview', {
			source: JSON.stringify({ kind: 'Channel', reference }),
			quality: 'high',
			refresh: false,
			after
		});
		if (frame.status === 200) {
			after = frame.headers.get('etag');
			assert.equal(frame.headers.get('content-type'), 'image/jpeg');
			const rgb = execFileSync(
				process.env.MAPGYVER_TEST_FFMPEG ?? 'ffmpeg',
				[
					'-v',
					'error',
					'-threads',
					'1',
					'-i',
					'pipe:0',
					'-vf',
					'scale=320:180',
					'-frames:v',
					'1',
					'-f',
					'rawvideo',
					'-pix_fmt',
					'rgb24',
					'-threads',
					'1',
					'pipe:1'
				],
				{ input: Buffer.from(await frame.arrayBuffer()), windowsHide: true, timeout: 5000 }
			);
			assert.equal(rgb.length, 320 * 180 * 3);
			counts = [
				[0, 0, 0],
				[0, 0, 0]
			];
			for (let i = 0; i < rgb.length; i += 3) {
				const half = Number((i / 3) % 320 >= 160);
				for (let color = 0; color < 3; color++) {
					const other = Math.max(rgb[i + ((color + 1) % 3)], rgb[i + ((color + 2) % 3)]);
					if (rgb[i + color] > 45 && rgb[i + color] > other + 32) counts[half][color]++;
				}
			}
			if (accepts(counts)) {
				samples[label] = counts;
				return;
			}
		} else {
			assert.equal(frame.status, 204, await frame.text());
		}
		await delay(45);
	} while (Date.now() < deadline);
	assert.fail(`${label}: last RGB counts ${JSON.stringify(counts)}\n${host.log()}`);
}

try {
	token = (await post('session', {})).token;
	const media = async (payload) =>
		(
			await send({
				kind: 'invokeAppOperation',
				namespace: 'mapgyver.media',
				operation: 'edit',
				payload
			})
		).result.value;
	({ reference } = await media({
		kind: 'CreateMedia',
		media_kind: 'ParticleSystem',
		label: 'Multi-emitter edits'
	}));
	await media({
		kind: 'ConfigureMediaResolution',
		media: reference.media,
		size: { kind: 'Fixed', extent: { width: 320, height: 180 } }
	});
	await snapshot();
	const scene = child(find(reference.media), 'particle_scene');
	const firstUuid = child(scene, 'emitter').uuid;
	const emitterType = scene.creatable_user_items.find(({ label }) => label === 'Emitter').node_type;
	const settings = child(scene, 'particles');
	const camera = child(scene, 'camera');
	await set(settings, 'capacity', { Int: 2048 });
	await set(settings, 'point_size', { Float: 10 });
	await set(settings, 'fade', { Float: 0 });
	await set(camera, 'lens_type', { Enum: 'Orthographic' });
	await set(camera, 'position', { Vec3: [0, 0, -6] });
	await set(camera, 'target_position', { Vec3: [0, 0, 0] });
	await set(camera, 'view_height', { Float: 4 });
	async function configureEmitter(uuid, x, color) {
		await set(find(uuid), 'shape', { Enum: 'Plane' });
		await snapshot();
		const emitter = find(uuid);
		await set(emitter, 'position', { Vec3: [x, 0, 0] });
		await set(emitter, 'rotation', { Vec3: [0, 0, 0] });
		await set(emitter, 'plane_size', { Vec2: [0.7, 0.7] });
		await set(emitter, 'rate', { Float: 360 });
		await set(emitter, 'speed', { Float: 0 });
		await set(emitter, 'lifetime', { Float: 0.45 });
		await set(emitter, 'birth_color', { Color: color });
	}
	// Match the two halves independently. View handedness need not be the same on every backend.
	const pairs = (first, second) => (counts) =>
		[0, 1].some((half) => counts[half][first] > 200 && counts[1 - half][second] > 200);
	await configureEmitter(firstUuid, -2, red);
	await observe('first emitter running before adding a second', (counts) =>
		[0, 1].some((half) => counts[half][0] > 200 && counts[1 - half].every((n) => n === 0))
	);
	const {
		created_node: { uuid: secondUuid }
	} = await send({
		kind: 'createUserItem',
		parent: scene.node_id,
		node_type: emitterType,
		label: 'Second emitter'
	});
	await snapshot();
	await configureEmitter(secondUuid, 2, green);
	await observe('both emitters running', pairs(0, 1));
	await set(find(secondUuid), 'birth_color', { Color: blue });
	await observe('second emitter changes with first still running', pairs(0, 2));
	const masks = [];
	for (const [uuid, label] of [
		[firstUuid, 'First mask'],
		[secondUuid, 'Second mask']
	]) {
		const { reference: mask } = await media({
			kind: 'CreateMedia',
			media_kind: 'SolidColor',
			label
		});
		await media({
			kind: 'ConfigureChannel',
			reference: mask,
			source: { kind: 'SolidColor', rgba: [1, 1, 1, 1] }
		});
		await set(find(uuid), 'media_mask', { Reference: { uuid: mask.channel } });
		masks.push(mask);
	}
	await observe('both emitters use independent live masks', pairs(0, 2));
	await media({
		kind: 'ConfigureChannel',
		reference: masks[1],
		source: { kind: 'SolidColor', rgba: [0, 0, 0, 1] }
	});
	await observe('second mask changes during playback', (counts) =>
		[0, 1].some((half) => counts[half][0] > 200 && counts[1 - half].every((n) => n === 0))
	);
	await media({
		kind: 'ConfigureChannel',
		reference: masks[1],
		source: { kind: 'SolidColor', rgba: [1, 1, 1, 1] }
	});
	await observe('second mask restores emission without toggling the emitter', pairs(0, 2));
	await set(find(firstUuid), 'birth_color', { Color: green });
	await observe('first emitter changes with second still running', pairs(1, 2));
	const project = path.join(directory, 'emitters.mapgyver');
	await post('project-save', { path: project });
	await post('project-load', { path: project });
	await snapshot();
	after = undefined;
	await observe('both emitters restored', pairs(1, 2));
	await set(find(secondUuid), 'birth_color', { Color: red });
	await observe('restored second emitter changes during playback', pairs(1, 0));
	await set(find(secondUuid), 'rate', { Float: 0 });
	const restoredScene = find(scene.uuid);
	const groupType = restoredScene.creatable_user_items.find(
		({ label }) => label === 'Emitter Group'
	).node_type;
	const {
		created_node: { uuid: group }
	} = await send({
		kind: 'createUserItem',
		parent: restoredScene.node_id,
		node_type: groupType,
		label: 'Shared emitters'
	});
	await snapshot();
	const template = child(find(group), 'template').uuid;
	await set(child(find(group), 'pattern'), 'size', { Float: 0.3 });
	await configureEmitter(template, 2, blue);
	await observe('shared template starts with the first emitter still running', pairs(1, 2));
	await set(find(template), 'birth_color', { Color: red });
	await observe('shared template edit reaches running instances', pairs(1, 0));
	console.log(JSON.stringify({ samples }, null, 2));
} finally {
	await host.close();
}
