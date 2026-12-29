import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdir, readFile } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { particleChild } from '../particle-graph.mjs';
import { openInitialScreenHeadless } from './initial-screen-host.mjs';

assert(process.argv[2], 'Pass a temporary project directory.');
const directory = path.resolve(process.argv[2]);
await mkdir(directory, { recursive: true });
const desktop = process.argv.includes('--desktop');
const traces = path.join(directory, 'traces');
const options = {
	environment: { MAPGYVER_AUTOMATION_DISABLE_DISPLAY_OUTPUTS: '1' }
};
const host = desktop
	? await (
			await import('../browser/native-editor.mjs')
		).openNativeEditor({
			temporaryRoot: directory,
			environment: { ...options.environment, MAPGYVER_NATIVE_DIAGNOSTICS: traces }
		})
	: await openInitialScreenHeadless(directory, options);
let token;
let graph;
let reference;
let after;
const samples = {};
let editorMovement;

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
const saturated = process.argv.includes('--saturated');

function dominantColor(pixels, i) {
	for (let color = 0; color < 3; color++) {
		const other = Math.max(pixels[i + ((color + 1) % 3)], pixels[i + ((color + 2) % 3)]);
		if (pixels[i + color] > 45 && pixels[i + color] > other + 32) return color;
	}
	return -1;
}

async function recordColors(op, source) {
	const { recorder } = await op('recorder', 'inspect', null);
	await op('recorder', 'edit', {
		kind: 'export',
		recorder,
		request: {
			source,
			range: { mode: 'manual', seconds: 2 },
			fps: 60,
			extent: [160, 90],
			directory: 'Exports',
			codec: 'H264'
		}
	});
	const deadline = Date.now() + 30000;
	let status;
	do {
		({ status } = await op('recorder', 'inspect', null));
		assert.notEqual(status.phase, 'failed', JSON.stringify(status));
		if (status.phase === 'saved') break;
		await delay(35);
	} while (Date.now() < deadline);
	assert.equal(status.phase, 'saved', JSON.stringify(status));
	const manifest = JSON.parse(await readFile(path.join(status.folder, 'take.json'), 'utf8'));
	assert.equal(manifest.frameCount, 120);
	assert.equal(manifest.repeatedVideoFrames, 0);
	const pixels = execFileSync(
		process.env.MAPGYVER_TEST_FFMPEG ?? 'ffmpeg',
		[
			'-v',
			'error',
			'-threads',
			'1',
			'-i',
			path.join(status.folder, manifest.tracks[0].file),
			'-vf',
			'scale=160:90',
			'-an',
			'-c:v',
			'rawvideo',
			'-pix_fmt',
			'rgb24',
			'-threads',
			'1',
			'-f',
			'rawvideo',
			'pipe:1'
		],
		{ windowsHide: true, timeout: 10000, maxBuffer: 8 * 1024 * 1024 }
	);
	const frameBytes = 160 * 90 * 3;
	assert.equal(pixels.length, manifest.frameCount * frameBytes);
	return Array.from({ length: manifest.frameCount }, (_, index) => {
		const counts = [0, 0, 0];
		for (let i = index * frameBytes, end = i + frameBytes; i < end; i += 3) {
			const color = dominantColor(pixels, i);
			if (color >= 0) counts[color]++;
		}
		return counts;
	});
}

async function observe(label, accepts) {
	const deadline = Date.now() + 12000;
	let counts;
	let blueY;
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
			let blueTotalY = 0;
			for (let i = 0; i < rgb.length; i += 3) {
				const half = Number((i / 3) % 320 >= 160);
				const color = dominantColor(rgb, i);
				if (color >= 0) counts[half][color]++;
				if (color === 2) blueTotalY += Math.floor(i / (320 * 3));
			}
			blueY = blueTotalY / (counts[0][2] + counts[1][2]);
			if (accepts(counts, blueY)) {
				samples[label] = counts;
				return blueY;
			}
		} else {
			assert.equal(frame.status, 204, await frame.text());
		}
		await delay(45);
	} while (Date.now() < deadline);
	assert.fail(
		`${label}: last RGB counts ${JSON.stringify(counts)}, blue y ${blueY}\n${host.log()}`
	);
}

async function moveEmitterInEditor(emitter, accepts, beforeY) {
	const { page } = host;
	await page
		.getByRole('tab')
		.filter({ hasText: /^Medias$/ })
		.click();
	const manager = page.getByRole('region', { name: 'Medias', exact: true });
	await manager.getByRole('button', { name: 'Multi-emitter edits', exact: true }).click();
	await manager.getByRole('button', { name: 'Open Particle Editor', exact: true }).click();
	const panel = page.locator('[data-panel-id="particle-editor"]');
	const viewport = panel.getByRole('application', { name: 'Particle 3D viewport' });
	await viewport.locator('[data-preview-installed="true"]').waitFor({ timeout: 15000 });
	await panel
		.locator(`[role="treeitem"][data-tree-node-id="${emitter.node_id}"] .outliner-item-label`)
		.click();
	await panel.getByRole('button', { name: 'Frame selected object (F)', exact: true }).click();
	await viewport.and(page.locator('[data-camera-animating="false"]')).waitFor();
	await viewport.press('w');
	const handle = viewport.locator('[data-particle-handle="translation-Y"]');
	const { x, y, width, height } = await handle.boundingBox();
	const center = [x + width / 2, y + height / 2];
	const { traceRows } = await import('../browser/native-particle-lifecycle.mjs');
	const advances = async () =>
		(await traceRows(traces))
			.flat()
			.flatMap(({ event }) => (event?.Procedure ? [event.Procedure] : []));
	const start = await advances();
	const pool = start.findLast(({ step_ns }) => step_ns > 0)?.storage;
	assert(pool, 'Capture the running GPU pool before the desktop edit');
	await page.mouse.move(...center);
	await page.mouse.down();
	await page.mouse.move(center[0], center[1] - 50, { steps: 12 });
	await page.mouse.up();
	const afterY = await observe(
		'desktop gizmo moves the second live emitter',
		(counts, centerY) => accepts(counts) && centerY < beforeY - 8
	);
	await snapshot();
	const position = child(find(emitter.uuid), 'position').data.param.value.Vec3;
	assert(position[1] > 0.1, JSON.stringify(position));
	const active = (await advances())
		.slice(start.length)
		.filter(({ step_ns, reset }) => step_ns > 0 || reset);
	assert(active.length > 0, 'Observe the pool advancing during the edit');
	assert(
		active.every(({ storage, reset }) => storage === pool && !reset),
		'The desktop edit should preserve the running simulation pool'
	);
	editorMovement = { beforeY, afterY, position, stepsWithoutReset: active.length };
	await set(find(emitter.uuid), 'position', { Vec3: [2, 0, 0] });
}

try {
	token = (await post('session', {})).token;
	const op = async (domain, operation, payload) =>
		(
			await send({
				kind: 'invokeAppOperation',
				namespace: `mapgyver.${domain}`,
				operation,
				payload
			})
		).result.value;
	const media = (payload) => op('media', 'edit', payload);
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
	await set(settings, 'capacity', { Int: saturated ? 256 : 2048 });
	await set(settings, 'point_size', { Float: 10 });
	await set(settings, 'fade', { Float: 0 });
	await set(camera, 'lens_type', { Enum: 'Orthographic' });
	await set(camera, 'position', { Vec3: [0, 0, -6] });
	await set(camera, 'target_position', { Vec3: [0, 0, 0] });
	await set(camera, 'view_height', { Float: 4 });
	async function configureEmitter(uuid, x, color, rate = 360) {
		await set(find(uuid), 'shape', { Enum: 'Plane' });
		await snapshot();
		const emitter = find(uuid);
		await set(emitter, 'position', { Vec3: [x, 0, 0] });
		await set(emitter, 'rotation', { Vec3: [0, 0, 0] });
		await set(emitter, 'plane_size', { Vec2: [0.7, 0.7] });
		await set(emitter, 'rate', { Float: rate });
		await set(emitter, 'speed', { Float: 0 });
		await set(emitter, 'lifetime', { Float: 0.45 });
		await set(emitter, 'birth_color', { Color: color });
	}
	// Match the two halves independently. View handedness need not be the same on every backend.
	const pairs = (first, second) => (counts) =>
		[0, 1].some((half) => counts[half][first] > 200 && counts[1 - half][second] > 200);
	await configureEmitter(firstUuid, -2, red, saturated ? 50000 : 360);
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
	await configureEmitter(secondUuid, 2, green, saturated ? 30 : 360);
	if (saturated) {
		await post('project-save', { path: path.join(directory, 'emitters.mapgyver') });
		const frames = await recordColors(op, reference.channel);
		const visible = frames.slice(30).filter(([red, green]) => red > 20 && green > 4).length;
		await set(find(firstUuid), 'rate', { Float: 30 });
		await set(find(secondUuid), 'rate', { Float: 50000 });
		const reversed = (await recordColors(op, reference.channel))
			.slice(30)
			.filter(([red, green]) => red > 4 && green > 20).length;
		console.log(JSON.stringify({ visible, reversed, sampledFrames: 90 }, null, 2));
		assert(visible >= 75, 'The low-rate emitter should keep emitting while the pool is full');
		assert(reversed >= 75, 'The low-rate emitter should also keep emitting in the first slot');
		await set(settings, 'capacity', { Int: 1 });
		await set(find(firstUuid), 'rate', { Float: 50000 });
		const sharedSlot = await recordColors(op, reference.channel);
		const redFrames = sharedSlot.filter(([red]) => red > 4).length;
		const greenFrames = sharedSlot.filter(([, green]) => green > 4).length;
		console.log(JSON.stringify({ sharedSlot: { redFrames, greenFrames } }, null, 2));
		assert(redFrames >= 25 && greenFrames >= 25, 'Both emitters should get turns with one slot');
		for (const uuid of [firstUuid, secondUuid]) {
			await set(find(uuid), 'lifetime', { Float: 0.1 });
		}
		await set(find(secondUuid), 'rate', { Float: 30 });
		const aligned = await recordColors(op, reference.channel);
		const lowRateFrames = aligned.filter(([, green]) => green > 4).length;
		await set(find(firstUuid), 'rate', { Float: 30 });
		await set(find(secondUuid), 'rate', { Float: 50000 });
		const alignedReversed = await recordColors(op, reference.channel);
		const reversedLowRateFrames = alignedReversed.filter(([red]) => red > 4).length;
		console.log(JSON.stringify({ lowRateFrames, reversedLowRateFrames }, null, 2));
		assert(
			lowRateFrames >= 25,
			'A low-rate emitter should get a turn when space opens on a later tick'
		);
		assert(
			reversedLowRateFrames >= 25,
			'A low-rate emitter in the first slot should also get a turn'
		);
	} else {
		await observe('both emitters running', pairs(0, 1));
		await set(find(secondUuid), 'birth_color', { Color: blue });
		const beforeMove = await observe(
			'second emitter changes with first still running',
			(counts) => pairs(0, 2)(counts) && counts.every(([, green]) => green < 10)
		);
		if (desktop) await moveEmitterInEditor(find(secondUuid), pairs(0, 2), beforeMove);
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
		await send({ kind: 'removeNode', node: find(secondUuid).node_id });
		await observe('removing the second emitter preserves the first stream', (counts) =>
			[0, 1].some((half) => counts[half][1] > 200 && counts[1 - half].every((n) => n === 0))
		);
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
		console.log(JSON.stringify({ samples, editorMovement }, null, 2));
	}
} finally {
	await host.close();
}
