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
async function intent(value, success = true) {
	const ack = await post('intent', value);
	assert.equal(ack.success, success, JSON.stringify(ack));
	return ack.result?.value;
}
const media = (payload, success = true) => intent({
	kind: 'invokeAppOperation', namespace: 'mapgyver.media', operation: 'edit', payload
}, success);
const set = (node, value) => intent({ kind: 'setParam', node: node.node_id, value, behaviour: 'Append' });
const child = (nodes, parent, decl) => nodes.find((node) => parent.children.includes(node.node_id) && node.decl_id === decl);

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

try {
	token = (await post('session', {})).token;
	const source = { kind: 'CreateMediaByType', media_type: `blueprint::extensions::${packageId}:source` };
	await media(source, false);

	await openManager('Installed · Disabled');
	assert(await button('Apply').isDisabled());
	await dialog.getByRole('checkbox', { name: /gpu.*compute/i }).check();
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
