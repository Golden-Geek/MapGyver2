// Real WebView pointer gestures and the independent mapped Screen. The optional visible
// window capture reads final pixels of our owned fixture and never samples GPU state.
import assert from 'node:assert/strict';
import { particleChild } from '../particle-graph.mjs';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { traceRows } from './native-particle-lifecycle.mjs';
import { isEditorDraw } from './particle-qualification-analysis.mjs';
import { camera as editorCamera, home, project } from '../../ui/src/lib/particle/geometry.ts';

const scope = 'mapgyver.particle.';
const different = (a, b) => JSON.stringify(a) !== JSON.stringify(b);

async function until(message, observe, pass, ms = 10000) {
	const end = Date.now() + ms;
	let result;
	while (Date.now() < end) {
		result = await observe();
		if (pass(result)) return result;
		await delay(60);
	}
	assert.fail(`${message}: ${JSON.stringify(result)}`);
}

export async function verifyParticleEditor({
	page,
	manager,
	post,
	scene,
	captureScreen,
	captureEditor,
	directory,
	setStage
}) {
	const graph = async () => (await post('snapshot', { scope: 'wholeGraph' })).nodes;
	const child = async (parent, match) => {
		const node = (await graph()).find(
			(item) => parent.children.includes(item.node_id) && match(item)
		);
		assert(node, `child of ${parent.node_type}`);
		return node;
	};
	const fresh = async (old) => (await graph()).find((node) => old.uuid === node.uuid);
	const typed = async (name) =>
		child(await fresh(scene), (item) => item.node_type === scope + name);
	const param = async (node, field) => {
		const nodes = await graph();
		const parameter = particleChild(nodes, nodes.find((item) => item.uuid === node.uuid), field);
		assert(parameter, `missing ${field}`);
		return parameter;
	};
	const value = async (node) => (await fresh(node)).data.param.value;
	const intent = async (request) => {
		const ack = await post('intent', request);
		assert(ack.success, JSON.stringify(ack));
		return ack;
	};
	const set = (node, value) =>
		intent({ kind: 'setParam', node: node.node_id, value, behaviour: 'Append' });
	const emitter = await typed('emitter');
	const cam = await typed('camera');
	const particles = await child(scene, (node) => node.decl_id === 'particles');
	const pause = await param(particles, 'paused');
	const emitPosition = await param(emitter, 'position');

	setStage('open the dedicated Particle Editor from Medias and present the shared render pass');
	await manager.getByRole('button', { name: 'Open Particle Editor', exact: true }).click();
	const panel = page.locator('[data-panel-id="particle-editor"]');
	const viewport = panel.getByRole('application', { name: 'Particle 3D viewport' });
	const native = viewport.getByLabel('Live particle simulation');
	await native.waitFor({ timeout: 15000 });
	await until(
		'native editor aperture installed',
		() => native.getAttribute('data-preview-installed'),
		(s) => s === 'true'
	);
	await native.locator('.unavailable').waitFor({ state: 'detached' });
	await delay(650);
	const row = (node) => panel.locator(`[role="treeitem"][data-tree-node-id="${node.node_id}"]`);
	const item = (node) => row(node).locator('.outliner-item-label');
	const pick = (node) => viewport.locator(`[data-particle-pick="${node.uuid}"] .marker-hit`);
	const button = (label) => panel.getByRole('button', { name: label, exact: true });
	const gizmo = (name) => viewport.locator(`[data-particle-handle="${name}"]`);
	const viewSize = () =>
		viewport.evaluate((element) => [element.clientWidth, element.clientHeight]);
	const frameSettled = () =>
		until(
			'frame selected settled',
			() => viewport.getAttribute('data-camera-animating'),
			(s) => s === 'false'
		);
	const apertureBox = await viewport.boundingBox();
	const canvasBox = await panel.locator('.particle-canvas').boundingBox();
	const toolbarBox = await panel.getByRole('group', { name: 'Viewport controls' }).boundingBox();
	assert.deepEqual(apertureBox, canvasBox, '3D viewport fills the available pane');
	assert.deepEqual(await native.boundingBox(), apertureBox, 'native raster fills the working view');
	assert(Math.abs(apertureBox.width / apertureBox.height - 16 / 9) > 0.1);
	assert(Math.abs(toolbarBox.x + toolbarBox.width / 2 - (canvasBox.x + canvasBox.width / 2)) < 1);
	assert(toolbarBox.y - canvasBox.y < 16, 'toolbar floats at the top');
	const cube = panel.getByRole('group', { name: 'View cube' });
	assert.equal(await cube.getByText(/^(Perspective|Switching|Orthographic)$/).count(), 0);
	assert(
		await cube
			.locator('.face-label')
			.first()
			.evaluate((label) => getComputedStyle(label).transform.startsWith('matrix3d('))
	);
	async function selected(node) {
		await until(
			'shared Golden selection',
			() => viewport.getAttribute('data-particle-selection'),
			(s) => s === node.uuid
		);
		assert.equal(await row(node).getAttribute('aria-selected'), 'true');
		await page
			.locator(`.inspector-header[data-node-id="${node.node_id}"]`)
			.waitFor({ timeout: 8000 });
	}
	async function idle() {
		await until(
			'gesture completed',
			() => viewport.getAttribute('data-edit-active'),
			(s) => s === 'false'
		);
		assert.deepEqual(await panel.locator('.particle-edit-error').allTextContents(), []);
	}
	const boxCenter = async (locator) => {
		await locator.waitFor({ timeout: 8000 });
		const box = await locator.boundingBox();
		assert(box);
		return [box.x + box.width / 2, box.y + box.height / 2];
	};
	async function startDrag(name, dx, dy) {
		await until('previous edit fully closed', () => button('Add child item').isEnabled(), Boolean);
		const target = gizmo(name);
		await target.hover();
		const [x, y] = await boxCenter(target);
		await page.mouse.move(x, y);
		assert.equal(
			await page.evaluate(
				({ x, y }) =>
					document
						.elementFromPoint(x, y)
						?.closest('[data-particle-handle]')
						?.getAttribute('data-particle-handle'),
				{ x, y }
			),
			name,
			'gizmo button owns the pointer-down location'
		);
		await page.mouse.down();
		await until(
			`${name} accepted pointer down`,
			() => viewport.getAttribute('data-edit-active'),
			(s) => s === 'true',
			1500
		);
		await page.mouse.move(x + dx, y + dy, { steps: 6 });
	}
	async function drag(name, dx, dy, parameter) {
		const initial = await value(parameter);
		await startDrag(name, dx, dy);
		const interim = await until(
			`${name} live canonical value`,
			() => value(parameter),
			(sample) => different(sample, initial)
		);
		await page.mouse.up();
		await idle();
		return { initial, interim, final: await value(parameter) };
	}
	async function dragOutward(name, amount, parameter) {
		const [dx, dy] = await viewport.locator(`[data-particle-wire="${name}"]`).evaluate((wire) => {
			const matrix = wire.getScreenCTM();
			const start = wire.getPointAtLength(0).matrixTransform(matrix);
			const end = wire.getPointAtLength(wire.getTotalLength()).matrixTransform(matrix);
			return [end.x - start.x, end.y - start.y];
		});
		const length = Math.hypot(dx, dy);
		assert(length > 0, `${name} has a projected axis`);
		return drag(name, (dx * amount) / length, (dy * amount) / length, parameter);
	}

	setStage('pick the point emitter in 3D, frame it, and drag a world axis into Golden');
	await pick(emitter).click();
	await selected(emitter);
	const beforeFrame = Number(await viewport.getAttribute('data-camera-distance'));
	await viewport.press('f');
	const inFlight = await until(
		'F continuously changes the frame distance',
		async () => ({
			animating: await viewport.getAttribute('data-camera-animating'),
			distance: Number(await viewport.getAttribute('data-camera-distance'))
		}),
		({ animating, distance }) => animating === 'true' && distance < beforeFrame
	);
	await frameSettled();
	assert(Number(await viewport.getAttribute('data-camera-distance')) < inFlight.distance);
	const initialPosition = (await value(emitPosition)).Vec3;
	const markerX = () => pick(emitter).getAttribute('cx');
	const framedView = editorCamera(
		{
			...home(),
			target: initialPosition,
			distance: Number(await viewport.getAttribute('data-camera-distance'))
		},
		await viewSize()
	);
	const settledMarker = (position) =>
		until(
			'authoritative emitter marker projected',
			markerX,
			(sample) => Math.abs(Number(sample) - project(framedView, position)[0]) < 0.001
		);
	assert.deepEqual(
		(await viewport.getAttribute('data-camera-target')).split(',').map(Number),
		initialPosition
	);
	const move = await dragOutward('translation-X', 42, emitPosition);
	assert(move.final.Vec3[0] > initialPosition[0] + 0.1, JSON.stringify(move));
	assert.deepEqual(move.final.Vec3.slice(1), initialPosition.slice(1), 'world X only');
	await intent({ kind: 'undo' });
	assert.deepEqual(
		await value(emitPosition),
		move.initial,
		'single Undo restores the whole multi-sample drag'
	);
	await settledMarker(move.initial.Vec3);
	await intent({ kind: 'redo' });
	assert.deepEqual(await value(emitPosition), move.final);
	await settledMarker(move.final.Vec3);
	await startDrag('translation-X', -38, 6);
	await until(
		'canceled sample was canonical before Esc',
		() => value(emitPosition),
		(sample) => different(sample, move.final)
	);
	await page.keyboard.press('Escape');
	await page.mouse.up();
	await idle();
	assert.deepEqual(await value(emitPosition), move.final, 'Escape restores original value');
	await intent({ kind: 'undo' });
	assert.deepEqual(await value(emitPosition), move.initial, 'cancel creates no phantom undo');
	await settledMarker(move.initial.Vec3);
	await startDrag('translation-X', -24, 4);
	await until(
		'temporary drag while Redo is available',
		() => value(emitPosition),
		(sample) => different(sample, move.initial)
	);
	await page.keyboard.press('Escape');
	await page.mouse.up();
	await idle();
	await intent({ kind: 'redo' });
	assert.deepEqual(await value(emitPosition), move.final, 'cancel preserves the prior Redo branch');
	await intent({ kind: 'undo' });
	await settledMarker(move.initial.Vec3);

	const forward = await dragOutward('translation-Z', 30, emitPosition);
	assert(forward.final.Vec3[2] > initialPosition[2] + 0.1, JSON.stringify(forward));
	assert.deepEqual(forward.final.Vec3.slice(0, 2), initialPosition.slice(0, 2));
	await intent({ kind: 'undo' });
	await settledMarker(move.initial.Vec3);

	const planar = await drag('translation-view', 24, 17, emitPosition);
	assert.notEqual(planar.final.Vec3[0], initialPosition[0]);
	assert.notEqual(planar.final.Vec3[1], initialPosition[1], JSON.stringify(planar));
	await intent({ kind: 'undo' });
	await settledMarker(move.initial.Vec3);

	setStage('resize a rotated box in local space and select force nodes through Golden');
	await set(await param(emitter, 'shape'), { Enum: 'Box' });
	await set(await param(emitter, 'rotation'), { Vec3: [0, 0, 39] });
	await item(emitter).click();
	await selected(emitter);
	await button('Frame selected object (F)').click();
	await frameSettled();
	await viewport.press('r');
	assert.equal(await button('Scale (R)').getAttribute('aria-pressed'), 'true');
	assert.equal(await gizmo('translation-X').count(), 0, 'only the active tool is shown');
	await gizmo('extent-X-negative').waitFor();
	const resize = await dragOutward('extent-X', 45, await param(emitter, 'extent'));
	assert(
		resize.final.Vec3[0] > 1.15 && resize.final.Vec3[1] === 1 && resize.final.Vec3[2] === 1,
		JSON.stringify(resize)
	);
	assert.deepEqual(await value(emitPosition), move.initial, 'resize not a center edit');
	const shape = await param(emitter, 'shape');
	await set(shape, { Enum: 'Plane' });
	await viewport.press('f');
	await frameSettled();
	const plane = await dragOutward('plane-X', 34, await param(emitter, 'plane_size'));
	assert(
		plane.final.Vec2[0] > plane.initial.Vec2[0] && plane.final.Vec2[1] === plane.initial.Vec2[1]
	);
	await set(shape, { Enum: 'Torus' });
	await gizmo('torusInner-X').waitFor();
	await gizmo('torusTube-Y').waitFor();
	await set(shape, { Enum: 'Box' });

	const add = async (label, kind) => {
		await button('Add child item').click();
		await page.getByRole('menuitem', { name: 'Forces', exact: true }).hover();
		await page.getByRole('menuitem', { name: label, exact: true }).click();
		await panel.getByRole('button', { name: label, exact: true }).waitFor();
		return typed(kind);
	};
	const force = await add('Directional Force', 'directional_force');
	await item(force).click();
	await selected(force);
	await viewport.press('f');
	await frameSettled();
	await viewport.press('e');
	assert.equal(await button('Rotate (E)').getAttribute('aria-pressed'), 'true');
	const space = panel.getByRole('group', { name: 'Rotation space', exact: true });
	const local = space.getByRole('button', { name: 'Local', exact: true });
	const global = space.getByRole('button', { name: 'Global', exact: true });
	await gizmo('rotation-view').waitFor();
	assert.equal(await global.getAttribute('aria-pressed'), 'true');
	await local.click();
	assert.equal(await local.getAttribute('aria-pressed'), 'true');
	assert.equal(await gizmo('rotation-Y').getAttribute('aria-label'), 'Rotate Y (local)');
	await gizmo('rotation-view').waitFor();
	await global.click();
	assert.equal(await gizmo('rotation-Y').getAttribute('aria-label'), 'Rotate Y (global)');
	await gizmo('rotation-view').waitFor();
	const ring = 'rotation-Y';
	const marker = await boxCenter(gizmo(ring));
	const bounds = await viewport.boundingBox();
	const [viewWidth, viewHeight] = await viewSize();
	const ringPath = await viewport.locator(`[data-particle-wire="${ring}"]`).getAttribute('d');
	const points = [...ringPath.matchAll(/M(-?[\d.]+),(-?[\d.]+)/g)].map(([, x, y]) => [
		bounds.x + (Number(x) * bounds.width) / viewWidth,
		bounds.y + (Number(y) * bounds.height) / viewHeight
	]);
	const distance = ([x, y]) => Math.hypot(marker[0] - x, marker[1] - y);
	const index = points.indexOf(points.reduce((a, b) => (distance(a) < distance(b) ? a : b)));
	const target = points[(index + 7) % points.length];
	const rotation = await drag(
		ring,
		target[0] - marker[0],
		target[1] - marker[1],
		await param(force, 'rotation')
	);
	assert(
		Math.abs(rotation.final.Vec3[1]) > 5 &&
			rotation.final.Vec3[0] === 0 &&
			rotation.final.Vec3[2] === 0,
		JSON.stringify(rotation)
	);
	await set(await param(force, 'strength'), { Float: 0 });

	const vortex = await add('Vortex', 'vortex');
	await item(vortex).click();
	await selected(vortex);
	assert.deepEqual(await value(await param(vortex, 'local_force')), { Bool: false });
	await button('Scale (R)').waitFor({ state: 'hidden' });
	await set(await param(vortex, 'local_force'), { Bool: true });
	await button('Frame selected object (F)').click();
	await frameSettled();
	await button('Scale (R)').click();
	const radius = await drag('radius-X', 30, -2, await param(vortex, 'radius'));
	assert(radius.final.Float > 4.1, JSON.stringify(radius));
	await set(await param(vortex, 'strength'), { Float: 0 });
	await gizmo('radius-X').waitFor();
	await page.screenshot({ path: path.join(directory, 'vortex-guide-dom.png') });

	setStage('orbit, pan, zoom and hide editor guides without changing mapped pixels');
	await set(pause, { Bool: true });
	await set(await param(particles, 'reset'), { Trigger: [] });
	const focusedDistance = Number(await viewport.getAttribute('data-camera-distance'));
	await viewport.press('h');
	await until(
		'home settled',
		() => viewport.getAttribute('data-camera-animating'),
		(s) => s === 'false'
	);
	assert(Number(await viewport.getAttribute('data-camera-distance')) > focusedDistance);
	const held = await captureScreen('editor-held');
	assert(held.particles > 50);
	const grid = viewport.locator('.grid-overlay');
	const fadingGrid = () =>
		page.waitForFunction(() => {
			const grid = document.querySelector('.particle-canvas .grid-overlay');
			if (!grid) return false;
			const opacity = Number(getComputedStyle(grid).opacity);
			return opacity > 0 && opacity < 1;
		});
	await Promise.all([fadingGrid(), button('Guides').click()]);
	assert.equal(await viewport.locator('.guides').count(), 0);
	await grid.waitFor({ state: 'detached' });
	const nativeBefore = captureEditor ? await captureEditor('editor-view-held', native) : null;
	await button('Front orthographic view').click();
	await until(
		'transition visibly blends projection',
		() => viewport.getAttribute('data-camera-projection'),
		(s) => Number(s) > 0 && Number(s) < 1
	);
	await until(
		'front face snapped',
		() => viewport.getAttribute('data-camera-face'),
		(s) => s === 'Front'
	);
	assert.equal(await viewport.getAttribute('data-camera-projection'), '1');
	const nativeOrtho = captureEditor ? await captureEditor('editor-view-ortho', native) : null;
	if (nativeBefore && nativeOrtho) {
		assert(nativeOrtho[0].particles > 20, 'orthographic editor still draws the held particles');
		assert.notEqual(nativeOrtho[0].hash, nativeBefore[0].hash);
	}
	await button('Back orthographic view').click();
	await until(
		'back face snapped',
		() => viewport.getAttribute('data-camera-face'),
		(s) => s === 'Back'
	);
	await button('Top orthographic view').click();
	await until(
		'top face snapped',
		() => viewport.getAttribute('data-camera-face'),
		(s) => s === 'Top'
	);
	await button('Home · Frame all (H)').click();
	await until(
		'home icon returns to perspective',
		() => viewport.getAttribute('data-camera-projection'),
		(s) => s === '0'
	);
	await button('Front orthographic view').click();
	await until(
		'front face returned',
		() => viewport.getAttribute('data-camera-face'),
		(s) => s === 'Front'
	);
	const [x, y] = await boxCenter(viewport);
	const startYaw = Number(await viewport.getAttribute('data-camera-yaw'));
	await page.mouse.move(x, y);
	await page.mouse.down({ button: 'right' });
	await page.mouse.move(x - 95, y + 23, { steps: 9 });
	await page.mouse.up({ button: 'right' });
	assert(Math.abs(Number(await viewport.getAttribute('data-camera-yaw')) - startYaw) > 0.25);
	assert.equal(await viewport.getAttribute('data-camera-projection'), '0');
	assert.equal(await viewport.getAttribute('data-camera-face'), '');
	await delay(300);
	const nativeAfter = captureEditor ? await captureEditor('editor-view-orbited', native) : null;
	if (nativeBefore && nativeAfter) {
		assert(
			nativeBefore[0].particles > 20 && nativeAfter[0].particles > 20,
			'real native 3D viewport depicts particles'
		);
		assert.notEqual(nativeAfter[0].hash, nativeBefore[0].hash, 'orbit reprojects the held pool');
	}
	const startTarget = await viewport.getAttribute('data-camera-target');
	await page.mouse.down({ button: 'middle' });
	await page.mouse.move(x - 65, y + 42, { steps: 5 });
	await page.mouse.up({ button: 'middle' });
	assert.notEqual(await viewport.getAttribute('data-camera-target'), startTarget);
	const startZoom = Number(await viewport.getAttribute('data-camera-distance'));
	await page.mouse.wheel(0, -180);
	await until(
		'editor zoom responded',
		() => viewport.getAttribute('data-camera-distance'),
		(s) => Number(s) < startZoom
	);
	assert.equal(
		(await captureScreen('editor-nav')).rgbaHash,
		held.rgbaHash,
		'editor-only camera and guides never enter mapped pixels'
	);

	setStage('move the output camera from the 3D panel and verify mapped reframing');
	await Promise.all([fadingGrid(), button('Guides').click()]);
	await item(cam).click();
	await selected(cam);
	await button('Frame selected object (F)').click();
	await frameSettled();
	await viewport.press('w');
	assert.equal(await button('Move (W)').getAttribute('aria-pressed'), 'true');
	const camera = await dragOutward('translation-X', 41, await param(cam, 'position'));
	assert(camera.final.Vec3[0] > camera.initial.Vec3[0] + 0.1, JSON.stringify(camera));
	await delay(260);
	const reframed = await captureScreen('camera-reframed');
	assert(
		reframed.particles > 50 && reframed.rgbaHash !== held.rgbaHash,
		'output camera changes mapped framing with simulation held'
	);
	await intent({ kind: 'undo' });
	await delay(260);
	assert.equal(
		(await captureScreen('output-camera-reverted')).rgbaHash,
		held.rgbaHash,
		'Undo restores exact mapped pixels'
	);
	await set(pause, { Bool: false });
	await delay(700);
	return {
		move,
		forward,
		planar,
		resize,
		plane,
		rotation,
		radius,
		camera,
		heldHash: held.rgbaHash,
		reframedHash: reframed.rgbaHash,
		nativeBefore,
		nativeOrtho,
		nativeAfter
	};
}

export async function verifyParticleEditorTraces(traces) {
	let sharedSteps = 0;
	let sharedHolds = 0;
	const seen = new Set();
	const key = ({ device, serial }) => `${device.runtime}:${device.generation}:${serial}`;
	for (const log of await traceRows(traces)) {
		const end = log.findLast(({ kind }) => kind === 'capture_end');
		assert(end && end.summary.diagnostics.dropped_full === 0, 'lossless timing trace');
		const events = log.filter(({ event }) => event).map(({ event }) => event);
		const pool = events.filter(({ Procedure }) => Procedure).map(({ Procedure }) => Procedure);
		const submitted = new Map(
			events
				.filter(({ Schedule: row }) => row?.disposition === 'Submitted')
				.map(({ Schedule: row }) => [key(row.token), row])
		);
		const receipts = Map.groupBy(
			events.filter(({ Output: row }) => row?.outcome === 'Accepted').map(({ Output: row }) => row),
			({ token }) => key(token)
		);
		for (const [token, rows] of Map.groupBy(pool, ({ token }) => key(token))) {
			for (const view of rows.filter(isEditorDraw)) {
				assert(!view.reset && view.step_ns === 0, 'editor view never advances compute');
				const writers = rows.filter((row) => row.storage === view.storage && !row.view_target);
				assert.equal(
					writers.length,
					1,
					'editor uses the single mapped procedure buffer in this token'
				);
				const [owner] = writers;
				assert.equal(
					view.elapsed_ns,
					owner.elapsed_ns,
					'editor sees the owner’s state from this tick'
				);
				assert.equal(view.monotonic_ns, owner.monotonic_ns);
				const delivery = receipts.get(token) ?? [];
				if (!(
					delivery.some(({ window_present }) => window_present) &&
					delivery.some(({ spout_image }) => spout_image)
				))
					continue;
				if (owner.step_ns > 0) {
					const tick = submitted.get(token);
					assert(tick && tick.observed_monotonic_ns === owner.monotonic_ns);
					const step = `${owner.storage}:${tick.cadence}:${tick.frame_index}`;
					assert(!seen.has(step), 'one step for a tick consumed by native editor and Screen');
					seen.add(step);
					sharedSteps++;
				} else if (!owner.reset) sharedHolds++;
			}
		}
	}
	assert(sharedSteps >= 8 && sharedHolds >= 8, JSON.stringify({ sharedSteps, sharedHolds }));
	return { sharedSteps, sharedHolds };
}
