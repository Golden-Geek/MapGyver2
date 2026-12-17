import assert from 'node:assert/strict';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openNativeEditor } from './native-editor.mjs';

const [archive] = process.argv.slice(2);
assert(archive, 'Pass the Pointer Lamp archive');
const native = await openNativeEditor({ launchArguments: ['--install-extension', path.resolve(archive)] });
const { page } = native;
let token;

async function post(route, payload) {
	const response = await fetch(`${native.base}/api/ui/${route}`, {
		method: 'POST',
		headers: { 'Content-Type': 'application/json', ...(token && { Authorization: `Bearer ${token}` }) },
		body: JSON.stringify(payload),
		signal: AbortSignal.timeout(6000)
	});
	assert(response.ok, `${route} returned ${response.status}`);
	return response;
}

async function intent(value) {
	const ack = await (await post('intent', value)).json();
	assert.equal(ack.success, true, JSON.stringify(ack));
	return ack.result?.value;
}

const media = (payload) => intent({ kind: 'invokeAppOperation', namespace: 'mapgyver.media', operation: 'edit', payload });
const red = ([r, g, b]) => r > 230 && g < 20 && b < 20;
const green = ([r, g, b]) => g > 230 && r < 20 && b < 20;

async function expectPixel(reference, x, y, matches) {
	const deadline = Date.now() + 10000;
	let pixel;
	while (Date.now() < deadline) {
		const response = await post('browser-preview', {
			source: JSON.stringify({ kind: 'Channel', reference }), quality: 'high', refresh: true
		});
		if (response.status === 200) {
			const image = Array.from(new Uint8Array(await response.arrayBuffer()));
			pixel = await page.evaluate(async ({ image, x, y }) => {
				const bitmap = await createImageBitmap(new Blob([new Uint8Array(image)], { type: 'image/jpeg' }));
				const canvas = new OffscreenCanvas(bitmap.width, bitmap.height);
				const ctx = canvas.getContext('2d');
				ctx.drawImage(bitmap, 0, 0);
				bitmap.close();
				return Array.from(ctx.getImageData(Math.floor(x * canvas.width), Math.floor(y * canvas.height), 1, 1).data);
			}, { image, x, y });
			if (matches(pixel)) return pixel;
		}
		await delay(80);
	}
	assert.fail(`Unexpected preview pixel at (${x}, ${y}): ${pixel}`);
}

try {
	token = (await (await post('session', {})).json()).token;
	const dialog = page.getByRole('dialog', { name: 'Extensions', exact: true });
	await page.getByRole('button', { name: 'Open File menu' }).click();
	await page.getByRole('menuitem', { name: 'Manage Extensions…' }).click();
	await dialog.getByRole('button', { name: 'fixture.pointer-lamp Installed · Disabled', exact: true }).click();
	await dialog.getByRole('checkbox', { name: /gpu.*compute/i }).check();
	await dialog.getByRole('checkbox', { name: /command.*aim/i }).check();
	await dialog.getByRole('button', { name: 'Save Approvals' }).click();
	await dialog.getByText('Approvals saved.', { exact: true }).waitFor();
	await dialog.getByRole('button', { name: 'Apply' }).click();
	await dialog.getByRole('button', { name: 'fixture.pointer-lamp Active', exact: true }).waitFor();
	await dialog.getByRole('button', { name: 'Close', exact: true }).click();
	const { reference } = await media({ kind: 'CreateMediaByType', media_type: 'blueprint::extensions::fixture.pointer-lamp:lamp' });
	await media({ kind: 'ConfigureMediaResolution', media: reference.media,
		size: { kind: 'Fixed', extent: { width: 481, height: 273 } } });
	const before = await expectPixel(reference, 0.5, 0.5, red);
	const { nodes } = await (await post('snapshot', { scope: 'wholeGraph' })).json();
	const root = nodes.find(({ uuid }) => uuid === reference.media);
	const light = nodes.find(({ decl_id }) => decl_id === 'light');
	assert(light);
	await intent({ kind: 'setParam', node: light.node_id, value: { Color: [0, 1, 0, 1] }, behaviour: 'Append' });
	const recolored = await expectPixel(reference, 0.5, 0.5, green);
	await page.getByRole('tab').filter({ hasText: /^Medias$/ }).click();
	await page.getByRole('region', { name: 'Medias', exact: true })
		.locator(`[data-tree-node-id="${root.node_id}"]`)
		.getByRole('button', { name: 'Open Aim Lamp', exact: true }).click();
	const canvas = page.locator('[data-extension-viewport-canvas]:visible');
	await canvas.waitFor();
	await page.getByText('Hold to aim the lamp.', { exact: true }).waitFor();
	const box = await canvas.boundingBox();
	assert(box);
	await page.mouse.move(box.x + box.width * 0.23, box.y + box.height * 0.71);
	await page.mouse.down();
	const aimed = await expectPixel(reference, 0.23, 0.71, green).finally(() => page.mouse.up());
	await expectPixel(reference, 0.5, 0.5, green);
	console.log(JSON.stringify({ result: 'pass', before, recolored, aimed }));
} catch (error) {
	console.error(native.log());
	throw error;
} finally {
	await native.close();
}
