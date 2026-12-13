import assert from 'node:assert/strict';
import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openNativeEditor } from './native-editor.mjs';
import { directChildren, particleChild } from '../particle-graph.mjs';

const directory = await mkdtemp(path.join(tmpdir(), 'mapgyver-camera-inspector-'));
const app = await openNativeEditor({ appDataDirectory: path.join(directory, 'profile') });
const { page } = app;
let token;
async function post(route, body) {
	const response = await fetch(app.base + '/api/ui/' + route, {
		method: 'POST',
		headers: {
			'Content-Type': 'application/json',
			...(token && { Authorization: 'Bearer ' + token })
		},
		body: JSON.stringify(body),
		signal: AbortSignal.timeout(6000)
	});
	assert(response.ok, `${route}: ${response.status} ${response.ok ? '' : await response.text()}`);
	return response.json();
}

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
	const editor = page.locator('[data-panel-id="particle-editor"]');
	await editor.getByRole('button', { name: 'Output Camera', exact: true }).click();
	const graph = async () => (await post('snapshot', { scope: 'wholeGraph' })).nodes;
	const nodes = await graph();
	const camera = nodes.find((node) => node.node_type === 'mapgyver.particle.camera');
	const param = (name) =>
		page.locator(
			`.parameter-inspector[data-node-id="${particleChild(nodes, camera, name).node_id}"]`
		);
	const node = (node) => page.locator(`.node-inspector[data-node-id="${node.node_id}"]`);
	const group = (name) => {
		const folder = directChildren(nodes, camera).find((child) => child.decl_id === name);
		assert.equal(folder?.node_type, 'folder');
		return folder;
	};
	const projection = param('projection').locator('select');
	assert.equal(await projection.inputValue(), 'Standard');
	assert.equal(particleChild(nodes, camera, 'projection').meta.label, 'Projection Mode');
	const background = param('background_color');
	await background.waitFor();
	assert.deepEqual(particleChild(nodes, camera, 'background_color').data.param.value, {
		Color: [0, 0, 0, 1]
	});
	const switchControl = (locator) =>
		locator.getByRole('switch', { name: 'Toggle node enabled', exact: true });
	for (const side of ['min', 'max']) {
		const distance = param(side + '_distance');
		const fade = param(side + '_dist_fade');
		await distance.waitFor();
		await fade.waitFor({ state: 'hidden' });
		await switchControl(distance).click();
		await fade.waitFor();
	}
	await projection.selectOption('Room');
	await background.waitFor();
	await param('min_distance').waitFor();
	await node(group('depth_of_field')).waitFor();
	await param('lens_type').waitFor({ state: 'hidden' });
	const room = group('room');
	await node(room).waitFor();
	const front = param('front_enabled').getByRole('checkbox');
	await front.uncheck();
	assert.equal(await front.isChecked(), false);
	await node(particleChild(nodes, room, 'front')).waitFor({ state: 'hidden' });
	const viewport = editor.getByRole('application', { name: 'Particle 3D viewport' });
	const button = (name) => editor.getByRole('button', { name, exact: true });
	await button('Front orthographic view').click();
	await viewport.and(page.locator('[data-camera-animating="false"]')).waitFor();
	const drag = async (tool, handle, key, dx, dy) => {
		await button(tool).click();
		const control = viewport.locator(`[data-particle-handle="${handle}"]`);
		await control.hover();
		const box = await control.boundingBox();
		const x = box.x + box.width / 2;
		const y = box.y + box.height / 2;
		await page.mouse.move(x, y);
		await page.mouse.down();
		await page.mouse.move(x + dx, y + dy, { steps: 6 });
		await page.mouse.up();
		await viewport.and(page.locator('[data-edit-active="false"]')).waitFor();
		const end = Date.now() + 2000;
		let value;
		do {
			const all = await graph();
			value = particleChild(all, camera, key).data.param.value.Vec3;
			if (value.some((component) => component !== 0)) return value;
			await delay(40);
		} while (Date.now() < end);
		assert.fail(`${key} did not change: ${JSON.stringify(value)}`);
	};
	const moved = await drag('Move (W)', 'translation-X', 'projection_position', 24, 0);
	const rotated = await drag('Rotate (E)', 'rotation-view', 'projection_rotation', 12, 27);
	await projection.selectOption('Cylinder');
	await background.waitFor();
	await node(group('cylinder')).waitFor();
	await projection.selectOption('Dome');
	await background.waitFor();
	await node(group('dome')).waitFor();
	assert.equal(await param('dome_mode').locator('select').inputValue(), 'Dome Master 180°');
	const all = await graph();
	assert.deepEqual(particleChild(all, camera, 'projection_position').data.param.value.Vec3, moved);
	assert.deepEqual(
		particleChild(all, camera, 'projection_rotation').data.param.value.Vec3,
		rotated
	);
	await param('min_dist_fade').waitFor();
	await node(group('depth_of_field')).waitFor();
	await projection.selectOption('Standard');
	await param('min_dist_fade').waitFor();
	await param('max_dist_fade').waitFor();
	console.log(
		JSON.stringify({
			result: 'pass',
			inspectorProjectionModes: true,
			optionalFades: true,
			moved,
			rotated
		})
	);
} finally {
	await app.close();
	await rm(directory, { recursive: true, force: true });
}
