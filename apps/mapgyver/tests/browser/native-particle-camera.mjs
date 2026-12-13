// Exercise the authored output rig through pointer input in the bundled workbench.
import assert from 'node:assert/strict';
import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openNativeEditor } from './native-editor.mjs';

const directory = await mkdtemp(path.join(tmpdir(), 'mapgyver-camera-'));
const app = await openNativeEditor({ appDataDirectory: path.join(directory, 'profile') });
const { page } = app;
let token;
async function post(route, body) {
	const response = await fetch(`${app.base}/api/ui/${route}`, {
		method: 'POST',
		headers: {
			'Content-Type': 'application/json',
			...(token && { Authorization: `Bearer ${token}` })
		},
		body: JSON.stringify(body),
		signal: AbortSignal.timeout(6000)
	});
	const result = await response.json();
	assert(response.ok, `${route}: ${JSON.stringify(result)}`);
	return result;
}
async function intent(body) {
	const ack = await post('intent', body);
	assert(ack.success, JSON.stringify(ack));
}
async function until(label, read, matches) {
	const deadline = Date.now() + 8000;
	let current;
	do {
		current = await read();
		if (matches(current)) return current;
		await delay(50);
	} while (Date.now() < deadline);
	assert.fail(`${label}: ${JSON.stringify(current)}`);
}
const graph = async () => (await post('snapshot', { scope: 'wholeGraph' })).nodes;
const child = (nodes, parent, key) => {
	const node = nodes.find(
		({ node_id, decl_id }) => parent.children.includes(node_id) && decl_id.split('/').at(-1) === key
	);
	assert(node, `Missing ${key} on ${parent.meta.label}`);
	return node;
};
const set = (node, value) =>
	intent({ kind: 'setParam', node: node.node_id, value, behaviour: 'Append' });
const delta = (a, b) => a.map((value, i) => value - b[i]);

try {
	token = (await post('session', {})).token;
	await page
		.getByRole('tab')
		.filter({ hasText: /^Medias$/ })
		.click();
	const manager = page.getByRole('region', { name: 'Medias', exact: true });
	await manager.getByRole('button', { name: 'Add child item', exact: true }).click();
	await page.getByRole('menuitem', { name: 'Simulation', exact: true }).hover();
	await page.getByRole('menuitem', { name: 'Particle System', exact: true }).click();
	await manager.getByRole('button', { name: 'Particle System', exact: true }).click();
	await manager.getByRole('button', { name: 'Open Particle Editor', exact: true }).click();
	const panel = page.locator('[data-panel-id="particle-editor"]');
	const viewport = panel.getByRole('application', { name: 'Particle 3D viewport' });
	const button = (name) => panel.getByRole('button', { name, exact: true });
	const handle = (name) => viewport.locator(`[data-particle-handle="${name}"]`);
	const pathRange = panel.getByRole('slider', { name: 'Camera path range', exact: true });
	for (const otherTool of ['Rotate (E)', 'Scale (R)']) {
		await button('Emitter').click();
		assert.equal(await pathRange.count(), 0, 'path range is only shown for the selected camera');
		await button(otherTool).click();
		await button('Output Camera').click();
		await handle('translation-view').waitFor();
		await handle('cameraTarget-view').waitFor();
		assert.equal(await button('Move (W)').getAttribute('aria-pressed'), 'true');
		assert.equal(await button(otherTool).count(), 0, 'camera only offers its supported tool');
		await viewport.press('w');
		await button('Emitter').click();
		assert.equal(await button(otherTool).getAttribute('aria-pressed'), 'true');
	}
	await button('Output Camera').click();
	assert.equal(await pathRange.inputValue(), '2');
	await button('Frame selected object (F)').click();
	const face = (name) => button(`${name} orthographic view`);
	const settled = () =>
		until(
			'view settled',
			() => viewport.getAttribute('data-camera-animating'),
			(v) => v === 'false'
		);
	await settled();
	await face('Front').click();
	await settled();
	assert.equal(await viewport.getAttribute('data-camera-face'), 'Front');

	const nodes = await graph();
	const scene = nodes.find(({ node_type }) => node_type === 'mapgyver.particle.scene');
	const camera = child(nodes, scene, 'camera');
	const positioning = child(nodes, camera, 'positioning');
	const animation = child(nodes, camera, 'animation');
	assert.equal(animation.node_type, 'folder');
	assert.equal(animation.meta.can_be_disabled, true);
	const fadeTime = child(nodes, animation, 'animation_fade_time');
	const panSpeed = child(nodes, animation, 'pan_speed');
	const tiltSpeed = child(nodes, animation, 'tilt_speed');
	const rollSpeed = child(nodes, animation, 'roll_speed');
	const roll = child(nodes, positioning, 'roll');
	const eye = child(nodes, positioning, 'position');
	const target = child(nodes, positioning, 'target_position');
	const lens = child(nodes, camera, 'lens');
	const lensType = child(
		nodes,
		lens,
		nodes.some((node) => lens.children.includes(node.node_id) && node.decl_id === 'lens/lens_type')
			? 'lens_type'
			: 'projection'
	);
	const particles = child(nodes, scene, 'particles');
	const appearance = child(nodes, particles, 'appearance');
	const boost = child(nodes, appearance, 'color_boost');
	const read = (all, node) => all.find(({ uuid }) => uuid === node.uuid).data.param;
	const rig = async () => {
		const all = await graph();
		return [read(all, eye).value.Vec3, read(all, target).value.Vec3];
	};
	const link = button('Move camera and target together');
	async function drag(name, dx, dy, endpoint, cancel = false) {
		const before = await rig();
		const control = handle(name);
		await control.hover();
		const box = await control.boundingBox();
		const x = box.x + box.width / 2;
		const y = box.y + box.height / 2;
		await page.mouse.move(x, y);
		await page.mouse.down();
		await page.mouse.move(x + dx, y + dy, { steps: 5 });
		await until(`${name} edited live`, rig, (value) =>
			value[endpoint].some((component, i) => component !== before[endpoint][i])
		);
		if (cancel) await page.keyboard.press('Escape');
		await page.mouse.up();
		await until(
			'edit closed',
			() => viewport.getAttribute('data-edit-active'),
			(v) => v === 'false'
		);
		assert.deepEqual(await panel.locator('.particle-edit-error').allTextContents(), []);
		return rig();
	}

	assert.equal(await link.getAttribute('aria-pressed'), 'false');
	const frustum = viewport.locator(`[data-particle-pick="${camera.uuid}"] .wire`);
	const perspective = await frustum.getAttribute('d');
	await set(lensType, { Enum: 'Orthographic' });
	await until(
		'orthographic frustum',
		() => frustum.getAttribute('d'),
		(d) => d && d !== perspective
	);
	const original = await rig();
	const aimed = await drag('cameraTarget-view', -30, -20, 1);
	assert.deepEqual(aimed[0], original[0], 'dragging the target leaves the camera position alone');
	const moved = await drag('translation-X', 24, 0, 0);
	assert.deepEqual(moved[1], aimed[1], 'dragging the camera leaves the target alone');
	await set(lensType, { Enum: 'Perspective' });
	await link.click();
	assert.equal(await link.getAttribute('aria-pressed'), 'true');
	const together = await drag('cameraTarget-X', -32, 0, 1);
	assert(Math.abs(together[0][0] - moved[0][0]) > 0.1);
	assert(
		delta(together[1], together[0]).every(
			(offset, i) => Math.abs(offset - delta(moved[1], moved[0])[i]) < 1e-9
		),
		'linked move preserves the target offset'
	);
	await intent({ kind: 'undo' });
	assert.deepEqual(await rig(), moved, 'one Undo restores both endpoints');
	await intent({ kind: 'redo' });
	assert.deepEqual(await rig(), together, 'one Redo moves both endpoints again');
	assert.deepEqual(
		await drag('translation-view', 24, 20, 0, true),
		together,
		'Escape restores both endpoints'
	);

	assert(read(nodes, boost).constraints?.range == null, 'Color Boost has no default range');
	assert.deepEqual(read(nodes, boost).value, { Float: 1 });
	await set(boost, { Float: 128 });
	assert.deepEqual(read(await graph(), boost).value, { Float: 128 });

	const animationSwitch = page
		.locator(`.node-inspector[data-node-id="${animation.node_id}"] > .node-header`)
		.getByRole('switch', { name: 'Toggle node enabled', exact: true });
	async function enableAnimation(enabled) {
		await animationSwitch.click();
		await until(
			'Animation Inspector switch',
			() => animationSwitch.getAttribute('aria-checked'),
			(checked) => checked === String(enabled)
		);
	}
	const animated = viewport.locator('[data-particle-animated-camera]');
	const future = viewport.locator('[data-particle-camera-trail="future"]');
	const history = viewport.locator('[data-particle-camera-trail="history"]');
	await set(fadeTime, { Float: 0.6 });
	await enableAnimation(false);
	await animated.waitFor({ state: 'detached' });
	await set(panSpeed, { Float: 75 });
	await set(tiltSpeed, { Float: 35 });
	assert.equal(await animated.count(), 0, 'authored speeds do not bypass the disabled folder');
	await enableAnimation(true);
	await future.first().waitFor({ state: 'attached' });
	await until(
		'steady animation records positions without parameter edits',
		() => history.count(),
		(count) => count > 18
	);
	const beforeOrbit = await animated.getAttribute('d');
	await until(
		'animated gizmo moves',
		() => animated.getAttribute('d'),
		(d) => d && d !== beforeOrbit
	);
	const trailOpacity = (path) =>
		path.evaluateAll((paths) => paths.map((path) => Number(path.getAttribute('opacity'))));
	const forecast = await trailOpacity(future);
	const past = await trailOpacity(history);
	assert(forecast.length > 10 && forecast[0] > forecast.at(-1), 'forecast fades into the distance');
	assert(past.length > 1 && past[0] < past.at(-1), 'recorded history fades into the distance');
	const forecastLength = () =>
		future.evaluateAll((paths) => paths.reduce((total, path) => total + path.getTotalLength(), 0));
	const defaultLength = await forecastLength();
	await pathRange.press('Home');
	assert.equal(await pathRange.inputValue(), '0.25');
	await until(
		'shorter recorded trail',
		() => history.count(),
		(count) => count > 0 && count < past.length / 2
	);
	assert((await forecastLength()) < defaultLength * 0.6, 'the same slider shortens the forecast');
	await pathRange.press('End');
	assert.equal(await pathRange.inputValue(), '6');
	await until(
		'longer recorded trail',
		() => history.count(),
		(count) => count > past.length
	);

	await set(panSpeed, { Float: 0 });
	await set(tiltSpeed, { Float: 0 });
	await future.first().waitFor({ state: 'detached' });
	assert(await animated.count(), 'zero speed holds the animated pose without hiding its gizmo');
	const inspectCamera = async () => {
		const ack = await post('intent', {
			kind: 'invokeAppOperation',
			namespace: 'mapgyver.media',
			operation: 'edit',
			payload: { kind: 'InspectParticleCamera', camera: camera.uuid }
		});
		assert(ack.success, JSON.stringify(ack));
		return ack.result.value.preview;
	};
	await set(panSpeed, { Float: -75 });
	await future.first().waitFor({ state: 'attached' });
	await enableAnimation(false);
	const returning = await inspectCamera();
	assert(returning.fade < 0 && returning.initial_speed[0] === -75 / 360);
	await animated.waitFor({ state: 'detached' });
	await history.first().waitFor({ state: 'attached' });
	assert.equal(await future.count(), 0, 'settled return leaves only recorded history');
	await intent({ kind: 'undo' });
	await animated.waitFor({ state: 'attached' });
	await intent({ kind: 'redo' });
	await animated.waitFor({ state: 'detached' });

	const authoredCamera = viewport.locator(`[data-particle-pick="${camera.uuid}"] .wire`);
	const unrolled = await authoredCamera.getAttribute('d');
	await set(roll, { Float: 35 });
	await until(
		'authored roll updates the camera guide',
		() => authoredCamera.getAttribute('d'),
		(d) => d && d !== unrolled
	);
	await set(panSpeed, { Float: 0 });
	await set(rollSpeed, { Float: 90 });
	await enableAnimation(true);
	const beforeRoll = await animated.getAttribute('d');
	await until(
		'roll speed turns the animated camera guide',
		() => animated.getAttribute('d'),
		(d) => d && d !== beforeRoll
	);
	assert.equal(await future.count(), 0, 'roll alone leaves the camera eye in place');
	await enableAnimation(false);
	await animated.waitFor({ state: 'detached' });

	const saved = path.join(directory, 'rig.mapgyver');
	assert((await post('project-save', { path: saved })).ok);
	assert((await post('project-new', {})).ok);
	assert.equal((await post('project-load', { path: saved })).path, saved);
	assert.deepEqual(await rig(), together);
	assert.deepEqual(read(await graph(), boost).value, { Float: 128 });
	const restored = await graph();
	assert.equal(restored.find(({ uuid }) => uuid === animation.uuid).meta.enabled, false);
	assert.deepEqual(read(restored, fadeTime).value, { Float: 0.6 });
	console.log(
		'Native particle camera, animation trajectory, linked history, and Color Boost passed'
	);
} finally {
	await app.close();
	await rm(directory, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
}
