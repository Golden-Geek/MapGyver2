// Ordinary native workbench, public project intents and actual rendered preview pixels.
// Run with --dev for a development binary. Use --feedback-loop or --lens-flare for a focused check.
import assert from 'node:assert/strict';
import { writeFile } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openNativeEditor } from './native-editor.mjs';

const development = process.argv.includes('--dev');
let vite;
const native = await openNativeEditor({
	development,
	prepareFrontend: development
		? async (port, directory) => {
				const { createServer } = await import('vite');
				vite = await createServer({
					root: path.resolve('apps/mapgyver/ui'),
					cacheDir: path.join(directory, 'vite-cache'),
					define: { 'import.meta.env.VITE_GC_UI_BACKEND_PORT': JSON.stringify(String(port)) },
					server: { host: '127.0.0.1', port: 0 }
				});
				await vite.listen();
				return vite.resolvedUrls.local[0];
			}
		: undefined
}).catch(async (error) => {
	await vite?.close();
	throw error;
});
const { page } = native;
if (development) page.setDefaultTimeout(20000);
const errors = [];
page.on('pageerror', (error) => errors.push(String(error)));
let token;
async function request(route, body) {
	const response = await fetch(native.base + '/api/ui/' + route, {
		method: 'POST',
		headers: {
			'Content-Type': 'application/json',
			...(token ? { Authorization: `Bearer ${token}` } : {})
		},
		body: JSON.stringify(body),
		signal: AbortSignal.timeout(8000)
	});
	assert(response.ok, `${route}: ${response.status} ${response.ok ? '' : await response.text()}`);
	return response;
}
const post = async (route, body) => (await request(route, body)).json();
async function intent(value) {
	const ack = await post('intent', value);
	assert(ack.success, JSON.stringify(ack));
	return ack;
}
const edit = async (payload) =>
	(
		await intent({
			kind: 'invokeAppOperation',
			namespace: 'mapgyver.media',
			operation: 'edit',
			payload
		})
	).result.value;
const graph = async () => (await post('snapshot', { scope: 'wholeGraph' })).nodes;
const child = (nodes, parent, decl) =>
	nodes.find((node) => parent.children.includes(node.node_id) && node.decl_id === decl);
const set = (node, value) =>
	intent({ kind: 'setParam', node: node.node_id, value, behaviour: 'Append' });

async function preview(reference, phase, accepts, positions = [[0.5, 0.5]]) {
	const deadline = Date.now() + 15000;
	let rgb;
	while (Date.now() < deadline) {
		const frame = await request('browser-preview', {
			source: JSON.stringify({ kind: 'Channel', reference }),
			quality: 'high',
			refresh: true
		});
		if (frame.status === 200) {
			const samples = await page.evaluate(
				async ({ data, positions }) => {
					const bitmap = await createImageBitmap(
						new Blob([new Uint8Array(data)], { type: 'image/jpeg' })
					);
					const canvas = new OffscreenCanvas(bitmap.width, bitmap.height);
					const ctx = canvas.getContext('2d');
					ctx.drawImage(bitmap, 0, 0);
					bitmap.close();
					return positions.map(([x, y]) =>
						Array.from(
							ctx.getImageData(Math.floor(x * canvas.width), Math.floor(y * canvas.height), 1, 1)
								.data
						).slice(0, 3)
					);
				},
				{ data: Array.from(new Uint8Array(await frame.arrayBuffer())), positions }
			);
			rgb = positions.length === 1 ? samples[0] : samples;
			if (accepts(rgb)) return { phase, rgb };
		}
		await delay(60);
	}
	assert.fail(`${phase}: ${JSON.stringify(rgb)}\n${native.log()}`);
}

const create = async (label, media_kind = 'Shader') => {
	const { reference } = await edit({ kind: 'CreateMedia', media_kind, label });
	await edit({
		kind: 'ConfigureMediaResolution',
		media: reference.media,
		size: { kind: 'Fixed', extent: { width: 64, height: 32 } }
	});
	return reference;
};
const shader = (reference, code, format = 'GLSL', texture = null) =>
	edit({
		kind: 'ConfigureChannel',
		reference,
		source: {
			kind: 'Shader',
			format,
			input: { kind: 'Embedded', code },
			textures: [texture, null, null, null]
		}
	});
const sample = (x) => [x / 64, 0.5];
const black = (rgb) => rgb.every((component) => component < 10);
const red = ([r, g, b]) => r > 240 && g < 15 && b < 15;
const manager = page.getByRole('region', { name: 'Medias', exact: true });

async function checkLensFlare() {
	const source = await create('Lens Flare test lights');
	const resolution = (width, height) =>
		edit({
			kind: 'ConfigureMediaResolution',
			media: source.media,
			size: { kind: 'Fixed', extent: { width, height } }
		});
	await resolution(256, 160);
	const light = (x, y) =>
		shader(
			source,
			`void main() {
		vec2 center = vec2(${x}, ${y}) * iResolution.xy;
		float bright = 1.0 - smoothstep(4.0, 5.0, length(gl_FragCoord.xy - center));
		fragColor = vec4(vec3(bright), 1.0);
	}`
		);
	await light(0.24, 0.32);
	const row = manager.getByRole('treeitem', { name: 'Lens Flare test lights', exact: true });
	await row.getByRole('button', { name: 'Lens Flare test lights', exact: true }).click();
	let nodes = await graph();
	const media = nodes.find((node) => node.uuid === source.media);
	const fx = child(nodes, media, 'fx');
	const inspector = page.locator(`.node-inspector[data-node-id="${fx.node_id}"]`);
	await inspector.getByRole('button', { name: 'Add child item', exact: true }).click();
	await page.getByRole('menuitem', { name: 'Image', exact: true }).hover();
	const menuItem = page.getByRole('menuitem', { name: 'Lens Flare', exact: true });
	await menuItem.locator('img').waitFor();
	await menuItem.click();
	nodes = await graph();
	const children = nodes.find((node) => node.node_id === fx.node_id).children;
	const flare = nodes.find(
		(node) => children.includes(node.node_id) && node.node_type === 'mapgyver.media.fx.lens_flare'
	);
	const style = child(nodes, flare, 'style');
	const threshold = child(nodes, flare, 'threshold');
	const intensity = child(nodes, flare, 'intensity');
	const size = child(nodes, flare, 'size');
	assert.equal(style.data.param.value.Enum, 'Anamorphic');
	const ghost = [0.76, 0.68];
	const movedGhost = [0.68, 0.77];
	const blueGhost = ([r, g, b]) => b > 45 && b > r + 12 && g > r + 8;
	const warmRay = ([r, g, b]) => r > 20 && r >= g && g >= b;
	const observations = [];
	const profile = (y) => Array.from({ length: 25 }, (_, i) => [0.31 + i * 0.015, y]);
	const noiseSamples = [
		[0.38, 0.74],
		[0.62, 0.74]
	];
	const streakIsContinuous = (samples) =>
		samples.every(
			([r, , b], i) => b > 24 && b > r + 12 && (i === 0 || Math.abs(b - samples[i - 1][2]) < 20)
		);
	const hdLight = (shift, marker) =>
		shader(
			source,
			`void main() {
		vec2 uv = gl_FragCoord.xy / iResolution.xy;
		vec2 center = vec2(0.24, 0.32) * iResolution.xy + vec2(${shift});
		float bright = 1.0 - smoothstep(7.0, 9.0, length(gl_FragCoord.xy - center));
		if (all(equal(ivec2(gl_FragCoord.xy), ivec2(vec2(0.16, 0.74) * iResolution.xy)))) bright = 1.0;
		if (all(equal(ivec2(gl_FragCoord.xy), ivec2(vec2(0.81, 0.74) * iResolution.xy)))) bright = 4.0;
		if (uv.x > 0.9 && uv.y > 0.9) bright = ${marker.toFixed(2)};
		fragColor = vec4(vec3(bright), 1.0);
	}`
		);
	const markerSample = [0.95, 0.95];
	await resolution(1280, 720);
	await hdLight(0.0, 0.1);
	const steady = await preview(
		source,
		'Anamorphic draws a continuous blue streak over a third of the frame',
		(rgb) =>
			rgb.at(-1)[0] > 70 &&
			rgb.at(-1)[0] < 105 &&
			streakIsContinuous(rgb.slice(0, -3)) &&
			rgb.slice(-3, -1).every(black),
		[...profile(0.32), ...noiseSamples, markerSample]
	);
	observations.push(steady);
	await hdLight(1.75, 0.2);
	observations.push(
		await preview(
			source,
			'A subpixel move preserves the streak without relighting the isolated hot pixel',
			(rgb) =>
				rgb.at(-1)[0] > 115 &&
				rgb.slice(-3, -1).every(black) &&
				streakIsContinuous(rgb.slice(0, -3)) &&
				rgb.slice(0, -3).every((p, i) => Math.abs(p[2] - steady.rgb[i][2]) < 18),
			[...profile(0.32 + 1.75 / 720), ...noiseSamples, markerSample]
		)
	);
	await set(size, { Float: 0.25 });
	observations.push(
		await preview(source, 'Size shortens the streak tail', black, [[0.6, 0.32 + 1.75 / 720]])
	);
	await set(size, { Float: 1 });
	await resolution(256, 160);
	await light(0.24, 0.32);
	await set(style, { Enum: 'Cinematic' });
	observations.push(
		await preview(source, 'Cinematic reflects a bright light across the center', blueGhost, [ghost])
	);
	await light(0.32, 0.23);
	observations.push(
		await preview(
			source,
			'Automatic reflections follow the light',
			([old, moved]) => black(old) && blueGhost(moved),
			[ghost, movedGhost]
		)
	);
	await light(0.24, 0.32);
	await set(threshold, { Float: 1.1 });
	observations.push(await preview(source, 'Threshold suppresses the reflection', black, [ghost]));
	await set(threshold, { Float: 0.72 });
	await set(style, { Enum: 'Anamorphic' });
	observations.push(
		await preview(
			source,
			'Anamorphic produces a blue horizontal streak',
			([on, off]) => blueGhost(on) && black(off),
			[
				[0.35, 0.32],
				[0.35, 0.55]
			]
		)
	);
	await set(style, { Enum: 'Starburst' });
	observations.push(
		await preview(
			source,
			'Starburst adds warm horizontal and diagonal rays',
			([horizontal, diagonal]) => warmRay(horizontal) && warmRay(diagonal),
			[
				[0.3, 0.32],
				[0.275, 0.417]
			]
		)
	);
	await set(intensity, { Float: 0 });
	observations.push(
		await preview(source, 'Zero intensity leaves the source untouched', black, [[0.3, 0.32]])
	);
	await intent({ kind: 'undo' });
	observations.push(await preview(source, 'Undo restores the starburst', warmRay, [[0.3, 0.32]]));
	const project = path.join(native.directory, 'Lens Flare.mapgyver');
	await set(style, { Enum: 'Anamorphic' });
	assert((await post('project-save', { path: project })).ok);
	await set(style, { Enum: 'Cinematic' });
	observations.push(
		await preview(source, 'Changing the style restores the reflected ghost', blueGhost, [ghost])
	);
	await post('project-load', { path: project });
	observations.push(
		await preview(
			source,
			'Project reload restores the saved anamorphic streak',
			([line, reflected]) => blueGhost(line) && black(reflected),
			[[0.55, 0.32], ghost]
		)
	);
	return observations;
}

async function checkFeedbackLoop() {
	const observations = [];
	const loopSource = await create('Feedback Loop test strip');
	await shader(
		loopSource,
		`void main() {
			float red = gl_FragCoord.x < 8.0 ? 1.0 : 0.0;
			fragColor = vec4(red, 0.0, 0.0, 1.0);
		}`
	);
	const loopSourceRow = manager.getByRole('treeitem', {
		name: 'Feedback Loop test strip',
		exact: true
	});
	await loopSourceRow
		.getByRole('button', { name: 'Feedback Loop test strip', exact: true })
		.click();
	let nodes = await graph();
	const loopMedia = nodes.find((node) => node.uuid === loopSource.media);
	const loopManager = child(nodes, loopMedia, 'fx');
	await page
		.locator(`.node-inspector[data-node-id="${loopManager.node_id}"]`)
		.getByRole('button', { name: 'Add child item', exact: true })
		.click();
	await page.getByRole('menuitem', { name: 'Temporal', exact: true }).hover();
	const loopMenuItem = page.getByRole('menuitem', { name: 'Feedback Loop', exact: true });
	await loopMenuItem.locator('img').waitFor();
	await loopMenuItem.click();
	await loopSourceRow.getByRole('img', { name: 'Has FX' }).waitFor();
	await loopSourceRow.locator('.outliner-item-content > div[aria-hidden="true"]').click();
	await manager
		.getByRole('treeitem', { name: 'Feedback Loop', exact: true })
		.getByRole('button', { name: 'Feedback Loop', exact: true })
		.click();
	nodes = await graph();
	const loop = nodes.find((node) => node.node_type === 'mapgyver.media.fx.feedback_loop');
	await page
		.locator(`.node-inspector.root[data-node-id="${loop.node_id}"]`)
		.getByText('Hue Shift', { exact: true })
		.waitFor();
	const loopControl = (decl) => child(nodes, loop, decl);
	await set(loopControl('zoom'), { Float: 1 });
	await set(loopControl('rotation'), { Float: 0 });
	await set(loopControl('offset'), { Vec2: [0.125, 0] });
	const trailPoints = [4, 12, 20].map(sample);
	const redTrail = ([r, g, b]) => r > 190 && g < 20 && b < 20;
	const hasTrail = ([first, second, third]) => red(first) && redTrail(second) && redTrail(third);
	const stripOnly = ([first, second, third]) => red(first) && black(second) && black(third);
	const nearGray = ([r, g, b]) => r > 85 && Math.abs(r - g) < 10 && Math.abs(r - b) < 10;
	observations.push(
		await preview(
			loopSource,
			'Feedback Loop repeats its own output across frames',
			hasTrail,
			trailPoints
		)
	);
	await set(loopControl('saturation'), { Float: 0 });
	observations.push(
		await preview(
			loopSource,
			'Feedback Loop desaturates echoes while preserving the original color',
			([first, second]) => red(first) && nearGray(second),
			trailPoints
		)
	);
	await intent({ kind: 'undo' });
	observations.push(await preview(loopSource, 'Undo restores trail color', hasTrail, trailPoints));
	await set(loopControl('hue_shift'), { Float: 30 });
	observations.push(
		await preview(
			loopSource,
			'Feedback Loop shifts the hue again on each pass',
			([first, second, third]) => red(first) && second[1] > 100 && third[1] > second[1] + 30,
			trailPoints
		)
	);
	await set(loopControl('hue_shift'), { Float: 0 });
	await set(loopControl('source_opacity'), { Float: 0 });
	observations.push(
		await preview(
			loopSource,
			'Zero Source Opacity stops injecting the strip',
			(rgb) => rgb.every(black),
			trailPoints
		)
	);
	await intent({ kind: 'undo' });
	await set(loopControl('blend'), { Enum: 'Source Over' });
	observations.push(
		await preview(
			loopSource,
			'Source Over covers the echoes with the opaque input',
			stripOnly,
			trailPoints
		)
	);
	await set(loopControl('blend'), { Enum: 'Lighten' });
	await set(loopControl('offset'), { Vec2: [-0.125, 0] });
	await set(loopControl('edges'), { Enum: 'Wrap' });
	observations.push(
		await preview(loopSource, 'Wrap brings the trail back at the opposite edge', redTrail, [
			sample(60)
		])
	);
	await set(loopControl('edges'), { Enum: 'Transparent' });
	await set(loopControl('offset'), { Vec2: [0.125, 0] });
	const loopProject = path.join(native.directory, 'Feedback Loop.mapgyver');
	assert((await post('project-save', { path: loopProject })).ok);
	await intent({ kind: 'patchMeta', node: loop.node_id, patch: { enabled: false } });
	observations.push(
		await preview(loopSource, 'Bypassed Feedback Loop shows only the input', stripOnly, trailPoints)
	);
	await post('project-load', { path: loopProject });
	observations.push(
		await preview(loopSource, 'Reload restores the authored Feedback Loop', hasTrail, trailPoints)
	);

	return observations;
}

async function checkOtherEffects() {
	const { reference } = await edit({
		kind: 'CreateMedia',
		media_kind: 'SolidColor',
		label: 'Built-in FX source'
	});
	const color = (rgba) =>
		edit({ kind: 'ConfigureChannel', reference, source: { kind: 'SolidColor', rgba } });
	await color([0, 1, 0, 1]);
	await edit({
		kind: 'ConfigureMediaResolution',
		media: reference.media,
		size: { kind: 'Fixed', extent: { width: 48, height: 32 } }
	});

	const sourceRow = manager.getByRole('treeitem', { name: 'Built-in FX source', exact: true });
	await sourceRow.getByRole('button', { name: 'Built-in FX source', exact: true }).click();
	let nodes = await graph();
	const source = nodes.find((node) => node.uuid === reference.media);
	const fx = child(nodes, source, 'fx');
	assert.equal(fx.creatable_user_items.length, 27);
	const section = page.locator(`.node-inspector[data-node-id="${fx.node_id}"]`);
	await section.getByRole('button', { name: 'Add child item', exact: true }).click();
	await page.getByRole('menuitem', { name: 'Custom Shader', exact: true }).waitFor();
	await page.getByRole('menuitem', { name: 'Keying', exact: true }).hover();
	const menuItem = page.getByRole('menuitem', { name: 'Chroma Key', exact: true });
	await menuItem.locator('img').waitFor();
	await menuItem.click();
	await sourceRow.getByRole('img', { name: 'Has FX' }).waitFor();
	assert.equal(
		await section.getByRole('button', { name: 'Inspect effect', exact: true }).count(),
		0
	);
	assert.equal(await section.getByRole('button', { name: 'Copy Shader Media into FX' }).count(), 0);
	assert.equal(await sourceRow.getAttribute('aria-expanded'), 'false');
	const keyRow = manager.getByRole('treeitem', { name: 'Chroma Key', exact: true });
	assert.equal(await keyRow.count(), 0);
	await sourceRow.locator('.outliner-item-content > div[aria-hidden="true"]').click();
	await keyRow.waitFor();
	assert.equal(
		Number(await keyRow.getAttribute('aria-level')),
		Number(await sourceRow.getAttribute('aria-level')) + 1
	);
	assert.equal(
		await manager.locator(`.outliner-item-content[data-node-id="${fx.node_id}"]`).count(),
		0
	);
	await keyRow.getByRole('button', { name: 'Chroma Key', exact: true }).click();
	nodes = await graph();
	const key = nodes.find((node) => node.node_type === 'mapgyver.media.fx.chroma_key');
	await page
		.locator(`.node-inspector.root[data-node-id="${key.node_id}"]`)
		.getByText('Softness', { exact: true })
		.waitFor();

	const green = ([r, g, b]) => r < 10 && g > 245 && b < 10;
	const observations = [await preview(reference, 'Default Chroma Key preserves green', green)];
	const saturation = child(nodes, key, 'sat_high');
	await set(saturation, { Float: 0.8 });
	observations.push(
		await preview(reference, 'Chroma Key removes pixels above Saturation High', black)
	);
	await set(saturation, { Float: 1 });
	observations.push(await preview(reference, 'Saturation High includes its boundary', green));

	const value = child(nodes, key, 'value_high');
	await set(value, { Float: 0.8 });
	observations.push(await preview(reference, 'Chroma Key removes pixels above Value High', black));
	await set(value, { Float: 1 });
	observations.push(await preview(reference, 'Value High includes its boundary', green));

	const hue = child(nodes, key, 'hue_high');
	const previewToggle = child(nodes, key, 'preview');
	await set(previewToggle, { Bool: true });
	await set(hue, { Float: 115.5 });
	observations.push(
		await preview(
			reference,
			'Chroma Key feathers pixels just outside Hue High',
			([r, g, b]) => r > 125 && r < 175 && g > 200 && b > 80 && b < 125
		)
	);
	await set(hue, { Float: 80 });
	observations.push(
		await preview(
			reference,
			'Chroma Key highlights the matte over source color',
			([r, g, b]) => r > 165 && g > 75 && b > 110
		)
	);
	await set(previewToggle, { Bool: false });
	observations.push(await preview(reference, 'Chroma Key removes pixels above Hue High', black));
	const hueLow = child(nodes, key, 'hue_low');
	await set(hueLow, { Float: 160 });
	await color([1, 0, 0, 1]);
	observations.push(
		await preview(
			reference,
			'Wrapped hue range preserves red',
			([r, g, b]) => r > 245 && g < 10 && b < 10
		)
	);
	await color([0, 1, 0, 1]);
	observations.push(await preview(reference, 'Wrapped hue range removes green', black));
	await set(hue, { Float: 360 });
	observations.push(await preview(reference, 'Chroma Key removes pixels below Hue Low', black));
	const project = path.join(native.directory, 'Built-in FX.mapgyver');
	assert((await post('project-save', { path: project })).ok);
	await set(hueLow, { Float: 0 });
	observations.push(await preview(reference, 'Full hue range restores green', green));
	await intent({ kind: 'undo' });
	observations.push(await preview(reference, 'Undo restores the key', black));
	await set(hueLow, { Float: 0 });
	observations.push(
		await preview(reference, 'Full hue range preserves green before reload', green)
	);
	await post('project-load', { path: project });
	observations.push(await preview(reference, 'Reload restores the saved Hue Low', black));
	nodes = await graph();
	await intent({ kind: 'removeNode', node: nodes.find((node) => node.uuid === key.uuid).node_id });
	await sourceRow.getByRole('img', { name: 'Has FX' }).waitFor({ state: 'detached' });

	async function addEffect(type, owner = reference) {
		const media = nodes.find((node) => node.uuid === owner.media);
		const parent = child(nodes, media, 'fx').node_id;
		const { created_node } = await intent({
			kind: 'createUserItem',
			parent,
			node_type: `mapgyver.media.fx.${type}`
		});
		nodes = await graph();
		return nodes.find((node) => node.uuid === created_node.uuid);
	}
	await color([0, 0, 0, 1]);
	const brightness = await addEffect('brightness');
	await set(child(nodes, brightness, 'brightness'), { Float: 0.5 });
	observations.push(
		await preview(reference, 'Brightness adjusts black to mid-gray', (rgb) =>
			rgb.every((component) => component >= 184 && component <= 192)
		)
	);
	await intent({ kind: 'patchMeta', node: brightness.node_id, patch: { enabled: false } });
	observations.push(await preview(reference, 'Bypassed Brightness restores black', black));

	const feedback = await addEffect('delay');
	await set(child(nodes, feedback, 'scale'), { Float: 1 });
	await set(child(nodes, feedback, 'separate_rgb'), { Bool: true });
	nodes = await graph();
	const enabledFeedback = nodes.find((node) => node.uuid === feedback.uuid);
	await set(child(nodes, enabledFeedback, 'rgb_feedback'), { Vec3: [0.99, 0, 0] });
	await color([1, 1, 0, 1]);
	observations.push(
		await preview(
			reference,
			'Delay receives a yellow frame',
			([r, g, b]) => r > 245 && g > 245 && b < 10
		)
	);
	await color([0, 0, 0, 1]);
	observations.push(
		await preview(
			reference,
			'Separate RGB leaves only the red echo',
			([r, g, b]) => r > 50 && g < 10 && b < 10
		)
	);
	const remove = (node) => intent({ kind: 'removeNode', node: node.node_id });
	const blue = ([r, g, b]) => r < 15 && g < 15 && b > 240;
	const white = (rgb) => rgb.every((component) => component > 240);
	const magenta = ([r, g, b]) => r > 240 && g < 15 && b > 240;
	await remove(feedback);
	await color([1, 1, 1, 1]);
	const vignette = await addEffect('vignette');
	const vignettePositions = [
		[0.5, 0.5],
		[0.8, 0.5],
		[0.98, 0.5]
	];
	observations.push(
		await preview(
			reference,
			'Vignette keeps the center clear and darkens the edges smoothly',
			([middle, feather, edge]) => white(middle) && feather[0] < 240 && feather[0] > edge[0] + 20,
			vignettePositions
		)
	);
	await set(child(nodes, vignette, 'intensity'), { Float: 0 });
	observations.push(
		await preview(
			reference,
			'Zero Vignette intensity preserves the source',
			(rgb) => rgb.every(white),
			vignettePositions
		)
	);
	await remove(vignette);
	await color([0, 1, 0, 1]);
	const extract = await addEffect('extract');
	observations.push(
		await preview(reference, 'Extract removes a pixel outside the value band', black)
	);
	await set(child(nodes, extract, 'high'), { Float: 1 });
	observations.push(await preview(reference, 'Extract keeps a pixel inside the value band', green));
	await remove(extract);
	const colorKey = await addEffect('color_key');
	const colors = child(nodes, colorKey, 'colors');
	assert.equal(colors.node_type, 'folder');
	assert.equal(colors.meta.label, 'Colors');
	assert.equal(colors.meta.can_be_disabled, false);
	const swatches = () =>
		nodes.filter((node) => child(nodes, colorKey, 'colors').children.includes(node.node_id));
	assert.equal(swatches().length, 1);
	const [defaultSwatch] = swatches();
	assert.equal(defaultSwatch.node_type, 'color');
	assert.equal(defaultSwatch.meta.can_be_disabled, true);
	observations.push(await preview(reference, 'Color Key uses the default green swatch', black));
	await color([0, 0.18, 0, 1]);
	observations.push(
		await preview(
			reference,
			'Color Key distinguishes darker pixels of the same hue',
			([r, g, b]) => r < 15 && g > 95 && b < 15
		)
	);
	await color([0, 0, 1, 1]);
	observations.push(await preview(reference, 'Color Key leaves a distant color alone', blue));
	const colorKeyRow = manager.getByRole('treeitem', { name: 'Color Key', exact: true });
	await colorKeyRow.getByRole('button', { name: 'Color Key', exact: true }).click();
	const colorKeyInspector = page.locator(
		`.node-inspector.root[data-node-id="${colorKey.node_id}"]`
	);
	await colorKeyInspector
		.locator(`.node-inspector[data-node-id="${colors.node_id}"]`)
		.getByRole('button', { name: 'Add key color', exact: true })
		.click();
	await colorKeyInspector
		.getByText(/^Key Color(?:\s+\d+)?$/)
		.nth(1)
		.waitFor();
	nodes = await graph();
	assert.equal(swatches().length, 2);
	const swatch = swatches().find((node) => node.uuid !== defaultSwatch.uuid);
	assert(swatch);
	assert.equal(swatch.node_type, 'color');
	assert.equal(swatch.meta.can_be_disabled, true);
	assert.equal(swatch.children?.length ?? 0, 0);
	await set(swatch, { Color: [0, 0, 1, 1] });
	observations.push(await preview(reference, 'Color Key adds a second independent color', black));
	const swatchToggle = colorKeyInspector
		.locator(`.node-inspector.parameter[data-node-id="${swatch.node_id}"]`)
		.getByRole('switch', { name: 'Toggle node enabled' });
	await swatchToggle.click();
	observations.push(await preview(reference, 'A disabled swatch stops keying its color', blue));
	await color([0, 1, 0, 1]);
	observations.push(await preview(reference, 'Color Key retains the first swatch', black));
	await swatchToggle.click();
	await set(child(nodes, colorKey, 'tolerance'), { Float: 0.015 });
	await set(child(nodes, colorKey, 'softness'), { Float: 0 });
	await color([0.214041, 0.073239, 0.033105, 1]);
	observations.push(
		await preview(
			reference,
			'An unmatched midtone remains visible',
			([r, g, b]) => r > 115 && r < 140 && g > 65 && g < 95 && b > 40 && b < 60
		)
	);
	await set(swatch, { Color: [0.5, 0.3, 0.2, 1] });
	observations.push(
		await preview(reference, 'An sRGB picker swatch matches the rendered midtone', black)
	);
	await remove(colorKey);
	await color([1, 0, 0, 1]);
	const table = path.join(native.directory, 'swap-red-blue.cube');
	await writeFile(table, 'LUT_3D_SIZE 2\n0 0 0\n0 0 1\n0 1 0\n0 1 1\n1 0 0\n1 0 1\n1 1 0\n1 1 1\n');
	const lut = await addEffect('lut');
	await set(child(nodes, lut, 'file'), { File: table });
	observations.push(await preview(reference, '3D LUT swaps red and blue', blue));
	await set(child(nodes, lut, 'intensity'), { Float: 0.5 });
	observations.push(
		await preview(
			reference,
			'LUT intensity blends in linear light',
			([r, g, b]) => r >= 184 && r <= 192 && g < 10 && b >= 184 && b <= 192
		)
	);
	await set(child(nodes, lut, 'intensity'), { Float: 1 });
	const raster = path.join(native.directory, 'swap-red-blue.png');
	const png = await page.evaluate(async () => {
		const ctx = new OffscreenCanvas(4, 2).getContext('2d');
		const data = ctx.createImageData(4, 2);
		for (let y = 0; y < 2; y++) {
			for (let x = 0; x < 4; x++)
				data.data.set([x < 2 ? 0 : 255, y * 255, (x % 2) * 255, 255], (4 * y + x) * 4);
		}
		ctx.putImageData(data, 0, 0);
		return Array.from(new Uint8Array(await (await ctx.canvas.convertToBlob()).arrayBuffer()));
	});
	await writeFile(raster, Buffer.from(png));
	await set(child(nodes, lut, 'file'), { File: raster });
	observations.push(await preview(reference, 'PNG strip LUT swaps red and blue', blue));
	const jpegPath = path.join(native.directory, 'cyan.jpg');
	const jpeg = await page.evaluate(async () => {
		const ctx = new OffscreenCanvas(4, 2).getContext('2d');
		ctx.fillStyle = '#00ffff';
		ctx.fillRect(0, 0, 4, 2);
		const blob = await ctx.canvas.convertToBlob({ type: 'image/jpeg', quality: 1 });
		return Array.from(new Uint8Array(await blob.arrayBuffer()));
	});
	await writeFile(jpegPath, Buffer.from(jpeg));
	await set(child(nodes, lut, 'file'), { File: jpegPath });
	observations.push(
		await preview(
			reference,
			'JPEG lookup-table image loads as a custom LUT',
			([r, g, b]) => r < 15 && g > 240 && b > 240
		)
	);
	await set(child(nodes, lut, 'preset'), { Enum: 'Silver Screen' });
	observations.push(
		await preview(reference, 'Built-in LUT is grayscale without the custom file', (rgb) =>
			rgb.every((component) => component > 10 && component < 75)
		)
	);
	await remove(lut);

	const thresholdSource = await create('Threshold test bands');
	await shader(
		thresholdSource,
		`void main() {
		float x = gl_FragCoord.x;
		fragColor = x < 16.0 ? vec4(0.1, 0.1, 0.1, 1.0) :
			x < 32.0 ? vec4(0.5, 0.5, 0.5, 1.0) :
			x < 48.0 ? vec4(0.0, 0.7, 0.0, 0.5) : vec4(1.0);
	}`
	);
	const thresholdPreview = await create('Threshold over blue');
	await shader(
		thresholdPreview,
		`void main() {
		vec4 c = texture(iChannel0, gl_FragCoord.xy / iResolution.xy);
		fragColor = vec4(mix(vec3(0.0, 0.0, 1.0), c.rgb, c.a), 1.0);
	}`,
		'GLSL',
		thresholdSource.channel
	);
	nodes = await graph();
	const threshold = await addEffect('threshold', thresholdSource);
	await set(child(nodes, threshold, 'softness'), { Float: 0.4 });
	const thresholdSamples = [8, 24, 40, 56].map(sample);
	const near = (rgb, expected) => rgb.every((value, i) => Math.abs(value - expected[i]) < 12);
	observations.push(
		await preview(
			thresholdPreview,
			'Threshold reveals the background and feathers white while respecting source alpha',
			([dark, feather, translucent, bright]) =>
				blue(dark) &&
				near(feather, [188, 188, 255]) &&
				near(translucent, [137, 137, 255]) &&
				white(bright),
			thresholdSamples
		)
	);
	await set(child(nodes, threshold, 'matte'), { Bool: true });
	observations.push(
		await preview(
			thresholdPreview,
			'Threshold alpha matte feathers the original colors',
			([dark, feather, translucent, bright]) =>
				blue(dark) &&
				near(feather, [137, 137, 225]) &&
				near(translucent, [0, 116, 225]) &&
				white(bright),
			thresholdSamples
		)
	);
	await remove(threshold);

	const highlights = await create('Bloom quality test');
	const squareHighlight = `void main() {
		vec2 delta = abs(gl_FragCoord.xy - vec2(32.0, 16.0));
		float bright = float(delta.x < 2.0 && delta.y < 2.0);
		fragColor = vec4(vec3(bright), 1.0);
	}`;
	await shader(highlights, squareHighlight);
	nodes = await graph();
	const bloom = await addEffect('bloom', highlights);
	const bloomQuality = child(nodes, bloom, 'quality');
	assert.equal(bloomQuality.data.param.value.Enum, 'Medium');
	observations.push(
		await preview(
			highlights,
			'Bloom Medium draws a halo at the default quality',
			([a, b]) => white(a) && b.every((component) => component > 25),
			[sample(32), sample(37)]
		)
	);
	await shader(
		highlights,
		`void main() {
		float bright = float(gl_FragCoord.x >= 31.0 && gl_FragCoord.x < 33.0);
		fragColor = vec4(vec3(bright), 1.0);
	}`
	);
	await set(bloomQuality, { Enum: 'Low' });
	observations.push(
		await preview(
			highlights,
			'Bloom Low uses a coarse buffer that misses a narrow highlight',
			([a, b]) => white(a) && black(b),
			[sample(32), sample(39)]
		)
	);
	await set(bloomQuality, { Enum: 'High' });
	observations.push(
		await preview(
			highlights,
			'Bloom High retains a narrow highlight and draws a halo',
			([a, b]) => white(a) && b.every((component) => component > 25),
			[sample(32), sample(39)]
		)
	);
	await remove(bloom);

	await shader(highlights, squareHighlight);
	const blur = await addEffect('blur', highlights);
	const blurSamples = [sample(36), [0.5, 20 / 32]];
	const softened = (rgb) => rgb.every((component) => component > 30 && component < 200);
	observations.push(
		await preview(
			highlights,
			'Standard Blur softens both axes',
			([horizontal, vertical]) => softened(horizontal) && softened(vertical),
			blurSamples
		)
	);
	await set(child(nodes, blur, 'blur_type'), { Enum: 'Directional' });
	observations.push(
		await preview(
			highlights,
			'Directional Blur at zero degrees softens the horizontal axis',
			([horizontal, vertical]) => softened(horizontal) && black(vertical),
			blurSamples
		)
	);
	await set(child(nodes, blur, 'blur_type'), { Enum: 'Radial' });
	await set(child(nodes, blur, 'radius'), { Float: 100 });
	observations.push(
		await preview(
			highlights,
			'Radial Blur stretches the highlight outward from its center',
			softened,
			[sample(39)]
		)
	);
	await remove(blur);

	const bars = await create('FX test bars');
	await shader(
		bars,
		`void main() {
		int band = int(gl_FragCoord.x / 8.0) % 4;
		fragColor = band == 0 ? vec4(1,0,0,1) : band == 1 ? vec4(0,1,0,1) :
			band == 2 ? vec4(0,0,1,1) : vec4(1);
	}`
	);
	nodes = await graph();
	const edges = await addEffect('edge', bars);
	await set(child(nodes, edges, 'denoise'), { Float: 0 });
	await set(child(nodes, edges, 'strength'), { Float: 2 });
	await set(child(nodes, edges, 'edge_color'), { Color: [1, 0, 1, 1] });
	observations.push(
		await preview(
			bars,
			'Edge Detection draws a fixed tint and leaves flat areas black',
			([a, b]) => black(a) && b[0] > 170 && b[2] > 140 && b[1] < 60,
			[sample(3), sample(7)]
		)
	);
	await set(child(nodes, edges, 'color_mode'), { Enum: 'Source Color' });
	observations.push(
		await preview(
			bars,
			'Edge Detection retains the original color on the edge',
			([r, g, b]) => r > 165 && r > g + 75 && b < 60,
			[sample(7)]
		)
	);
	await remove(edges);

	const texture = await create('FX test texture');
	await shader(
		texture,
		`void main() {
		float checker = mod(floor(gl_FragCoord.x / 2.0), 2.0) * 2.0 - 1.0;
		float level = gl_FragCoord.x < 32.0 ? 0.25 : 0.65;
		fragColor = vec4(vec3(level + 0.08 * checker), 1.0);
	}`
	);
	const texturePositions = [5, 6, 55, 56].map(sample);
	const textureDelta = ([a, b]) => Math.abs(a[0] - b[0]);
	const untreated = await preview(
		texture,
		'Test texture contains fine noise',
		(rgb) => textureDelta(rgb) > 20,
		texturePositions
	);
	nodes = await graph();
	const noiseEdges = await addEffect('edge', texture);
	await set(child(nodes, noiseEdges, 'strength'), { Float: 4 });
	await set(child(nodes, noiseEdges, 'denoise'), { Float: 0 });
	const fineEdges = await preview(
		texture,
		'Unfiltered Edge Detection reads high-frequency noise',
		([a, b]) => a[0] > 112 && b[0] > 112 && Math.abs(a[0] - b[0]) < 8,
		[sample(5), sample(6)]
	);
	await set(child(nodes, noiseEdges, 'denoise'), { Float: 1.5 });
	observations.push(
		await preview(
			texture,
			'Default Edge Detection denoise suppresses texture but retains the large edge',
			([a, b, edge]) =>
				a[0] < fineEdges.rgb[0][0] * 0.9 && b[0] < fineEdges.rgb[1][0] * 0.9 && edge[0] > 170,
			[sample(5), sample(6), sample(31)]
		)
	);
	await remove(noiseEdges);
	const denoise = await addEffect('noise_reduction', texture);
	await set(child(nodes, denoise, 'radius'), { Float: 4 });
	observations.push(
		await preview(
			texture,
			'Noise Reduction damps fine noise without washing out contrast',
			(rgb) => textureDelta(rgb) < textureDelta(untreated.rgb) * 0.75 && rgb[2][0] > rgb[0][0] + 45,
			texturePositions
		)
	);
	await remove(denoise);

	await shader(
		texture,
		'void main() { fragColor = vec4(vec3(gl_FragCoord.x / iResolution.x), 1.0); }'
	);
	const chromatic = await addEffect('chromatic', texture);
	const radialIntensity = child(nodes, chromatic, 'radial_intensity');
	assert.equal(radialIntensity.data.param.value.Float, 0);
	await set(child(nodes, chromatic, 'amount'), { Float: 28 });
	const chromaticPositions = [sample(40), sample(54)];
	const separation = ([r, , b]) => Math.abs(r - b);
	const originalSeparation = await preview(
		texture,
		'Chromatic Aberration separates colors at both sample positions with zero radial intensity',
		([near, outer]) => separation(near) > 22 && separation(outer) > 40,
		chromaticPositions
	);
	await set(radialIntensity, { Float: 1 });
	observations.push(
		await preview(
			texture,
			'Radial Intensity clears the center and retains color separation farther out',
			([near, outer]) =>
				separation(near) < separation(originalSeparation.rgb[0]) / 2 && separation(outer) > 24,
			chromaticPositions
		)
	);
	await remove(chromatic);

	await shader(texture, 'void main() { fragColor = vec4(vec3(0.25), 1.0); }');
	const grain = await addEffect('film_grain', texture);
	await set(child(nodes, grain, 'rate'), { Float: 0 });
	await set(child(nodes, grain, 'amount'), { Float: 1 });
	const grainPositions = [5, 10, 15, 20, 25, 30, 35, 40, 45, 50, 55].map(sample);
	const spread = (values) => Math.max(...values) - Math.min(...values);
	observations.push(
		await preview(
			texture,
			'Monochromatic Film Grain changes brightness without adding color',
			(rgb) =>
				rgb.every((p) => spread(p) < 4 && p[0] > 80 && p[0] < 185) &&
				spread(rgb.map((p) => p[0])) > 25,
			grainPositions
		)
	);
	await set(child(nodes, grain, 'mode'), { Enum: 'Colored' });
	observations.push(
		await preview(
			texture,
			'Colored Film Grain adds channel variation',
			(rgb) => rgb.some((p) => spread(p) > 12),
			grainPositions
		)
	);
	await remove(grain);

	const pixelate = await addEffect('pixelate', bars);
	await set(child(nodes, pixelate, 'block_size'), { Int: 24 });
	observations.push(
		await preview(
			bars,
			'Pixelate uses the center color for a whole block',
			([a, b]) => green(a) && green(b),
			[sample(4), sample(20)]
		)
	);
	await remove(pixelate);

	const sort = await addEffect('pixel_sorting', bars);
	assert.equal(child(nodes, sort, 'mode').data.param.value.Enum, 'Mosh');
	await set(child(nodes, sort, 'low'), { Float: 0 });
	await set(child(nodes, sort, 'high'), { Float: 1 });
	observations.push(
		await preview(
			bars,
			'Default Pixel Sorting smears color into neighboring blocks',
			(rgb) => rgb.some((p) => p.filter((component) => component > 45).length >= 2),
			[4, 12, 20].map(sample)
		)
	);
	await set(child(nodes, sort, 'mode'), { Enum: 'Sort' });
	await set(child(nodes, sort, 'span'), { Int: 32 });
	await set(child(nodes, sort, 'low'), { Float: 0 });
	await set(child(nodes, sort, 'high'), { Float: 1 });
	observations.push(
		await preview(
			bars,
			'Pixel Sorting orders the run by luminance',
			([a, b, c, d]) => blue(a) && red(b) && green(c) && white(d),
			[4, 12, 20, 28].map(sample)
		)
	);
	await remove(sort);

	const displacement = await addEffect('displacement', bars);
	const map = await create('FX vector map', 'SolidColor');
	await edit({
		kind: 'ConfigureChannel',
		reference: map,
		source: { kind: 'SolidColor', rgba: [1, 0.5, 0.5, 1] }
	});
	await set(child(nodes, displacement, 'map'), { Reference: { uuid: map.channel } });
	await set(child(nodes, displacement, 'amount'), { Vec2: [16, 0] });
	observations.push(
		await preview(bars, 'Displacement shifts red to blue using a Channel map', blue, [sample(4)])
	);
	await remove(displacement);

	const strobe = await addEffect('strobe', bars);
	await set(child(nodes, strobe, 'off_mode'), { Enum: 'Color' });
	nodes = await graph();
	await set(
		child(
			nodes,
			nodes.find((node) => node.uuid === strobe.uuid),
			'off_color'
		),
		{ Color: [1, 0, 1, 1] }
	);
	await set(child(nodes, strobe, 'duty'), { Float: 0 });
	observations.push(
		await preview(bars, 'Strobe uses its off color at zero duty', magenta, [sample(4)])
	);
	await set(child(nodes, strobe, 'rate'), { Float: 0 });
	observations.push(
		await preview(bars, 'A stopped Strobe passes the source through', red, [sample(4)])
	);
	await remove(strobe);

	const mirror = await addEffect('mirror', bars);
	observations.push(
		await preview(bars, 'Mirror reverses the order of the horizontal bars', white, [sample(4)])
	);
	await remove(mirror);
	const kaleidoscope = await addEffect('kaleidoscope', bars);
	await set(child(nodes, kaleidoscope, 'segments'), { Int: 2 });
	observations.push(
		await preview(
			bars,
			'Kaleidoscope repeats the right-hand wedge on the left',
			([left, right]) => white(left) && white(right),
			[sample(4), sample(60)]
		)
	);
	await remove(kaleidoscope);

	await color([1, 0, 0, 1]);
	const hsl = await addEffect('hsl');
	await set(child(nodes, hsl, 'hue'), { Float: 120 });
	observations.push(await preview(reference, 'HSL shifts red to green', green));
	await remove(hsl);
	await color([0.25, 0.25, 0.25, 1]);
	const levels = await addEffect('levels');
	await set(child(nodes, levels, 'gamma'), { Float: 2 });
	observations.push(
		await preview(reference, 'Levels gamma lifts quarter intensity to half', (rgb) =>
			near(rgb, [188, 188, 188])
		)
	);
	await remove(levels);
	await color([1, 1, 1, 1]);
	const curves = await addEffect('curves');
	const master = child(nodes, curves, 'master');
	const endKey = nodes.find(
		(node) =>
			master.children.includes(node.node_id) &&
			child(nodes, node, 'position')?.data.param.value.Float === 1
	);
	await set(child(nodes, endKey, 'value'), { Float: 0.25 });
	observations.push(
		await preview(reference, 'The master curve maps white to quarter intensity', (rgb) =>
			near(rgb, [137, 137, 137])
		)
	);
	await remove(curves);
	return observations;
}

try {
	token = (await post('session', {})).token;
	await page
		.getByRole('tab')
		.filter({ hasText: /^Medias$/ })
		.click();
	const observations = [];
	const feedbackOnly = process.argv.includes('--feedback-loop');
	const flareOnly = process.argv.includes('--lens-flare');
	if (!feedbackOnly && !flareOnly) observations.push(...(await checkOtherEffects()));
	if (!feedbackOnly) observations.push(...(await checkLensFlare()));
	if (!flareOnly) observations.push(...(await checkFeedbackLoop()));
	assert.deepEqual(errors, []);
	console.log(JSON.stringify({ observations }));
} finally {
	await vite?.close();
	await native.close();
}
