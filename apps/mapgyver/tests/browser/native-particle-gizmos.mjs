import assert from 'node:assert/strict';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { pathToFileURL } from 'node:url';
import { createServer } from 'vite';
import { particleChild } from '../particle-graph.mjs';
import { openNativeEditor } from './native-editor.mjs';

export async function verifyParticleGizmoVisibility({ page, base, directory }) {
	const media = page.getByRole('region', { name: 'Medias', exact: true });
	await page
		.getByRole('tab')
		.filter({ hasText: /^Medias$/ })
		.click();
	await media.getByRole('button', { name: 'Add child item', exact: true }).click();
	await page.getByRole('menuitem', { name: 'Simulation', exact: true }).hover();
	await page.getByRole('menuitem', { name: 'Particle System', exact: true }).click();
	await media.getByRole('button', { name: 'Particle System', exact: true }).click();
	await media.getByRole('button', { name: 'Open Particle Editor', exact: true }).click();
	const panel = page.locator('[data-panel-id="particle-editor"]');
	const viewport = panel.getByRole('application', { name: 'Particle 3D viewport' });
	const outliner = panel.getByLabel('Particle outliner', { exact: true });
	const tree = outliner.getByRole('tree');
	const filters = outliner.getByRole('group', { name: 'Gizmo visibility', exact: true });
	const searchBox = await outliner.getByPlaceholder('Search scene…').boundingBox();
	const filterBox = await filters.boundingBox();
	const treeBox = await tree.boundingBox();
	assert(searchBox && filterBox && treeBox);
	assert(searchBox.y + searchBox.height <= filterBox.y);
	assert(filterBox.y + filterBox.height <= treeBox.y);

	const force = 'Directional Force';
	const vortex = 'Vortex';
	const emitter = 'Emitter';
	const camera = 'Output Camera';
	const folder = 'Folder';
	const emitterGroup = 'Emitter Group';
	const forceGroup = 'Force Group';
	const label = (name) => tree.getByRole('button', { name, exact: true });
	const eye = (name) =>
		tree.getByRole('button', { name: `Gizmo visibility for ${name}`, exact: true });
	const select = (name, options) => label(name).click(options);
	const add = async (name) => {
		await outliner.getByRole('button', { name: 'Add child item', exact: true }).click();
		await page.getByRole('menuitem', { name, exact: true }).click();
		await eye(name).waitFor();
	};
	await add(force);
	await add(vortex);
	await add(folder);
	await select(folder);
	await add(emitterGroup);
	await select(folder);
	await add(forceGroup);

	async function marker(name) {
		const uuid = await eye(name).getAttribute('data-particle-gizmo-visibility');
		assert(uuid);
		return viewport.locator(`[data-particle-pick="${uuid}"]`);
	}
	async function shown(name, visible) {
		const pick = await marker(name);
		await pick.waitFor({ state: visible ? 'attached' : 'detached' });
	}
	async function center(name) {
		const box = await eye(name).boundingBox();
		assert(box);
		return [box.x + box.width / 2, box.y + box.height / 2];
	}
	const pressed = (name) => eye(name).getAttribute('aria-pressed');
	const memberSelector = async (name) =>
		`[data-particle-members="${await eye(name).getAttribute('data-particle-gizmo-visibility')}"]`;
	const emitterMembers = await memberSelector(emitterGroup);
	const forceMembers = await memberSelector(forceGroup);
	for (const selector of [emitterMembers, forceMembers]) {
		const guides = viewport.locator(selector);
		assert.equal(await guides.locator('[data-particle-member]').count(), 2);
		assert.equal(
			await guides.locator('[data-particle-pick], [data-particle-handle], .hit').count(),
			0
		);
		assert.equal(
			await guides
				.locator('.wire')
				.first()
				.evaluate((element) => getComputedStyle(element).pointerEvents),
			'none'
		);
	}
	async function overridden(name, expected) {
		assert.equal(await eye(name).isDisabled(), expected, name);
		if (expected) {
			assert.equal(await pressed(name), 'false', name);
			assert.equal(
				await eye(name).evaluate((element) => getComputedStyle(element).color),
				'rgb(141, 186, 255)',
				name
			);
		}
	}
	const handles = viewport.locator('[data-particle-handle]');
	const selected = () => viewport.getAttribute('data-particle-selection');
	await shown(emitter, true);
	await shown(camera, true);
	await shown(forceGroup, true);
	await shown(emitterGroup, true);

	await select(force);
	const selection = await selected();
	assert.equal(selection, await eye(force).getAttribute('data-particle-gizmo-visibility'));
	await handles.first().waitFor();
	await page.mouse.move(...(await center(force)));
	await page.mouse.down();
	await shown(force, false);
	assert.equal(await pressed(force), 'false', 'mouse-down alone applies visibility');
	assert.equal(await handles.count(), 0, 'hidden objects have no transform handles');
	await page.mouse.move(...(await center(vortex)), { steps: 4 });
	await shown(vortex, false);
	await page.mouse.move(...(await center(force)), { steps: 4 });
	assert.equal(await pressed(force), 'false', 'crossing a painted row again does not flip it');
	await page.mouse.move(0, 0);
	await page.mouse.up();
	await eye(emitter).hover();
	assert.equal(await pressed(emitter), 'true', 'release outside the tree finishes the stroke');
	assert.equal(await selected(), selection, 'painting does not select objects');

	await page.mouse.move(...(await center(vortex)));
	await page.mouse.down();
	await shown(vortex, true);
	await page.mouse.move(...(await center(force)), { steps: 4 });
	await page.mouse.up();
	await shown(force, true);
	assert.equal(await pressed(force), 'true', 'a stroke can show as well as hide');
	await handles.first().waitFor();

	await eye(emitterGroup).press('Space');
	await shown(emitterGroup, false);
	assert.equal(await viewport.locator(emitterMembers).count(), 0);
	await eye(folder).click();
	await shown(forceGroup, false);
	assert.equal(await viewport.locator(forceMembers).count(), 0);
	await shown(force, true);
	await eye(folder).click();
	await shown(forceGroup, true);
	await shown(emitterGroup, false);
	await eye(emitterGroup).press('Enter');
	await shown(emitterGroup, true);

	const filter = (name) => filters.getByRole('button', { name, exact: true });
	const forces = filter('Force gizmos');
	const emitters = filter('Emitter gizmos');
	const solo = filter('Show only selected gizmos');
	await eye(vortex).click();
	await forces.click();
	await shown(force, false);
	await shown(forceGroup, false);
	assert.equal(await viewport.locator(forceMembers).count(), 0);
	await shown(emitterGroup, true);
	await overridden(force, true);
	await overridden(forceGroup, true);
	await overridden(vortex, true);
	await overridden(folder, false);
	await overridden(emitterGroup, false);
	await page.mouse.click(...(await center(force)));
	await page.mouse.move(...(await center(emitter)));
	await page.mouse.down();
	await page.mouse.move(...(await center(force)));
	await page.mouse.up();
	await shown(emitter, false);
	await forces.click();
	await shown(force, true);
	await shown(forceGroup, true);
	await shown(vortex, false);
	await overridden(force, false);
	await overridden(vortex, false);
	await eye(emitter).click();

	await emitters.click();
	await shown(emitter, false);
	await shown(emitterGroup, false);
	assert.equal(await viewport.locator(emitterMembers).count(), 0);
	await shown(forceGroup, true);
	await shown(camera, true);
	await overridden(emitter, true);
	await overridden(emitterGroup, true);
	await overridden(forceGroup, false);
	await emitters.click();
	await shown(emitter, true);
	await shown(emitterGroup, true);

	await select(emitter);
	await select(force, { modifiers: ['Control'] });
	await solo.click();
	await shown(emitter, true);
	await shown(force, true);
	await shown(camera, false);
	await shown(forceGroup, false);
	await shown(emitterGroup, false);
	await overridden(camera, true);
	await overridden(folder, true);
	await overridden(emitter, false);
	await select(folder);
	await shown(emitter, false);
	await shown(force, false);
	await shown(forceGroup, true);
	await shown(emitterGroup, true);
	await overridden(folder, false);
	await overridden(emitter, true);
	await solo.click();
	await shown(camera, true);
	await shown(vortex, false);

	let token;
	async function post(route, body) {
		const response = await fetch(`${base}/api/ui/${route}`, {
			method: 'POST',
			headers: {
				'Content-Type': 'application/json',
				...(token && { Authorization: `Bearer ${token}` })
			},
			body: JSON.stringify(body),
			signal: AbortSignal.timeout(5000)
		});
		assert(response.ok, `${route}: ${response.status}`);
		return response.json();
	}
	token = (await post('session', {})).token;
	const nodes = (await post('snapshot', { scope: 'wholeGraph' })).nodes;
	const scene = nodes.find(({ node_type }) => node_type === 'mapgyver.particle.scene');
	const child = (owner, key) => {
		const parameter = particleChild(nodes, owner, key);
		assert(parameter, key);
		return parameter;
	};
	const namedNode = (name) => nodes.find(({ meta }) => meta.label === name);
	const emitterTemplate = child(namedNode(emitterGroup), 'template');
	const forceTemplate = child(namedNode(forceGroup), 'template');
	const particles = child(scene, 'particles');
	const outputCamera = namedNode(camera);
	const cameraAnimation = nodes.find(
		({ node_id, decl_id }) => outputCamera.children.includes(node_id) && decl_id === 'animation'
	);
	assert(cameraAnimation);
	assert(
		(
			await post('intent', {
				kind: 'patchMeta',
				node: cameraAnimation.node_id,
				patch: { enabled: true }
			})
		).success
	);
	await viewport.locator('[data-particle-animated-camera]').waitFor();
	const set = async (owner, key, value) =>
		assert(
			(
				await post('intent', {
					kind: 'setParam',
					node: child(owner, key).node_id,
					value,
					behaviour: 'Append'
				})
			).success
		);
	const pause = (value) => set(particles, 'paused', { Bool: value });
	const reset = () => set(particles, 'reset', { Trigger: [] });
	const preview = async () => {
		const ack = await post('intent', {
			kind: 'invokeAppOperation',
			namespace: 'mapgyver.media',
			operation: 'edit',
			payload: { kind: 'InspectParticlePatterns', scene: scene.uuid }
		});
		assert(ack.success);
		return ack.result.value.preview;
	};
	async function until(read, matches) {
		for (let i = 0; i < 80; i++) {
			const value = await read();
			if (matches(value)) return value;
			await delay(30);
		}
		assert.fail('Timed out waiting for the group guide to update');
	}
	const markerPosition = (selector) =>
		viewport
			.locator(`${selector} [data-particle-member="0"] .marker`)
			.evaluate((dot) => [dot.cx.baseVal.value, dot.cy.baseVal.value]);
	const positions = () =>
		Promise.all([markerPosition(emitterMembers), markerPosition(forceMembers)]);
	const forceVolumes = () =>
		viewport
			.locator(`${forceMembers} [data-particle-member] .wire:not(.outer-fade)`)
			.evaluateAll((paths) => paths.map((path) => path.getAttribute('d')));
	const moved = (before, after) => Math.hypot(before[0] - after[0], before[1] - after[1]) > 2;
	const same = (before, after) => Math.hypot(before[0] - after[0], before[1] - after[1]) < 0.01;

	assert.deepEqual(child(forceTemplate, 'local_force').data.param.value, { Bool: true });
	await pause(true);
	const standaloneForce = namedNode(force);
	await select(force);
	await set(standaloneForce, 'local_force', { Bool: true });
	for (const [owner, guide] of [
		[standaloneForce, await marker(force)],
		[forceTemplate, viewport.locator(`${forceMembers} [data-particle-member="0"]`)]
	]) {
		await set(owner, 'radius', { Float: 0.6 });
		await set(owner, 'weight_fade', { Float: 1 });
		const outer = guide.locator('.outer-fade');
		assert.equal(await outer.count(), 0, 'zero Outside Factor has no outer guide');
		await set(owner, 'outside_factor', { Float: 1 });
		await outer.waitFor({ state: 'attached' });
		const alpha = (locator) =>
			locator.evaluate((element) => {
				const { opacity, strokeOpacity } = getComputedStyle(element);
				return Number(opacity) * Number(strokeOpacity);
			});
		const innerAlpha = await alpha(guide.locator('.wire:not(.outer-fade)'));
		const outerAlpha = await alpha(outer);
		assert(outerAlpha > 0 && outerAlpha <= innerAlpha / 2, 'the outer guide is visibly dimmer');
		await set(owner, 'outside_factor', { Float: 0 });
		await outer.waitFor({ state: 'detached' });
	}
	await set(emitterTemplate, 'shape', { Enum: 'Box' });
	await set(forceTemplate, 'field', { Enum: 'Directional' });
	const patterns = [];
	const speedToggle = (pattern, checked) =>
		page
			.locator(`.parameter-inspector[data-node-id="${child(pattern, 'speed').node_id}"]`)
			.getByRole('switch', { name: 'Toggle node enabled', exact: true, checked });
	async function toggleSpeed(pattern, enabled) {
		await tree
			.locator(`[data-tree-node-id="${pattern.node_id}"]`)
			.getByRole('button', { name: 'Pattern', exact: true })
			.click();
		await speedToggle(pattern, !enabled).click();
		await speedToggle(pattern, enabled).waitFor();
	}
	for (const [name, shape, speed] of [
		[emitterGroup, 'Circle', 0.8],
		[forceGroup, 'Line', -0.5]
	]) {
		const pattern = child(namedNode(name), 'pattern');
		patterns.push(pattern);
		assert.equal(particleChild(nodes, pattern, 'animation'), undefined, 'the mode enum is gone');
		assert.equal(child(pattern, 'speed').meta.enabled, false);
		assert.equal(child(pattern, 'speed').meta.can_be_disabled, true);
		await set(pattern, 'shape', { Enum: shape });
		await set(pattern, 'animation_fade_time', { Float: 0.75 });
		await set(pattern, 'speed', { Float: speed });
		await toggleSpeed(pattern, true);
		await page
			.locator(
				`.parameter-inspector[data-node-id="${child(pattern, 'animation_fade_time').node_id}"]`
			)
			.waitFor();
	}
	await reset();
	const atStart = ({ phases }) => phases.length === 2 && phases.every(({ offset }) => offset === 0);
	await until(preview, atStart);
	await delay(150);
	const start = await positions();
	assert.notEqual(await viewport.locator(`${emitterMembers} .wire`).first().getAttribute('d'), '');
	const fixedPattern = (await marker(forceGroup)).locator('.wire:not(.outer-fade)');
	const fixedWire = await fixedPattern.getAttribute('d');
	const initialVolumes = await forceVolumes();
	assert.equal(initialVolumes.length, 2);
	assert(
		initialVolumes.every((wire) => wire?.length > 100),
		'both local force volumes are drawn'
	);
	await select('Particles');
	await pause(false);
	await until(
		forceVolumes,
		(wires) =>
			wires.length === initialVolumes.length && wires.every((wire, i) => wire !== initialVolumes[i])
	);
	await until(positions, (value) => value.every((point, i) => moved(start[i], point)));
	assert.equal(await fixedPattern.getAttribute('d'), fixedWire, 'only the member gizmos move');
	await pause(true);
	await delay(150);
	const frozen = await positions();
	await delay(200);
	assert.deepEqual(await positions(), frozen, 'paused guides must hold the simulation position');
	const held = await preview();
	assert(held.phases.every(({ offset }) => offset !== 0));
	const captureFrames = () =>
		page.evaluateHandle(
			(groups) => {
				const frames = [];
				let frame;
				const read = () =>
					groups.map((group) => {
						const dot = document.querySelector(
							`[data-panel-id="particle-editor"] ${group} [data-particle-member="0"] .marker`
						);
						return dot ? [dot.cx.baseVal.value, dot.cy.baseVal.value] : null;
					});
				const tick = () => {
					frames.push(read());
					frame = requestAnimationFrame(tick);
				};
				tick();
				return {
					stop() {
						cancelAnimationFrame(frame);
						return frames;
					}
				};
			},
			[emitterMembers, forceMembers]
		);
	async function assertHeld(capture, expected) {
		const frames = await capture.evaluate((recorder) => recorder.stop());
		await capture.dispose();
		assert(frames.length > 10, 'sampled painted frames throughout the edits');
		const jumps = frames.filter((points) =>
			points.some((point, i) => !point || !same(expected[i], point))
		);
		assert(
			jumps.length === 0,
			`${jumps.length}/${frames.length} frames changed the held gizmos during a speed edit or toggle. Held ${JSON.stringify(expected)}, first jump ${JSON.stringify(jumps[0])}`
		);
	}
	const edits = await captureFrames();
	await set(patterns[0], 'speed', { Float: -2 });
	await set(patterns[1], 'speed', { Float: 2 });
	await delay(180);
	assert.deepEqual(await positions(), frozen, 'editing speed must retain the current position');
	for (const [i, sample] of (await preview()).phases.entries()) {
		assert.equal(sample.pattern, held.phases[i].pattern);
		assert(Math.abs(sample.offset - held.phases[i].offset) < 1e-9);
	}

	const heldOffsets = new Map(held.phases.map(({ pattern, offset }) => [pattern, offset]));
	for (const pattern of patterns) {
		await set(pattern, 'speed', { Float: 0.35 * Math.sign(heldOffsets.get(pattern.uuid)) });
		await set(pattern, 'animation_fade_time', { Float: 1.5 });
		await toggleSpeed(pattern, false);
	}
	await delay(150);
	assert.deepEqual(await positions(), frozen, 'disabling starts the return from the held pose');
	await assertHeld(edits, frozen);
	await pause(false);
	await until(
		preview,
		({ phases }) =>
			phases.length === patterns.length &&
			phases.every(({ pattern, offset }) => {
				const start = heldOffsets.get(pattern);
				// Both patterns were traveling away from their authored phase at the switch.
				return (offset - start) * Math.sign(start) > 0.00001;
			})
	);
	await until(positions, (value) => value.every((point, i) => moved(frozen[i], point)));
	await until(preview, atStart);
	await until(positions, (value) => value.every((point, i) => same(start[i], point)));

	for (const pattern of patterns) await toggleSpeed(pattern, true);
	await until(positions, (value) => value.every((point, i) => moved(start[i], point)));
	await pause(true);
	await delay(180);
	const heldBeforeToggle = await positions();
	const toggles = await captureFrames();
	for (const pattern of patterns) await toggleSpeed(pattern, false);
	for (const pattern of patterns) await toggleSpeed(pattern, true);
	await delay(180);
	await assertHeld(toggles, heldBeforeToggle);
	await reset();
	await until(preview, atStart);
	await until(positions, (value) => value.every((point, i) => same(start[i], point)));

	// A persisted running Force Group must resume its member guides without touching
	// the Pattern Inspector after opening the project.
	await pause(false);
	const saved = path.join(directory, 'moving-force-group.mapgyver');
	assert.equal((await post('project-save', { path: saved })).ok, true);
	assert.equal((await post('project-new', {})).ok, true);
	assert.equal((await post('project-load', { path: saved })).path, saved);
	await media.getByRole('button', { name: 'Particle System', exact: true }).click();
	await media.getByRole('button', { name: 'Open Particle Editor', exact: true }).click();
	await viewport.locator(forceMembers).waitFor();
	assert((await preview()).moving, 'saved animation runs as soon as the project opens');
	const loadedVolumes = await forceVolumes();
	assert.equal(loadedVolumes.length, 2);
	await until(
		forceVolumes,
		(wires) =>
			wires.length === loadedVolumes.length && wires.every((wire, i) => wire !== loadedVolumes[i])
	);
	await select(forceGroup);
	const restored = (await post('snapshot', { scope: 'wholeGraph' })).nodes;
	const restoredForce = restored.find(({ uuid }) => uuid === forceTemplate.uuid);
	const restoredLocal = particleChild(restored, restoredForce, 'local_force');
	assert(
		(
			await post('intent', {
				kind: 'setParam',
				node: restoredLocal.node_id,
				value: { Bool: false },
				behaviour: 'Append'
			})
		).success
	);
	await viewport.locator(forceMembers).waitFor({ state: 'detached' });
}

if (process.argv[1] && import.meta.url === pathToFileURL(path.resolve(process.argv[1])).href) {
	const development = process.argv.includes('--dev');
	let vite;
	let app;
	try {
		app = await openNativeEditor({
			development,
			prepareFrontend: development
				? async (port, directory) => {
						vite = await createServer({
							root: path.resolve('apps/mapgyver/ui'),
							cacheDir: path.join(directory, 'vite-cache'),
							define: { 'import.meta.env.VITE_GC_UI_BACKEND_PORT': JSON.stringify(String(port)) },
							server: { host: '127.0.0.1', port: 0, watch: { ignored: /./ } }
						});
						await vite.listen();
						return vite.resolvedUrls.local[0];
					}
				: undefined
		});
		if (development) app.page.setDefaultTimeout(15000);
		const pageErrors = [];
		app.page.on('pageerror', (error) => pageErrors.push(String(error)));
		await verifyParticleGizmoVisibility(app);
		assert.deepEqual(pageErrors, [], 'an unrelated overlay must not stop viewport updates');
		console.log(
			`Read-only generated force volumes and emitter gizmos moved in ${development ? 'Vite' : 'bundled'} WebView2`
		);
	} finally {
		await vite?.close();
		await app?.close();
	}
}
