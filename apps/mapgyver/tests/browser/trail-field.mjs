import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { mkdir, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openNativeEditor } from './native-editor.mjs';

const [archive, output] = process.argv.slice(2);
assert(archive && output, 'Pass the Trail Field archive and a fresh evidence directory');
const directory = path.resolve(output);
await mkdir(directory);
const packageId = 'studio.trail-field';
const native = await openNativeEditor({ launchArguments: ['--install-extension', path.resolve(archive)] });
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
const graph = () => post('snapshot', { scope: 'wholeGraph' });
const node = async (uuid) => (await graph()).nodes.find((entry) => entry.uuid === uuid);
const add = async (parent, nodeType, params = []) => (await apply({
	kind: 'createUserItem', parent: parent.node_id, node_type: nodeType,
	initial_params: params.map(([decl_id, value]) => ({ decl_id, value }))
})).created_node;
const ref = (uuid) => ({ Reference: { uuid } });

async function preview(reference, label, positions, accept) {
	let rgb;
	const deadline = Date.now() + 15000;
	while (Date.now() < deadline) {
		const result = await request('browser-preview', {
			source: JSON.stringify({ kind: 'Channel', reference }), quality: 'high', refresh: true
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
	await button(`${packageId} ${status}`).click();
}

async function openField(reference) {
	await page.getByRole('tab').filter({ hasText: /^Medias$/ }).click();
	const owner = await node(reference.media);
	const tree = page.getByRole('region', { name: 'Medias', exact: true });
	await tree.locator(`[data-tree-node-id="${owner.node_id}"]`)
		.getByRole('button', { name: 'Open Trail Field', exact: true }).click();
	const canvas = page.locator('[data-extension-viewport-canvas]:visible');
	await canvas.waitFor();
	await page.getByRole('button', { name: 'Attract', exact: true }).waitFor();
	return canvas;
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
		seen.push(await preview(sequence, 'playback returns to the base preset', [[0.5, 0.85]], ([rgb]) => dark(rgb)));
		assert((await node(position.uuid)).data.param.value.Float >= 3900);
	} finally {
		await set(child(transport, timeline, 'pause'), { Trigger: [] });
	}
	assert.deepEqual((await node(tint.uuid)).data.param.value, { Color: [0, 0, 1, 1] });
	return seen;
}

try {
	token = (await post('session', {})).token;
	const source = { kind: 'CreateMediaByType', media_type: `blueprint::extensions::${packageId}:source` };
	await media(source, false);

	await openManager('Installed · Disabled');
	assert(await button('Apply').isDisabled());
	await dialog.getByRole('checkbox', { name: /gpu.*compute/i }).check();
	await dialog.getByRole('checkbox', { name: /command.*editor/i }).check();
	await button('Save Approvals').click();
	await dialog.getByText('Approvals saved.', { exact: true }).waitFor();
	await button('Apply').click();
	await button(`${packageId} Active`).waitFor();
	await button('Close').click();

	const { reference } = await media(source);
	const nodes = (await post('snapshot', { scope: 'wholeGraph' })).nodes;
	const root = nodes.find((node) => node.uuid === reference.media);
	const settings = child(nodes, root, 'extension_settings');
	assert.equal(settings.authored_type, `${packageId}:settings`);
	const tint = child(nodes, settings, 'tint');
	const texture = child(nodes, settings, 'texture');
	const gain = child(nodes, settings, 'gain');
	const decay = child(nodes, settings, 'decay');
	const observations = [];
	const initial = await preview(reference, 'visible trail without an upstream texture', stripe, (rgb) =>
		rgb.some(([r]) => r > 100) && rgb.some(dark));
	observations.push({ label: initial.label, digest: initial.digest });
	const advanced = await preview(reference, 'persistent trail advances', stripe, (rgb, digest) =>
		digest !== initial.digest && rgb.some(([r]) => r > 100) && rgb.some(dark));
	observations.push({ label: advanced.label, digest: advanced.digest });

	const { reference: green } = await media({ kind: 'CreateMedia', media_kind: 'SolidColor', label: 'Field texture' });
	await media({ kind: 'ConfigureChannel', reference: green, source: { kind: 'SolidColor', rgba: [0, 1, 0, 1] } });
	await media({ kind: 'ConfigureMediaResolution', media: green.media, size: { kind: 'Fixed', extent: { width: 23, height: 37 } } });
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
	const { reference: otherField } = await media({ ...source, label: 'Independent field' });
	observations.push(...await pointerCheck(reference, otherField, settings, decay));
	await set(texture, ref(green.channel));
	observations.push(...await sequenceCheck(reference, tint));
	await set(texture, ref('00000000-0000-0000-0000-000000000000'));
	await set(tint, { Color: [1, 0, 0, 1] });

	const { reference: composition } = await media({ kind: 'CreateMedia', media_kind: 'Composition', label: 'Shared Trail' });
	const compositionEdit = (edit) => media({ kind: 'Composition', reference: composition, edit });
	await media({ kind: 'ConfigureMediaResolution', media: composition.media, size: { kind: 'Fixed', extent: { width: 256, height: 72 } } });
	const { instances } = await compositionEdit({ kind: 'AddInstances', sources: [reference, reference] });
	const { snapshot } = await compositionEdit({ kind: 'Inspect' });
	for (const [index, x] of [[0, 64], [1, 192]]) {
		await compositionEdit({
			kind: 'ConfigureInstance', instance: instances[index].instance,
			definition: {
				...snapshot.instances[index].definition,
				transform: { position: [x, 36], scale: [1, 1], rotation_degrees: 0, pivot: [0.5, 0.5] }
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
	await openManager('Active');
	await button('Disable').click();
	await button(`${packageId} Installed · Disabled`).waitFor();
	await button('Close').click();
	const absent = await preview(composition, 'package retirement clears both placements', positions, (rgb) => rgb.every(dark));
	observations.push({ label: absent.label, digest: absent.digest });
	const projectAfterDisable = (await post('snapshot', { scope: 'wholeGraph' })).nodes;
	const mediaAfterDisable = projectAfterDisable.find((node) => node.uuid === reference.media);
	assert.equal(child(projectAfterDisable, mediaAfterDisable, 'extension_settings').uuid, settings.uuid);
	assert.deepEqual(errors, []);
	const report = { result: 'pass', observations };
	await writeFile(path.join(directory, 'trail-field.json'), JSON.stringify(report, null, 2));
	console.log(JSON.stringify(report));
} catch (error) {
	await page.screenshot({ path: path.join(directory, 'failure.png') }).catch(() => undefined);
	await writeFile(path.join(directory, 'page.txt'), await page.locator('body').ariaSnapshot()).catch(() => undefined);
	throw error;
} finally {
	await native.close();
	await writeFile(path.join(directory, 'host.log'), native.log());
}
