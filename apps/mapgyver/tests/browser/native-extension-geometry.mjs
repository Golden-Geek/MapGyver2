// Package two unrelated triangle programs against an already-built Windows host.
import { execFileSync } from 'node:child_process';
import assert from 'node:assert/strict';
import { readFile, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openInstalledMedia } from './installed-media.mjs';

const cases = [
	{ name: 'enamel', label: 'Enamel tiles', ids: ['beauty', 'distance'] },
	{ name: 'fold', label: 'Paper fold', ids: ['front', 'reverse'] }
];

const {
	native,
	root,
	proof,
	errors,
	session,
	post,
	intent,
	set,
	refresh,
	node,
	children,
	child,
	verifyHost
} = await openInstalledMedia(cases);
const { page, base } = native;
let token;
const project = path.join(root, 'Views.mapgyver');
let stage = 'start';
async function until(test) {
	const deadline = Date.now() + 8000;
	for (;;) {
		await refresh();
		if (test()) return;
		assert(Date.now() < deadline, 'Timed out during ' + stage);
		await delay(60);
	}
}

const sizes = new Map();
async function sample(reference, matches) {
	const deadline = Date.now() + 12000;
	let rgb;
	while (Date.now() < deadline) {
		const response = await fetch(base + '/api/ui/browser-preview', {
			method: 'POST',
			headers: { 'content-type': 'application/json', authorization: 'Bearer ' + token },
			body: JSON.stringify({
				source: JSON.stringify({ kind: 'Channel', reference }),
				quality: 'low',
				refresh: true
			}),
			signal: AbortSignal.timeout(6000)
		});
		assert(response.ok, 'Preview request failed ' + response.status);
		if (response.status === 200) {
			const bytes = Buffer.from(await response.arrayBuffer());
			const pixel = await page.evaluate(async (data) => {
				const image = await createImageBitmap(
					new Blob([Uint8Array.from(atob(data), (c) => c.charCodeAt(0))], { type: 'image/jpeg' })
				);
				const canvas = document.createElement('canvas');
				const context = canvas.getContext('2d');
				context.drawImage(image, -Math.floor(image.width / 2), -Math.floor(image.height / 2));
				const extent = { width: image.width, height: image.height };
				image.close();
				return { extent, rgb: [...context.getImageData(0, 0, 1, 1).data].slice(0, 3) };
			}, bytes.toString('base64'));
			rgb = pixel.rgb;
			const extent = JSON.parse(response.headers.get('x-gc-preview-extent'));
			assert.deepEqual(extent, sizes.get(reference.media));
			if (
				matches(rgb) &&
				Math.abs(pixel.extent.width / pixel.extent.height - extent.width / extent.height) < 0.01
			) {
				await writeFile(path.join(root, stage + '.jpg'), bytes);
				proof.cases.push({ stage, rgb, extent });
				return rgb;
			}
		}
		await delay(120);
	}
	throw Error('Incorrect center pixel ' + JSON.stringify(rgb));
}
const red = ([r, g, b]) => r > 160 && g < 45 && b < 45;
const green = ([r, g, b]) => r < 45 && g > 160 && b < 45;
const grey = (rgb) => Math.max(...rgb) - Math.min(...rgb) < 7;
const toggle = (id, enabled) =>
	intent({ kind: 'patchMeta', node: node(id).node_id, patch: { enabled } });
const editorChecks = [];
async function exerciseEditors(name, reference) {
	const id = reference.media;
	const tiles = name === 'enamel';
	const media = node(id);
	const timeline = children(media).find((n) => n.node_type === 'golden.timeline.sequence');
	assert(timeline);
	const settings = child(child(media, 'parameters'), 'extension_settings');
	const subject = tiles ? children(child(settings, 'tiles'))[0] : child(settings, 'paper');
	const camera = child(settings, tiles ? 'camera' : 'view');
	const position = child(subject, tiles ? 'location' : 'anchor');
	const eye = child(camera, tiles ? 'eye' : 'origin');
	const aim = child(camera, tiles ? 'look' : 'aim');
	const value = (param) => node(param.uuid).data.param.value.Vec3;
	const open = async (label) => {
		await page.locator('.gc-dv-tab[data-content-panel-id="media-manager"]').click();
		const row = page
			.locator('section[data-panel-id="media-manager"] [data-tree-node-id="' + media.node_id + '"]')
			.first();
		await row.getByRole('button', { name: label, exact: true }).click();
	};
	stage = name + ' timeline';
	await open('Open Sequence Editor');
	const editor = page.locator(
		'[data-panel-id="timeline"][data-editor-sequence="' + timeline.uuid + '"]'
	);
	await editor.waitFor();
	const insert = async (surface) => {
		const rect = await surface.boundingBox();
		assert(rect);
		await surface.dblclick({
			position: { x: Math.round(rect.width * 0.32), y: Math.round(rect.height / 2) }
		});
	};
	await insert(editor.getByRole('button', { name: 'Cue bar insertion area' }));
	const cues = () =>
		children(child(node(timeline.uuid), 'cues')).filter(
			(n) => n.node_type === 'golden.timeline.cue'
		);
	await until(() => cues().length === 1);
	const field = child(child(cues()[0], 'extension_settings'), 'instruction');
	await set(field, { Str: 'Frame ' + name });
	await editor.getByRole('group', { name: 'Add layer' }).getByRole('button').click();
	await page
		.getByRole('menuitem', { name: tiles ? 'Tile motion' : 'Paper motion', exact: true })
		.click();
	const layers = () =>
		children(node(timeline.uuid)).filter((n) => n.node_type === 'golden.timeline.clips');
	await until(() => layers().length === 1);
	await insert(editor.locator('[data-clip-layer]'));
	const clips = () => children(layers()[0]).filter((n) => n.node_type === 'golden.timeline.clip');
	await until(() => clips().length === 1);
	const clip = clips()[0].uuid;
	stage = name + ' open 3D';
	await open('Open 3D Editor');
	const panel = page.locator('[data-panel-id="scene-editor"]');
	const canvas = panel.getByRole('application', { name: 'Scene 3D viewport' });
	await canvas.waitFor();
	assert.equal(
		await panel
			.getByRole('button', { name: 'Show only selected gizmos' })
			.getAttribute('aria-pressed'),
		'true'
	);
	const cameraGuide = canvas.locator(`[data-camera-guide][data-particle-pick="${camera.uuid}"]`);
	const cameraToggle = panel.getByRole('button', { name: 'Camera guides', exact: true });
	const guidesToggle = panel.getByRole('button', { name: 'Guides', exact: true });
	await cameraGuide.locator('path.wire').waitFor();
	assert.equal(await canvas.locator(`[data-particle-pick="${subject.uuid}"]`).count(), 0);
	await guidesToggle.click();
	await cameraGuide.waitFor();
	await cameraToggle.click();
	await cameraGuide.waitFor({ state: 'detached' });
	await cameraToggle.click();
	await cameraGuide.waitFor();
	await guidesToggle.click();
	const row = (n) =>
		panel.locator('[role="treeitem"][data-tree-node-id="' + n.node_id + '"] .outliner-item-label');
	await row(subject).click();
	const handle = canvas.locator('[data-particle-handle="translation-X"]');
	await panel.getByRole('button', { name: 'Move (W)', exact: true }).click();
	await handle.waitFor();
	await delay(700);
	const samples = {};
	const screenshot = async (suffix) => {
		const file = path.join(root, name + '-' + suffix + '.png');
		if (process.env.SCENE_CAPTURE)
			execFileSync(
				'python',
				['apps/mapgyver/tests/native/scene_window.py', String(native.app.pid), file],
				{ timeout: 10000, windowsHide: true }
			);
		else {
			await panel.screenshot({ path: file });
			return;
		}
		const pixels = await canvas.evaluate(
			async (element, bytes) => {
				const image = await createImageBitmap(
					new Blob([Uint8Array.from(atob(bytes), (c) => c.charCodeAt(0))], { type: 'image/png' })
				);
				const rect = element.getBoundingClientRect();
				const bitmap = document.createElement('canvas');
				bitmap.width = Math.round(rect.width);
				bitmap.height = Math.round(rect.height);
				const context = bitmap.getContext('2d');
				context.drawImage(image, -rect.x, -rect.y, window.innerWidth, window.innerHeight);
				image.close();
				const data = context.getImageData(0, 0, bitmap.width, bitmap.height).data;
				let greenPixels = 0,
					sum = 0;
				for (let i = 0; i < data.length; i += 4) {
					if (data[i + 1] > 145 && data[i] < 60 && data[i + 2] < 60) {
						greenPixels++;
						sum += (i / 4) % bitmap.width;
					}
				}
				return { greenPixels, centerX: Math.round(sum / Math.max(1, greenPixels)) };
			},
			(await readFile(file)).toString('base64')
		);
		assert(
			pixels.greenPixels > 200,
			'Expected the green mesh in the native 3D viewport ' + JSON.stringify(pixels)
		);
		samples[suffix] = pixels;
	};
	stage = name + ' drag object';
	await screenshot('object');
	const before = value(position);
	const rect = await handle.boundingBox();
	assert(rect);
	const x = rect.x + rect.width / 2,
		y = rect.y + rect.height / 2;
	await page.mouse.move(x, y);
	await page.mouse.down();
	await page.mouse.move(x + 72, y, { steps: 10 });
	await page.mouse.up();
	await panel.locator('[data-edit-active="false"]').first().waitFor();
	await until(() => Math.abs(value(position)[0] - before[0]) > 0.1);
	const moved = value(position);
	await delay(400);
	await screenshot('moved');
	if (samples.object)
		assert(
			Math.abs(samples.moved.centerX - samples.object.centerX) > 15,
			'GPU geometry did not follow the gizmo'
		);
	await intent({ kind: 'undo' });
	await until(() => JSON.stringify(value(position)) === JSON.stringify(before));
	await intent({ kind: 'redo' });
	await until(() => JSON.stringify(value(position)) === JSON.stringify(moved));
	await intent({ kind: 'undo' });
	await until(() => JSON.stringify(value(position)) === JSON.stringify(before));
	stage = name + ' move camera';
	await row(camera).click();
	await canvas.locator('.camera-target').first().waitFor();
	const initialEye = value(eye),
		initialAim = value(aim);
	await canvas.focus();
	await page.keyboard.press('d');
	await until(() => value(eye)[0] !== initialEye[0] && value(aim)[0] !== initialAim[0]);
	const cameraAfter = value(eye);
	await panel.locator('[data-edit-active="false"]').first().waitFor();
	stage = name + ' undo camera';
	await intent({ kind: 'undo' });
	await until(
		() =>
			JSON.stringify(value(eye)) === JSON.stringify(initialEye) &&
			JSON.stringify(value(aim)) === JSON.stringify(initialAim)
	);
	stage = name + ' editor projection';
	await panel.getByRole('button', { name: 'Front orthographic view', exact: true }).click();
	await panel.locator('[data-camera-face="Front"][data-camera-animating="false"]').waitFor();
	const guide = await canvas
		.locator('[data-particle-pick="' + camera.uuid + '"] path.wire')
		.evaluate((path) => {
			// Measure the projected wire coordinates without stroke or hit padding.
			const { width, height } = path.getBBox();
			return { width, height };
		});
	assert(guide && guide.height > 0);
	const guideAspect = guide.width / guide.height;
	const { width, height } = sizes.get(id);
	assert(Math.abs(guideAspect - width / height) < 0.02, 'Camera guide aspect ' + guideAspect);
	await delay(250);
	await screenshot('camera');
	await sample(reference, green);
	// Move the output camera off the subject. The independent editor stays framed.
	stage = name + ' authored camera off subject';
	await set(aim, { Vec3: [8, 0, 0] });
	await sample(reference, (rgb) => Math.max(...rgb) < 25);
	await screenshot('independent');
	if (samples.camera)
		assert(
			Math.abs(samples.camera.centerX - samples.independent.centerX) < 8,
			'The editor followed the output camera'
		);
	await intent({ kind: 'undo' });
	stage = name + ' restored camera';
	await sample(reference, green);
	editorChecks.push({
		name,
		media: id,
		timeline: timeline.uuid,
		instruction: field.uuid,
		clip,
		object: subject.uuid,
		camera: camera.uuid,
		before,
		moved,
		initialEye,
		cameraAfter,
		guideAspect,
		samples
	});
}
const views = [];
try {
	token = await session();
	for (const { name, label, ids } of cases) {
		stage = name + ' create';
		const { reference } = await intent({
			kind: 'invokeAppOperation',
			namespace: 'mapgyver.media',
			operation: 'edit',
			payload: {
				kind: 'CreateMediaByType',
				media_type: 'blueprint::extensions::studio.' + name + ':source',
				label
			}
		});
		const id = reference.media;
		const extent = name === 'enamel' ? { width: 240, height: 160 } : { width: 160, height: 240 };
		sizes.set(id, extent);
		await intent({
			kind: 'invokeAppOperation',
			namespace: 'mapgyver.media',
			operation: 'edit',
			payload: { kind: 'ConfigureMediaResolution', media: id, size: { kind: 'Fixed', extent } }
		});
		await refresh();
		const outputs = children(child(node(id), 'channels'));
		assert.deepEqual(
			outputs.map((n) => n.decl_id),
			ids.map((k) => 'view/' + k)
		);
		assert.equal(outputs[0].uuid, reference.channel);
		for (const output of outputs) {
			assert.equal(output.meta.user_permissions?.can_remove_and_duplicate ?? false, false);
			assert.equal(output.meta.can_be_disabled, true);
		}
		assert.equal(outputs[1].meta.enabled, name === 'fold');
		views.push(outputs.map((n) => ({ media: id, channel: n.uuid })));
	}
	const [[color, depth], [front, back]] = views;
	stage = 'enable depth';
	await toggle(depth.channel, true);
	await until(() => node(depth.channel).meta.enabled);
	stage = 'depth first';
	const near = await sample(depth, (rgb) => grey(rgb) && rgb[0] > 35 && rgb[0] < 170);
	stage = 'color';
	await sample(color, red);
	const settings = child(child(node(color.media), 'parameters'), 'extension_settings');
	const tiles = child(settings, 'tiles');
	assert.equal(children(tiles).length, 1);
	stage = 'edit depth';
	await set(child(children(tiles)[0], 'z'), { Float: 0.72 });
	await sample(depth, (rgb) => grey(rgb) && rgb[0] > near[0] + 45);
	stage = 'edit paint';
	await set(child(children(tiles)[0], 'paint'), { Color: [0, 1, 0, 1] });
	await sample(color, green);
	stage = 'additional tile';
	await intent({
		kind: 'createUserItem',
		parent: tiles.node_id,
		node_type: 'golden.extension.row',
		initial_params: []
	});
	await sample(color, red);
	stage = 'undo row';
	await intent({ kind: 'undo' });
	await sample(color, green);
	stage = 'reverse ink';
	await sample(back, red);
	stage = 'front ink';
	await sample(front, green);
	stage = 'independent fullscreen resolve';
	const recolor = child(
		child(child(node(front.media), 'parameters'), 'extension_settings'),
		'recolor'
	);
	await set(recolor, { Bool: true });
	await sample(back, green);
	await sample(front, green);
	await set(recolor, { Bool: false });
	await sample(back, red);
	stage = 'nested uniform';
	const paper = child(child(child(node(front.media), 'parameters'), 'extension_settings'), 'paper');
	await set(child(paper, 'ink'), { Color: [1, 0, 0, 1] });
	await sample(front, red);
	stage = 'undo uniform';
	await intent({ kind: 'undo' });
	await sample(front, green);
	await exerciseEditors('enamel', color);
	await exerciseEditors('fold', front);
	stage = 'disable first channel';
	await toggle(front.channel, false);
	await until(() => !node(front.channel).meta.enabled);
	stage = 'save and reopen';
	assert((await post('project-save', { path: project })).ok);
	await post('project-new', {});
	await until(() => !node(color.media));
	assert.equal((await post('project-load', { path: project })).path, project);
	await until(() => node(color.media) && node(front.media));
	for (const outputs of views)
		for (const { channel } of outputs)
			assert.equal(node(channel).meta.user_permissions?.can_remove_and_duplicate ?? false, false);
	assert.equal(node(depth.channel).meta.enabled, true);
	assert.equal(node(front.channel).meta.enabled, false);
	stage = 'reopened back only';
	await sample(back, red);
	stage = 'reopened color';
	await sample(color, green);
	stage = 'reopened depth';
	await sample(depth, (rgb) => grey(rgb) && rgb[0] > near[0] + 45);
	for (const c of editorChecks) {
		assert.equal(node(c.instruction).data.param.value.Str, 'Frame ' + c.name);
		assert(node(c.object) && node(c.camera) && node(c.timeline) && node(c.clip));
	}
	proof.editors = editorChecks;
	await verifyHost();
	assert.deepEqual(errors, []);
	await writeFile(path.join(root, 'proof.json'), JSON.stringify(proof, null, 2) + '\n');
	console.log(JSON.stringify(proof));
} catch (error) {
	await page.screenshot({ path: path.join(root, 'failed.png') }).catch(() => {});
	await writeFile(
		path.join(root, 'failure.log'),
		stage + '\n' + native.log() + '\n' + errors.join('\n')
	);
	throw new Error(stage, { cause: error });
} finally {
	await native.close();
}
