import assert from 'node:assert/strict';
import { mkdtemp, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { chromium } from 'playwright-core';
import { openInitialScreenHeadless } from '../headless/initial-screen-host.mjs';
import { observeRejectedRequests } from './intent-observer.mjs';

const directory = await mkdtemp(path.resolve('target/sequence-audio-layer-'));
async function wav(name, seconds) {
	const bytes = seconds * 48000 * 4;
	const data = Buffer.alloc(44 + bytes);
	data.write('RIFF');
	data.writeUInt32LE(36 + bytes, 4);
	data.write('WAVEfmt ', 8);
	data.writeUInt32LE(16, 16);
	data.writeUInt16LE(1, 20);
	data.writeUInt16LE(2, 22);
	data.writeUInt32LE(48000, 24);
	data.writeUInt32LE(192000, 28);
	data.writeUInt16LE(4, 32);
	data.writeUInt16LE(16, 34);
	data.write('data', 36);
	data.writeUInt32LE(bytes, 40);
	// The long fixture ends in silence so a left trim has a visibly different waveform.
	for (let frame = 0; frame < 48000; frame++) {
		const sample = Math.round(16000 * Math.sin((2 * Math.PI * frame * 440) / 48000));
		data.writeInt16LE(sample, 44 + frame * 4);
		data.writeInt16LE(-sample, 46 + frame * 4);
	}
	const file = path.join(directory, name + '.wav');
	await writeFile(file, data);
	return file;
}
const original = await wav('Long Sound', 4);
const short = await wav('Short Sound', 1);
const host = await openInitialScreenHeadless(directory, { frontend: true });
let browser;
let token;
async function post(route, payload) {
	const response = await fetch(host.base + '/api/ui/' + route, {
		method: 'POST',
		headers: {
			'content-type': 'application/json',
			...(token && { authorization: 'Bearer ' + token })
		},
		body: JSON.stringify(payload)
	});
	const result = await response.json();
	assert.ok(response.ok, JSON.stringify(result));
	return result;
}
const snapshot = () => post('snapshot', { scope: 'wholeGraph' });
const child = ({ nodes }, parent, decl) =>
	nodes.find((node) => parent.children.includes(node.node_id) && node.decl_id === decl);
async function intent(request) {
	const ack = await post('intent', request);
	assert.ok(ack.success, JSON.stringify(ack));
	return ack.result?.value;
}
async function until(read, label) {
	const deadline = Date.now() + 10000;
	for (;;) {
		const result = await read();
		if (result) return result;
		assert.ok(Date.now() < deadline, label);
		await delay(40);
	}
}

try {
	token = (await post('session', {})).token;
	await intent({
		kind: 'invokeAppOperation',
		namespace: 'mapgyver.media',
		operation: 'edit',
		payload: { kind: 'CreateMedia', media_kind: 'Sequence', label: 'Audio authoring' }
	});
	browser = await chromium.launch();
	const page = await browser.newPage({ viewport: { width: 1600, height: 1000 } });
	page.setDefaultTimeout(10000);
	const rejected = observeRejectedRequests(page, () => 'Sequence audio authoring');
	const errors = [];
	page.on('pageerror', (error) => errors.push(String(error)));
	await page.goto(host.base);
	const tab = (id) => page.locator(`.gc-dv-tab[data-content-panel-id="${id}"]`);
	await tab('media-manager').click();
	await page.getByRole('button', { name: 'Audio authoring', exact: true }).click();
	await tab('timeline').click();
	const editor = page.locator('[data-panel-id="timeline"][data-editor-sequence]');
	await editor.getByRole('group', { name: 'Add layer' }).getByRole('button').click();
	await page.getByRole('menuitem', { name: 'Audio Layer', exact: true }).click();
	const row = editor.locator('.row').filter({
		has: page.getByRole('button', { name: 'Audio Layer', exact: true })
	});
	const lane = row.locator('.source-drop-zone');
	await lane.waitFor();
	assert.equal(await row.getByRole('button', { name: 'Add child item' }).count(), 0);
	const inspector = page.locator('.inspector[data-panel-id="inspector"]');
	await tab('inspector').click();
	await row.getByRole('button', { name: 'Audio Layer', exact: true }).click();
	await inspector.getByText('Gain', { exact: true }).waitFor();

	await page.evaluate(
		({ original, short }) => {
			window.isTauri = true;
			window.audioDialogs = [];
			window.__TAURI_INTERNALS__ = {
				async invoke(command, args) {
					if (command !== 'open_file_dialog') return null;
					window.audioDialogs.push(args);
					return args.title === 'Replace Audio File' ? short : original;
				}
			};
		},
		{ original, short }
	);
	await lane.dblclick({ position: { x: 25, y: 22 } });
	const clip = row.getByRole('group', { name: 'Long Sound', exact: true });
	await clip.waitFor();
	const wave = clip.locator('[data-sequence-waveform] path:not(.baseline)');
	await wave.waitFor({ state: 'attached' });
	assert.match(await wave.getAttribute('d'), /M.+V/);
	const body = clip.getByRole('button', { name: 'Long Sound', exact: true });
	await body.click();
	for (const label of ['Audio File', 'Volume', 'Left output', 'Right output']) {
		await inspector.getByText(label, { exact: true }).waitFor();
	}
	const uuid = await row.locator('[data-audio-block]').getAttribute('data-audio-block');
	async function authored() {
		const graph = await snapshot();
		const block = graph.nodes.find((node) => node.uuid === uuid);
		const params = child(graph, block, 'parameters');
		const timing = child(graph, params, 'parameters/timing');
		const lane = graph.nodes.find(
			(node) =>
				block.children.includes(node.node_id) && node.node_type === 'mapgyver.sequence.animation'
		);
		const curve = graph.nodes.find(
			(node) => lane?.children.includes(node.node_id) && node.node_type === 'animation_curve'
		);
		const get = (parent, name) => child(graph, parent, name).data.param.value;
		return {
			file: get(params, 'parameters/file').File,
			offset: get(timing, 'offset_ms').Float,
			length: get(timing, 'length_ms').Float,
			keys: graph.nodes
				.filter(
					(node) =>
						curve?.children.includes(node.node_id) && node.node_type === 'animation_curve_key'
				)
				.map((node) => get(node, 'value').Float)
		};
	}
	assert.equal((await authored()).length, 4000);
	assert.deepEqual((await authored()).keys, []);

	const box = await clip.boundingBox();
	const trim = await clip.getByRole('button', { name: 'Trim start', exact: true }).boundingBox();
	await page.mouse.move(trim.x + 2, trim.y + trim.height - 4);
	await page.mouse.down();
	await page.mouse.move(trim.x + 2 + box.width / 2, trim.y + trim.height - 4, { steps: 6 });
	await page.mouse.up();
	const trimmed = await until(async () => {
		const state = await authored();
		return state.offset > 1500 && state;
	}, 'Audio clip did not trim');
	await clip.locator('.trim-edge.left').waitFor();
	await until(
		async () => (await wave.getAttribute('d')) === '',
		'Trim did not display the silent tail'
	);
	await body.dblclick();
	await until(async () => {
		const state = await authored();
		return (
			state.file === short && state.offset < 1000 && state.length <= 1000 - state.offset + 1e-6
		);
	}, 'Replacement did not shorten the Audio Block');
	await wave.waitFor({ state: 'attached' });
	assert.match(await wave.getAttribute('d'), /M.+V/);
	await page.getByTitle('Ctrl/Cmd+Z', { exact: true }).click();
	await until(async () => {
		const state = await authored();
		return (
			state.file === original && state.offset === trimmed.offset && state.length === trimmed.length
		);
	}, 'Undo did not restore the file and timing together');
	await clip.getByRole('button', { name: 'Trim start', exact: true }).dblclick();
	await until(
		async () => (await authored()).offset === 0,
		'Trim reset did not restore the source start'
	);
	assert.match(await wave.getAttribute('d'), /M.+V/);

	async function envelopeMenu() {
		await body.click({ button: 'right' });
		await page.getByRole('menuitem', { name: 'Animate', exact: true }).hover();
	}
	await envelopeMenu();
	await page.getByRole('menuitem', { name: 'Gain Envelope', exact: true }).click();
	const envelope = editor.getByRole('group', { name: 'Gain envelope editor' });
	const canvas = envelope.locator('canvas');
	await canvas.waitFor();
	assert.deepEqual((await authored()).keys, [0, 0]);
	for (const guide of ['0 dB', '−6 dB', '−∞ dB']) {
		await envelope.getByText(guide, { exact: true }).waitFor();
	}
	await until(
		() => canvas.evaluate((element) => document.activeElement === element),
		'Opening the envelope did not focus it'
	);
	await page.keyboard.press('Escape');
	await envelope.waitFor({ state: 'detached' });
	assert(await body.evaluate((element) => document.activeElement === element));
	await envelopeMenu();
	await page.getByRole('menuitem', { name: 'Gain Envelope Hidden', exact: true }).click();
	await canvas.waitFor();
	const plot = await canvas.boundingBox();
	await canvas.dblclick({
		position: { x: Math.round(plot.width / 2), y: Math.round(plot.height * 0.8) }
	});
	await until(async () => {
		const values = (await authored()).keys;
		return values.length === 3 && values.some((value) => value < -0.15);
	}, 'Editing in the clip did not author a gain key');
	await envelope.getByRole('button', { name: 'Hide gain envelope lane', exact: true }).click();
	await envelope.waitFor({ state: 'detached' });
	assert.equal((await authored()).keys.length, 3);

	const laneBox = await lane.boundingBox();
	await lane.dblclick({ position: { x: Math.floor(laneBox.width) - 18, y: 20 } });
	const second = row.locator('[data-audio-block]').nth(1);
	await second.waitFor();
	const secondUuid = await second.getAttribute('data-audio-block');
	async function secondClipTiming() {
		const graph = await snapshot();
		const timeline = graph.nodes.find((node) => node.node_type === 'golden.timeline.sequence');
		const duration = child(graph, timeline, 'duration_ms').data.param.value.Float;
		const block = graph.nodes.find((node) => node.uuid === secondUuid);
		if (!block) return { duration, end: null };
		const timing = child(graph, child(graph, block, 'parameters'), 'parameters/timing');
		const start = child(graph, timing, 'start_ms').data.param.value.Float;
		const length = child(graph, timing, 'length_ms').data.param.value.Float;
		assert.equal(length, 4000);
		return { duration, end: start + length };
	}
	const { duration, end } = await secondClipTiming();
	assert.ok(duration > 30000);
	assert.ok(Math.abs(duration - end) < 1e-6);
	await page.getByTitle('Ctrl/Cmd+Z', { exact: true }).click();
	await until(async () => {
		const state = await secondClipTiming();
		return state.duration === 30000 && state.end === null;
	}, 'Undo did not remove the Audio Block and restore the Sequence duration');
	await page.getByTitle('Ctrl/Cmd+Shift+Z or Ctrl+Y', { exact: true }).click();
	await second.waitFor();
	assert.deepEqual(await secondClipTiming(), { duration, end });
	assert.equal(await editor.locator('[data-sequence-envelope-editor]').count(), 0);
	await envelopeMenu();
	await page.getByRole('menuitem', { name: 'Remove Gain Envelope animation', exact: true }).click();
	await until(
		async () => (await authored()).keys.length === 0,
		'Removing a hidden envelope did not delete it'
	);
	await page.getByTitle('Ctrl/Cmd+Z', { exact: true }).click();
	await until(
		async () => (await authored()).keys.length === 3,
		'Undo did not restore the envelope'
	);
	const dialogs = await page.evaluate(() => window.audioDialogs);
	assert.deepEqual(
		dialogs.map(({ title }) => title),
		['Choose Timeline Audio File', 'Replace Audio File', 'Choose Timeline Audio File']
	);
	assert(dialogs.every((dialog) => dialog.allowed_extensions.includes('wav')));
	assert.deepEqual(errors, []);
	assert.deepEqual(rejected, []);
	console.log(JSON.stringify({ result: 'pass', audioClips: 2, envelopeKeys: 3 }));
} finally {
	await browser?.close();
	await host.close();
}
