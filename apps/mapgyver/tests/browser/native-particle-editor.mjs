// Real WebView pointer gestures and the independent mapped Screen. The optional visible
// window capture reads final pixels of our owned fixture and never samples GPU state.
import assert from 'node:assert/strict';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { traceRows } from './native-particle-lifecycle.mjs';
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
	const param = async (node, field) => child(await fresh(node), (item) => item.decl_id === field);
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
	const pause = await param(scene, 'paused');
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
	const item = (node) => panel.locator(`[data-particle-object="${node.uuid}"]`);
	const pick = (node) => viewport.locator(`[data-particle-pick="${node.uuid}"] .marker-hit`);
	const button = (label) => panel.getByRole('button', { name: label, exact: true });
	const gizmo = (name) => viewport.locator(`[data-particle-handle="${name}"]`);
	async function selected(node) {
		await until(
			'shared Golden selection',
			() => viewport.getAttribute('data-particle-selection'),
			(s) => s === node.uuid
		);
		assert.equal(await item(node).getAttribute('aria-pressed'), 'true');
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
		assert.equal(
			await panel.locator('footer [role="alert"]').count(),
			0,
			await panel.locator('footer').innerText()
		);
	}
	const boxCenter = async (locator) => {
		await locator.waitFor({ timeout: 8000 });
		const box = await locator.boundingBox();
		assert(box);
		return [box.x + box.width / 2, box.y + box.height / 2];
	};
	async function startDrag(name, dx, dy) {
		const target = gizmo(name);
		await target.hover();
		const [x, y] = await boxCenter(target);
		await page.mouse.move(x, y);
		await page.mouse.down();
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

	setStage('pick the point emitter in 3D, frame it, and drag a world axis into Golden');
	await pick(emitter).click();
	await selected(emitter);
	const beforeFrame = await viewport.getAttribute('data-camera-distance');
	await button('Frame selected object (F)').click();
	assert.notEqual(await viewport.getAttribute('data-camera-distance'), beforeFrame);
	const initialPosition = (await value(emitPosition)).Vec3;
	const markerX = () => pick(emitter).getAttribute('cx');
	const framedView = editorCamera({
		...home(),
		target: initialPosition,
		distance: Number(await viewport.getAttribute('data-camera-distance'))
	});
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
	const move = await drag('translation-X', 42, -4, emitPosition);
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

	setStage('resize a rotated box in local space and select force nodes through Golden');
	await set(await param(emitter, 'shape'), { Enum: 'Box' });
	await set(await param(emitter, 'rotation'), { Vec3: [0, 0, 39] });
	await item(emitter).click();
	await selected(emitter);
	await button('Frame selected object (F)').click();
	const resize = await drag('extent-X', 35, -32, await param(emitter, 'extent'));
	assert(
		resize.final.Vec3[0] > 1.15 && resize.final.Vec3[1] === 1 && resize.final.Vec3[2] === 1,
		JSON.stringify(resize)
	);
	assert.deepEqual(await value(emitPosition), move.initial, 'resize not a center edit');

	const add = async (label, kind) => {
		await button('Add child item').click();
		await page.getByRole('menuitem', { name: label, exact: true }).click();
		await panel.getByRole('button', { name: label, exact: true }).waitFor();
		return typed(kind);
	};
	const force = await add('Directional Force', 'directional_force');
	await item(force).click();
	await selected(force);
	await button('Frame selected object (F)').click();
	const ring = 'rotation-Y';
	const marker = await boxCenter(gizmo(ring));
	const bounds = await viewport.boundingBox();
	const ringPath = await viewport.locator(`[data-particle-wire="${ring}"]`).getAttribute('d');
	const points = [...ringPath.matchAll(/M(-?[\d.]+),(-?[\d.]+)/g)].map(([, x, y]) => [
		bounds.x + (Number(x) * bounds.width) / 800,
		bounds.y + (Number(y) * bounds.height) / 450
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
	await button('Frame selected object (F)').click();
	const radius = await drag('radius-X', 30, -2, await param(vortex, 'radius'));
	assert(radius.final.Float > 4.1, JSON.stringify(radius));
	await set(await param(vortex, 'strength'), { Float: 0 });
	await page.screenshot({ path: path.join(directory, 'vortex-guide-dom.png') });

	setStage('orbit, pan, zoom and hide editor guides without changing mapped pixels');
	await set(pause, { Bool: true });
	await set(await param(scene, 'reset'), { Trigger: [] });
	await button('Home').click();
	await delay(340);
	const held = await captureScreen('editor-held');
	assert(held.particles > 50);
	await button('Guides').click();
	assert.equal(await viewport.locator('.guides').count(), 0);
	await delay(180);
	const nativeBefore = captureEditor ? await captureEditor('editor-view-held', native) : null;
	const [x, y] = await boxCenter(viewport);
	const startYaw = Number(await viewport.getAttribute('data-camera-yaw'));
	await page.mouse.move(x, y);
	await page.mouse.down({ button: 'right' });
	await page.mouse.move(x - 95, y + 23, { steps: 9 });
	await page.mouse.up({ button: 'right' });
	assert(Math.abs(Number(await viewport.getAttribute('data-camera-yaw')) - startYaw) > 0.25);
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
	await button('Guides').click();
	await item(cam).click();
	await selected(cam);
	await button('Frame selected object (F)').click();
	const camera = await drag('translation-X', 41, -4, await param(cam, 'position'));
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
		resize,
		rotation,
		radius,
		camera,
		heldHash: held.rgbaHash,
		reframedHash: reframed.rgbaHash,
		nativeBefore,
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
			for (const view of rows.filter(({ view_target }) => view_target)) {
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
