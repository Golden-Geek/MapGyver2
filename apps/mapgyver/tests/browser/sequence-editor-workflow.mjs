import assert from 'node:assert/strict';
import { mkdtemp } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { chromium } from 'playwright-core';
import { contentLock, persistedPanelState } from './content-lock.mjs';
import { observeRejectedRequests } from './intent-observer.mjs';
import { videoFile } from './video-file-fixture.mjs';
import { openInitialScreenHeadless } from '../headless/initial-screen-host.mjs';

const directory = await mkdtemp(path.resolve('target/sequence-editor-workflow-'));
const host = await openInitialScreenHeadless(directory, { frontend: true });
let token;
async function post(route, payload) {
	const result = await fetch(host.base + '/api/ui/' + route, {
		method: 'POST',
		headers: {
			'content-type': 'application/json',
			...(token && { authorization: 'Bearer ' + token })
		},
		body: JSON.stringify(payload)
	});
	const json = await result.json();
	assert.ok(result.ok, JSON.stringify(json));
	return json;
}
const snapshot = () => post('snapshot', { scope: 'wholeGraph' });
const child = ({ nodes }, parent, decl) =>
	nodes.find((node) => parent.children.includes(node.node_id) && node.decl_id === decl);
async function intent(request) {
	const ack = await post('intent', request);
	assert.ok(ack.success, JSON.stringify(ack));
	return ack.result?.value;
}
const mediaEdit = (payload) =>
	intent({ kind: 'invokeAppOperation', namespace: 'mapgyver.media', operation: 'edit', payload });
const set = (node, value) =>
	intent({ kind: 'setParam', node: node.node_id, value, behaviour: 'Append' });
async function until(read, label) {
	const deadline = Date.now() + 10000;
	for (;;) {
		const result = await read();
		if (result) return result;
		assert.ok(Date.now() < deadline, label);
		await delay(35);
	}
}

let browser;
try {
	token = (await post('session', {})).token;
	browser = await chromium.launch();
	const page = await browser.newPage({ viewport: { width: 1600, height: 1000 } });
	page.setDefaultTimeout(10000);
	const rejected = observeRejectedRequests(page, () => 'Sequence editor workflow');
	const errors = [];
	page.on('pageerror', (error) => errors.push(String(error)));
	await page.goto(host.base);
	const tabs = (id) => page.locator(`.gc-dv-tab[data-content-panel-id="${id}"]`);
	const panel = (id) => page.locator(`[data-panel-id="${id}"][data-editor-sequence]`);
	const editor = panel('timeline');
	const medias = page.getByRole('region', { name: 'Medias', exact: true });
	async function select(label) {
		await tabs('media-manager').click();
		await medias.getByRole('button', { name: label, exact: true }).click();
	}
	async function show(id, sequence) {
		await tabs(id).click();
		await panel(id)
			.and(page.locator(`[data-editor-sequence="${sequence}"]`))
			.waitFor();
	}
	async function makeSequence(label) {
		const { reference } = await mediaEdit({ kind: 'CreateMedia', media_kind: 'Sequence', label });
		const graph = await snapshot();
		return child(
			graph,
			graph.nodes.find((node) => node.uuid === reference.media),
			'timeline'
		);
	}
	const first = await makeSequence('Editor A');
	const second = await makeSequence('Editor B');
	const { reference: solid } = await mediaEdit({
		kind: 'CreateMedia',
		media_kind: 'SolidColor',
		label: 'Unrelated source'
	});
	await select('Editor A');
	await show('timeline', first.uuid);
	const scale = editor.getByRole('slider', { name: 'Sequence playhead' });
	const overview = editor.getByRole('slider', { name: 'Visible time range' });
	const cueBar = editor.getByRole('button', { name: 'Cue bar insertion area' });
	const ruler = await scale.boundingBox();
	const x = (time) => ruler.x + (time / 30000) * ruler.width;
	const y = ruler.y + ruler.height / 2;
	const near = async (control, field, value, tolerance = 0.001) =>
		until(
			async () => Math.abs(Number(await control.getAttribute(field)) - value) < tolerance,
			`${field} did not reach ${value}`
		);
	const expectView = (start, end) =>
		until(async () => {
			const [from, to] = (await overview.getAttribute('aria-valuetext'))
				.replace(' milliseconds', '')
				.split(' to ')
				.map(Number);
			return Math.abs(from - start) < 0.001 && Math.abs(to - end) < 0.001;
		}, `Expected the timeline view to frame ${start} to ${end}`);
	async function startDrag(control) {
		const bounds = await control.boundingBox();
		const x = bounds.x + bounds.width / 2;
		const y = bounds.y + bounds.height / 2;
		await page.mouse.move(x, y);
		await page.mouse.down();
		return (dx) => page.mouse.move(x + dx, y);
	}
	const undo = page.getByTitle('Ctrl/Cmd+Z', { exact: true });
	const total = editor.getByRole('button', { name: 'Total time', exact: true });
	const expectDuration = (expected) =>
		until(async () => {
			const graph = await snapshot();
			return Math.abs(child(graph, first, 'duration_ms').data.param.value.Float - expected) < 0.001;
		}, `Authored duration did not reach ${expected}`);
	const dragDuration = await startDrag(total);
	await dragDuration(15);
	await expectDuration(30000 + 5000 / 60);
	await near(scale, 'aria-valuemax', 30000 + 5000 / 60);
	await dragDuration(30);
	await expectDuration(30000 + 10000 / 60);
	await page.mouse.up();
	await undo.click();
	await expectDuration(30000);
	await near(scale, 'aria-valuemax', 30000);
	await (
		await startDrag(total)
	)(30);
	await expectDuration(30000 + 10000 / 60);
	await total.dispatchEvent('pointercancel', { pointerId: 1, pointerType: 'mouse' });
	await page.mouse.up();
	await expectDuration(30000);
	await near(scale, 'aria-valuemax', 30000);
	await cueBar.dblclick({ position: { x: Math.round(ruler.width * 0.2), y: 7 } });
	await editor.getByRole('button', { name: 'Cue', exact: true }).waitFor();
	const cueTime = await until(async () => {
		const graph = await snapshot();
		const cue = graph.nodes.find((node) => node.node_type === 'golden.timeline.cue');
		return cue && child(graph, cue, 'time_ms')?.data.param.value.Float;
	}, 'double-click did not author a cue');
	const expectCue = (time) =>
		until(async () => {
			const graph = await snapshot();
			const cue = graph.nodes.find((node) => node.node_type === 'golden.timeline.cue');
			return Math.abs(child(graph, cue, 'time_ms').data.param.value.Float - time) < 0.001;
		}, `Cue did not reach ${time}`);
	await (
		await startDrag(editor.getByRole('button', { name: 'Cue', exact: true }))
	)(ruler.width / 30);
	await expectCue(cueTime + 1000);
	await page.mouse.up();
	await undo.click();
	await expectCue(cueTime);
	async function addLayer(label) {
		await editor.getByRole('group', { name: 'Add layer' }).getByRole('button').click();
		await page.getByRole('menuitem', { name: label, exact: true }).click();
		const row = editor
			.locator('.row')
			.filter({ has: page.getByRole('button', { name: label, exact: true }) });
		await row.waitFor();
		return row;
	}
	const layer = await addLayer('Media Layer');
	assert.equal(await layer.getByRole('button', { name: 'Add child item' }).count(), 0);
	await layer.locator('.source-drop-zone').click({ button: 'right', position: { x: 30, y: 20 } });
	await page.getByRole('menuitem', { name: 'Files', exact: true }).hover();
	await page.getByRole('menuitem', { name: 'Video', exact: true }).waitFor();
	await page.keyboard.press('Escape');
	const video = await videoFile(directory, 'trim-test.mp4', 'red', 'blue');
	const track = await until(
		async () =>
			(await snapshot()).nodes.find((node) => node.node_type === 'mapgyver.sequence.media_layer'),
		'Media Layer was not created'
	);
	const { block } = await mediaEdit({
		kind: 'DropSequenceFile',
		layer: track.uuid,
		path: video,
		start_ms: 18500
	});
	const clip = layer.getByRole('group', { name: 'trim-test', exact: true });
	await clip.waitFor();
	const timing = await until(async () => {
		const graph = await snapshot();
		const authored = graph.nodes.find((node) => node.uuid === block);
		const timing = child(graph, child(graph, authored, 'parameters'), 'parameters/timing');
		return child(graph, timing, 'length_ms').data.param.value.Float === 4500 && { graph, timing };
	}, 'Video did not fit its 4.5-second source');
	assert.equal(await clip.locator('.trim-edge').count(), 0);
	await set(child(timing.graph, timing.timing, 'offset_ms'), { Float: 500 });
	await set(child(timing.graph, timing.timing, 'length_ms'), { Float: 3000 });
	await clip.locator('.trim-edge.left').waitFor({ state: 'visible' });
	await clip.locator('.trim-edge.right').waitFor({ state: 'visible' });
	await clip.getByRole('button', { name: 'trim-test', exact: true }).click();
	await page.keyboard.press('f');
	await expectView(18200, 21800);
	await page.keyboard.press('h');
	await expectView(0, 30000);
	const inspector = page.locator('.inspector[data-panel-id="inspector"]');
	await inspector.getByText('Block Timing', { exact: true }).waitFor();
	const clipNode = timing.graph.nodes.find((node) => node.uuid === block);
	const source = timing.graph.nodes.find(
		(node) => clipNode.children.includes(node.node_id) && node.node_type === 'mapgyver.media'
	);
	const folder = child(timing.graph, source, 'parameters');
	const videoParameters = inspector.locator(`.node-inspector[data-node-id="${folder.node_id}"]`);
	const title = videoParameters.getByText('Media Parameters', { exact: true });
	await title.waitFor();
	if (!(await videoParameters.getByText('Current Position', { exact: true }).isVisible()))
		await title.click();
	await videoParameters.getByText('Current Position', { exact: true }).waitFor();
	const startCrop = videoParameters.getByText('Start', { exact: true });
	const endCrop = videoParameters.getByText('End', { exact: true });
	assert.equal(await startCrop.count(), 0);
	assert.equal(await endCrop.count(), 0);
	const legacyStart = child(timing.graph, folder, 'parameters/video_start_ms');
	await set(legacyStart, { Float: 250 });
	await startCrop.waitFor();
	await endCrop.waitFor();
	await set(legacyStart, { Float: 0 });
	await startCrop.waitFor({ state: 'detached' });

	const replacement = await videoFile(directory, 'replacement.mp4', 'green', 'yellow', [1.5, 4]);
	await page.evaluate((path) => {
		window.isTauri = true;
		window.videoFileDialogs = [];
		window.selectedVideoFile = null;
		window.__TAURI_INTERNALS__ = {
			async invoke(command, args) {
				if (command !== 'open_file_dialog') return null;
				window.videoFileDialogs.push(args.title);
				return window.selectedVideoFile === 'replacement' ? path : null;
			}
		};
	}, replacement);
	const pickerCalls = () => page.evaluate(() => window.videoFileDialogs);
	const trimStart = clip.getByRole('button', { name: 'Trim start', exact: true });
	const trimEnd = clip.getByRole('button', { name: 'Trim end', exact: true });
	for (const [edge, direction] of [
		['in', 1],
		['out', -1]
	]) {
		const field = `fade_${edge}_ms`;
		const id = child(timing.graph, timing.timing, field).node_id;
		const fadeField = inspector.locator(`.parameter-inspector[data-node-id="${id}"] .number-field`);
		if (!(await fadeField.isVisible()))
			await inspector.getByText('Block Timing', { exact: true }).click();
		const before = await fadeField.inputValue();
		const expectFade = (expected) =>
			until(async () => {
				const graph = await snapshot();
				return graph.nodes.find((node) => node.node_id === id).data.param.value.Float === expected;
			}, `Authored ${field} did not reach ${expected}`);
		const dragFade = await startDrag(
			clip.getByRole('button', { name: `Fade ${edge}`, exact: true })
		);
		await dragFade((direction * ruler.width) / 120);
		await expectFade(250);
		await until(
			async () => (await fadeField.inputValue()) !== before,
			`Inspector did not reflect ${field}`
		);
		await dragFade((direction * ruler.width) / 60);
		await expectFade(500);
		await page.mouse.up();
		await undo.click();
		await expectFade(0);
	}
	const expectTiming = (start, length, offset) =>
		until(
			async () => {
				const graph = await snapshot();
				const node = graph.nodes.find((node) => node.uuid === block);
				const timing = child(graph, child(graph, node, 'parameters'), 'parameters/timing');
				return ['start_ms', 'length_ms', 'offset_ms'].every(
					(field, index) =>
						Math.abs(
							child(graph, timing, field).data.param.value.Float - [start, length, offset][index]
						) < 1e-6
				);
			},
			`Expected clip timing ${[start, length, offset]}`
		);
	const dragTrim = await startDrag(trimStart);
	await dragTrim(ruler.width / 60);
	await expectTiming(19000, 2500, 1000);
	await dragTrim(ruler.width / 30);
	await expectTiming(19500, 2000, 1500);
	await page.mouse.up();
	await undo.click();
	await expectTiming(18500, 3000, 500);
	await trimStart.dblclick();
	await expectTiming(18000, 3500, 0);
	await clip.locator('.trim-edge.left').waitFor({ state: 'detached' });
	await clip.locator('.trim-edge.right').waitFor({ state: 'visible' });
	await undo.click();
	await expectTiming(18500, 3000, 500);
	await clip.locator('.trim-edge.left').waitFor({ state: 'visible' });
	await trimEnd.dblclick();
	await expectTiming(18500, 4000, 500);
	await clip.locator('.trim-edge.right').waitFor({ state: 'detached' });
	await clip.locator('.trim-edge.left').waitFor({ state: 'visible' });
	await trimEnd.dblclick();
	assert.deepEqual(await pickerCalls(), []);
	await undo.click();
	await expectTiming(18500, 3000, 500);
	await clip.locator('.trim-edge.right').waitFor({ state: 'visible' });

	const videoReference = async (block) =>
		(await mediaEdit({ kind: 'InspectSequenceBlock', block })).video;
	const filePath = async (reference) =>
		(await mediaEdit({ kind: 'InspectChannel', reference })).snapshot.definition.source.file?.path;
	const original = await videoReference(block);
	const blockCount = async () =>
		(await snapshot()).nodes.filter((node) => node.node_type === 'mapgyver.sequence.media_block')
			.length;
	// Clicking the name uses the same replacement action, and cancelling leaves the file alone.
	await clip.locator('[data-block-label]').dblclick();
	await until(async () => (await pickerCalls()).length === 1, 'No replacement picker opened');
	assert.equal(await editor.getByRole('textbox', { name: 'Block name', exact: true }).count(), 0);
	assert.equal(await filePath(original), video);
	assert.equal(await blockCount(), 1);
	await page.evaluate(() => (window.selectedVideoFile = 'replacement'));
	await clip.getByRole('button', { name: 'trim-test', exact: true }).dblclick();
	await until(async () => (await filePath(original)) === replacement, 'Owned Video did not relink');
	assert.deepEqual(await videoReference(block), original);
	assert.deepEqual(await pickerCalls(), ['Replace Video File', 'Replace Video File']);
	assert.equal(await blockCount(), 1);
	await expectTiming(18500, 3000, 500);
	await undo.click();
	await until(async () => (await filePath(original)) === video, 'Undo did not restore the Video');

	const { reference: library } = await mediaEdit({
		kind: 'CreateMedia',
		media_kind: 'Video',
		label: 'Library movie'
	});
	await mediaEdit({ kind: 'ConfigureVideoFile', reference: library, file: video });
	await mediaEdit({
		kind: 'DropSequenceSource',
		layer: track.uuid,
		source: library.channel,
		// Keep the full 4.5-second clip inside the 30-second ruler fixture.
		start_ms: 25500,
		copy: false
	});
	const linked = layer.getByRole('group', { name: 'Library movie', exact: true });
	const linkedId = await until(async () => {
		const graph = await snapshot();
		return graph.nodes.find(
			(node) =>
				node.node_type === 'mapgyver.sequence.media_block' && node.meta.label === 'Library movie'
		)?.uuid;
	}, 'No linked Video block was created');
	await until(async () => {
		const source = await mediaEdit({ kind: 'InspectSequenceBlock', block: linkedId });
		return source.duration_ms === 4500;
	}, 'Linked Video metadata did not settle');
	assert.deepEqual(await videoReference(linkedId), library);
	await linked.getByRole('button', { name: 'Library movie', exact: true }).dblclick();
	const detached = await until(async () => {
		const reference = await videoReference(linkedId);
		return reference && reference.media !== library.media && reference;
	}, 'Linked Video was not replaced in its block');
	assert.equal(await filePath(detached), replacement);
	assert.equal(await filePath(library), video);
	assert.equal(await blockCount(), 2);
	await intent({ kind: 'undo' });
	assert.deepEqual(await videoReference(linkedId), library, 'Undo lost the Video link');
	await mediaEdit({
		kind: 'DropSequenceSource',
		layer: track.uuid,
		source: solid.channel,
		start_ms: 24000,
		copy: false
	});
	const color = layer.getByRole('group', { name: 'Unrelated source', exact: true });
	await color.getByRole('button', { name: 'Unrelated source', exact: true }).dblclick();
	await color.getByRole('button', { name: 'Trim end', exact: true }).dblclick();
	assert.equal(await editor.getByRole('textbox', { name: 'Block name', exact: true }).count(), 0);
	assert.equal(await color.locator('.trim-edge').count(), 0);

	const curve = await addLayer('Curve Layer');
	const canvas = curve.locator('canvas');
	const canvasBox = await canvas.boundingBox();
	await canvas.dblclick({
		position: { x: Math.round(canvasBox.width * 0.4), y: Math.round(canvasBox.height / 2) }
	});
	const curveTime = await until(async () => {
		const graph = await snapshot();
		return graph.nodes
			.filter((node) => node.node_type === 'animation_curve_key')
			.map((key) => 1000 * child(graph, key, 'position').data.param.value.Float)
			.find((time) => Math.abs(time - 12000) < 150);
	}, 'curve key was not created');
	await canvas.click({
		position: { x: Math.round(canvasBox.width * 0.4), y: Math.round(canvasBox.height / 2) }
	});
	await page.keyboard.press('f');
	await expectView(curveTime - 500, curveTime + 500);
	await page.keyboard.press('h');
	await expectView(0, 30000);
	assert.deepEqual(await pickerCalls(), Array(3).fill('Replace Video File'));
	const after = await snapshot();
	const blocks = after.nodes.filter((node) => node.node_type === 'mapgyver.sequence.media_block');
	assert.equal(blocks.length, 3);
	const solidBlock = blocks.find((node) => node.meta.label === 'Unrelated source');
	const solidTiming = child(after, child(after, solidBlock, 'parameters'), 'parameters/timing');
	assert.equal(child(after, solidTiming, 'length_ms').data.param.value.Float, 1000);
	await page.evaluate(() => (window.isTauri = false));

	async function scrubTo(time, shift) {
		await page.mouse.move(x(time) - 25, y);
		if (shift) await page.keyboard.down('Shift');
		await page.mouse.down();
		await page.mouse.move(x(time), y, { steps: 4 });
		await page.mouse.up();
		if (shift) await page.keyboard.up('Shift');
	}
	await scrubTo(cueTime + 4 * (30000 / ruler.width), false);
	await near(scale, 'aria-valuenow', cueTime + 4 * (30000 / ruler.width), 25);
	for (const time of [cueTime, curveTime, 18500, 21500]) {
		await scrubTo(time + 4 * (30000 / ruler.width), true);
		await near(scale, 'aria-valuenow', time);
	}
	await scrubTo(cueTime - 300, false);
	await near(scale, 'aria-valuenow', cueTime - 300, 25);
	const clock = await editor
		.getByRole('button', { name: 'Current time', exact: true })
		.boundingBox();
	const clockX = clock.x + clock.width / 2;
	const clockY = clock.y + clock.height / 2;
	await page.mouse.move(clockX, clockY);
	await page.keyboard.down('Shift');
	await page.mouse.down();
	await page.mouse.move(clockX + 6, clockY);
	await near(scale, 'aria-valuenow', cueTime);
	await page.mouse.up();
	await page.keyboard.up('Shift');
	await near(scale, 'aria-valuenow', cueTime);
	await page.mouse.move(x(3000), y);
	await page.mouse.down({ button: 'right' });
	await page.mouse.move(x(24000), y, { steps: 6 });
	await page.mouse.up({ button: 'right' });
	assert.equal(await page.getByRole('menuitem', { name: 'Set end here' }).count(), 0);
	await near(overview, 'aria-valuenow', 3000, 40);
	await overview.press('Home');
	await near(overview, 'aria-valuenow', 0);
	const clickX = Math.round(x(25000));
	await page.mouse.click(clickX, y, { button: 'right' });
	await page.getByRole('menuitem', { name: 'Set end here', exact: true }).click();
	const duration = Math.round(((clickX - ruler.x) / ruler.width) * 1800) * (1000 / 60);
	await near(scale, 'aria-valuemax', duration);
	await page.getByTitle('Ctrl/Cmd+Z', { exact: true }).click();
	await near(scale, 'aria-valuemax', 30000);

	await (await contentLock(editor)).press('Space');
	await select('Editor B');
	await show('timeline', first.uuid);
	const group = tabs('timeline').locator('xpath=ancestor::*[contains(@class,"dv-groupview")][1]');
	await group.getByRole('button', { name: 'Add panel in this group', exact: true }).click();
	await page.getByRole('menuitem', { name: 'Media Editors', exact: true }).hover();
	await page
		.getByRole('menuitem')
		.filter({ has: page.getByText('Sequence Editor', { exact: true }) })
		.click();
	const peerId = await page
		.locator('.gc-dv-tab[data-panel-type="timeline"]')
		.last()
		.getAttribute('data-content-panel-id');
	assert.ok(peerId && peerId !== 'timeline');
	await show(peerId, second.uuid);
	await persistedPanelState(page, 'timeline', { sequence: first.uuid, locked: true });
	await persistedPanelState(page, peerId, { sequence: second.uuid, locked: false });
	await select('Unrelated source');
	await show(peerId, second.uuid);
	const layout = await page.evaluate(() => {
		const key = Object.keys(localStorage).find((key) => key.endsWith('layout.v1'));
		return JSON.parse(localStorage.getItem(key)).payload;
	});
	const project = path.join(directory, 'sequence-panels.mapgyver');
	assert.ok(
		(
			await post('project-save', {
				path: project,
				ui_state: { dock_layout: layout, selected_node_ids: [] }
			})
		).ok
	);
	await page.reload();
	await show(peerId, second.uuid);
	await show('timeline', first.uuid);
	await contentLock(editor, true);
	await post('project-new', {});
	await show('timeline', '');
	await post('project-load', { path: project });
	await show(peerId, second.uuid);
	await show('timeline', first.uuid);
	await (await contentLock(editor, true)).click();
	await select('Editor B');
	await show('timeline', second.uuid);
	assert.deepEqual(errors, []);
	assert.deepEqual(rejected, []);
	console.log(
		'PASS live duration, fades, trims and cues, trim resets, Video replacement, framing clips and keys, panel locking, reload and reopen'
	);
} finally {
	await browser?.close();
	await host.close();
}
