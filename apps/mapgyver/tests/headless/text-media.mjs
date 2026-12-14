// Run with a native or portable GPU preview build and FFmpeg on PATH.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdtemp } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { particleChild } from '../particle-graph.mjs';
import { openInitialScreenHeadless } from './initial-screen-host.mjs';

const directory = await mkdtemp(path.join(tmpdir(), 'mapgyver-text-'));
process.env.MAPGYVER_TEST_BINARY ??= path.resolve(
	'target/debug',
	process.platform === 'win32' ? 'MapGyver.exe' : 'MapGyver'
);
const host = await openInitialScreenHeadless(directory, {
	environment: { MAPGYVER_AUTOMATION_DISABLE_DISPLAY_OUTPUTS: '1' }
});
let token;
async function post(route, body = {}) {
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
const json = async (route, body) => (await post(route, body)).json();
async function intent(request) {
	const ack = await json('intent', request);
	assert(ack.success, JSON.stringify(ack));
	return ack;
}
const graph = async () => (await json('snapshot', { scope: 'wholeGraph' })).nodes;
const edit = async (payload) =>
	(
		await intent({
			kind: 'invokeAppOperation',
			namespace: 'mapgyver.media',
			operation: 'edit',
			payload
		})
	).result.value;
const add = async (parent, node_type) =>
	(await intent({ kind: 'createUserItem', parent, node_type, label: null, initial_params: [] }))
		.created_node;
const write = (node, value) => intent({ kind: 'setParam', node, value, behaviour: 'Append' });

try {
	token = (await json('session')).token;
	const manager = (await graph()).find(({ node_type }) => node_type === 'mapgyver.media.manager');
	const { uuid: media } = await add(manager.node_id, 'mapgyver.media.text');
	const catalog = async () => (await edit({ kind: 'InspectManager' })).snapshot.media;
	const main = async () => (await catalog()).find(({ id }) => id === media).channels[0];
	const { reference } = await main();
	const source = async () => (await main()).definition.source;
	assert.deepEqual(await source(), {
		kind: 'Text',
		text: 'MapGyver',
		size: 20,
		rgba: [1, 1, 1, 1]
	});
	const extent = { width: 320, height: 180 };
	await edit({ kind: 'ConfigureMediaResolution', media, size: { kind: 'Fixed', extent } });

	async function frame(matches, kind = 'Channel', target = reference) {
		let after = null;
		let rendered = 0;
		const deadline = Date.now() + (target === reference ? 15000 : 100000);
		do {
			const response = await post('browser-preview', {
				source: JSON.stringify({ kind, reference: target }),
				quality: 'high',
				after
			});
			if (response.status === 200) {
				rendered++;
				after = response.headers.get('etag');
				const delivered = JSON.parse(response.headers.get('x-gc-preview-extent'));
				assert.deepEqual(delivered, extent);
				const result = spawnSync(
					process.env.MAPGYVER_TEST_FFMPEG ?? 'ffmpeg',
					[
						'-v',
						'error',
						'-i',
						'pipe:0',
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
				assert.ifError(result.error);
				assert.equal(result.status, 0, String(result.stderr));
				if (matches(result.stdout)) return;
			}
			await delay(60);
		} while (Date.now() < deadline);
		assert.fail(
			`No matching ${kind} preview for ${target.media} in ${rendered} frames\n${host.log()}`
		);
	}
	const pixels = (bytes, matches) => {
		const counts = [0, 0];
		for (let index = 0; index < bytes.length; index += 3) {
			const [r, g, b] = bytes.subarray(index, index + 3);
			if (matches(r, g, b)) counts[Number(index >= bytes.length / 2)]++;
		}
		return counts;
	};
	await frame((bytes) => pixels(bytes, (r, g, b) => Math.min(r, g, b) > 160).some((n) => n > 40));
	await frame((bytes) => {
		const topRow = bytes.subarray(0, extent.width * 3);
		return Math.min(...topRow) > 25 && Math.max(...topRow) - Math.min(...topRow) > 8;
	}, 'ChannelTransparency');

	const nodes = await graph();
	const channel = nodes.find(({ uuid }) => uuid === reference.channel);
	const parameters = nodes.find(
		({ node_id, decl_id }) => channel.children.includes(node_id) && decl_id === 'parameters'
	);
	const field = (name) =>
		nodes.find(
			({ node_id, decl_id }) =>
				parameters.children.includes(node_id) && decl_id === `parameters/${name}`
		).node_id;
	await write(field('text_content'), { Str: '' });
	await frame((bytes) => bytes.every((value) => value < 8));
	await write(field('text_content'), { Str: 'TOP\nBOTTOM' });
	const whiteCount = (bytes) =>
		pixels(bytes, (r, g, b) => Math.min(r, g, b) > 160).reduce((a, b) => a + b);
	let initialInk;
	await frame((bytes) => (initialInk = whiteCount(bytes)) > 80);
	await write(field('text_size'), { Float: 25 });
	await frame((bytes) => whiteCount(bytes) > initialInk * 1.25);
	await write(field('rgba'), { Color: [0, 1, 0, 1] });
	const green = (r, g, b) => g > 120 && g > Math.max(r, b) + 32;
	const greenLines = (bytes) => pixels(bytes, green).every((n) => n > 40);
	await frame(greenLines);
	await intent({ kind: 'undo' });
	assert.deepEqual((await source()).rgba, [1, 1, 1, 1]);
	await intent({ kind: 'redo' });
	assert.deepEqual((await source()).rgba, [0, 1, 0, 1]);
	await assert.rejects(write(field('text_content'), { Str: 'a'.repeat(65) }), /printable ASCII/);
	assert.equal((await source()).text, 'TOP\nBOTTOM');

	const effects = nodes.find(
		({ node_id, decl_id }) => channel.children.includes(node_id) && decl_id === 'text_effects'
	);
	const child = (graph, parent, name) => {
		const result = graph.find(
			({ node_id, decl_id }) => parent.children.includes(node_id) && decl_id === name
		);
		assert(result, name);
		return result;
	};
	const addEffect = async (type, control) => {
		const effect = await add(effects.node_id, 'mapgyver.media.text_effect.' + type);
		const latest = await graph();
		const owner = latest.find(({ uuid }) => uuid === effect.uuid);
		const field = (name) => child(latest, owner, name);
		const set = (name, value) => write(field(name).node_id, value);
		assert.deepEqual(
			latest
				.filter(({ node_id }) => owner.children.includes(node_id))
				.map(({ decl_id }) => decl_id)
				.sort(),
			['unit', 'start', 'end', 'fade', control].sort()
		);
		assert.deepEqual(field('unit').data.param.value, { Enum: 'Character' });
		for (const [key, expected] of [
			['start', 0],
			['end', 1],
			['fade', 0]
		]) {
			const param = field(key).data.param;
			assert.deepEqual(param.value, { Float: expected });
			assert.deepEqual(param.constraints.range, { kind: 'uniform', min: 0, max: 1 });
		}
		const enable = (enabled) =>
			intent({ kind: 'patchMeta', node: owner.node_id, patch: { enabled } });
		return { uuid: effect.uuid, field, set, enable };
	};
	const position = await addEffect('position', 'position_offset');
	function lineInk(bytes, lower) {
		let count = 0;
		let columns = 0;
		let peak = 0;
		let firstRow = Infinity;
		let lastRow = -1;
		const pixels = bytes.length / 3;
		const previewWidth = Math.round(Math.sqrt((pixels * extent.width) / extent.height));
		const start = lower ? pixels / 2 : 0;
		const end = lower ? pixels : pixels / 2;
		for (let pixel = start; pixel < end; pixel++) {
			const index = pixel * 3;
			if (green(bytes[index], bytes[index + 1], bytes[index + 2])) {
				count++;
				columns += ((pixel % previewWidth) * extent.width) / previewWidth;
				peak = Math.max(peak, bytes[index + 1]);
				const row = Math.floor(pixel / previewWidth);
				firstRow = Math.min(row, firstRow);
				lastRow = Math.max(row, lastRow);
			}
		}
		return { count, center: columns / count, peak, height: lastRow - firstRow + 1 };
	}
	let originalWord;
	await frame((bytes) => {
		originalWord = lineInk(bytes, true);
		return originalWord.count > 40;
	});
	await write(field('text_h_anchor'), { Enum: 'Left' });
	await frame((bytes) => lineInk(bytes, true).center < originalWord.center - 50);
	await write(field('text_v_anchor'), { Enum: 'Bottom' });
	await frame(
		(bytes) => lineInk(bytes, false).count === 0 && lineInk(bytes, true).count > originalWord.count
	);
	await write(field('text_v_anchor'), { Enum: 'Middle' });
	await write(field('text_h_anchor'), { Enum: 'Center' });
	await write(field('text_position_offset'), { Vec2: [20, 0] });
	await frame((bytes) => lineInk(bytes, true).center > originalWord.center + 15);
	await write(field('text_position_offset'), { Vec2: [0, 0] });
	await frame((bytes) => Math.abs(lineInk(bytes, true).center - originalWord.center) < 3);

	await position.set('unit', { Enum: 'Word' });
	await position.set('start', { Float: 0.5 });
	await position.set('position_offset', { Vec2: [35, 0] });
	await frame((bytes) => lineInk(bytes, true).center > originalWord.center + 25);

	const color = await addEffect('color', 'color');
	await color.set('unit', { Enum: 'Word' });
	await color.set('end', { Float: 0.5 });
	await color.set('color', { Color: [1, 0, 0, 1] });
	const red = (r, g, b) => r > 120 && r > Math.max(g, b) + 32;
	const blue = (r, g, b) => b > 120 && b > Math.max(r, g) + 32;
	await frame((bytes) => pixels(bytes, red)[0] > 40 && pixels(bytes, green)[1] > 40);

	const gradient = await addEffect('gradient', 'gradient');
	await gradient.set('unit', { Enum: 'Word' });
	const gradientNode = gradient.field('gradient');
	assert.equal(gradientNode.node_type, 'gradient');
	const stopsGraph = await graph();
	const stops = stopsGraph.filter(({ node_id }) => gradientNode.children.includes(node_id));
	assert.equal(stops.length, 2);
	await write(child(stopsGraph, stops[0], 'color').node_id, { Color: [1, 0, 0, 1] });
	await write(child(stopsGraph, stops[1], 'color').node_id, { Color: [0, 0, 1, 1] });
	await frame((bytes) => pixels(bytes, red)[0] > 40 && pixels(bytes, blue)[1] > 40);
	await write(child(stopsGraph, stops[0], 'color').node_id, { Color: [0, 1, 0, 1] });
	await frame((bytes) => pixels(bytes, green)[0] > 40 && pixels(bytes, blue)[1] > 40);
	await intent({ kind: 'undo' });
	await frame((bytes) => pixels(bytes, red)[0] > 40 && pixels(bytes, blue)[1] > 40);
	await gradient.enable(false);
	await color.enable(false);

	const character = await addEffect('character_offset', 'character_offset');
	await character.set('end', { Float: 0.3 });
	const shiftInk = (bytes) => pixels(bytes, green)[0];
	let unshifted;
	await frame((bytes) => greenLines(bytes) && (unshifted = shiftInk(bytes)) > 40);
	await character.set('character_offset', { Int: 1 });
	await frame((bytes) => Math.abs(shiftInk(bytes) - unshifted) > 10);
	await character.enable(false);
	await frame((bytes) => shiftInk(bytes) === unshifted);

	const rotation = await addEffect('rotation', 'rotation');
	await rotation.set('unit', { Enum: 'Word' });
	await rotation.set('end', { Float: 0.5 });
	let unrotated;
	await frame((bytes) => (unrotated = lineInk(bytes, false).height) > 10);
	await rotation.set('rotation', { Float: 90 });
	await frame((bytes) => lineInk(bytes, false).height > unrotated * 1.3);
	await rotation.enable(false);

	const opacity = await addEffect('opacity', 'opacity');
	await opacity.set('unit', { Enum: 'Word' });
	await opacity.set('start', { Float: 0.5 });
	await opacity.set('opacity', { Float: 0 });
	const cutWord = (bytes) => lineInk(bytes, false).count > 40 && lineInk(bytes, true).count === 0;
	await frame(cutWord);
	await opacity.set('start', { Float: 0.66 });
	await opacity.set('fade', { Float: 1 });
	const fadedWord = (bytes) => {
		const upper = lineInk(bytes, false);
		const lower = lineInk(bytes, true);
		return upper.peak > 230 && lower.count > 40 && lower.peak >= 130 && lower.peak < 220;
	};
	await frame(fadedWord);

	const particles = await edit({ kind: 'CreateMedia', media_kind: 'ParticleSystem', label: null });
	const latest = await graph();
	const particleMedia = latest.find(({ uuid }) => uuid === particles.reference.media);
	const scene = latest.find(
		({ node_id, decl_id }) =>
			particleMedia.children.includes(node_id) && decl_id === 'particle_scene'
	);
	const { uuid: definition } = await add(scene.node_id, 'mapgyver.particle.behavior_definition');
	const starter = async () => {
		const latest = await graph();
		const owner = latest.find(({ uuid }) => uuid === definition);
		return latest.find(
			({ node_id, decl_id }) => owner.children.includes(node_id) && decl_id === 'source'
		).data.param.value.Str;
	};
	const code = await starter();
	assert.match(code, /\/\/ Force runs[\s\S]*vec3 force\([\s\S]*sin\(phase\)/);
	assert.match(code, /\/\/ Select Spawn[\s\S]*void spawn\([\s\S]*p\.position \+=/);
	const withDefinition = await graph();
	const emitter = particleChild(withDefinition, scene, 'emitter');
	const settings = particleChild(withDefinition, scene, 'particles');
	const hook = particleChild(
		withDefinition,
		withDefinition.find(({ uuid }) => uuid === definition),
		'hook'
	);
	await write(particleChild(withDefinition, emitter, 'birth_color').node_id, {
		Color: [1, 1, 1, 1]
	});
	await write(particleChild(withDefinition, emitter, 'rate').node_id, { Float: 45 });
	await write(particleChild(withDefinition, settings, 'point_size').node_id, { Float: 32 });
	await write(particleChild(withDefinition, settings, 'blend_mode').node_id, { Enum: 'Alpha' });
	await edit({
		kind: 'ConfigureMediaResolution',
		media: particles.reference.media,
		size: { kind: 'Fixed', extent }
	});
	await write(hook.node_id, { Enum: 'Spawn' });
	await frame(
		(bytes) => pixels(bytes, (r, g, b) => Math.min(r, g, b) > 130).some((n) => n > 20),
		'Channel',
		particles.reference
	);
	await edit({ kind: 'InstantiateParticleBehavior', definition });
	await frame(
		(bytes) => pixels(bytes, (r, g, b) => b > 110 && b > r + 30 && g > r + 20).some((n) => n > 20),
		'ChannelTransparency',
		particles.reference
	);

	const saved = path.join(directory, 'text.mapgyver');
	await write(field('text_h_anchor'), { Enum: 'Right' });
	await write(field('text_position_offset'), { Vec2: [-15, 0] });
	await json('project-save', { path: saved });
	await json('project-load', { path: saved });
	assert.deepEqual(await source(), {
		kind: 'Text',
		text: 'TOP\nBOTTOM',
		size: 25,
		rgba: [0, 1, 0, 1]
	});
	assert.equal(await starter(), code);
	const reloaded = await graph();
	for (const effect of [position, color, gradient, character, rotation, opacity]) {
		assert(reloaded.some(({ uuid }) => uuid === effect.uuid));
	}
	assert.deepEqual(
		reloaded.find(({ uuid }) => uuid === opacity.field('fade').uuid).data.param.value,
		{ Float: 1 }
	);
	const reloadedChannel = reloaded.find(({ uuid }) => uuid === reference.channel);
	const reloadedParams = reloaded.find(
		({ node_id, decl_id }) => reloadedChannel.children.includes(node_id) && decl_id === 'parameters'
	);
	const reloadedField = (name) =>
		reloaded.find(
			({ node_id, decl_id }) =>
				reloadedParams.children.includes(node_id) && decl_id === `parameters/${name}`
		).data.param.value;
	assert.deepEqual(reloadedField('text_h_anchor'), { Enum: 'Right' });
	assert.deepEqual(reloadedField('text_position_offset'), { Vec2: [-15, 0] });
	await frame(fadedWord);
	console.log(
		'Text anchors and six scoped effects render and reload. The GLSL starter tinted live particles and persisted.'
	);
} finally {
	await host.close();
}
