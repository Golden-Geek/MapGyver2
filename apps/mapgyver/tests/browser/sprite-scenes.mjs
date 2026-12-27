import { execFileSync } from 'node:child_process';
import assert from 'node:assert/strict';
import { mkdir, readdir, readFile, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { extensionCard, extensionDetails, openNativeEditor } from './native-editor.mjs';

const [archive, folder, scan] = process.argv.slice(2);
assert(
	archive && folder && scan,
	'Pass the Point Cloud archive, a new evidence directory and a scan'
);
const evidence = path.resolve(folder);
await mkdir(evidence);
const traces = path.join(evidence, 'traces');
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
		: undefined,
	launchArguments: ['--install-extension', path.resolve(archive)],
	environment: { MAPGYVER_NATIVE_DIAGNOSTICS: traces, MAPGYVER_GPU_PASSES: '1' }
});
const { page } = native;
const helix = scan === 'helix';
const id = helix ? 'examples.helix' : 'studio.point-cloud';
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

try {
	token = (await post('session', {})).token;
	page.setDefaultTimeout(development ? 35000 : 12000);
	await page.getByRole('button', { name: 'Open File menu' }).click();
	await page.getByRole('menuitem', { name: /Manage Extensions/ }).click();
	const dialog = page.getByRole('dialog', { name: 'Extensions', exact: true });
	const button = (name) => dialog.getByRole('button', { name, exact: true });
	await extensionDetails(dialog, id).click();
	if (await button('Save Approvals').count()) {
		await dialog.getByRole('checkbox', { name: /gpu.*sprites/i }).check();
		if (!helix) await dialog.getByRole('checkbox', { name: /file.*scene-files/i }).check();
		await button('Save Approvals').click();
		await dialog.getByText('Approvals saved.', { exact: true }).waitFor();
		await button('Apply').click();
	}
	await extensionCard(dialog, id).getByText('Active', { exact: true }).waitFor();
	await button('Close').click();

	const { reference } = await media({
		kind: 'CreateMediaByType',
		media_type: `blueprint::extensions::${id}:${helix ? 'spiral' : 'cloud'}`
	});
	const resize = (width, height) =>
		media({
			kind: 'ConfigureMediaResolution',
			media: reference.media,
			size: { kind: 'Fixed', extent: { width, height } }
		});

	await resize(1920, 1080);
	const { nodes } = await post('snapshot', { scope: 'wholeGraph' });
	const child = (parent, key) =>
		nodes.find((n) => parent.children.includes(n.node_id) && n.decl_id === key);
	const root = nodes.find((n) => n.uuid === reference.media);
	const settings = child(child(root, 'parameters'), 'extension_settings');
	const cloud = child(settings, 'cloud'),
		camera = child(settings, 'camera');
	const folderOf = (group, key) =>
		group === 'camera'
			? child(camera, ['eye', 'target', 'roll'].includes(key) ? 'transform' : 'lens')
			: group === 'focus'
				? child(camera, 'focus')
				: group === 'preview'
					? child(settings, 'preview')
					: child(cloud, group);
	const param = (folder, key) => child(folderOf(folder, key), key);
	const toggle = async (node, enabled) =>
		intent({ kind: 'patchMeta', node: node.node_id, patch: { enabled } });
	const snapshot = async () => (await post('snapshot', { scope: 'wholeGraph' })).nodes;
	const editCurve = async (curve) => {
		assert.equal(curve.node_type, 'animation_curve');
		assert.equal(curve.meta.enabled, false);
		assert.equal(curve.meta.can_be_disabled, true);
		await toggle(curve, true);
		const title = page
			.locator(`.inspector .node-inspector[data-node-id="${curve.node_id}"] .node-title`)
			.first();
		if ((await title.getAttribute('aria-checked')) === 'false') await title.click();
		const canvas = page
			.locator(`.inspector .node-inspector[data-node-id="${curve.node_id}"] canvas.curve-canvas`)
			.first();
		await canvas.waitFor();
		await canvas.scrollIntoViewIfNeeded();
		await delay(350);
		const box = await canvas.boundingBox();
		await canvas.click({
			position: { x: box.width * 0.55, y: box.height * 0.7 },
			modifiers: ['Control']
		});
		await delay(450);
		const all = await snapshot();
		const keys = all.filter(
			(n) =>
				all.find((c) => c.uuid === curve.uuid).children.includes(n.node_id) &&
				n.node_type === 'animation_curve_key'
		);
		assert.equal(keys.length, 3, 'Ctrl-click on Golden curve adds a native key');
		console.log('Golden curve', curve.meta.label, keys.length, 'keys');
		return keys.map((k) =>
			all.find((n) => k.children.includes(n.node_id) && n.decl_id === 'value')
		);
	};
	const add = async (label) => {
		const type = paramCollection(label);
		const previous = (await snapshot()).find((n) => n.uuid === type.uuid).children;
		await panel.locator('[title="Add modifier"] button').click();
		await page.getByRole('menuitem', { name: label, exact: true }).click();
		await delay(700);
		const all = await snapshot(),
			collection = all.find((n) => n.uuid === type.uuid);
		const modifier = all.find(
			(n) => collection.children.includes(n.node_id) && !previous?.includes(n.node_id)
		);
		assert(modifier, 'create ' + label);
		await row(modifier).click();
		const field = (key) =>
			all.find((n) => modifier.children.includes(n.node_id) && n.decl_id === key);
		console.log('created', label, field('order').data.param.value);
		return { modifier, field, collection };
	};
	const paramCollection = (label) => child(child(settings, 'modifiers'), label.toLowerCase());
	const scene = () =>
		intent({
			kind: 'invokeAppOperation',
			namespace: 'mapgyver.media',
			operation: 'spriteScene',
			payload: { media: root.node_id }
		});
	if (!helix) {
		await set(param('transform', 'rotation'), {
			Vec3: scan.includes('Paris') ? [-90, 0, 0] : [0, 0, 0]
		});
		if (scan.endsWith('.e57')) {
			await set(param('camera', 'eye'), { Vec3: [0, 4, 9] });
			await set(param('camera', 'span'), { Float: 7 });
		}
		await set(param('source', 'metadata'), { File: path.resolve(scan) });
	}
	await page
		.getByRole('tab')
		.filter({ hasText: /^Medias$/ })
		.click();
	await page
		.getByRole('region', { name: 'Medias', exact: true })
		.locator(`[data-tree-node-id="${root.node_id}"]`)
		.getByRole('button', { name: helix ? 'Open 3D Editor' : 'Open Point Cloud Editor', exact: true })
		.click();
	const panel = page.locator(
		`[data-panel-id="${helix ? 'scene-editor' : 'scene-editor:studio.point-cloud:scene'}"]`
	);
	const canvas = panel.getByRole('application', { name: 'Scene 3D viewport' });
	const buttonInScene = (name) => panel.getByRole('button', { name, exact: true });
	const row = (node) =>
		panel.locator(
			'[role="treeitem"][data-tree-node-id="' + node.node_id + '"] .outliner-item-label'
		);
	await canvas.waitFor();
	let state;
	for (let i = 0; i < 60; i++) {
		await delay(250);
		state = await scene();
		if (state?.count > 0 && state.draftCount) break;
	}
	console.log(state?.message, state?.count, state?.error, state?.draftCount);
	assert(state?.draftCount > 0);
	await delay(900);
	const original = await preview(reference, 'geometry', (p) => p.peak > 30);
	await buttonInScene('Top orthographic view').click();
	await delay(450);
	await page.screenshot({ path: path.join(evidence, 'editor.png') });
	const capture = (name) => {
		if (process.env.SCENE_CAPTURE)
			execFileSync(
				'python',
				[
					'apps/mapgyver/tests/native/scene_window.py',
					String(native.app.pid),
					path.join(evidence, name + '.png')
				],
				{ timeout: 10000 }
			);
	};
	capture('native');
	if (helix) {
		assert.equal(state.count, 4096);
		await set(child(settings, 'width'), { Float: 0.6 });
		await delay(600);
		assert(!original.equals(await preview(reference, 'narrow', (p) => p.peak > 40)));
	} else {
		const value = async (node) =>
			(await post('snapshot', { scope: 'wholeGraph' })).nodes.find(
				(n) => n.node_id === node.node_id
			).data.param.value;
		assert(!(await panel.innerText()).includes('Preparing built-in particle shaders'));
		const labels = (parent) =>
			parent.children.map((id) => nodes.find((n) => n.node_id === id).decl_id);
		assert.deepEqual(labels(cloud), ['source', 'transform', 'appearance']);
		assert.deepEqual(labels(camera), ['transform', 'lens', 'focus']);
		await row(cloud).click();
		await buttonInScene('Frame selected object (F)').click();
		await delay(400);
		capture('framed');
		if (process.env.SCENE_PREVIEW) {
			const full = await preview(reference, 'beforePreview', (p) => p.peak > 30);
			await set(param('preview', 'preview_count'), { Int: 1500 });
			await set(param('preview', 'preview_size'), { Float: 6 });
			await delay(800);
			capture('sparse');
			const unchanged = await preview(reference, 'afterPreview', (p) => p.peak > 30);
			assert(full.equals(unchanged), 'preview edits must leave output unchanged');
			await set(param('source', 'unit'), { Enum: 'cm' });
			await delay(350);
			await buttonInScene('Frame selected object (F)').click();
			await delay(500);
			capture('centimeters');
			await set(param('source', 'unit'), { Enum: 'm' });
			await set(param('preview', 'preview_count'), { Int: 60000 });
			await set(param('preview', 'preview_size'), { Float: 2.5 });
			await delay(400);
			await buttonInScene('Frame selected object (F)').click();
			await delay(500);
		}
		for (const [label, role, handle] of [
			['Move (W)', 'position', 'translation-X'],
			['Rotate (E)', 'rotation', 'rotation-view'],
			['Scale (R)', 'scale', 'extent-X']
		]) {
			const node = param('transform', role);
			const before = await value(node);
			await buttonInScene(label).click();
			const marker = canvas.locator('[data-particle-handle="' + handle + '"]');
			await marker.waitFor();
			await delay(250);
			const box = await marker.boundingBox();
			const x = box.x + box.width / 2,
				y = box.y + box.height / 2;
			await page.mouse.move(x, y);
			await page.mouse.down();
			await page.mouse.move(x + 24, y + 16, { steps: 6 });
			await page.mouse.up();
			await delay(350);
			assert.notDeepEqual(await value(node), before, label);
			await set(node, before);
			await delay(200);
		}
		await set(param('camera', 'projection'), { Enum: 'Orthographic' });
		await set(param('focus', 'blur'), { Float: 5 });
		await delay(650);
		const changed = await preview(reference, 'orthographic', (p) => p.peak > 20);
		assert(!original.equals(changed));
		await set(param('camera', 'projection'), { Enum: 'Perspective' });
		await set(param('focus', 'blur'), { Float: 0 });
		assert.deepEqual(await panel.locator('.outliner-item-label').allTextContents(), [
			'Cloud',
			'Output Camera'
		]);
		assert.equal(await buttonInScene('Edit GLSL behavior').count(), 0);
		const { field, modifier, collection } = await add('Custom');
		await set(field('global'), { Bool: true });
		const code = async (text) => {
			const editor = panel.locator('.cm-content');
			await editor.click();
			await page.keyboard.press('Control+a');
			await page.keyboard.insertText(text);
			await buttonInScene('Apply GLSL behavior').click();
			await delay(750);
		};
		await code('color = vec4(0.0,1.0,0.0,1.0);');
		await preview(reference, 'effect', (p) => p.g > 2 * p.r && p.peak > 60);
		await code('p.y = ;');
		assert((await scene()).error);
		await preview(reference, 'held', (p) => p.g > 2 * p.r && p.peak > 60);
		await code('p.y += .02*sin(5.0*rest.x+time);');
		assert.equal((await scene()).error, '');
		await row(child(settings, 'camera')).click();
		await buttonInScene('Move (W)').click();
		const eye = param('camera', 'eye'),
			before = await value(eye);
		await canvas.focus();
		await page.keyboard.press('w');
		await delay(300);
		assert.notDeepEqual(await value(eye), before);
		await set(eye, before);
		await set(field('global'), { Bool: false });
		await row(modifier).click();
		await buttonInScene('Scale (R)').click();
		await canvas.locator('[data-particle-handle="radius-X"]').waitFor();
		const list = panel.locator('.outliner-item-label');
		assert.deepEqual(await list.allTextContents(), ['Cloud', 'Output Camera', 'Custom']);
		const offsets = await list.evaluateAll((labels) =>
			labels.map((el) => el.getBoundingClientRect().left)
		);
		assert(Math.max(...offsets) - Math.min(...offsets) < 1, JSON.stringify(offsets));
		capture('localized');
		await set(field('global'), { Bool: true });
		await code('color = vec4(1.,0.,0.,1.);');
		await preview(reference, 'modifier', (p) => p.r > 2 * p.g && p.peak > 60);
		if (process.env.SCENE_ROWS) {
			const curve = field('curve');
			await set(field('global'), { Bool: false });
			await set(field('radius'), { Float: 100000 });
			const keys = await editCurve(curve);
			for (const key of keys) await set(key, { Float: 0 });
			await preview(reference, 'curveZero', (p) => p.peak > 60 && p.r < 2 * p.g);
			await toggle(curve, false);
			await preview(reference, 'smoothstep', (p) => p.r > 2 * p.g && p.peak > 60);
			await toggle(curve, true);
			await preview(reference, 'curveRestored', (p) => p.peak > 60 && p.r < 2 * p.g);
			for (const key of keys) await set(key, { Float: 1 });
			await preview(reference, 'curveFull', (p) => p.r > 2 * p.g && p.peak > 60);
			const { modifier: other, field: next } = await add('Custom');
			await set(next('global'), { Bool: true });
			await code('color = vec4(color.b, color.g, color.r, 1.);');
			await preview(reference, 'chain', (p) => p.b > 2 * p.r && p.peak > 60);
			const file = path.join(evidence, 'modifiers.mapgyver');
			assert((await post('project-save', { path: file })).ok);
			assert((await post('project-new', {})).ok);
			assert.equal((await post('project-load', { path: file })).path, file);
			const reloaded = await snapshot();
			assert.equal(reloaded.find((n) => n.uuid === curve.uuid).meta.enabled, true);
			for (const key of keys)
				assert.deepEqual(reloaded.find((n) => n.uuid === key.uuid).data.param.value, { Float: 1 });
			assert.deepEqual(
				reloaded
					.find((n) => n.uuid === collection.uuid)
					.children.map((id) => reloaded.find((n) => n.node_id === id).uuid),
				[modifier.uuid, other.uuid]
			);
			await preview(reference, 'reloaded', (p) => p.b > 2 * p.r && p.peak > 60);
		} else {
			await code('p.y += .02*sin(5.0*rest.x+time);');
			if (!process.env.SCENE_TIMING) await set(field('active'), { Bool: false });
			await row(child(settings, 'camera')).click();
			if (process.env.SCENE_MODIFIERS) {
				for (const label of ['Wave', 'Attraction', 'Vortex', 'Scatter', 'Noise']) {
					const fx = await add(label);
					await set(fx.field('global'), { Bool: true });
					await delay(850);
					assert.equal((await scene()).error, '', label + ' ' + (await scene()).error);
					if (label === 'Noise') {
						assert.deepEqual(await value(fx.field('mode')), { Enum: 'Perlin' });
						await preview(reference, 'perlin', (p) => p.peak > 60);
						await set(fx.field('mode'), { Enum: 'Curl' });
						await delay(1100);
						assert.equal((await scene()).error, '');
						await preview(reference, 'curl', (p) => p.peak > 60);
						await set(fx.field('global'), { Bool: false });
						await editCurve(fx.field('curve'));
						capture('noise');
						await toggle(fx.field('curve'), false);
					}
					await set(fx.field('active'), { Bool: false });
				}
				await row(modifier).click();
				await set(field('active'), { Bool: true });
				await set(field('speed'), { Float: 1 });
				await code('color = vec4(0.5+0.45*sin(time*0.4),0.5+0.45*cos(time*0.4),0.,1.);');
				const phase = async (label) => {
					let angle;
					await preview(reference, label, (p) => {
						angle = Math.atan2(p.r, p.g);
						return p.peak > 40 && p.b < Math.max(p.r, p.g) * 0.25;
					});
					return angle;
				};
				await delay(1600);
				const before = await phase('moving');
				await set(field('speed'), { Float: 0 });
				await delay(300);
				const frozen = await phase('paused');
				assert(Math.abs(frozen - before) < 0.1, 'phase should not jump when paused');
				await delay(850);
				assert(Math.abs((await phase('still')) - frozen) < 0.008, 'zero speed should hold');
				await set(field('speed'), { Float: -1 });
				await delay(750);
				assert(Math.abs((await phase('reversed')) - frozen) > 0.01);
			}
			if (process.env.SCENE_OPTICS) {
				// Use the XY grid generated by the decoder test. Its depth range is 499 to 501 m.
				const number = (group, key, Float) => set(param(group, key), { Float });
				const lens = (key, n) => number('camera', key, n);
				const source = (key, n) => number('appearance', key, n);
				const farSize = param('appearance', 'far');
				await set(eye, { Vec3: [0, 0, 500] });
				await set(param('camera', 'target'), { Vec3: [0, 0, 0] });
				await set(param('appearance', 'coloring'), { Enum: 'White' });
				await toggle(farSize, false);
				await delay(1000);
				let bright = 0;
				await preview(reference, 'base', (p) => (bright = p.g) > 5);
				const focus = child(camera, 'focus');
				await number('focus', 'distance', 20);
				await number('focus', 'blur', 12);
				await delay(350);
				const blurred = await preview(reference, 'blurred', (p) => p.g > 0);
				await toggle(focus, false);
				await delay(350);
				const sharp = await preview(reference, 'sharp', (p) => p.g > bright * 0.94);
				assert(!sharp.equals(blurred));
				await lens('near_fade', 1800);
				await preview(reference, 'nearFade', (p) => p.g < bright * 0.8 && p.g > 0);
				await lens('near_fade', 0);
				await preview(reference, 'restored', (p) => p.g > bright * 0.94);
				await lens('far', 600);
				await lens('far_fade', 450);
				await preview(reference, 'farFade', (p) => p.g < bright * 0.8 && p.g > 0);
				await lens('far_fade', 0);
				await preview(reference, 'hardClip', (p) => p.g > bright * 0.94);
				await toggle(farSize, true);
				await preview(reference, 'size', (p) => p.g < bright * 0.65 && p.g > 0);
				await toggle(farSize, false);
				await source('fade_in', 0.6);
				await source('stagger', 1.5);
				await lens('far', 100);
				await preview(reference, 'culled', (p) => p.peak === 0);
				await lens('far', 600);
				await preview(reference, 'partial', (p) => p.g > bright * 0.03 && p.g < bright * 0.8);
				await preview(reference, 'complete', (p) => p.g > bright * 0.94);
			}
			if (process.env.SCENE_TIMING) {
				await page
					.getByRole('tab')
					.filter({ hasText: /^Media Preview$/ })
					.first()
					.click();
				await delay(1500);
				await page.screenshot({ path: path.join(evidence, 'timing.png') });
				capture('output');
				const start = performance.now();
				let edits = 0;
				while (performance.now() - start < 8000) {
					const t = (performance.now() - start) / 1000;
					await set(param('camera', 'eye'), {
						Vec3: [200 * Math.sin(t), 400 - t * 36, 900 - t * 75]
					});
					edits++;
					await delay(22);
				}
				console.log('Camera samples', edits, (await scene()).count);
			}
		}
	}
} catch (error) {
	console.error((await page.locator('body').innerText()).slice(-900), native.log().slice(-460));
	await page.screenshot({ path: path.join(evidence, 'failure.png') });
	throw error;
} finally {
	await native.close();
	await vite?.close();
}
if (process.env.SCENE_TIMING) {
	for (const name of await readdir(traces)) {
		if (!name.endsWith('.jsonl')) continue;
		const events = (await readFile(path.join(traces, name), 'utf8'))
			.trim()
			.split('\n')
			.map((l) => JSON.parse(l));
		const outputs = new Map();
		const passes = events.map((e) => e.event?.GpuPass).filter(Boolean);
		const renders = passes.map((p) => p.work?.Render).filter(Boolean);
		const fullFrames = new Set(
			passes
				.filter((p) => {
					const r = p.work?.Render;
					return r?.stage === 'Procedure' && r.width === 1920 && r.height === 1080;
				})
				.map((p) => p.token.serial)
		);
		assert(
			renders.some((r) => r.stage?.Raster === 'Sprites'),
			'shared editor raster'
		);
		const full = renders.filter(
			(r) => r.stage === 'Procedure' && r.width === 1920 && r.height === 1080
		);
		console.log('Full resolution GPU draws', full.length);
		assert(full.length > 400, 'output preview must be active during timing');
		for (const event of events) {
			const frame = event.event?.Output;
			if (frame?.outcome !== 'Accepted' || !frame.window_present) continue;
			if (!outputs.has(frame.output)) outputs.set(frame.output, []);
			outputs
				.get(frame.output)
				.push({ t: frame.delivery.end / events[0].qpc_frequency, serial: frame.token.serial });
		}
		for (const [id, times] of outputs) {
			const window = times.filter(({ t }) => t > times.at(-1).t - 7.5 && t < times.at(-1).t - 0.5);
			const frames = window.map((f) => f.t);
			const distinct = new Set(window.map((f) => f.serial).filter((id) => fullFrames.has(id))).size;
			console.log('Full resolution draws in the 7s window', distinct, 'of', frames.length);
			assert(distinct >= frames.length * 0.9);
			if (frames.length < 2) continue;
			const ms = frames
				.slice(1)
				.map((t, i) => (t - frames[i]) * 1000)
				.sort((a, b) => a - b);
			console.log(
				'Window',
				id,
				'accepted FPS',
				(frames.length - 1) / (frames.at(-1) - frames[0]),
				'p95 ms',
				ms[Math.floor(ms.length * 0.95)],
				'max ms',
				ms.at(-1)
			);
		}
	}
}
