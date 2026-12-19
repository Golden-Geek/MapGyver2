import assert from 'node:assert/strict';
import { createHash, randomUUID } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { mkdir, readdir, readFile, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { extensionCard, extensionDetails, openNativeEditor } from './native-editor.mjs';
import { recordedSources, screenRecording } from './particle-screen-recording.mjs';

const [archive, output] = process.argv.slice(2);
assert(archive && output, 'Pass the Trail Field archive and a fresh evidence directory');
const directory = path.resolve(output);
await mkdir(directory);
const packageId = 'studio.trail-field';
const fieldExtent = { width: 1920, height: 1080 };
const resizedExtent = { width: 1281, height: 721 };
const traces = path.join(directory, 'traces');
const native = await openNativeEditor({
	launchArguments: ['--install-extension', path.resolve(archive)],
	environment: {
		MAPGYVER_NATIVE_DIAGNOSTICS: traces,
		MAPGYVER_GPU_PASSES: '1',
		MAPGYVER_WEB_PROFILE_ROOT: path.join(directory, 'web-profiles'),
		MAPGYVER_WEB_DIAGNOSTICS: '1'
	}
});
const { page } = native;
const errors = [];
page.on('pageerror', (error) => errors.push(String(error)));
let token;

async function request(route, payload) {
	const response = await fetch(`${native.base}/api/ui/${route}`, {
		method: 'POST',
		headers: { 'Content-Type': 'application/json', ...(token && { Authorization: `Bearer ${token}` }) },
		body: JSON.stringify(payload),
		signal: AbortSignal.timeout(6000)
	});
	assert(response.ok, `${route} ${response.status} ${response.ok ? '' : await response.text()}`);
	return response;
}
const post = async (route, payload) => (await request(route, payload)).json();
async function apply(value, success = true) {
	const ack = await post('intent', value);
	assert.equal(ack.success, success, JSON.stringify(ack));
	return ack;
}
const intent = async (value, success = true) => (await apply(value, success)).result?.value;
const media = (payload, success = true) => intent({
	kind: 'invokeAppOperation', namespace: 'mapgyver.media', operation: 'edit', payload
}, success);
const preset = (payload) => intent({
	kind: 'invokeAppOperation', namespace: 'golden.presets', operation: 'edit', payload
});
const set = (node, value) => intent({ kind: 'setParam', node: node.node_id, value, behaviour: 'Append' });
const child = (nodes, parent, decl) => nodes.find((node) => parent.children.includes(node.node_id) && node.decl_id === decl);
const extensionSettings = (nodes, owner) => child(nodes, child(nodes, owner, 'parameters'), 'extension_settings');
const graph = () => post('snapshot', { scope: 'wholeGraph' });
const node = async (uuid) => (await graph()).nodes.find((entry) => entry.uuid === uuid);
async function waitForGraph(label, condition) {
	const deadline = Date.now() + 8000;
	do {
		const snapshot = await graph();
		if (condition(snapshot)) return;
		await delay(60);
	} while (Date.now() < deadline);
	assert.fail(label);
}
const add = async (parent, nodeType, params = []) => (await apply({
	kind: 'createUserItem', parent: parent.node_id, node_type: nodeType,
	initial_params: params.map(([decl_id, value]) => ({ decl_id, value }))
})).created_node;
const ref = (uuid) => ({ Reference: { uuid } });

async function preview(reference, label, positions, accept) {
	return previewSource({ kind: 'Channel', reference }, label, positions, accept);
}

async function previewSource(source, label, positions, accept) {
	let rgb;
	const deadline = Date.now() + 15000;
	const thumbnail = typeof source === 'string';
	while (Date.now() < deadline) {
		const result = await request('browser-preview', {
			source: thumbnail ? source : JSON.stringify(source), quality: thumbnail ? 'low' : 'high', refresh: !thumbnail
		});
		if (result.status === 200) {
			const image = Buffer.from(await result.arrayBuffer());
			rgb = await page.evaluate(async ({ image, positions }) => {
				const bitmap = await createImageBitmap(new Blob([new Uint8Array(image)], { type: 'image/jpeg' }));
				const canvas = new OffscreenCanvas(bitmap.width, bitmap.height);
				const context = canvas.getContext('2d');
				context.drawImage(bitmap, 0, 0);
				bitmap.close();
				return positions.map(([x, y]) =>
					Array.from(context.getImageData(Math.floor(x * canvas.width), Math.floor(y * canvas.height), 1, 1).data).slice(0, 3));
			}, { image: Array.from(image), positions });
			const digest = createHash('sha256').update(image).digest('hex');
			if (accept(rgb, digest)) return { label, rgb, digest };
		}
		await delay(60);
	}
	assert.fail(`${label}: last samples ${JSON.stringify(rgb)}\n${native.log()}`);
}

const dark = ([r, g, b]) => Math.max(r, g, b) < 9;
const red = ([r, g, b]) => r > 240 && g < 15 && b < 15;
const blue = ([r, g, b]) => b > 240 && g < 15 && r < 15;
const stripe = Array.from({ length: 60 }, (_, i) => [(i + 2) / 64, 21 / 72]);
const dialog = page.getByRole('dialog', { name: 'Extensions', exact: true });
const button = (name) => dialog.getByRole('button', { name, exact: true });
async function openManager(status) {
	await page.getByRole('button', { name: 'Open File menu' }).click();
	await page.getByRole('menuitem', { name: 'Manage Extensions…' }).click();
	await extensionCard(dialog, packageId).getByText(status, { exact: true }).waitFor();
	await extensionDetails(dialog, packageId).click();
}

async function openField(reference) {
	await page.getByRole('tab').filter({ hasText: /^Medias$/ }).click();
	const owner = await node(reference.media);
	const tree = page.getByRole('region', { name: 'Medias', exact: true });
	await tree.locator(`[data-tree-node-id="${owner.node_id}"]`)
		.getByRole('button', { name: 'Open Trail Field', exact: true }).click();
	const canvas = page.locator('[data-extension-viewport-canvas]:visible');
	await canvas.waitFor();
	await page.getByRole('status', { name: 'Extension viewport status' }).filter({ hasText: 'Brush Mode and Brush Size' }).waitFor();
	return canvas;
}

async function checkEditorUnderlay() {
	const viewport = page.getByRole('application', { name: 'Trail Field viewport' });
	const preview = viewport.locator('.native-preview[data-preview-state="available"][data-preview-installed="true"]');
	await preview.waitFor();
	const bounds = await preview.boundingBox();
	assert(bounds && bounds.width > 40 && bounds.height > 40);
	const image = await page.screenshot({
		omitBackground: true,
		clip: { x: Math.floor(bounds.x + bounds.width / 2), y: Math.floor(bounds.y + bounds.height * 0.6), width: 1, height: 1 }
	});
	const alpha = await page.evaluate(async (png) => {
		const bitmap = await createImageBitmap(new Blob([new Uint8Array(png)], { type: 'image/png' }));
		const context = new OffscreenCanvas(1, 1).getContext('2d');
		context.drawImage(bitmap, 0, 0);
		bitmap.close();
		return context.getImageData(0, 0, 1, 1).data[3];
	}, Array.from(image));
	assert.equal(alpha, 0, 'WebView must leave the installed native preview visible through the dock group');
	return { label: 'editor exposes the native trail underlay', alpha };
}

async function pointerCheck(reference, otherField, settings, decay) {
	await set(decay, { Float: 0 });
	const start = await graph();
	const canvas = await openField(reference);
	const box = await canvas.boundingBox();
	assert(box && box.width > 40);
	const cdp = await page.context().newCDPSession(page);
	const y = 0.8;
	const pen = (type, x, force, buttons) => cdp.send('Input.dispatchMouseEvent', {
		type, x: box.x + box.width * x, y: box.y + box.height * y,
		button: type === 'mouseMoved' ? 'none' : 'left', buttons, clickCount: 1, pointerType: 'pen', force
	});
	const seen = [];
	await pen('mousePressed', 0.42, 0.25, 1);
	await canvas.locator('.overlay').waitFor();
	seen.push(await preview(reference, 'pen force at first position', [[0.42, y]],
		([[r, g, b]]) => r > 100 && r < 170 && g < 15 && b < 15));
	await delay(950);
	seen.push(await preview(reference, 'stationary pen remains active', [[0.42, y]],
		([[r, g, b]]) => r > 100 && r < 170 && g < 15 && b < 15));
	seen.push(await preview(otherField, 'pen does not transfer to another field', [[0.42, y]], ([rgb]) => dark(rgb)));
	await pen('mouseMoved', 0.72, 0.8, 1);
	seen.push(await preview(reference, 'new position and higher force replace the live input', [[0.42, y], [0.72, y]],
		([before, [r, g, b]]) => dark(before) && r > 210 && g < 15 && b < 15));
	await page.keyboard.press('Escape');
	await canvas.locator('.overlay').waitFor({ state: 'hidden' });
	await pen('mouseReleased', 0.72, 0, 0);
	seen.push(await preview(reference, 'Escape retires the captured pen', [[0.72, y]], ([rgb]) => dark(rgb)));
	assert.equal((await graph()).history.undo_len, start.history.undo_len);
	await pen('mousePressed', 0.42, 0.7, 1);
	await canvas.locator('.overlay').waitFor();
	const tab = page.locator(`[data-panel-type="extension-view"][data-content-panel-id$=":${settings.uuid}"]`);
	await tab.getByRole('button', { name: 'Close panel' }).focus();
	await page.keyboard.press('Enter');
	await tab.waitFor({ state: 'detached' });
	await pen('mouseReleased', 0.42, 0, 0);
	seen.push(await preview(reference, 'closed editor leaves no live input', [[0.42, y]], ([rgb]) => dark(rgb)));
	assert.equal((await graph()).history.undo_len, start.history.undo_len);
	await set(decay, { Float: 0.94 });
	return seen;
}

async function brushCheck(reference, mode, size, decay) {
	await set(decay, { Float: 1 });
	await set(size, { Float: 0.02 });
	const canvas = await openField(reference);
	const box = await canvas.boundingBox();
	assert(box && box.width > 40);
	const [x, y] = [0.2, 0.82];
	const sample = [[x, y], [x + 0.025, y]];
	await page.mouse.move(box.x + x * box.width, box.y + y * box.height);
	await page.mouse.down();
	try {
		const narrow = await preview(reference, 'narrow Brush Size affects the rendered mark', sample,
			([center, edge]) => red(center) && dark(edge));
		await set(size, { Float: 0.2 });
		const wide = await preview(reference, 'wider Brush Size reaches the adjacent sample', sample,
			([center, edge]) => red(center) && red(edge));
		await set(mode, { Enum: 'Erase' });
		const erased = await preview(reference, 'Erase Brush Mode removes the rendered mark', sample,
			(rgb) => rgb.every(dark));
		return [narrow, wide, erased];
	} finally {
		await page.mouse.up();
		await set(mode, { Enum: 'Attract' });
		await set(size, { Float: 8 / 72 });
		await set(decay, { Float: 0.94 });
	}
}

async function thumbnailCheck(reference, composition, solid, decay) {
	await set(decay, { Float: 1 });
	const canvas = await openField(reference);
	const box = await canvas.boundingBox();
	assert(box && box.width > 40);
	const cdp = await page.context().newCDPSession(page);
	const [x, y] = [0.72, 0.8];
	const input = { x: box.x + box.width * x, y: box.y + box.height * y, button: 'left', clickCount: 1, pointerType: 'pen' };
	await cdp.send('Input.dispatchMouseEvent', { ...input, type: 'mousePressed', buttons: 1, force: 0.9 });
	const mark = ([r, g, b]) => r > 216 && g < 20 && b < 20;
	await preview(reference, 'stamp a persistent trail below the automatic brush', [[x, y]], ([rgb]) => mark(rgb));
	await cdp.send('Input.dispatchMouseEvent', { ...input, type: 'mouseReleased', buttons: 0, force: 0 });
	await canvas.locator('.overlay').waitFor({ state: 'hidden' });
	const { reference: web } = await media({ kind: 'CreateMedia', media_kind: 'Web', label: 'Trail Field texture receiver' });
	await media({ kind: 'ConfigureMediaResolution', media: web.media, size: { kind: 'Fixed', extent: { width: 96, height: 64 } } });
	const bind = (texture) => media({
		kind: 'ConfigureChannel', reference: web,
		source: { kind: 'Web', texture, input: { kind: 'LocalHtml', file: {
			kind: 'absolute', path: fileURLToPath(new URL('../fixtures/web/texture.html', import.meta.url))
		} } }
	});
	await bind(reference.channel);
	await preview(web, 'Web texture receives the automatic brush', stripe,
		(rgb) => rgb.some(([r, g, b]) => r > 216 && g < 24 && b < 60));
	const bridged = await preview(web, 'Web texture retains the pen mark from the live field', [[x, y]],
		([[r, g, b]]) => r > 216 && g < 24 && b < 60);
	const direct = `media-thumbnail:trail-field:${JSON.stringify({ kind: 'Channel', reference })}`;
	const nested = `matrix-thumbnail:trail-field:${JSON.stringify({ kind: 'Channel', reference: composition })}`;
	const timed = `sequence-thumbnail:trail-field:2000000000:${JSON.stringify({ kind: 'Channel', reference })}`;
	const frame = await previewSource(direct, 'media thumbnail samples the existing field after the pen is released', [[x, y]], ([rgb]) => mark(rgb));
	const both = await previewSource(nested, 'Composition thumbnail samples the existing field twice', [[x * 0.5, y], [0.5 + x * 0.5, y]],
		(rgb) => rgb.every(mark));
	const film = await previewSource(timed, 'timed thumbnail of a live field uses the current simulation', [[x, y]], ([rgb]) => mark(rgb));
	await set(decay, { Float: 0 });
	await preview(reference, 'live field clears the persistent pen mark', [[x, y]], ([rgb]) => dark(rgb));
	const frozen = await previewSource(direct, 'thumbnail stays on its first live frame', [[x, y]], ([rgb], digest) => mark(rgb) && digest === frame.digest);
	await delay(2600);
	const fresh = await previewSource(direct, 'new thumbnail lease samples the updated field', [[x, y]],
		([rgb], digest) => dark(rgb) && digest !== frame.digest);
	const cleared = await preview(web, 'Web texture reflects the cleared live field', [[x, y]],
		([[r, g, b]]) => g < 32 && (r < 16 || b > 110));
	await bind(solid.channel);
	const rebound = await preview(web, 'Web texture switches from the live field to a solid source', [[0.5, 0.5]],
		([[r, g, b]]) => g > 240 && r < 15 && b < 15);
	await bind(null);
	const unbound = await preview(web, 'unbinding the Web texture clears the canvas', [[0.5, 0.5]],
		([[r, g, b]]) => r > 225 && b > 225 && g < 25);
	await set(decay, { Float: 0.94 });
	return [frame, both, film, bridged, frozen, fresh, cleared, rebound, unbound];
}

async function sequenceCheck(reference, tint) {
	const capture = async (value) => {
		await set(tint, { Color: value });
		const { membership } = await preset({ kind: 'addMember', source: tint.uuid, destination: { kind: 'newGroup', label: 'Trail Color' } });
		const children = (await graph()).nodes;
		const group = children.find((entry) => entry.uuid === membership.group);
		const authored = await add(child(children, group, 'presets'), 'preset');
		const result = await preset({ kind: 'capture', preset: authored.uuid, mode: { kind: 'includeAll' } });
		assert.equal(result.written, 1, 'the preset contains only Tint');
		return authored.uuid;
	};
	const base = await capture([0, 0, 0, 1]);
	const warm = await capture([1, 0, 0, 1]);
	const cool = await capture([0, 1, 0, 1]);
	await set(tint, { Color: [0, 0, 1, 1] });
	const { reference: sequence } = await media({ kind: 'CreateMedia', media_kind: 'Sequence', label: 'Trail color cues' });
	await media({ kind: 'ConfigureMediaResolution', media: sequence.media, size: { kind: 'Fixed', extent: { width: 128, height: 72 } } });
	const owner = await node(sequence.media);
	const timeline = child((await graph()).nodes, owner, 'timeline');
	const group = await add(timeline, 'golden.timeline.group');
	const layer = await add(group, 'mapgyver.sequence.media_layer');
	const presets = await add(group, 'mapgyver.sequence.golden_preset_layer', [['base_preset', ref(base)]]);
	await media({ kind: 'DropSequenceSource', layer: layer.uuid, source: reference.channel, start_ms: 0, copy: false });
	const mediaLayer = await node(layer.uuid);
	const block = (await graph()).nodes.find((entry) => entry.node_id === mediaLayer.children.at(-1));
	await media({
		kind: 'SetSequenceBlockTiming', block: block.uuid,
		start_ms: null, length_ms: 5000, offset_ms: null, fade_in_ms: null, fade_out_ms: null
	});
	for (const [cue, time] of [[warm, 500], [cool, 2000]]) {
		await add(presets, 'mapgyver.sequence.golden_preset_block', [
			['preset', ref(cue)], ['timing/start_ms', { Float: time }], ['timing/length_ms', { Float: 2000 }],
			['timing/fade_in_ms', { Float: 500 }], ['timing/fade_out_ms', { Float: 500 }]
		]);
	}
	const position = child((await graph()).nodes, timeline, 'position_ms');
	const at = async (time, label, check) => {
		await set(position, { Float: time });
		return preview(sequence, label, [[0.5, 0.85]], ([rgb]) => check(rgb));
	};
	const green = ([r, g, b]) => g > 240 && r < 15 && b < 15;
	const blend = ([r, g, b]) => r > 160 && r < 211 && g > 160 && g < 211 && b < 16;
	const seen = [
		await at(0, 'Sequence field starts with its base preset', dark),
		await at(1500, 'Sequence field takes the first Tint preset', red),
		await at(2250, 'overlapping field presets interpolate the two tints', blend),
		await at(3000, 'Sequence field takes the second Tint preset', green),
		await at(4250, 'Sequence field restores the base preset', dark),
		await at(2250, 'backward scrub recomputes overlapping field presets', blend),
		await preview(reference, 'the standalone field keeps its authored Tint', [[0.5, 0.85]], ([rgb]) => blue(rgb)),
	];
	const transport = (await graph()).nodes;
	await set(position, { Float: 2750 });
	await set(child(transport, timeline, 'play'), { Trigger: [] });
	try {
		seen.push(await preview(sequence, 'playback applies the second preset', [[0.5, 0.85]], ([rgb]) => green(rgb)));
		const beforeReload = (await node(position.uuid)).data.param.value.Float;
		await page.reload();
		seen.push(await preview(sequence, 'playback returns to the base preset', [[0.5, 0.85]], ([rgb]) => dark(rgb)));
		const afterReload = (await node(position.uuid)).data.param.value.Float;
		assert(afterReload >= 3900 && afterReload > beforeReload);
		seen.push({ label: 'Sequence transport survives workbench reload', beforeReload, afterReload });
	} finally {
		await set(child(transport, timeline, 'pause'), { Trigger: [] });
	}
	assert.deepEqual((await node(tint.uuid)).data.param.value, { Color: [0, 0, 1, 1] });
	return seen;
}

async function sharedOutputCheck(reference, composition) {
	const screens = (payload) => intent({ kind: 'invokeAppOperation', namespace: 'mapgyver.screens', operation: 'edit', payload });
	const { snapshot: { screens: [screen] } } = await screens({ kind: 'InspectManager' });
	const [surface] = screen.surfaces;
	const screenExtent = { width: 640, height: 360 };
	const takeExtent = { width: 320, height: 180 };
	await screens({
		kind: 'ConfigureScreen', screen: screen.id,
		definition: {
			...screen.definition, enabled: true, anti_aliasing: 'Raw',
			target: { kind: 'Spout', sender: 'MapGyver Trail Field ' + randomUUID(), extent: screenExtent },
			frame_rate: { kind: 'Explicit', fps: 60 }
		}
	});
	await screens({
		kind: 'ConfigureSurface', reference: surface.reference,
		definition: {
			...surface.definition, source: composition,
			quad: { corners: [{ x: 0.05, y: 0.1 }, { x: 0.95, y: 0.1 }, { x: 0.95, y: 0.9 }, { x: 0.05, y: 0.9 }] }
		}
	});
	let nodes;
	const recording = await screenRecording({
		post, intent: apply, screen, directory, extent: takeExtent,
		refresh: async () => { nodes = (await graph()).nodes; },
		find: (uuid) => nodes.find((entry) => entry.uuid === uuid),
		set: (parent, decl, value) => set(child(nodes, parent, decl), value)
	});
	const tab = (label) => page.getByRole('tab').filter({ hasText: new RegExp(`^${label}$`) });
	await tab('Medias').click();
	const selected = await node(reference.media);
	await page.getByRole('region', { name: 'Medias', exact: true })
		.locator(`[data-tree-node-id="${selected.node_id}"]`).getByRole('button', { name: selected.meta.label, exact: true }).click();
	await tab('Media Preview').click();
	const installed = page.locator('[data-panel-id="media-preview"] .native-preview[data-preview-installed="true"]').first();
	await installed.waitFor({ timeout: 15000 });
	await recording.start();
	const mapped = { kind: 'Screen', screen: screen.id };
	const sample = stripe.map(([x, y]) => [0.05 + x * 0.45, 0.1 + y * 0.8]);
	const bright = (rgb) => rgb.some(([r]) => r > 110) && rgb.some(dark);
	const before = await previewSource(mapped, 'mapped Screen before workbench reload', sample, bright);
	await delay(400);
	const beforeReload = (await recording.status()).frames;
	await page.reload();
	await installed.waitFor({ timeout: 15000 });
	const after = await previewSource(mapped, 'mapped Screen after workbench reload', sample,
		(rgb, digest) => digest !== before.digest && bright(rgb));
	const afterReload = (await recording.status()).frames;
	await delay(850);
	const saved = await recording.stop();
	const recorder = (await intent({ kind: 'invokeAppOperation', namespace: 'mapgyver.recorder', operation: 'inspect', payload: null })).recorder;
	const recorderGraph = (await graph()).nodes;
	const realtime = child(recorderGraph, recorderGraph.find(({ uuid }) => uuid === recorder), 'realtime');
	await set(realtime, { Bool: false });
	await intent({ kind: 'invokeAppOperation', namespace: 'mapgyver.recorder', operation: 'edit', payload: { kind: 'start', recorder } });
	const deadline = Date.now() + 10000;
	let offline = await recording.status();
	while (offline.phase !== 'failed' && Date.now() < deadline) {
		assert.notEqual(offline.phase, 'recording', 'Frame Perfect must never start a second field simulation');
		await delay(50);
		offline = await recording.status();
	}
	assert.equal(offline.phase, 'failed');
	assert.match(offline.message, /live GPU field that needs Realtime recording/);
	await set(realtime, { Bool: true });
	return { saved, screenExtent, takeExtent, before, after, beforeReload, afterReload, framePerfect: offline.message };
}

const tokenKey = ({ device, serial }) => `${device.runtime}/${device.generation}/${serial}`;

async function sharedOutputReceipt({ saved, screenExtent, takeExtent, before, after, beforeReload, afterReload, framePerfect }) {
	const { frameTimeline, ...manifest } = JSON.parse(await readFile(path.join(saved.folder, 'take.json'), 'utf8'));
	assert.deepEqual(manifest.resolution, [takeExtent.width, takeExtent.height]);
	assert.equal(manifest.tracks[0].source.kind, 'Screen');
	assert(manifest.frameCount >= 30);
	const logs = await Promise.all((await readdir(traces)).filter((name) => name.endsWith('.jsonl')).map(async (name) =>
		(await readFile(path.join(traces, name), 'utf8')).trim().split('\n').map((line) => JSON.parse(line))));
	const { distinctReadbacks } = recordedSources(frameTimeline, manifest);
	const recorded = frameTimeline.spans.filter(({ repeated }) => !repeated);
	const outputs = new Map();
	const computes = new Map();
	let sawResize = false;
	const completeQueries = new Set();
	const ticks = new Set();
	for (const { event } of logs.flat()) {
		if (event?.Schedule?.disposition === 'Submitted') ticks.add(tokenKey(event.Schedule.token));
		const gpu = event?.Gpu;
		if (gpu?.passes?.status === 'Valid' && gpu.passes.recorded === gpu.passes.requested) {
			completeQueries.add(tokenKey(gpu.token));
		}
		const out = event?.Output;
		if (out?.outcome === 'Accepted') {
			const key = tokenKey(out.token);
			if (!outputs.has(key)) outputs.set(key, []);
			outputs.get(key).push(out);
		}
		const pass = event?.GpuPass;
		if (pass?.work.Render?.stage === 'Compute') {
			const { width, height } = pass.work.Render;
			sawResize ||= width === resizedExtent.width && height === resizedExtent.height;
			const key = tokenKey(pass.token);
			if (!computes.has(key)) computes.set(key, []);
			computes.get(key).push(pass.work.Render);
		}
	}
	assert(sawResize, 'the field must dispatch at the requested odd-sized extent');
	const shared = recorded.filter(({ source }) => {
		const key = tokenKey(source.submission);
		const batch = outputs.get(key) ?? [];
		return ticks.has(key) && completeQueries.has(key) &&
			batch.some((out) => out.output === 1 && out.window_present) &&
			batch.some((out) => out.spout_image) && batch.some((out) => out.output === source.output);
	});
	const beforeBatches = shared.filter(({ firstFrame }) => firstFrame < beforeReload);
	const afterBatches = shared.filter(({ firstFrame }) => firstFrame >= afterReload);
	assert(beforeBatches.length >= 5 && afterBatches.length >= 5,
		`Expected verified batches shared with the Window and Spout on both sides of reload. Found ${beforeBatches.length} before and ${afterBatches.length} after`);
	const passes = [...beforeBatches, ...afterBatches].map(({ source }) => {
		const work = computes.get(tokenKey(source.submission)) ?? [];
		assert.equal(work.length, 1, 'one field compute for Preview, Composition, mapped Screen and Recorder');
		assert.deepEqual({ width: work[0].width, height: work[0].height }, fieldExtent);
		return work[0].pass;
	});
	assert.equal(new Set(passes).size, 1);
	const file = path.join(saved.folder, manifest.tracks[0].file);
	const decoded = execFileSync('ffmpeg', [
		'-v', 'error', '-i', file, '-filter_threads', '1', '-vf', 'scale=64:36:flags=area,format=rgb24', '-an', '-threads:v', '1', '-f', 'rawvideo', '-'
	], { windowsHide: true, timeout: 15000, maxBuffer: manifest.frameCount * 64 * 36 * 3 + 1024 });
	const bytes = 64 * 36 * 3;
	assert.equal(decoded.length, manifest.frameCount * bytes);
	const pictures = new Set();
	for (let offset = 0; offset < decoded.length; offset += bytes) {
		const picture = decoded.subarray(offset, offset + bytes);
		const row = picture.subarray(bytes / 3, 2 * bytes / 3);
		if (row.some((r, i) => i % 3 === 0 && r > 110 && row[i + 1] < 30 && row[i + 2] < 30)) {
			pictures.add(createHash('sha256').update(row).digest('hex'));
		}
	}
	assert(pictures.size >= 5, 'the take contains changing red Trail Field pixels');
	return { fieldExtent, screenExtent, takeExtent, before, after, recordedFrames: manifest.frameCount, distinctReadbacks,
		sharedBatchesBeforeReload: beforeBatches.length, sharedBatchesAfterReload: afterBatches.length,
		pass: passes[0], framesWithChangingTrail: pictures.size, framePerfect };
}

let report;
let sharedOutput;
try {
	token = (await post('session', {})).token;
	const source = { kind: 'CreateMediaByType', media_type: `blueprint::extensions::${packageId}:brush_source` };
	await media(source, false);

	await openManager('Disabled');
	const contents = dialog.getByRole('region', { name: 'Package contents', exact: true });
	await contents.getByText('Adds panel Trail Field', { exact: true }).waitFor();
	await contents.getByText('Adds media source Trail Field', { exact: true }).waitFor();
	assert(await button('Apply').isDisabled());
	await dialog.getByRole('checkbox', { name: /gpu.*compute/i }).check();
	await dialog.getByRole('checkbox', { name: /command.*brush-editor/i }).check();
	await button('Save Approvals').click();
	await dialog.getByText('Approvals saved.', { exact: true }).waitFor();
	await button('Apply').click();
	await extensionCard(dialog, packageId).getByText('Active', { exact: true }).waitFor();
	await button('Close').click();

	const inspectorGroup = page.locator('[data-content-panel-id="inspector"]')
		.locator('xpath=ancestor::*[contains(@class,"dv-groupview")][1]');
	await inspectorGroup.getByRole('button', { name: 'Add panel in this group', exact: true }).click();
	await page.getByRole('menuitem', { name: 'Extensions', exact: true }).click();
	await page.getByRole('menuitem', { name: 'Trail Field', exact: true }).click();
	const selectionTab = inspectorGroup.locator('[data-panel-type="extension-view"]');
	await selectionTab.waitFor();
	const selectionPanel = page.getByRole('region', { name: 'Trail Field', exact: true });
	await selectionPanel.getByText('Select a compatible item to use Trail Field.').waitFor();

	const { reference } = await media(source);
	await media({ kind: 'ConfigureMediaResolution', media: reference.media, size: { kind: 'Fixed', extent: fieldExtent } });
	const nodes = (await post('snapshot', { scope: 'wholeGraph' })).nodes;
	const root = nodes.find((node) => node.uuid === reference.media);
	await page.getByRole('tab').filter({ hasText: /^Medias$/ }).click();
	await page.getByRole('region', { name: 'Medias', exact: true })
		.locator(`[data-tree-node-id="${root.node_id}"]`)
		.getByRole('button', { name: root.meta.label, exact: true }).click();
	await page.getByRole('button', { name: 'Open Trail Field', exact: true }).waitFor();
	await selectionPanel.getByRole('status', { name: 'Extension viewport status' })
		.filter({ hasText: 'Brush Mode and Brush Size are in Media Parameters.' }).waitFor();
	const underlay = await checkEditorUnderlay();
	await selectionTab.getByRole('button', { name: 'Close panel' }).focus();
	await page.keyboard.press('Enter');
	await selectionTab.waitFor({ state: 'detached' });

	const parameters = child(nodes, root, 'parameters');
	const inspectorParameters = page.locator(`.node-inspector[data-node-id="${parameters.node_id}"]`);
	for (const label of ['Gain', 'Decay', 'Tint', 'Texture', 'Brush Mode', 'Brush Size']) {
		await inspectorParameters.getByText(label, { exact: true }).waitFor();
	}
	const settings = extensionSettings(nodes, root);
	assert.equal(settings.authored_type, `${packageId}:brush-settings`);
	const tint = child(nodes, settings, 'tint');
	const texture = child(nodes, settings, 'texture');
	const gain = child(nodes, settings, 'gain');
	const decay = child(nodes, settings, 'decay');
	const brushMode = child(nodes, settings, 'brush_mode');
	const mode = inspectorParameters.getByRole('combobox', { name: 'Brush Mode', exact: true });
	const waitForMode = (value) => waitForGraph(`Inspector saves ${value}`, ({ nodes }) =>
		nodes.find(({ uuid }) => uuid === brushMode.uuid)?.data.param.value.Enum === value);
	await mode.selectOption({ label: 'Erase' });
	await waitForMode('Erase');
	await mode.selectOption({ label: 'Attract' });
	await waitForMode('Attract');
	await set(brushMode, { Enum: 'attract' });
	const observations = [underlay];
	await media({ kind: 'ConfigureMediaResolution', media: reference.media, size: { kind: 'Fixed', extent: resizedExtent } });
	observations.push(await preview(reference, 'visible trail after resizing to 1281 × 721', stripe,
		(rgb) => rgb.some(([r]) => r > 100) && rgb.some(dark)));
	await media({ kind: 'ConfigureMediaResolution', media: reference.media, size: { kind: 'Fixed', extent: fieldExtent } });
	const initial = await preview(reference, 'visible trail without an upstream texture', stripe, (rgb) =>
		rgb.some(([r]) => r > 100) && rgb.some(dark));
	observations.push({ label: initial.label, digest: initial.digest });
	const advanced = await preview(reference, 'persistent trail advances', stripe, (rgb, digest) =>
		digest !== initial.digest && rgb.some(([r]) => r > 100) && rgb.some(dark));
	observations.push({ label: advanced.label, digest: advanced.digest });
	observations.push({ label: 'Inspector selects the canonical Brush Mode and a saved variant ID still renders' });

	await openField(reference);
	const warning = (snapshot) => snapshot.nodes.find(({ uuid }) => uuid === root.uuid)
		?.meta.presentation?.warnings?.find(({ id }) => id === 'extension-media-render');
	await media({ kind: 'ConfigureMediaResolution', media: reference.media,
		size: { kind: 'Fixed', extent: { width: 8192, height: 8192 } } });
	await waitForGraph('Failure publishes the render cause to the media warning and Logger', (snapshot) =>
		warning(snapshot)?.detail?.match(/budget|limit/i) && snapshot.logger.records?.some(
			({ message }) => message.includes('Extension media is not producing frames') && /budget|limit/i.test(message)));
	await media({ kind: 'ConfigureMediaResolution', media: reference.media, size: { kind: 'Fixed', extent: fieldExtent } });
	await preview(reference, 'valid extent restores the field', stripe, (rgb) => rgb.some(([r]) => r > 100));
	await waitForGraph('The media warning clears after recovery', (snapshot) => !warning(snapshot));
	const warningEditor = page.getByRole('tab').filter({ hasText: /^Trail Field · Field Settings$/ });
	await warningEditor.getByRole('button', { name: 'Close panel' }).focus();
	await page.keyboard.press('Enter');
	await warningEditor.waitFor({ state: 'detached' });
	observations.push({ label: 'Render failure appears on the media and in Logger, and the warning clears on recovery' });
	const { reference: webcam } = await media({ kind: 'CreateMedia', media_kind: 'Webcam', label: 'Unconfigured Webcam' });
	await set(texture, ref(webcam.channel));
	observations.push(await preview(reference, 'an unavailable Webcam texture leaves the trail running', stripe,
		(rgb) => rgb.some(([r]) => r > 100) && rgb.some(dark)));
	await set(texture, ref('00000000-0000-0000-0000-000000000000'));

	const { reference: green } = await media({ kind: 'CreateMedia', media_kind: 'SolidColor', label: 'Field texture' });
	await media({ kind: 'ConfigureChannel', reference: green, source: { kind: 'SolidColor', rgba: [0, 1, 0, 1] } });
	await media({ kind: 'ConfigureMediaResolution', media: green.media, size: { kind: 'Fixed', extent: { width: 23, height: 37 } } });
	observations.push(await previewSource(`media-thumbnail:solid:${JSON.stringify({ kind: 'Channel', reference: green })}`,
		'ordinary stills render through the isolated thumbnail owner', [[0.5, 0.5]], ([[r, g, b]]) => g > 240 && r < 15 && b < 15));
	const lower = [[0.5, 0.9]];
	await set(texture, { Reference: { uuid: green.channel } });
	observations.push(await preview(reference, 'upstream texture resampled into the field', lower, ([rgb]) => red(rgb)));
	await set(tint, { Color: [0, 0, 1, 1] });
	observations.push(await preview(reference, 'typed Tint reaches the shader', lower, ([rgb]) => blue(rgb)));
	await set(gain, { Float: 0 });
	observations.push(await preview(reference, 'typed Gain reaches the shader', lower, ([rgb]) => dark(rgb)));
	await intent({ kind: 'undo' });
	observations.push(await preview(reference, 'Undo restores Gain', lower, ([rgb]) => blue(rgb)));
	await set(texture, { Reference: { uuid: '00000000-0000-0000-0000-000000000000' } });
	await set(tint, { Color: [1, 0, 0, 1] });

	const { reference: composition } = await media({ kind: 'CreateMedia', media_kind: 'Composition', label: 'Shared Trail' });
	const compositionEdit = (edit) => media({ kind: 'Composition', reference: composition, edit });
	await media({ kind: 'ConfigureMediaResolution', media: composition.media, size: { kind: 'Fixed', extent: { width: 256, height: 72 } } });
	const { instances } = await compositionEdit({ kind: 'AddInstances', sources: [reference, reference] });
	const { snapshot } = await compositionEdit({ kind: 'Inspect' });
	const scale = 128 / fieldExtent.width;
	for (const [index, x] of [[0, 64], [1, 192]]) {
		await compositionEdit({
			kind: 'ConfigureInstance', instance: instances[index].instance,
			definition: {
				...snapshot.instances[index].definition,
				transform: { position: [x, 36], scale: [scale, scale], rotation_degrees: 0, pivot: [0.5, 0.5] }
			}
		});
	}
	const positions = [...stripe.map(([x, y]) => [x * 0.5, y]), ...stripe.map(([x, y]) => [0.5 + x * 0.5, y])];
	const sameTrail = (rgb) => rgb.slice(0, stripe.length).some(([r]) => r > 100) &&
		rgb.slice(0, stripe.length).some(dark) &&
		rgb.slice(0, stripe.length).every(([r], index) => Math.abs(r - rgb[index + stripe.length][0]) < 22);
	const frame = await preview(composition, 'two Composition instances sample the same field', positions, sameTrail);
	const next = await preview(composition, 'both Composition instances see the next state', positions,
		(rgb, digest) => digest !== frame.digest && sameTrail(rgb));
	observations.push({ label: frame.label, digest: frame.digest }, { label: next.label, digest: next.digest });
	sharedOutput = await sharedOutputCheck(reference, composition);

	const { reference: otherField } = await media({ ...source, label: 'Independent field' });
	observations.push(...await pointerCheck(reference, otherField, settings, decay));
	observations.push(...await brushCheck(reference, brushMode, child(nodes, settings, 'brush_size'), decay));
	observations.push(...await thumbnailCheck(reference, composition, green, decay));
	await set(texture, ref(green.channel));
	observations.push(...await sequenceCheck(reference, tint));
	await set(texture, ref('00000000-0000-0000-0000-000000000000'));
	await set(tint, { Color: [1, 0, 0, 1] });
	await openManager('Active');
	await button('Disable').click();
	await extensionCard(dialog, packageId).getByText('Disabled', { exact: true }).waitFor();
	await button('Close').click();
	const absent = await preview(composition, 'package retirement clears both placements', positions, (rgb) => rgb.every(dark));
	observations.push({ label: absent.label, digest: absent.digest });
	const projectAfterDisable = (await post('snapshot', { scope: 'wholeGraph' })).nodes;
	const mediaAfterDisable = projectAfterDisable.find((node) => node.uuid === reference.media);
	assert.equal(extensionSettings(projectAfterDisable, mediaAfterDisable).uuid, settings.uuid);
	assert.deepEqual(errors, []);
	report = { result: 'pass', observations };
} catch (error) {
	await writeFile(path.join(directory, 'page-errors.json'), JSON.stringify(errors, null, 2));
	await page.screenshot({ path: path.join(directory, 'failure.png') }).catch(() => undefined);
	await writeFile(path.join(directory, 'page.txt'), await page.locator('body').ariaSnapshot()).catch(() => undefined);
	throw error;
} finally {
	await native.close();
	await writeFile(path.join(directory, 'host.log'), native.log());
}
report.sharedOutput = await sharedOutputReceipt(sharedOutput);
await writeFile(path.join(directory, 'trail-field.json'), JSON.stringify(report, null, 2));
console.log(JSON.stringify(report));
