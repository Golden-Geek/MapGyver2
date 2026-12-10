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
	await page.getByRole('menuitem', { name: 'Particle System', exact: true }).click();
	await manager.getByRole('button', { name: 'Particle System', exact: true }).click();
	await manager.getByRole('button', { name: 'Open Particle Editor', exact: true }).click();
	const panel = page.locator('[data-panel-id="particle-editor"]');
	const viewport = panel.getByRole('application', { name: 'Particle 3D viewport' });
	const button = (name) => panel.getByRole('button', { name, exact: true });
	await button('Output Camera').click();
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
	const eye = child(nodes, positioning, 'position');
	const target = child(nodes, positioning, 'target_position');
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
		const handle = viewport.locator(`[data-particle-handle="${name}"]`);
		await handle.hover();
		const box = await handle.boundingBox();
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
	const original = await rig();
	const aimed = await drag('cameraTarget-view', -30, -20, 1);
	assert.deepEqual(aimed[0], original[0], 'dragging the target leaves the camera position alone');
	const moved = await drag('translation-X', 24, 0, 0);
	assert.deepEqual(moved[1], aimed[1], 'dragging the camera leaves the target alone');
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
	const saved = path.join(directory, 'rig.mapgyver');
	assert((await post('project-save', { path: saved })).ok);
	assert((await post('project-new', {})).ok);
	assert.equal((await post('project-load', { path: saved })).path, saved);
	assert.deepEqual(await rig(), together);
	assert.deepEqual(read(await graph(), boost).value, { Float: 128 });
	console.log('Native particle camera, linked history, and unbounded Color Boost passed');
} finally {
	await app.close();
	await rm(directory, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
}
