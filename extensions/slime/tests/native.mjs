import assert from 'node:assert/strict';
import { mkdir, readdir, readFile, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { extensionCard, openNativeEditor } from '../../../apps/mapgyver/tests/browser/native-editor.mjs';

const [archive, folder] = process.argv.slice(2);
assert(archive && folder, 'Pass the Slime archive and a new evidence directory');
const evidence = path.resolve(folder);
await mkdir(evidence);
const traces = path.join(evidence, 'traces');
const native = await openNativeEditor({
	launchArguments: ['--install-extension', path.resolve(archive)],
	environment: { MAPGYVER_NATIVE_DIAGNOSTICS: traces, MAPGYVER_GPU_PASSES: '1' }
});
const { page } = native;
const id = 'studio.slime';
let token;

async function post(route, body) {
	const result = await fetch(`${native.base}/api/ui/${route}`, {
		method: 'POST',
		headers: {
			'Content-Type': 'application/json',
			...(token && { Authorization: `Bearer ${token}` })
		},
		body: JSON.stringify(body),
		signal: AbortSignal.timeout(10000)
	});
	assert(result.ok, `${route} ${result.status}`);
	return route === 'browser-preview' ? result : result.json();
}

async function intent(body) {
	const ack = await post('intent', body);
	assert(ack.success, JSON.stringify(ack));
	return ack.result?.value;
}
const media = (payload) =>
	intent({ kind: 'invokeAppOperation', namespace: 'mapgyver.media', operation: 'edit', payload });
const set = (node, value) =>
	intent({ kind: 'setParam', node: node.node_id, value, behaviour: 'Append' });

async function preview(reference, label, check) {
	const deadline = Date.now() + 15000;
	let stats;
	while (Date.now() < deadline) {
		const response = await post('browser-preview', {
			source: JSON.stringify({ kind: 'Channel', reference }),
			quality: 'high',
			refresh: true
		});
		if (response.status === 200) {
			const jpg = Buffer.from(await response.arrayBuffer());
			stats = await page.evaluate(async (data) => {
				const image = await createImageBitmap(
					new Blob([new Uint8Array(data)], { type: 'image/jpeg' })
				);
				const { width, height } = image;
				const ctx = new OffscreenCanvas(width, height).getContext('2d');
				ctx.drawImage(image, 0, 0);
				image.close();
				const pixels = ctx.getImageData(0, 0, width, height).data;
				const sums = [0, 0, 0];
				let peak = 0;
				for (let i = 0; i < pixels.length; i += 4) {
					for (let c = 0; c < 3; c++) sums[c] += pixels[i + c];
					peak = Math.max(peak, pixels[i], pixels[i + 1], pixels[i + 2]);
				}
				const [r, g, b] = sums.map((sum) => sum / (width * height));
				return { r, g, b, peak };
			}, Array.from(jpg));
			if (check(stats)) {
				console.log(label, stats);
				await writeFile(path.join(evidence, label + '.jpg'), jpg);
				return jpg;
			}
		}
		await delay(80);
	}
	assert.fail(label + ' ' + JSON.stringify(stats));
}

const extents = [
	[1920, 1080],
	[1281, 721],
	[3840, 2160]
];
try {
	token = (await post('session', {})).token;
	page.setDefaultTimeout(12000);
	await page.getByRole('button', { name: 'Open File menu' }).click();
	await page.getByRole('menuitem', { name: 'Manage Extensions…' }).click();
	const dialog = page.getByRole('dialog', { name: 'Extensions', exact: true });
	const button = (name) => dialog.getByRole('button', { name, exact: true });
	await extensionCard(dialog, id).getByText('Active', { exact: true }).waitFor();
	await button('Close').click();

	const { reference } = await media({
		kind: 'CreateMediaByType',
		media_type: `blueprint::extensions::${id}:slime`
	});
	const resize = (width, height) =>
		media({
			kind: 'ConfigureMediaResolution',
			media: reference.media,
			size: { kind: 'Fixed', extent: { width, height } }
		});
	const { nodes } = await post('snapshot', { scope: 'wholeGraph' });
	const child = (parent, name) =>
		nodes.find((n) => parent.children.includes(n.node_id) && n.decl_id === name);
	const root = nodes.find((n) => n.uuid === reference.media);
	const parameters = child(root, 'parameters');
	const settings = child(parameters, 'extension_settings');
	const general = child(settings, 'general');
	assert.equal(general.children.length, 3);
	const count = child(general, 'agent_count');
	const background = child(general, 'background_color');
	const additive = child(general, 'additive_rendering');
	assert.deepEqual(background.data.param.value.Color, [0, 0, 0, 0]);
	assert.equal(additive.data.param.value.Float, 0);
	const main = child(settings, 'main');
	const influence = child(settings, 'influence');
	assert.equal(child(main, 'texture_color_weight'), undefined);
	assert(child(influence, 'texture_color_weight')?.data.param);
	for (const group of [main, influence]) {
		assert.equal(
			group.children.indexOf(child(group, 'color').node_id),
			group.children.indexOf(child(group, 'agent_opacity').node_id) + 1
		);
		for (const name of [
			'agent_size',
			'agent_opacity',
			'agent_speed',
			'sensor_angle',
			'rotate_angle',
			'sensor_distance',
			'color',
			'evaporation',
			'blur'
		]) {
			assert(child(group, name)?.data.param, name);
		}
	}
	await page
		.getByRole('tab')
		.filter({ hasText: /^Medias$/ })
		.click();
	await page
		.getByRole('region', { name: 'Medias', exact: true })
		.locator(`[data-tree-node-id="${root.node_id}"]`)
		.getByRole('button', { name: root.meta.label, exact: true })
		.click();
	const inspector = page.locator(`.node-inspector[data-node-id="${parameters.node_id}"]`);
	for (const label of ['General', 'Main', 'Texture Influence']) {
		await inspector.getByText(label, { exact: true }).waitFor();
	}
	await resize(...extents[0]);
	const visible = ({ r, g, peak }) => g > 25 && g > 1.5 * r && peak > 60;
	const first = await preview(reference, 'start', visible);
	await delay(1800);
	const later = await preview(reference, 'growth', visible);
	assert(!first.equals(later), 'expected moving trails');
	await set(child(main, 'color'), { Color: [0.105, 0.18, 0.43, 1] });
	await set(additive, { Float: 1 });
	await delay(400);
	await preview(reference, 'blue-glow', ({ r, b, peak }) => b > r + 2 && peak > 240);
	await set(additive, { Float: 0 });
	await set(child(main, 'color'), { Color: [0.12, 1, 0.68, 1] });
	await resize(...extents[1]);
	await preview(reference, 'uneven', visible);
	await set(count, { Int: 2000000 });
	await resize(...extents[2]);
	await delay(500);
	await preview(reference, 'two-million', visible);
	await set(child(main, 'blur'), { Float: 1 });
	await delay(500);
	await preview(reference, 'maximum-at-4k', visible);
	await set(child(main, 'blur'), { Float: 0.65 });
	await resize(...extents[1]);
	await set(child(main, 'color'), { Color: [1, 0, 0, 1] });
	await set(child(influence, 'color'), { Color: [0, 0, 1, 1] });
	const { reference: input } = await media({
		kind: 'CreateMedia',
		media_kind: 'SolidColor',
		label: 'Guide'
	});
	const guide = (rgba) =>
		media({ kind: 'ConfigureChannel', reference: input, source: { kind: 'SolidColor', rgba } });
	await guide([0, 0, 0, 1]);
	await set(child(influence, 'texture'), { Reference: { uuid: input.channel } });
	await preview(reference, 'luminance', ({ r, b }) => r > 20 && r > 3 * b);
	await set(child(influence, 'mode'), { Enum: 'Alpha' });
	await preview(reference, 'alpha', ({ r, b }) => b > 20 && b > 3 * r);
	const weight = child(influence, 'weight');
	await set(weight, { Float: 0.5 });
	await preview(reference, 'half-weight', ({ r, b }) => r > 20 && Math.abs(r - b) < 5);
	await set(weight, { Float: 0 });
	await preview(reference, 'zero-weight', ({ r, b }) => r > 20 && b < 5);
	await set(weight, { Float: 1 });
	await guide([0, 1, 0, 1]);
	await set(child(influence, 'texture_color_weight'), { Float: 1 });
	await preview(reference, 'texture-color', ({ r, g, b }) => g > 20 && g > 3 * Math.max(r, b));
	await set(child(influence, 'evaporation'), { Float: 1 });
	await set(child(influence, 'agent_opacity'), { Float: 0 });
	await preview(reference, 'empty', ({ peak }) => peak < 5);
	await intent({ kind: 'undo' });
	await preview(reference, 'undo', visible);

	// A dense, stationary colony gives full green coverage over a red background.
	await set(child(influence, 'agent_speed'), { Float: 0 });
	await set(child(influence, 'agent_opacity'), { Float: 1 });
	await resize(320, 180);
	await set(background, { Color: [1, 0, 0, 1] });
	const green = ({ r, g, b }) => r < 8 && g > 245 && b < 8;
	const white = ({ r, g, b }) => Math.min(r, g, b) > 245;
	await preview(reference, 'over', green);
	await set(additive, { Float: 0.5 });
	await preview(reference, 'half', ({ r, g, b }) => r > 245 && g > 245 && b > 160 && b < 210);
	await set(additive, { Float: 1 });
	await preview(reference, 'plus', white);
	await set(background, { Color: [0, 0, 0, 0] });
	await preview(reference, 'emissive', white);

	// With no surviving history, even maximum blur must leave new deposits sharp.
	const blur = child(influence, 'blur');
	const evaporation = child(influence, 'evaporation');
	await set(blur, { Float: 0 });
	await set(count, { Int: 300 });
	const dots = ({ g, peak }) => g < 5 && peak > 160;
	const sharp = await preview(reference, 'sharp', dots);
	await set(blur, { Float: 1 });
	await delay(250);
	assert.deepEqual(await preview(reference, 'fresh-at-max', dots), sharp);

	// Stop the agents with a retained field. Blur alone must spread those
	// existing points, and the spread must persist after blur returns to zero.
	await set(blur, { Float: 0 });
	await set(evaporation, { Float: 0 });
	await delay(250);
	await set(count, { Int: 0 });
	await delay(200);
	await preview(reference, 'retained-dots', dots);
	await set(blur, { Float: 1 });
	const spread = ({ g, peak }) => g > 12 && peak < 160;
	await preview(reference, 'diffused-history', spread);
	await set(blur, { Float: 0 });
	await delay(250);
	await preview(reference, 'retained-spread', spread);
	await set(evaporation, { Float: 1 });
	await preview(reference, 'history-cleared', ({ peak }) => peak < 5);
	await set(blur, { Float: 0.65 });
	await set(count, { Int: 2000000 });

	// Confirm transparency against a separate layer, including at the additive endpoint.
	const { reference: comp } = await media({
		kind: 'CreateMedia',
		media_kind: 'Composition',
		label: 'Blend'
	});
	const size = { kind: 'Fixed', extent: { width: 320, height: 180 } };
	for (const item of [comp, input])
		await media({ kind: 'ConfigureMediaResolution', media: item.media, size });
	await set(child(influence, 'texture_color_weight'), { Float: 0 });
	await set(child(influence, 'color'), { Color: [0, 1, 0, 1] });
	await guide([1, 0, 0, 1]);
	await media({
		kind: 'Composition',
		reference: comp,
		edit: { kind: 'AddInstances', sources: [reference, input] }
	});
	await preview(comp, 'additive-layer', white);
	await set(child(influence, 'agent_opacity'), { Float: 0.02 });
	await preview(comp, 'additive-over-red', ({ r, g, b }) => r > 245 && g > 150 && b < 10);
	await set(child(influence, 'agent_opacity'), { Float: 1 });
	await set(additive, { Float: 0 });
	await preview(comp, 'alpha-layer', green);
	await set(count, { Int: 0 });
	await preview(comp, 'transparent', ({ r, g, b }) => r > 245 && g < 8 && b < 8);

	// White lanes cover a quarter of the test mask. With identical motion
	// profiles, the green-to-red ratio measures how many agents follow them.
	const mask = await page.evaluate(async () => {
		const canvas = new OffscreenCanvas(320, 180);
		const ctx = canvas.getContext('2d');
		ctx.fillStyle = 'black';
		ctx.fillRect(0, 0, 320, 180);
		ctx.fillStyle = 'white';
		for (let x = 15; x < 320; x += 40) ctx.fillRect(x, 0, 10, 180);
		return Array.from(new Uint8Array(await (await canvas.convertToBlob()).arrayBuffer()));
	});
	const file = path.join(evidence, 'lanes.png');
	await writeFile(file, Buffer.from(mask));
	const { reference: picture } = await media({
		kind: 'CreateMedia',
		media_kind: 'Picture',
		label: 'Lanes'
	});
	await media({
		kind: 'ImportPicture',
		target: picture,
		locator: { kind: 'absolute', path: file },
		label: null
	});
	await set(child(influence, 'texture'), { Reference: { uuid: picture.channel } });
	await set(child(influence, 'mode'), { Enum: 'Luminance' });
	const pathWeight = child(influence, 'path_weight');
	await set(pathWeight, { Float: 0 });
	for (const group of [main, influence]) {
		await set(child(group, 'blur'), { Float: 0 });
		await set(child(group, 'agent_speed'), { Float: 1 });
		await set(child(group, 'agent_opacity'), { Float: 1 });
		await set(child(group, 'sensor_distance'), { Float: 6 });
		await set(child(group, 'evaporation'), { Float: 1 });
	}
	await resize(321, 181);
	await set(count, { Int: 6000 });
	await preview(reference, 'free', ({ r, g }) => r > 2 * g && g > 3);
	await set(pathWeight, { Float: 1 });
	await preview(reference, 'guided', ({ r, g }) => g > r && g > 5);
} catch (error) {
	await writeFile(path.join(evidence, 'page.txt'), await page.locator('body').ariaSnapshot());
	await writeFile(
		path.join(evidence, 'snapshot.json'),
		JSON.stringify(await post('snapshot', { scope: 'wholeGraph' }))
	);
	throw error;
} finally {
	await native.close();
	await writeFile(path.join(evidence, 'host.log'), native.log());
}

const sizes = new Set();
for (const file of await readdir(traces)) {
	if (!file.endsWith('.jsonl')) continue;
	for (const line of (await readFile(path.join(traces, file), 'utf8')).trim().split('\n')) {
		const pass = JSON.parse(line).event?.GpuPass?.work.Render;
		if (pass?.stage === 'Compute') sizes.add(`${pass.width}x${pass.height}`);
	}
}
for (const [w, h] of extents)
	assert(sizes.has(`${w}x${h}`), 'Missing compute pass at ' + w + 'x' + h);
console.log('Slime passed', [...sizes]);
