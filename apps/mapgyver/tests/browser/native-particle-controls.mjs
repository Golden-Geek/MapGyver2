import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';
import { openNativeEditor } from './native-editor.mjs';
import { directChildren, particleChild } from '../particle-graph.mjs';

const app = await openNativeEditor();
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
	if (!response.ok) assert.fail(await response.text());
	return response.json();
}
async function intent(input) {
	const ack = await post('intent', input);
	assert(ack.success, JSON.stringify(ack));
	return ack.result?.value;
}
const graph = async () => (await post('snapshot', { scope: 'wholeGraph' })).nodes;
const tab = (name) => page.getByRole('tab').filter({ hasText: new RegExp('^' + name + '$') });
const inspector = (node) =>
	page.locator('.parameter-inspector[data-node-id="' + node.node_id + '"]');

try {
	token = (await post('session', {})).token;
	await tab('Medias').click();
	const manager = page.getByRole('region', { name: 'Medias', exact: true });
	await manager.getByRole('button', { name: 'Add child item', exact: true }).click();
	await page.getByRole('menuitem', { name: 'Particle System', exact: true }).click();
	await manager.getByRole('button', { name: 'Particle System', exact: true }).click();
	await manager.getByRole('button', { name: 'Open Particle Editor', exact: true }).click();
	const panel = page.locator('[data-panel-id="particle-editor"]');
	const viewport = panel.getByRole('application', { name: 'Particle 3D viewport' });
	await viewport.waitFor();
	const nodes = await graph();
	const ofType = (type) => nodes.find((node) => node.node_type === 'mapgyver.particle.' + type);
	const emitter = ofType('emitter');
	const particles = ofType('particles');
	const camera = ofType('camera');
	const select = async (node) => {
		await panel.locator('[data-tree-node-id="' + node.node_id + '"] .outliner-item-label').click();
		await page.locator('.inspector-header[data-node-id="' + node.node_id + '"]').waitFor();
	};
	const folder = async (owner, key, snapshot = nodes) => {
		const node = directChildren(snapshot, owner).find((child) => child.decl_id === key);
		assert.equal(node?.node_type, 'folder');
		const header = page.locator(
			'.node-inspector[data-node-id="' + node.node_id + '"] > .node-header'
		);
		await header.waitFor();
		return node;
	};
	const get = async (old) => (await graph()).find(({ uuid }) => uuid === old.uuid).data.param.value;
	const slider = (node) =>
		inspector(node).getByRole('slider', { name: 'Adjust ' + node.meta.label });
	const useSlider = async (node) => {
		const control = slider(node);
		await control.waitFor();
		await control.hover();
		const previous = await get(node);
		const { x, y, width, height } = await control.boundingBox();
		await page.mouse.move(x + width / 2, y + height / 2);
		await page.mouse.down();
		await page.mouse.move(x + width / 2 + 22, y + height / 2, { steps: 4 });
		await page.mouse.up();
		let current = await get(node);
		const deadline = Date.now() + 1500;
		while (JSON.stringify(current) === JSON.stringify(previous) && Date.now() < deadline) {
			await delay(40);
			current = await get(node);
		}
		assert.notDeepEqual(current, previous, node.meta.label + ' slider changes authored value');
	};
	await select(emitter);
	await folder(emitter, 'emission');
	await folder(emitter, 'positioning');
	await useSlider(particleChild(nodes, emitter, 'rate'));
	await select(particles);
	await folder(particles, 'appearance');
	await folder(particles, 'simulation');
	await useSlider(particleChild(nodes, particles, 'capacity'));
	const orientation = particleChild(nodes, particles, 'orient_particle');
	await intent({
		kind: 'setParam',
		node: orientation.node_id,
		value: { Enum: 'Along Velocity' },
		behaviour: 'Append'
	});
	await useSlider(particleChild(nodes, particles, 'particle_stretch'));
	await select(camera);
	await folder(camera, 'positioning');
	await folder(camera, 'animation');
	await slider(particleChild(nodes, camera, 'pan_speed')).waitFor();
	await slider(particleChild(nodes, camera, 'tilt_speed')).waitFor();
	const lens = await folder(camera, 'depth_of_field');
	const blurStyle = particleChild(nodes, camera, 'blur_style');
	const blurBrightness = particleChild(nodes, camera, 'blur_brightness');
	assert(
		lens.children.includes(blurStyle.node_id) && lens.children.includes(blurBrightness.node_id)
	);
	const chooseBlur = inspector(blurStyle).locator('select');
	await chooseBlur.waitFor({ state: 'hidden' });
	const dof = particleChild(nodes, camera, 'depth_of_field');
	await intent({
		kind: 'setParam',
		node: dof.node_id,
		value: { Bool: true },
		behaviour: 'Append'
	});
	assert.equal(await chooseBlur.inputValue(), 'Soft');
	await chooseBlur.selectOption('Bokeh');
	await useSlider(blurBrightness);
	assert.deepEqual(await get(blurStyle), { Enum: 'Bokeh' });

	await panel.getByRole('button', { name: 'Add child item', exact: true }).click();
	await page.getByRole('menuitem', { name: 'Drag Force', exact: true }).click();
	await panel.getByRole('button', { name: 'Drag Force', exact: true }).waitFor();
	const withForce = await graph();
	const force = withForce.find((node) => node.node_type === 'mapgyver.particle.field_force');
	assert(force);
	await select(force);
	await folder(force, 'physics', withForce);
	await folder(force, 'positioning', withForce);
	assert.deepEqual(await get(particleChild(withForce, force, 'field')), { Enum: 'Drag' });
	await slider(particleChild(withForce, force, 'damping')).waitFor();

	await viewport.locator('.grid-overlay linearGradient').first().waitFor({ state: 'attached' });
	const hasFade = await viewport
		.locator('.grid-overlay linearGradient')
		.evaluateAll((gradients) =>
			gradients.some((gradient) => gradient.querySelector('stop[stop-opacity="0"]'))
		);
	assert(hasFade, 'visible working grid has a transparent edge');
	const zoom = await viewport.evaluate(async (element) => {
		const read = () => Number(element.dataset.cameraDistance);
		const before = read();
		element.dispatchEvent(
			new WheelEvent('wheel', { deltaMode: 1, deltaY: -10, bubbles: true, cancelable: true })
		);
		const immediate = read();
		const next = await new Promise((resolve) => setTimeout(() => resolve(read()), 50));
		await new Promise((resolve) => setTimeout(resolve, 210));
		return { before, immediate, next, after: read() };
	});
	assert.equal(zoom.immediate, zoom.before);
	assert(zoom.next < zoom.before && zoom.next > zoom.after, JSON.stringify(zoom));
	console.log(JSON.stringify({ folders: true, sliders: true, gridFade: true, mouseWheel: zoom }));
} finally {
	await app.close();
}
