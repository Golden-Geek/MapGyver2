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
const inspectorHeader = (node) => page.locator(`.inspector-header[data-node-id="${node.node_id}"]`);
const section = (node) => page.locator(`.node-inspector[data-node-id="${node.node_id}"]`);

try {
	token = (await post('session', {})).token;
	await tab('Medias').click();
	const manager = page.getByRole('region', { name: 'Medias', exact: true });
	await manager.getByRole('button', { name: 'Add child item', exact: true }).click();
	await page.getByRole('menuitem', { name: 'Simulation', exact: true }).hover();
	await page.getByRole('menuitem', { name: 'Particle System', exact: true }).click();
	await manager.getByRole('button', { name: 'Particle System', exact: true }).click();
	const nodes = await graph();
	const ofType = (type) => nodes.find((node) => node.node_type === 'mapgyver.particle.' + type);
	const scene = ofType('scene');
	assert(scene);
	const media = nodes.find((node) => node.children?.includes(scene.node_id));
	assert(media, 'Particle System media owns the scene');
	const emitter = ofType('emitter');
	const particles = ofType('particles');
	const camera = ofType('camera');
	await inspectorHeader(media).waitFor();
	const sceneToggle = section(scene).locator(':scope > .node-header > .node-title');
	await sceneToggle.and(page.locator('[aria-checked="false"]')).waitFor();
	for (const label of ['Media Parameters', 'FX']) {
		const child = directChildren(nodes, media).find((node) => node.meta.label === label);
		assert(child, label);
		await section(child).locator(':scope > .node-header').waitFor();
	}
	await sceneToggle.click();
	await section(particles).locator(':scope > .node-header').waitFor();
	await sceneToggle.click();
	const folderColor = (owner, key) => {
		const child = directChildren(nodes, owner).find((node) => node.decl_id === key);
		const color = child?.meta.presentation?.default_color;
		assert(color, `${key} has a default folder color`);
		return color;
	};
	assert.notDeepEqual(folderColor(emitter, 'emission'), folderColor(emitter, 'positioning'));
	assert.deepEqual(folderColor(camera, 'positioning'), folderColor(emitter, 'positioning'));

	await manager.getByRole('button', { name: 'Open Particle Editor', exact: true }).click();
	const panel = page.locator('[data-panel-id="particle-editor"]');
	const viewport = panel.getByRole('application', { name: 'Particle 3D viewport' });
	await viewport.waitFor();
	await viewport.locator('[data-preview-installed="true"]').waitFor({ timeout: 45000 });
	await panel.getByRole('button', { name: 'Add child item', exact: true }).click();
	await page.getByRole('menuitem', { name: 'Emitters', exact: true }).hover();
	await page.getByRole('menuitem', { name: 'Optical Emitter', exact: true }).waitFor();
	await page.getByRole('menuitem', { name: 'Forces', exact: true }).hover();
	await page.getByRole('menuitem', { name: 'Drag Force', exact: true }).click();
	await panel.getByRole('button', { name: 'Drag Force', exact: true }).waitFor();
	const withForce = await graph();
	const force = withForce.find((node) => node.node_type === 'mapgyver.particle.field_force');
	assert(force);
	const select = async (node) => {
		await panel.locator('[data-tree-node-id="' + node.node_id + '"] .outliner-item-label').click();
		await inspectorHeader(node).waitFor();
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
	await select(force);
	await folder(force, 'positioning', withForce);
	const fadeCurve = particleChild(withForce, force, 'fade_curve');
	await section(fadeCurve).waitFor({ state: 'hidden' });
	await intent({
		kind: 'setParam',
		node: particleChild(withForce, force, 'local_force').node_id,
		value: { Bool: true },
		behaviour: 'Append'
	});
	const fadeToggle = section(fadeCurve)
		.locator(':scope > .node-header')
		.getByRole('switch', { name: 'Toggle node enabled', exact: true });
	await fadeToggle.and(page.locator('[aria-checked="false"]')).waitFor();
	await fadeToggle.click();
	await fadeToggle.and(page.locator('[aria-checked="true"]')).waitFor();
	await select(emitter);
	const tree = panel.getByRole('tree', { name: 'Manager items', exact: true });
	const treeBounds = await tree.boundingBox();
	assert(treeBounds);
	await tree.click({ position: { x: 12, y: treeBounds.height - 8 } });
	await inspectorHeader(media).waitFor();
	await select(emitter);
	await folder(emitter, 'emission');
	await folder(emitter, 'positioning');
	await useSlider(particleChild(nodes, emitter, 'rate'));
	const shape = inspector(particleChild(nodes, emitter, 'shape')).locator('select');
	const emitterParameter = async (name) => {
		const snapshot = await graph();
		const owner = snapshot.find(({ uuid }) => uuid === emitter.uuid);
		return particleChild(snapshot, owner, name);
	};
	const maskLabel = page.getByText('Media Mask', { exact: true });
	const meshTypeLabel = page.getByText('Mesh Type', { exact: true });
	const meshFileLabel = page.getByText('Mesh File', { exact: true });
	await shape.selectOption('Plane');
	await maskLabel.waitFor();
	assert.equal(await meshTypeLabel.count(), 0);
	await shape.selectOption('Mesh');
	await meshTypeLabel.waitFor();
	await maskLabel.waitFor({ state: 'detached' });
	await inspector(await emitterParameter('mesh_type'))
		.locator('select')
		.selectOption('Custom');
	await meshFileLabel.waitFor();
	await inspector(await emitterParameter('mesh_emission'))
		.locator('select')
		.selectOption('Volume');
	await shape.selectOption('Point');
	await meshFileLabel.waitFor({ state: 'detached' });
	await select(particles);
	await folder(particles, 'appearance');
	await folder(particles, 'simulation');
	const scaleCurve = particleChild(nodes, particles, 'size_over_life');
	const scaleInspector = page.locator(`.node-inspector[data-node-id="${scaleCurve.node_id}"]`);
	const scaleTitle = scaleInspector.locator('.node-title');
	await scaleTitle.click();
	const resizeScale = scaleInspector.getByRole('slider', { name: 'Resize curve editor' });
	const scalePlot = scaleInspector.locator('.curve-canvas-shell');
	await resizeScale.waitFor();
	const scaleHeight = await scalePlot.evaluate((element) => {
		const rem = parseFloat(getComputedStyle(document.documentElement).fontSize);
		const compactHeight = Math.round(Math.max(96, Math.min(11 * rem, innerHeight * 0.24)));
		return { actual: element.clientHeight, compactHeight };
	});
	assert.equal(scaleHeight.actual, scaleHeight.compactHeight, 'Scale Over Life starts compact');
	await resizeScale.press('ArrowUp');
	assert.equal(
		await scalePlot.evaluate((element) => element.clientHeight),
		scaleHeight.actual + 16
	);
	await resizeScale.press('ArrowDown');
	assert.equal(await scalePlot.evaluate((element) => element.clientHeight), scaleHeight.actual);
	await scaleTitle.click();
	const blend = particleChild(nodes, particles, 'blend_mode');
	const chooseBlend = inspector(blend).locator('select');
	assert.equal(await chooseBlend.inputValue(), 'Additive');
	await chooseBlend.selectOption('Soft Additive');
	const blendDeadline = Date.now() + 1500;
	let selectedBlend = await get(blend);
	while (selectedBlend.Enum !== 'Soft Additive' && Date.now() < blendDeadline) {
		await delay(40);
		selectedBlend = await get(blend);
	}
	assert.deepEqual(selectedBlend, { Enum: 'Soft Additive' });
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
	assert.equal(lens.meta.can_be_disabled, true);
	assert.equal(lens.meta.enabled, false);
	assert(!directChildren(nodes, camera).some((entry) => entry.node_type === 'bool'));
	assert(!directChildren(nodes, lens).some((entry) => entry.node_type === 'bool'));
	const blurStyle = particleChild(nodes, camera, 'blur_style');
	const blurBrightness = particleChild(nodes, camera, 'blur_brightness');
	const focusRange = particleChild(nodes, camera, 'focus_range');
	assert(
		[blurStyle, blurBrightness, focusRange].every(({ node_id }) => lens.children.includes(node_id))
	);
	const chooseBlur = inspector(blurStyle).locator('select');
	const lensHeader = page.locator(`.node-inspector[data-node-id="${lens.node_id}"] > .node-header`);
	const toggleLens = lensHeader.getByRole('switch', { name: 'Toggle node enabled', exact: true });
	await toggleLens.click();
	await lensHeader.locator('.enable-button[aria-checked="true"]').waitFor();
	const focusAnchor = inspector(particleChild(nodes, camera, 'focus_anchor')).locator('select');
	const focusElement = particleChild(nodes, camera, 'focus_element');
	const focusPicker = inspector(focusElement).locator('.picker-trigger');
	assert.equal(await focusAnchor.inputValue(), 'Camera');
	await focusPicker.waitFor({ state: 'hidden' });
	await focusAnchor.selectOption('Target');
	await focusPicker.waitFor({ state: 'hidden' });
	await focusAnchor.selectOption('Element');
	await focusPicker.click();
	const picker = page.getByRole('dialog', { name: 'Select reference target' });
	await picker.getByRole('searchbox').fill('Drag Force');
	const forceParent = withForce.find((node) => node.children?.includes(force.node_id));
	assert(forceParent);
	for (const ancestor of forceParent.node_id === scene.node_id ? [scene] : [scene, forceParent]) {
		const row = picker.getByRole('treeitem', { name: ancestor.meta.label, exact: true });
		if ((await row.getAttribute('aria-expanded')) === 'false') await row.press('ArrowRight');
	}
	await picker.getByRole('treeitem', { name: 'Drag Force', exact: true }).press('Enter');
	await picker.getByRole('button', { name: 'Select', exact: true }).click();
	await focusPicker.getByText('Drag Force', { exact: true }).waitFor();
	assert.equal((await get(focusElement)).Reference.uuid, force.uuid);
	assert.equal(await chooseBlur.inputValue(), 'Soft');
	await chooseBlur.selectOption('Bokeh');
	await useSlider(focusRange);
	await useSlider(blurBrightness);
	assert.deepEqual(await get(blurStyle), { Enum: 'Bokeh' });
	await toggleLens.click();
	await lensHeader.locator('.enable-button[aria-checked="false"]').waitFor();
	assert.equal((await graph()).find(({ uuid }) => uuid === lens.uuid).meta.enabled, false);

	await select(force);
	await folder(force, 'physics', withForce);
	await folder(force, 'positioning', withForce);
	assert.deepEqual(await get(particleChild(withForce, force, 'field')), { Enum: 'Drag' });
	await slider(particleChild(withForce, force, 'damping')).waitFor();

	const grid = viewport.locator('canvas.grid-overlay');
	await grid.waitFor();
	assert(
		await grid.evaluate((canvas) => {
			const { width, height } = canvas;
			const data = canvas.getContext('2d').getImageData(0, 0, width, height).data;
			let visible = false;
			let transparent = false;
			for (let i = 3; i < data.length; i += 4) {
				visible ||= data[i] > 0;
				transparent ||= data[i] === 0;
				if (visible && transparent) return true;
			}
			return false;
		}),
		'The grid paints visible lines with a transparent edge'
	);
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
	console.log(
		JSON.stringify({
			sceneCollapsedByDefault: true,
			semanticFolderColors: true,
			folders: true,
			sliders: true,
			gridFade: true,
			mouseWheel: zoom
		})
	);
} finally {
	await app.close();
}
