import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdir, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { chromium } from 'playwright-core';
import { openInitialScreenHeadless } from '../headless/initial-screen-host.mjs';

const directory = path.resolve(process.argv[2]);
assert(process.env.MAPGYVER_TEST_BINARY, 'Set MAPGYVER_TEST_BINARY to the MapGyver executable.');
await mkdir(directory, { recursive: true });
const host = await openInitialScreenHeadless(directory, { frontend: true });
let browser, page, token;
let stage = 'fixture';
const pixels = {};

const request = (route, body) =>
	fetch(host.base + '/api/ui/' + route, {
		method: 'POST',
		headers: { 'content-type': 'application/json', ...(token && { authorization: 'Bearer ' + token }) },
		body: JSON.stringify(body),
		signal: AbortSignal.timeout(6000)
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
const nodes = async () => (await post('snapshot', { scope: 'wholeGraph' })).nodes;
const child = (graph, parent, decl) => graph.find((row) => parent.children.includes(row.node_id) && row.decl_id === decl);
const op = async (namespace, payload) =>
	(await send({ kind: 'invokeAppOperation', namespace, operation: 'edit', payload })).result.value;
const media = (payload) => op('mapgyver.media', payload);
const presets = (payload) => op('golden.presets', payload);
const create = async (parent, node_type, label) =>
	(await send({ kind: 'createUserItem', parent, node_type, ...(label && { label }), initial_params: [] })).created_node;
const set = (node, value) => send({ kind: 'setParam', node: node.node_id, value, behaviour: 'Append' });
function referenceTarget(node) {
	return node.data.param.value.Reference.uuid;
}
async function until(read, timeout = 8000) {
	const deadline = Date.now() + timeout;
	do {
		const result = await read();
		if (result) return result;
		await delay(30);
	} while (Date.now() < deadline);
	assert.fail(`Timed out during ${stage}`);
}

async function sample(reference, label, accepts) {
	let pixel, after = null;
	await until(async () => {
		const response = await request('browser-preview', {
			source: JSON.stringify({ kind: 'Channel', reference }),
			quality: 'high',
			refresh: false,
			after
		});
		if (response.status === 200) {
			after = response.headers.get('etag');
			assert.equal(response.headers.get('content-type'), 'image/jpeg');
			pixel = [...execFileSync(process.env.MAPGYVER_TEST_FFMPEG ?? 'ffmpeg', [
				'-v', 'error', '-i', 'pipe:0', '-vf', 'scale=1:1', '-frames:v', '1',
				'-f', 'rawvideo', '-pix_fmt', 'rgb24', 'pipe:1'
			], { input: Buffer.from(await response.arrayBuffer()), windowsHide: true, timeout: 5000 })];
			if (accepts(pixel)) return true;
		} else {
			assert.equal(response.status, 204, await response.text());
		}
	}).catch((error) => { throw new Error(`${label}: last pixel ${pixel}`, { cause: error }); });
	pixels[label] = pixel;
}

try {
	token = (await post('session', {})).token;
	const { reference: solid } = await media({ kind: 'CreateMedia', media_kind: 'SolidColor', label: 'Library source' });
	const { reference: sequence } = await media({ kind: 'CreateMedia', media_kind: 'Sequence', label: 'Preset score' });
	await media({ kind: 'ConfigureMediaResolution', media: solid.media, size: { kind: 'Fixed', extent: { width: 160, height: 90 } } });
	const { membership } = await presets({ kind: 'addMember', source: solid.media, destination: { kind: 'newGroup', label: 'Sequence looks' } });
	const graph = await nodes();
	const group = graph.find((row) => row.uuid === membership.group);
	const library = graph.find((row) => row.uuid === solid.media);
	const root = child(graph, group, 'presets').node_id;
	const timeline = child(graph, graph.find((row) => row.uuid === sequence.media), 'timeline');
	const duration = child(graph, timeline, 'duration_ms');
	await set(duration, { Float: 6800 });
	const color = (rgba) => media({ kind: 'ConfigureChannel', reference: solid, source: { kind: 'SolidColor', rgba } });
	const enabled = (value) => send({ kind: 'patchMeta', node: library.node_id, patch: { enabled: value } });
	const looks = {};
	for (const [label, rgba, on] of [
		['Base', [0, 0, 1, 1], true],
		['Highlight', [1, 0, 0, 1], true],
		['Green', [0, 1, 0, 1], true],
		['Blackout', [0, 1, 0, 1], false]
	]) {
		await color(rgba);
		await enabled(on);
		const preset = await create(root, 'preset', label);
		await presets({ kind: 'capture', preset: preset.uuid, mode: { kind: 'includeAll' } });
		looks[label] = preset;
	}
	await enabled(true);

	stage = 'create and assign Preset Layer in the workbench';
	browser = await chromium.launch({
		headless: true,
		...(process.env.GOLDEN_UI_BROWSER_PATH
			? { executablePath: process.env.GOLDEN_UI_BROWSER_PATH }
			: { channel: process.platform === 'win32' ? 'msedge' : undefined })
	});
	page = await browser.newPage({ viewport: { width: 1680, height: 1100 } });
	page.setDefaultTimeout(8000);
	const errors = [];
	page.on('pageerror', (error) => errors.push(String(error)));
	await page.goto(host.base, { waitUntil: 'networkidle' });
	await page.getByRole('button', { name: 'Preset score', exact: true }).click();
	await page.locator('.gc-dv-tab[data-content-panel-id="timeline"]').click();
	const editor = page.locator('[data-panel-id="timeline"][data-editor-sequence]');
	await editor.getByRole('group', { name: 'Add layer' }).getByRole('button').click();
	await page.getByRole('menuitem', { name: 'Preset Layer', exact: true }).click();
	await editor.getByRole('button', { name: 'Preset Layer', exact: true }).click();
	const layer = (await nodes()).find((row) => row.node_type === 'mapgyver.sequence.golden_preset_layer');
	const track = editor.locator(`[data-sequence-layer-row="${layer.uuid}"] .block-track`);
	const pickerButton = page.locator('.inspector .picker-trigger');
	await pickerButton.click();
	const picker = page.getByRole('dialog', { name: 'Select reference target' });
	await picker.getByRole('searchbox').fill('Base');
	await picker.getByRole('button', { name: 'Base', exact: true }).click();
	await picker.getByRole('button', { name: 'Select', exact: true }).click();
	await pickerButton.filter({ hasText: 'Base' }).waitFor();

	await page.getByRole('button', { name: 'Add panel in this group' }).first().click();
	await page.getByRole('menuitem', { name: 'Presets', exact: true }).hover();
	await page.getByRole('menuitem', { name: 'Preset', exact: true }).click();
	const manager = page.locator('section[aria-label="Presets"]');
	const blocks = async () => (await nodes()).filter((row) => row.node_type === 'mapgyver.sequence.golden_preset_block');
	await manager.getByRole('button', { name: 'Highlight', exact: true }).waitFor();
	async function drop(preset, target, fraction) {
		const source = manager.getByRole('button', { name: preset, exact: true });
		const box = await target.boundingBox();
		assert(box);
		const transfer = await page.evaluateHandle(() => new DataTransfer());
		try {
			const event = { dataTransfer: transfer, clientX: box.x + box.width * fraction, clientY: box.y + box.height / 2 };
			await source.dispatchEvent('dragstart', event);
			await target.dispatchEvent('dragover', event);
			await target.dispatchEvent('drop', event);
			await source.dispatchEvent('dragend', event);
		} finally {
			await transfer.dispose();
		}
	}
	const verifyBlock = (uuid, label) => until(async () => {
		const graph = await nodes();
		const block = graph.find((row) => row.uuid === uuid);
		return child(graph, block, 'preset') && referenceTarget(child(graph, block, 'preset')) === looks[label].uuid;
	});
	await drop('Highlight', track, 0.18);
	const highlight = await until(async () => (await blocks())[0]);
	await verifyBlock(highlight.uuid, 'Highlight');
	const highlightClip = track.locator(`[data-preset-block="${highlight.uuid}"]`);
	await highlightClip.getByText('Highlight', { exact: true }).waitFor();
	await drop('Blackout', highlightClip.getByText('Highlight', { exact: true }), 0.5);
	await verifyBlock(highlight.uuid, 'Blackout');
	await send({ kind: 'undo' });
	await verifyBlock(highlight.uuid, 'Highlight');
	await drop('Blackout', track, 0.70);
	const blackout = await until(async () => (await blocks()).find((row) => row.uuid !== highlight.uuid));
	await verifyBlock(blackout.uuid, 'Blackout');
	await drop('Green', track, 0.4);
	const greenBlock = await until(async () => (await blocks()).find((row) => ![highlight.uuid, blackout.uuid].includes(row.uuid)));
	await verifyBlock(greenBlock.uuid, 'Green');
	for (const [block, start, length, fadeIn, fadeOut] of [
		[highlight, 1000, 2000, 500, 300],
		[greenBlock, 2200, 1800, 200, 400],
		[blackout, 4600, 1200, 0, 0]
	]) {
		await media({ kind: 'SetSequenceBlockTiming', block: block.uuid, start_ms: start, length_ms: length, fade_in_ms: fadeIn, fade_out_ms: fadeOut });
	}

	stage = 'scrub and play project parameters from a preset-only Sequence';
	const red = ([r, g, b]) => r > 240 && g < 16 && b < 16;
	const blue = ([r, g, b]) => b > 240 && r < 16 && g < 16;
	const green = ([r, g, b]) => g > 240 && r < 16 && b < 16;
	const black = (rgb) => Math.max(...rgb) < 16;
	const position = child(graph, timeline, 'position_ms');
	await set(position, { Float: 500 });
	await sample(solid, 'base', blue);
	const ruler = editor.getByRole('slider', { name: 'Sequence playhead' });
	await ruler.focus();
	await page.keyboard.press('h');
	const bounds = await ruler.boundingBox();
	const scrub = (ms) => page.mouse.move(bounds.x + bounds.width * ms / 6800, bounds.y + bounds.height / 2);
	const mixed = (a, b) => (rgb) => rgb[a] > 100 && rgb[a] < 240 && rgb[b] > 100 && rgb[b] < 240 && rgb[3 - a - b] < 16;
	await scrub(1250);
	await page.mouse.down();
	await sample(solid, 'paused drag through fade-in', mixed(0, 2));
	await scrub(2600);
	await sample(solid, 'paused drag through overlap', mixed(0, 1));
	await scrub(3800);
	await sample(solid, 'paused drag through fade-out', mixed(1, 2));
	await scrub(2600);
	await page.mouse.up();
	await sample(solid, 'paused backward scrub commit', mixed(0, 1));

	const mode = (kind, value) => presets({
		kind: 'setMemberOption', preset: looks.Green.uuid, member: membership.member, option: { kind }, value
	});
	await mode('recallMode', { Enum: 'start' });
	await set(position, { Float: 2500 });
	await sample(solid, 'set at start of overlap', green);
	await set(position, { Float: 3700 });
	await sample(solid, 'set at start of fade-out', blue);
	await mode('recallMode', { Enum: 'end' });
	await set(position, { Float: 2800 });
	await sample(solid, 'set at end holds outgoing preset during overlap', red);
	await set(position, { Float: 3900 });
	await sample(solid, 'set at end holds through fade-out', green);
	await mode('recallMode', { Enum: 'percentage' });
	await mode('recallPercentage', { Float: 75 });
	await set(position, { Float: 2700 });
	await sample(solid, 'before overlap threshold', red);
	await set(position, { Float: 2800 });
	await sample(solid, 'at overlap threshold', green);
	await set(position, { Float: 3850 });
	await sample(solid, 'before fade-out threshold', green);
	await set(position, { Float: 3900 });
	await sample(solid, 'at fade-out threshold', blue);
	await mode('recallMode', { Enum: 'interpolate' });

	await set(position, { Float: 1700 });
	await sample(solid, 'highlight', red);
	await set(position, { Float: 4800 });
	await sample(solid, 'blackout', black);
	await set(position, { Float: 500 });
	await sample(solid, 'backward seek', blue);
	await set(child(graph, timeline, 'play'), { Trigger: [] });
	await sample(solid, 'play crosses highlight', red);
	await sample(solid, 'play crosses blackout', black);
	await sample(solid, 'play returns to base', blue);
	await set(child(graph, timeline, 'pause'), { Trigger: [] });

	stage = 'save and reopen the same project';
	await mode('recallMode', { Enum: 'percentage' });
	const file = path.join(directory, 'Preset score.mapgyver');
	await post('project-save', { path: file });
	await post('project-load', { path: file });
	const reopened = await nodes();
	const reopenedTimeline = reopened.find((row) => row.uuid === timeline.uuid);
	await sample(solid, 'reopened authored color before transport input', green);
	await set(child(reopened, reopenedTimeline, 'position_ms'), { Float: 4850 });
	await sample(solid, 'reopened blackout', black);
	await set(child(reopened, reopenedTimeline, 'position_ms'), { Float: 1750 });
	await sample(solid, 'reopened highlight', red);
	await set(child(reopened, reopenedTimeline, 'position_ms'), { Float: 2800 });
	await sample(solid, 'reopened overlap threshold', green);
	await set(child(reopened, reopenedTimeline, 'position_ms'), { Float: 2700 });
	await sample(solid, 'reopened seek before overlap threshold', red);
	await send({
		kind: 'patchMeta',
		node: reopened.find((row) => row.uuid === layer.uuid).node_id,
		patch: { enabled: false }
	});
	await sample(solid, 'disabled layer releases the authored color', green);
	assert.deepEqual(errors, []);
	await writeFile(path.join(directory, 'proof.json'), JSON.stringify({ sequence: sequence.media, layer: layer.uuid, pixels }, null, 2));
	console.log('Sequence Preset Layer authoring, enablement, rendered fades, playback, and reopen passed.');
} catch (error) {
	await page?.screenshot({ path: path.join(directory, 'failure.png') }).catch(() => {});
	throw new Error(`${stage}\n${host.log()}`, { cause: error });
} finally {
	await browser?.close();
	await host.close();
}
