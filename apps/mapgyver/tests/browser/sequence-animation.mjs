import assert from 'node:assert/strict';
import { mkdtemp } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { chromium } from 'playwright-core';
import { openInitialScreenHeadless } from '../headless/initial-screen-host.mjs';
import { observeRejectedRequests } from './intent-observer.mjs';

const directory = await mkdtemp(path.resolve('target/sequence-animation-'));
const host = await openInitialScreenHeadless(directory, { frontend: true });
let browser;
try {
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
	token = (await post('session', {})).token;
	const nodes = async () => (await post('snapshot', { scope: 'wholeGraph' })).nodes;
	const intent = async (payload) => {
		const ack = await post('intent', payload);
		assert.ok(ack.success, JSON.stringify(ack));
		return ack.result?.value;
	};
	const edit = (payload) =>
		intent({ kind: 'invokeAppOperation', namespace: 'mapgyver.media', operation: 'edit', payload });
	const { reference: solid } = await edit({
		kind: 'CreateMedia',
		media_kind: 'SolidColor',
		label: 'Color Library'
	});
	await edit({ kind: 'CreateMedia', media_kind: 'Sequence', label: 'Animated Timeline' });
	const timeline = (await nodes()).find((node) => node.node_type === 'golden.timeline.sequence');
	await intent({
		kind: 'createUserItem',
		parent: timeline.node_id,
		node_type: 'mapgyver.sequence.media_layer',
		initial_params: []
	});
	const layer = (await nodes()).find((node) => node.node_type === 'mapgyver.sequence.media_layer');
	await edit({
		kind: 'DropSequenceSource',
		layer: layer.uuid,
		source: solid.channel,
		start_ms: 1000,
		copy: false
	});
	const block = (await nodes()).find((node) => node.node_type === 'mapgyver.sequence.media_block');
	await edit({
		kind: 'SetSequenceBlockTiming',
		block: block.uuid,
		start_ms: null,
		length_ms: 5000,
		offset_ms: null,
		fade_in_ms: null,
		fade_out_ms: null
	});
	await intent({
		kind: 'createUserItem',
		parent: timeline.node_id,
		node_type: 'mapgyver.sequence.audio_layer',
		initial_params: []
	});
	const audioLayer = (await nodes()).find(
		(node) => node.node_type === 'mapgyver.sequence.audio_layer'
	);
	await intent({
		kind: 'createUserItem',
		parent: audioLayer.node_id,
		node_type: 'mapgyver.sequence.audio_block',
		initial_params: []
	});
	browser = await chromium.launch();
	const page = await browser.newPage({ viewport: { width: 1600, height: 1000 } });
	page.setDefaultTimeout(10000);
	const errors = [];
	const rejected = observeRejectedRequests(page, () => 'Sequence parameter animation');
	page.on('pageerror', (error) => errors.push(String(error)));
	await page.goto(host.base);
	const tab = (id) => page.locator(`.gc-dv-tab[data-content-panel-id="${id}"]`);
	await tab('media-manager').click();
	await page.getByRole('button', { name: 'Animated Timeline', exact: true }).click();
	await tab('timeline').click();
	const editor = page.locator('[data-panel-id="timeline"][data-editor-sequence]');
	const clip = editor.locator(`[data-sequence-block="${block.uuid}"]`);
	const body = clip.locator('.block button').filter({ has: page.locator('[data-block-label]') });
	const item = (name) => page.getByRole('menuitem', { name, exact: true });
	async function menu(...path) {
		await body.click({ button: 'right' });
		await item('Animate').hover();
		for (const label of path) await item(label).hover();
	}
	await menu('Parameters', 'Positioning');
	assert.equal(await item('Add Audio File').count(), 0);
	assert.equal(await item('Picture').count(), 0);
	await item('Rotation').click();
	const rotation = editor.getByRole('group', { name: 'Rotation animation editor' });
	await rotation.locator('canvas').waitFor();
	assert.equal(await clip.locator('canvas').count(), 0, 'animation belongs below the block row');
	await rotation.getByRole('button', { name: 'Hide animation lane' }).click();
	await rotation.waitFor({ state: 'detached' });
	await menu('Parameters', 'Positioning');
	await item('Rotation Hidden').click();
	await rotation.locator('canvas').waitFor();
	await menu('Parameters', 'Positioning');
	await item('Remove Rotation animation').click();
	await rotation.waitFor({ state: 'detached' });
	await page.getByTitle('Ctrl/Cmd+Z', { exact: true }).click();
	await rotation.waitFor();
	const colorTarget = (
		await edit({ kind: 'InspectSequenceAnimations', block: block.uuid })
	).targets.find((row) => row.label === 'Color');
	assert.deepEqual(colorTarget.path, ['Media Parameters']);
	await menu('Media Parameters');
	assert.equal(await item('Resolution').count(), 0);
	await item('Color').click();
	const gradient = editor.getByRole('group', { name: 'Color animation editor' });
	await gradient.getByRole('button', { name: 'Gradient stop at 100 percent' }).waitFor();
	await gradient.locator('.gradient-track').dblclick();
	await gradient.getByRole('button', { name: 'Gradient stop at 50 percent' }).waitFor();
	await menu('Parameters', 'Positioning');
	await item('Fit Mode').click();
	const fit = editor.getByRole('group', { name: 'Fit Mode animation editor' });
	await fit.locator('.step-plot').dblclick();
	await fit.getByRole('button', { name: 'Key at 50 percent' }).click();
	await fit.getByLabel('Key value', { exact: true }).waitFor();
	const audio = editor
		.locator('[data-audio-block] .block button')
		.filter({ has: page.locator('[data-block-label]') });
	await audio.click({ button: 'right' });
	await item('Animate').hover();
	await item('Gain Envelope').click();
	const envelope = editor.getByRole('group', { name: 'Gain envelope editor' });
	const canvas = envelope.locator('canvas');
	await canvas.waitFor();
	await envelope.getByText('0 dB', { exact: true }).waitFor();
	const bounds = await canvas.boundingBox();
	await canvas.dblclick({ position: { x: bounds.width / 2, y: bounds.height * 0.75 } });
	const envelopeLaneUuid = await envelope.getAttribute('data-sequence-animation-lane');
	async function envelopeKeys() {
		const graph = await nodes();
		const lane = graph.find((node) => node.uuid === envelopeLaneUuid);
		const curve = graph.find(
			(node) => lane.children.includes(node.node_id) && node.node_type === 'animation_curve'
		);
		return graph.filter(
			(node) => curve.children.includes(node.node_id) && node.node_type === 'animation_curve_key'
		).length;
	}
	const keyDeadline = Date.now() + 5000;
	while ((await envelopeKeys()) < 3) {
		assert.ok(Date.now() < keyDeadline, 'The audio lane did not author a gain key');
		await delay(30);
	}
	await envelope.getByRole('button', { name: 'Hide gain envelope lane' }).click();
	await envelope.waitFor({ state: 'detached' });
	assert.equal(await envelopeKeys(), 3);
	await intent({
		kind: 'duplicateNode',
		source: block.node_id,
		new_parent: layer.node_id,
		new_prev_sibling: block.node_id,
		initial_params: []
	});
	const duplicate = (await nodes()).find(
		(node) => node.node_type === 'mapgyver.sequence.media_block' && node.uuid !== block.uuid
	);
	const originalTracks = (await edit({ kind: 'InspectSequenceAnimations', block: block.uuid }))
		.targets;
	const duplicateTracks = (await edit({ kind: 'InspectSequenceAnimations', block: duplicate.uuid }))
		.targets;
	const animated = (rows, label) => rows.find((row) => row.label === label && row.lane);
	assert.notEqual(
		animated(originalTracks, 'Rotation').parameter,
		animated(duplicateTracks, 'Rotation').parameter
	);
	assert.equal(
		animated(originalTracks, 'Color').parameter,
		animated(duplicateTracks, 'Color').parameter
	);
	assert.notEqual(animated(originalTracks, 'Color').lane, animated(duplicateTracks, 'Color').lane);
	assert.deepEqual(errors, []);
	assert.deepEqual(rejected, []);
	console.log(
		JSON.stringify({ result: 'pass', editors: ['curve', 'gradient', 'step', 'gain envelope'] })
	);
} finally {
	await browser?.close();
	await host.close();
}
