// Shared render scenario for the native editor/Screen and portable automation.
import assert from 'node:assert/strict';
import { particleChild } from '../particle-graph.mjs';
import { setTimeout as delay } from 'node:timers/promises';

export async function verifyParticlePatterns({
	page,
	manager,
	post,
	scene,
	captureScreen,
	setStage
}) {
	const scope = 'mapgyver.particle.';
	let nodes;
	let particles;
	async function graph() {
		nodes = (await post('snapshot', { scope: 'wholeGraph' })).nodes;
	}
	const current = (owner) => nodes.find(({ uuid }) => uuid === owner.uuid);
	function find(owner, test) {
		const result = nodes.find(
			(node) => current(owner).children.includes(node.node_id) && test(node)
		);
		assert(result, `missing child of ${owner.meta.label}`);
		return result;
	}
	const child = (owner, key) => {
		const result = particleChild(nodes, current(owner), key);
		assert(result, `missing ${key} on ${owner.meta.label}`);
		return result;
	};
	const inspectorParam = (owner, key) =>
		page?.locator(`.parameter-inspector[data-node-id="${child(owner, key).node_id}"]`);
	const object = (type) => find(scene, ({ node_type }) => node_type === scope + type);
	const write = async (node, value) => {
		assert(
			(await post('intent', { kind: 'setParam', node: node.node_id, value, behaviour: 'Append' }))
				.success,
			`set ${node.decl_id} to ${JSON.stringify(value)}`
		);
	};
	const set = async (owner, key, value) => {
		// Shape and appearance edits can materialize optional parameter children.
		if (!particleChild(nodes, current(owner), key)) await graph();
		await write(child(owner, key), value);
	};
	const pause = (paused) => set(particles, 'paused', { Bool: paused });
	const reset = () => set(particles, 'reset', { Trigger: [] });
	let serial = 0;
	const pixel = async (label, expect) => {
		let frame;
		for (let attempt = 0; attempt < 8; attempt++) {
			frame = await captureScreen(`patterns-${serial++}-${label}`);
			if (expect(frame)) return frame;
			await delay(100);
		}
		assert.fail(`${label}: ${JSON.stringify(frame)}`);
	};

	setStage('create a shared Emitter Group in the Particle Editor');
	await manager?.getByRole('button', { name: 'Open Particle Editor', exact: true }).click();
	const panel = page?.locator('[data-panel-id="particle-editor"]');
	const tree = panel?.getByRole('complementary', { name: 'Particle outliner' }).getByRole('tree');
	const treeRow = (node) => tree?.locator(`[data-tree-node-id="${node.node_id}"]`);
	const setting = (node) => page.locator(`.node-inspector[data-node-id="${node.node_id}"]`);
	const selectParticles = () =>
		treeRow(particles).getByRole('button', { name: 'Particles', exact: true }).click();
	async function add(label, type, owner = scene) {
		if (panel) {
			if (owner !== scene)
				await treeRow(owner).getByRole('button', { name: owner.meta.label, exact: true }).click();
			else if (particles) await selectParticles();
			await panel.getByRole('button', { name: 'Add child item', exact: true }).click();
			if (owner === scene) {
				await page
					.getByRole('menuitem', {
						name: type.startsWith('emitter') ? 'Emitters' : 'Forces',
						exact: true
					})
					.hover();
			}
			if (owner.creatable_user_items.length > 1)
				await page.getByRole('menuitem', { name: label, exact: true }).click();
		} else {
			await graph();
			const item = current(owner).creatable_user_items.find((item) => item.label === label);
			assert(item, label);
			assert(
				(
					await post('intent', {
						kind: 'createUserItem',
						parent: current(owner).node_id,
						node_type: item.node_type,
						label,
						initial_params: item.initial_params ?? []
					})
				).success
			);
		}
		let node;
		for (let attempt = 0; attempt < 30 && !node; attempt++) {
			await graph();
			node = nodes.find(
				({ node_type, node_id, meta }) =>
					node_type === scope + type &&
					meta.label === label &&
					current(owner).children.includes(node_id)
			);
			if (!node) await delay(50);
		}
		assert(node, `${label} was not created`);
		await treeRow(node)?.waitFor();
		return node;
	}
	async function enableNode(node, enabled) {
		if (panel) {
			const isSetting = current(particles).children.includes(node.node_id);
			if (isSetting) await selectParticles();
			const row = isSetting ? setting(node) : treeRow(node);
			const toggle = (checked) =>
				row.getByRole('switch', { name: 'Toggle node enabled', exact: true, checked });
			await toggle(!enabled).click();
			await toggle(enabled).waitFor();
		} else {
			assert(
				(await post('intent', { kind: 'patchMeta', node: node.node_id, patch: { enabled } }))
					.success
			);
		}
		await graph();
		assert.equal(current(node).meta.enabled, enabled);
	}
	const group = await add('Emitter Group', 'emitter_group');
	particles = child(scene, 'particles');
	const life = child(particles, 'color_over_life');
	const speed = child(particles, 'color_over_speed');
	const curve = child(particles, 'size_over_life');
	const template = child(group, 'template');
	const pattern = child(group, 'pattern');
	const primary = object('emitter');
	const camera = object('camera');
	if (panel) {
		await selectParticles();
		assert.equal(await treeRow(particles).getAttribute('aria-expanded'), null);
		for (const [node, label] of [
			[curve, 'Scale Over Life'],
			[life, 'Color Over Life'],
			[speed, 'Color Over Speed']
		]) {
			await setting(node).getByText(label, { exact: true }).waitFor();
			assert.equal(
				await setting(node).locator('.node-title').getAttribute('aria-checked'),
				'false'
			);
			assert.equal(await treeRow(node).count(), 0);
		}
		const groupRow = treeRow(group);
		const shared = treeRow(template);
		assert.equal(await groupRow.getAttribute('aria-expanded'), 'true');
		await groupRow.press('ArrowLeft');
		await shared.waitFor({ state: 'hidden' });
		await groupRow.press('ArrowRight');
		await shared.getByRole('button', { name: 'Shared Emitter' }).click();
		await page.locator(`.inspector-header[data-node-id="${template.node_id}"]`).waitFor();
		await enableNode(group, false);
		await enableNode(group, true);
		const search = panel.getByPlaceholder('Search scene…');
		await search.fill('camera');
		await treeRow(camera).waitFor();
		await groupRow.waitFor({ state: 'hidden' });
		await search.clear();
		await groupRow.waitFor();
	}
	await pause(true);
	await set(primary, 'active', { Bool: false });
	await set(particles, 'appearance', { Enum: 'Square' });
	await set(particles, 'point_size', { Float: 64 });
	await set(particles, 'fade', { Float: 0 });
	await set(camera, 'lens_type', { Enum: 'Orthographic' });

	setStage('orient paused particles along their projected velocity and stretch only that axis');
	const orientation = inspectorParam(particles, 'orient_particle')?.locator('select');
	const stretch = inspectorParam(particles, 'particle_stretch');
	const orient = async (mode) => {
		if (orientation) {
			if (!(await orientation.isVisible())) await selectParticles();
			await orientation.selectOption(mode);
		} else {
			await set(particles, 'orient_particle', { Enum: mode });
		}
		await stretch?.waitFor({ state: mode === 'Along Velocity' ? 'visible' : 'hidden' });
	};
	if (orientation) {
		await selectParticles();
		await orientation.waitFor();
		assert.equal(await orientation.inputValue(), 'Face Camera');
		await stretch.waitFor({ state: 'hidden' });
	}
	await set(template, 'active', { Bool: false });
	await set(primary, 'active', { Bool: true });
	await set(primary, 'birth_color', { Color: [1, 0, 0, 1] });
	await set(primary, 'position', { Vec3: [0, 0.5, 0] });
	await set(primary, 'spread', { Float: 0 });
	await set(primary, 'speed', { Float: 1 });
	// Reset prewarms the paused scene. At 240 births/s, this lifetime gives one particle.
	await set(primary, 'lifetime', { Float: 0.006 });
	await reset();
	const facing = await pixel(
		'face-camera',
		({ red }) => red.count > 60 && red.height < 80 && Math.abs(red.y - 180) < 2
	);
	await orient('Along Velocity');
	if (stretch) {
		const input = stretch.locator('input.number-field');
		await input.fill('4');
		await input.press('Enter');
	} else {
		await set(particles, 'particle_stretch', { Float: 4 });
	}
	const vertical = await pixel(
		'stretch-vertical',
		({ red }) =>
			red.height > facing.red.height * 3 &&
			Math.abs(red.count / red.height - facing.red.count / facing.red.height) < 3 &&
			Math.abs(red.x - facing.red.x) < 2
	);
	await set(primary, 'shape', { Enum: 'Directional' });
	await set(primary, 'rotation', { Vec3: [90, 0, -90] });
	await reset();
	const horizontal = await pixel(
		'stretch-horizontal',
		({ red }) => red.count > facing.red.count * 3 && red.height < facing.red.height + 3
	);
	await set(primary, 'shape', { Enum: 'Point' });
	await orient('Face Camera');
	await reset();
	await pixel('stretch-bypassed', ({ rgbaHash }) => rgbaHash === facing.rgbaHash);
	await set(primary, 'speed', { Float: 0 });
	await reset();
	const stationaryFacing = await pixel(
		'stationary-facing',
		({ red }) => red.count > 60 && Math.abs(red.y - 180) < 2
	);
	await orient('Along Velocity');
	await pixel(
		'stationary-stretch-fallback',
		({ rgbaHash }) => rgbaHash === stationaryFacing.rgbaHash
	);
	await orient('Face Camera');
	await graph();
	assert.deepEqual(child(particles, 'particle_stretch').data.param.value, { Float: 4 });
	await set(primary, 'lifetime', { Float: 2.4 });

	setStage('verify Plane and Torus emission surfaces and their rotation');
	await set(primary, 'active', { Bool: true });
	await set(template, 'active', { Bool: false });
	await set(primary, 'birth_color', { Color: [1, 0, 0, 1] });
	await set(primary, 'position', { Vec3: [0, 0.5, 0] });
	await set(primary, 'speed', { Float: 0 });
	await set(primary, 'shape', { Enum: 'Plane' });
	await graph();
	await set(primary, 'rotation', { Vec3: [0, 0, 0] });
	await set(primary, 'plane_size', { Vec2: [3, 2] });
	await set(particles, 'point_size', { Float: 8 });
	await reset();
	const plane = await pixel('plane-filled', ({ red }) => red.height > 100 && red.center > 20);
	await set(primary, 'rotation', { Vec3: [90, 0, 0] });
	await reset();
	await pixel('plane-edge', ({ red }) => red.count > 40 && red.height < 20);
	await set(primary, 'shape', { Enum: 'Torus' });
	await graph();
	await set(primary, 'rotation', { Vec3: [0, 0, 0] });
	await set(primary, 'torus_inner_radius', { Float: 0.75 });
	await set(primary, 'torus_tube_radius', { Float: 0.18 });
	await reset();
	const torus = await pixel('torus-hole', ({ red }) => red.height > 90 && red.center === 0);
	await set(primary, 'rotation', { Vec3: [90, 0, 0] });
	await reset();
	await pixel('torus-edge', ({ red }) => red.count > 40 && red.height < 50);
	await set(primary, 'shape', { Enum: 'Point' });
	await set(primary, 'active', { Bool: false });
	await set(template, 'active', { Bool: true });
	await set(particles, 'point_size', { Float: 64 });

	await set(template, 'position', { Vec3: [0, 0.5, 0] });
	await set(template, 'speed', { Float: 0 });
	await set(template, 'rate', { Float: 240 });
	await set(template, 'lifetime', { Float: 0.5 });
	await set(template, 'birth_color', { Color: [1, 0, 0, 1] });
	await set(pattern, 'count', { Int: 3 });
	await set(pattern, 'size', { Float: 3 });
	await set(pattern, 'shape', { Enum: 'Line' });
	await reset();
	const line = await pixel('line', ({ red }) => red.count > 400 && red.height < 40);

	setStage('verify birth color latching and live color controls on held particles');
	const red = { Color: [1, 0, 0, 1] };
	const green = { Color: [0, 1, 0, 1] };
	const white = { Color: [1, 1, 1, 1] };
	const override = child(particles, 'color_override');
	const greenOnly = ({ red, green }) => red.count === 0 && green.count > 400;
	const redOnly = ({ red, green }) => red.count > 400 && green.count === 0;
	const enableOverride = async (enabled) => {
		if (panel) {
			await selectParticles();
			const parameter = inspectorParam(particles, 'color_override');
			await parameter.getByRole('switch', { checked: !enabled }).click();
			await parameter.getByRole('switch', { checked: enabled }).waitFor();
		} else {
			assert(
				(await post('intent', { kind: 'patchMeta', node: override.node_id, patch: { enabled } }))
					.success
			);
		}
		await graph();
		assert.equal(current(override).meta.enabled, enabled);
	};
	for (const node of [override, life, speed]) {
		assert.equal(node.meta.enabled, false);
		assert.equal(node.meta.can_be_disabled, true);
	}
	await set(template, 'birth_color', green);
	await pixel('birth-color-held', ({ rgbaHash }) => rgbaHash === line.rgbaHash);
	await set(particles, 'color_override', green);
	await enableOverride(true);
	await pixel('live-override', greenOnly);
	await set(particles, 'color_override', red);
	await pixel('live-override-edited', ({ rgbaHash }) => rgbaHash === line.rgbaHash);
	await enableOverride(false);
	await reset();
	await pixel('next-birth-color', greenOnly);
	await set(template, 'birth_color', white);
	await reset();
	const stops = (gradient) =>
		nodes
			.filter(
				({ node_id, node_type }) =>
					current(gradient).children.includes(node_id) && node_type === 'gradient_stop'
			)
			.sort(
				(a, b) =>
					child(a, 'position').data.param.value.Float - child(b, 'position').data.param.value.Float
			);
	const [young, ...later] = stops(life);
	const old = later.pop();
	assert(old);
	for (const stop of later) {
		assert((await post('intent', { kind: 'removeNode', node: stop.node_id })).success);
	}
	await graph();
	await set(young, 'color', green);
	await set(young, 'interpolation', { Enum: 'none' });
	await set(old, 'color', red);
	await set(old, 'position', { Float: 0 });
	await enableNode(life, true);
	await pixel('life-aged', redOnly);
	await set(old, 'position', { Float: 1 });
	await pixel('life-young', greenOnly);
	await set(template, 'spread', { Float: 0 });
	await set(template, 'speed', { Float: 1 });
	await set(particles, 'point_size', { Float: 12 });
	await set(old, 'position', { Float: 0.5 });
	await reset();
	await pixel('life-split', ({ red, green }) => red.count > 80 && green.count > 80);
	await set(old, 'position', { Float: 1 });
	await set(particles, 'point_size', { Float: 64 });
	await enableNode(life, false);
	const [stationary, fast] = stops(speed);
	await set(stationary, 'color', green);
	await set(fast, 'color', red);
	await enableNode(speed, true);
	await pixel('speed-low', greenOnly);
	await set(particles, 'gradient_max_speed', { Float: 1 });
	await pixel('speed-high', redOnly);
	await enableNode(life, true); // Held ages use green, multiplied by the fast red stop.
	await pixel('gradients-composed', ({ red, green }) => red.count === 0 && green.count === 0);
	await enableNode(life, false);
	await pixel('speed-restored', redOnly);
	await enableNode(speed, false);
	await set(template, 'speed', { Float: 0 });
	await set(template, 'birth_color', red);
	await reset();

	const animatePattern = async (enabled) =>
		assert(
			(await post('intent', { kind: 'patchMeta', node: child(pattern, 'speed').node_id, patch: { enabled } })).success
		);
	await animatePattern(true);
	await set(pattern, 'speed', { Float: 0.7 });
	await pause(false);
	await delay(420);
	await pixel(
		'line-animated',
		({ red, rgbaHash }) => red.count > 400 && red.height < 40 && rgbaHash !== line.rgbaHash
	);
	await pause(true);
	await animatePattern(false);
	await set(pattern, 'size', { Float: 1.5 });
	await set(pattern, 'shape', { Enum: 'Circle' });
	await reset();
	const circle = await pixel('circle', ({ red }) => red.count > 400 && red.height > 120);
	setStage('subtract a weighted pattern layer from the rendered Emitter Group');
	const emitterLayer = await add('Pattern Layer', 'group_pattern_layer', group);
	await set(emitterLayer, 'size', { Float: 1.5 });
	await set(emitterLayer, 'weight', { Float: 0.5 });
	await set(emitterLayer, 'blend_mode', { Enum: 'Subtract' });
	await reset();
	await pixel(
		'combined-emitter-patterns',
		({ red }) => red.count > 400 && red.height < circle.red.height * 0.8
	);
	await enableNode(emitterLayer, false);
	await reset();
	await pixel('emitter-pattern-layer-disabled', ({ rgbaHash }) => rgbaHash === circle.rgbaHash);
	await animatePattern(true);
	await pause(false);
	await delay(420);
	await pixel(
		'animated',
		({ red, rgbaHash }) => red.count > 400 && red.height > 120 && rgbaHash !== circle.rgbaHash
	);
	await pause(true);

	setStage('edit the locked Scale Over Life curve and redraw a paused distribution');
	await animatePattern(false);
	await reset();
	const still = await pixel(
		'before-size',
		({ red, rgbaHash }) => red.count > 400 && rgbaHash === circle.rgbaHash
	);
	if (panel) {
		await selectParticles();
		await setting(curve).locator('.node-title').click();
		await setting(curve).locator('canvas.curve-canvas').waitFor();
		await setting(curve)
			.getByText('Bounds : X [min: 0, max: 1] | Y [min: 0, max: 1]', { exact: true })
			.waitFor();
	}
	const enableSize = (enabled) => enableNode(curve, enabled);
	const keys = nodes.filter(
		({ node_id, node_type }) =>
			current(curve).children.includes(node_id) && node_type === 'animation_curve_key'
	);
	assert.equal(keys.length, 4);
	for (const key of keys) await set(key, 'value', { Float: 0.4 });
	await enableSize(true);
	const smaller = await pixel(
		'curve',
		({ red }) => red.count > 25 && red.count < still.red.count * 0.7
	);
	for (const key of keys) await set(key, 'value', { Float: 1.5 });
	await graph();
	for (const key of keys) assert.deepEqual(child(key, 'value').data.param.value, { Float: 1 });
	const fullScale = await pixel('curve-clamped', ({ rgbaHash }) => rgbaHash === still.rgbaHash);
	await enableSize(false);
	await pixel('curve-bypassed', ({ rgbaHash }) => rgbaHash === still.rgbaHash);

	setStage('apply each built-in force to a controlled stationary emitter');
	const field = await add('Radial Force', 'field_force');
	assert.deepEqual(child(field, 'field').data.param.value, { Enum: 'Radial' });
	assert.deepEqual(child(field, 'local_force').data.param.value, { Bool: false });
	await inspectorParam(field, 'position')?.waitFor({ state: 'hidden' });
	await inspectorParam(field, 'weight_fade')?.waitFor({ state: 'hidden' });
	await inspectorParam(field, 'strength')?.waitFor();
	await inspectorParam(field, 'octaves')?.waitFor({ state: 'hidden' });
	if (panel) {
		const icon = (node) => treeRow(node).locator('img.outliner-item-icon');
		const emitterIcon = await icon(primary).getAttribute('src');
		const fieldIcon = await icon(field).getAttribute('src');
		assert(emitterIcon && fieldIcon && emitterIcon !== fieldIcon);
		const strength = inspectorParam(field, 'strength').locator('input.number-field');
		await strength.fill('650');
		await strength.press('Enter');
		for (let attempt = 0; attempt < 30; attempt++) {
			await graph();
			if (child(field, 'strength').data.param.value.Float === 650) break;
			await delay(50);
		}
		assert.deepEqual(child(field, 'strength').data.param.value, { Float: 650 });
	}
	await set(template, 'active', { Bool: false });

	setStage('verify independent inside and outside weights and the smooth outer ramp');
	await set(field, 'local_force', { Bool: true });
	await inspectorParam(field, 'position')?.waitFor();
	await set(field, 'field', { Enum: 'Directional' });
	await set(field, 'rotation', { Vec3: [90, 0, 0] });
	await set(field, 'position', { Vec3: [0, 0.5, 0] });
	await set(field, 'radius', { Float: 1 });
	await set(field, 'strength', { Float: 16 });
	await set(primary, 'lifetime', { Float: 10 });
	const weightTrial = async (label, x, fade, inside, outside, movement) => {
		await set(primary, 'position', { Vec3: [x, 0.5, 0] });
		await set(primary, 'active', { Bool: true });
		await set(field, 'weight_fade', { Float: fade });
		await set(field, 'inside_factor', { Float: inside });
		await set(field, 'outside_factor', { Float: outside });
		await reset();
		const baseline = await pixel(
			label + '-held',
			({ red }) =>
				red.count > 40 &&
				Math.abs(red.y - 180) < 4 &&
				Math.abs(red.x - (320 + (x * 360) / 5.34)) < 5
		);
		await set(primary, 'active', { Bool: false });
		await pause(false);
		await delay(360);
		await pause(true);
		const frame = await pixel(
			label,
			({ red }) => red.count > 40 && movement(baseline.red.y - red.y)
		);
		return baseline.red.y - frame.red.y;
	};
	const moving = (distance) => distance > 10;
	const held = (distance) => Math.abs(distance) < 2;
	// Separate the held surface cases so neither can pass on the other's cached reset frame.
	const sphereWeights = {
		inside: await weightTrial('inside-full', 0.3, 0, 1, 0, moving),
		insideOff: await weightTrial('inside-zero', 0.3, 0, 0, 1, held),
		outsideFlat: await weightTrial('outside-flat-near-surface', 1.01, 0, 0, 1, moving),
		outsideNear: await weightTrial('outside-near-zero', 1.01, 100, 0, 1, held),
		outsideRising: await weightTrial('outside-rising', 1.5, 100, 0, 1, moving),
		surface: await weightTrial('zero-at-surface', 1, 100, 1, 1, held),
		outsideFull: await weightTrial('outside-full-at-double-radius', 2, 100, 0, 1, moving),
		outsideBeyond: await weightTrial('outside-full-beyond-double-radius', 2.2, 100, 0, 1, moving)
	};
	await set(field, 'local_force', { Bool: false });
	await inspectorParam(field, 'position')?.waitFor({ state: 'hidden' });
	await inspectorParam(field, 'radius')?.waitFor({ state: 'hidden' });
	sphereWeights.global = await weightTrial('global-bypasses-sphere', 2.2, 100, 0, 0, moving);
	await set(field, 'local_force', { Bool: true });
	await set(field, 'radius', { Float: 4 });
	await set(field, 'weight_fade', { Float: 100 });
	await set(field, 'inside_factor', { Float: 1 });
	await set(field, 'outside_factor', { Float: 0 });

	setStage('apply each built-in force to a controlled stationary emitter');
	await set(primary, 'position', { Vec3: [0.8, 0.95, 0.2] });
	await set(primary, 'lifetime', { Float: 10 });
	await set(primary, 'rate', { Float: 20 });
	await set(primary, 'speed', { Float: 0 });
	await set(primary, 'birth_color', { Color: [1, 0, 0, 1] });
	await set(field, 'position', { Vec3: [0, 0.5, 0] });
	const motions = {};
	for (const variant of [
		'Radial',
		'Orthoradial',
		'Vortex',
		'Vortex reverse',
		'Perlin',
		'Curl',
		'Directional',
		'Orthoaxial',
		'Perlin layered',
		'Curl layered'
	]) {
		const [kind, variation] = variant.split(' ');
		const layered = variation === 'layered';
		const reversed = variation === 'reverse';
		await pause(true);
		await set(field, 'field', { Enum: kind });
		await set(field, 'strength', { Float: reversed ? -35 : 35 });
		await inspectorParam(field, 'inward_pull')?.waitFor({
			state: kind === 'Vortex' ? 'visible' : 'hidden'
		});
		if (kind === 'Orthoradial' || kind === 'Vortex') {
			await set(field, 'position', { Vec3: [0, 0.95, 0] });
			await set(field, 'rotation', { Vec3: [0, 0, 0] });
			if (kind === 'Vortex') await set(field, 'inward_pull', { Float: 100 });
		} else if (kind === 'Directional' || kind === 'Orthoaxial') {
			await set(field, 'position', { Vec3: [0, 0.5, 0] });
			await set(field, 'rotation', { Vec3: [90, 0, 0] });
		} else if (kind === 'Perlin' || kind === 'Curl') {
			await set(field, 'evolution', { Float: 0 });
			await set(field, 'octaves', { Int: layered ? 3 : 1 });
			await inspectorParam(field, 'octaves')?.waitFor();
			await inspectorParam(field, 'roughness')?.waitFor({ state: layered ? 'visible' : 'hidden' });
			if (layered) {
				await set(field, 'roughness', { Float: 0.7 });
				await set(field, 'lacunarity', { Float: 2.4 });
			}
		}
		await set(primary, 'active', { Bool: true });
		await reset();
		const baseline = await pixel(
			`before-${variant}`,
			({ red, rgbaHash }) =>
				red.count > 100 &&
				Math.abs(red.x - 374) < 4 &&
				Math.abs(red.y - 150) < 4 &&
				rgbaHash !== motions.previous
		);
		await set(primary, 'active', { Bool: false });
		await pause(false);
		if (!layered) {
			await delay(285);
			await pause(true);
		}
		const moved = await pixel(
			variant,
			({ red }) => red.count > 100 && Math.hypot(red.x - baseline.red.x, red.y - baseline.red.y) > 4
		);
		if (layered) await pause(true);
		const dx = moved.red.x - baseline.red.x;
		const dy = moved.red.y - baseline.red.y;
		if (kind === 'Radial' || kind === 'Orthoaxial') assert(dx > 4, `expected outward ${kind}`);
		if (kind === 'Orthoradial') assert(dy > 4, 'expected tangent around local +Z');
		if (kind === 'Vortex') {
			assert(reversed ? dy < -4 : dy > 4, 'expected Vortex spin to follow the sign of Strength');
			assert(dx < motions.Orthoradial[0] - 4, 'expected Vortex to pull inward beyond Orthoradial');
		}
		if (kind === 'Directional') assert(dy < -4, 'expected motion along rotated local +Z');
		motions[variant] = [dx, dy];
		motions.previous = moved.rgbaHash;
	}
	delete motions.previous;

	setStage('apply one shared directional force at both Force Group members');
	await set(field, 'strength', { Float: 0 });
	const forceGroup = await add('Force Group', 'force_group');
	const forcePattern = child(forceGroup, 'pattern');
	const force = child(forceGroup, 'template');
	assert.deepEqual(child(force, 'local_force').data.param.value, { Bool: true });
	for (const layout of [pattern, forcePattern]) {
		await set(layout, 'shape', { Enum: 'Line' });
		await set(layout, 'count', { Int: 2 });
		await set(layout, 'size', { Float: 2 });
	}
	const forceLayer = await add('Pattern Layer', 'group_pattern_layer', forceGroup);
	await set(forcePattern, 'size', { Float: 1 });
	await set(forceLayer, 'shape', { Enum: 'Line' });
	await set(forceLayer, 'size', { Float: 2 });
	await set(forceLayer, 'weight', { Float: 0.5 });
	await set(force, 'field', { Enum: 'Directional' });
	await set(force, 'position', { Vec3: [0, 0.5, 0] });
	await set(force, 'rotation', { Vec3: [90, 0, 0] });
	await set(force, 'radius', { Float: 0.4 });
	await set(force, 'strength', { Float: 20 });
	await set(template, 'active', { Bool: true });
	await set(template, 'lifetime', { Float: 5 });
	await reset();
	const before = await pixel(
		'force-group-before',
		({ red }) => red.count > 500 && Math.abs(red.x - 320) < 10
	);
	await set(template, 'active', { Bool: false });
	await pause(false);
	await delay(315);
	await pause(true);
	const after = await pixel(
		'force-group-after',
		({ red }) => red.count > 500 && Math.abs(red.x - 320) < 10 && red.y < before.red.y - 20
	);
	setStage('combine two shared directional forces at both Force Group members');
	const sideForce = await add('Directional Force', 'field_force', forceGroup);
	await set(sideForce, 'position', { Vec3: [0, 0.5, 0] });
	await set(sideForce, 'rotation', { Vec3: [0, -90, 0] });
	await set(sideForce, 'radius', { Float: 0.4 });
	await set(sideForce, 'strength', { Float: 20 });
	await set(template, 'active', { Bool: true });
	await reset();
	await pixel('combined-forces-before', ({ red }) => red.count > 500 && Math.abs(red.x - 320) < 10);
	await set(template, 'active', { Bool: false });
	await pause(false);
	await delay(315);
	await pause(true);
	await pixel(
		'combined-forces-after',
		({ red }) => red.count > 500 && red.x > before.red.x + 12 && red.y < before.red.y - 12
	);
	await enableNode(sideForce, false);
	setStage('verify Drag slows targeted particles and can be disabled from the outliner');
	if (panel) await selectParticles();
	const drag = await add('Drag Force', 'field_force');
	await set(drag, 'local_force', { Bool: true });
	await inspectorParam(drag, 'damping')?.waitFor();
	await inspectorParam(drag, 'strength')?.waitFor({ state: 'hidden' });
	await set(force, 'strength', { Float: 0 });
	await set(particles, 'point_size', { Float: 16 });
	await set(primary, 'position', { Vec3: [0, 0, 0] });
	await set(primary, 'spread', { Float: 0 });
	await set(primary, 'speed', { Float: 3 });
	await set(primary, 'lifetime', { Float: 0.5 });
	await set(primary, 'rate', { Float: 240 });
	await set(primary, 'active', { Bool: true });
	await set(drag, 'damping', { Float: 45 });
	await set(drag, 'radius', { Float: 3 });
	const dragFrame = async (label, expect) => {
		await reset();
		await pause(false);
		await delay(820);
		return pixel(label, ({ red }) => red.count > 25 && expect(red.height));
	};
	const damped = await dragFrame('drag', (height) => height < 30);
	await set(drag, 'target', { Enum: 'Group 2' });
	const untargeted = await dragFrame('drag-untargeted', (height) => height > 60);
	await set(drag, 'target', { Enum: 'Group 1' });
	await enableNode(drag, false);
	const disabled = await dragFrame('drag-disabled', (height) => height > 60);
	await enableNode(drag, true);
	await dragFrame('drag-enabled', (height) => height < 30);
	await pause(true);
	return {
		orientation: {
			facing: facing.red.height,
			vertical: vertical.red.height,
			horizontal: horizontal.red.height
		},
		emitterSurfaces: { planeCenter: plane.red.center, torusCenter: torus.red.center },
		sphereWeights,
		line: line.red.count,
		circle: circle.red.count,
		smaller: smaller.red.count,
		fullScale: fullScale.red.count,
		motions,
		forceGroupY: after.red.y - before.red.y,
		dragHeight: {
			damped: damped.red.height,
			untargeted: untargeted.red.height,
			disabled: disabled.red.height
		}
	};
}
