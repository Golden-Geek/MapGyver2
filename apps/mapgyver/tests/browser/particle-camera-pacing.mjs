import assert from 'node:assert/strict';
import { mkdir } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { particleChild } from '../particle-graph.mjs';
import { openNativeEditor } from './native-editor.mjs';
import { traceRows } from './native-particle-lifecycle.mjs';
import { isEditorDraw } from './particle-qualification-analysis.mjs';

assert(process.argv[2], 'Pass a temporary project directory.');
const directory = path.resolve(process.argv[2]);
await mkdir(directory, { recursive: true });
const traces = path.join(directory, 'traces');
const native = await openNativeEditor({
	temporaryRoot: directory,
	environment: { MAPGYVER_NATIVE_DIAGNOSTICS: traces, MAPGYVER_GPU_PASSES: '1' }
});
const { page } = native;
let token;
async function post(route, body) {
	const response = await fetch(native.base + '/api/ui/' + route, {
		method: 'POST',
		headers: {
			'content-type': 'application/json',
			...(token && { authorization: 'Bearer ' + token })
		},
		body: JSON.stringify(body),
		signal: AbortSignal.timeout(6000)
	});
	const result = await response.json();
	assert(response.ok, JSON.stringify(result));
	return result;
}
const events = async () =>
	(await traceRows(traces)).flat().flatMap(({ event }) => (event ? [event] : []));
const editorDraw = (event) => {
	const render = event.GpuPass?.work.Render;
	return render?.stage?.Raster === 'Sprites' && isEditorDraw({ view_target: render.target });
};
async function latestTick() {
	const event = (await events()).findLast(({ Schedule }) => Schedule?.disposition === 'Submitted');
	return event.Schedule.token;
}
function percent(values, p) {
	return values.toSorted((a, b) => a - b)[Math.ceil(values.length * p) - 1];
}

try {
	token = (await post('session', {})).token;
	const label = 'Camera pacing';
	const created = await post('intent', {
		kind: 'invokeAppOperation',
		namespace: 'mapgyver.media',
		operation: 'edit',
		payload: { kind: 'CreateMedia', media_kind: 'ParticleSystem', label }
	});
	assert(created.success, JSON.stringify(created));
	await page
		.getByRole('tab')
		.filter({ hasText: /^Medias$/ })
		.click({ timeout: 15000 });
	const manager = page.getByRole('region', { name: 'Medias', exact: true });
	await manager.getByRole('button', { name: label, exact: true }).click();
	await manager.getByRole('button', { name: 'Open Particle Editor', exact: true }).click();
	const panel = page.locator('[data-panel-id="particle-editor"]');
	const viewport = panel.getByRole('application', { name: 'Particle 3D viewport' });
	await viewport.locator('[data-preview-installed="true"]').waitFor({ timeout: 15000 });
	await delay(700);
	const box = await viewport.boundingBox();
	assert(box);
	const x = box.x + box.width * 0.4;
	const y = box.y + box.height * 0.6;
	const yaw = await viewport.getAttribute('data-camera-yaw');
	const target = await viewport.getAttribute('data-camera-target');
	const begin = await latestTick();
	for (const button of ['right', 'middle']) {
		await page.mouse.move(x, y);
		await page.mouse.down({ button });
		for (let i = 1; i <= 108; i++) {
			await page.mouse.move(x + (i * box.width) / 400, y + Math.sin(i / 12) * 22);
			await delay(10);
		}
		await page.mouse.up({ button });
	}
	const end = await latestTick();
	assert.notEqual(await viewport.getAttribute('data-camera-yaw'), yaw, 'orbit applied');
	assert.notEqual(await viewport.getAttribute('data-camera-target'), target, 'pan applied');
	await viewport.locator('[data-preview-installed="true"]').waitFor({ timeout: 10000 });
	await delay(500);
	const graph = async () => (await post('snapshot', { scope: 'wholeGraph' })).nodes;
	const nodes = await graph();
	const camera = nodes.find((row) => row.node_type === 'mapgyver.particle.camera');
	assert(camera);
	await panel
		.locator(`[role="treeitem"][data-tree-node-id="${camera.node_id}"] .outliner-item-label`)
		.click();
	await panel.getByRole('button', { name: 'Frame selected object (F)', exact: true }).click();
	await viewport.and(page.locator('[data-camera-animating="false"]')).waitFor();
	await viewport.press('w');
	const handle = viewport.locator('[data-particle-handle="translation-X"]');
	const hit = await handle.boundingBox();
	assert(hit);
	const [handleX, handleY] = [hit.x + hit.width / 2, hit.y + hit.height / 2];
	const position = particleChild(nodes, camera, 'position');
	const initial = position.data.param.value.Vec3;
	await handle.hover();
	await page.mouse.move(handleX, handleY);
	await page.mouse.down();
	await page.mouse.move(handleX + 55, handleY, { steps: 12 });
	await page.mouse.up();
	await viewport.and(page.locator('[data-edit-active="false"]')).waitFor();
	const authored = (await graph()).find((row) => row.uuid === position.uuid).data.param.value.Vec3;
	assert.notDeepEqual(authored, initial, 'the camera gizmo commits the authored position');
	const tickBySerial = new Map(),
		drawSerials = new Set(),
		pools = new Set();
	for (const event of await events()) {
		const token = (event.Schedule ?? event.GpuPass ?? event.Procedure)?.token;
		if (
			!token ||
			token.device.runtime !== begin.device.runtime ||
			token.device.generation !== begin.device.generation ||
			token.serial <= begin.serial + 2 ||
			token.serial >= end.serial - 2
		)
			continue;
		if (event.Schedule?.disposition === 'Submitted')
			tickBySerial.set(token.serial, event.Schedule.frame_index);
		if (editorDraw(event)) drawSerials.add(token.serial);
		if (event.Procedure?.step_ns > 0) {
			assert(!event.Procedure.reset, 'navigation preserves simulation progress');
			pools.add(event.Procedure.storage);
		}
	}
	const drawTicks = [...drawSerials].map((id) => tickBySerial.get(id)).sort((a, b) => a - b);
	assert(drawTicks.length > 50 && drawTicks.every(Number.isFinite));
	assert.equal(pools.size, 1, 'one shared simulation pool');
	const gaps = drawTicks.slice(1).map((tick, i) => tick - drawTicks[i]);
	const result = {
		rate: await panel.getByLabel('3D draft target frame rate', { exact: true }).textContent(),
		scheduledFrames: tickBySerial.size,
		editorDraws: drawTicks.length,
		medianTickGap: percent(gaps, 0.5),
		p95TickGap: percent(gaps, 0.95),
		maxTickGap: Math.max(...gaps),
		authoredCamera: { initial, authored }
	};
	console.log(JSON.stringify(result, null, 2));
	if (!process.argv.includes('--measure-only')) {
		assert.equal(result.medianTickGap, 1, 'light scene redraws on every navigation tick');
		assert(result.p95TickGap <= 2, 'at least 95% of editor draws are within two ticks');
	}
} catch (error) {
	throw new Error((await page.locator('body').innerText()).slice(0, 2500) + '\n' + native.log(), {
		cause: error
	});
} finally {
	await native.close();
}
