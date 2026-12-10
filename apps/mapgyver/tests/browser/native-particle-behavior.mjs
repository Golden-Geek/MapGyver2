// Author GLSL in the shared editor, manipulate generated controls, and measure native Screen pixels.
import assert from 'node:assert/strict';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';

const scope = 'mapgyver.particle.';
const spiral = `void spawn(inout Particle p, Context ctx, Parameters inputs) {
    float index = float(ctx.index);
    float angle = index * 0.41;
    float radius = inputs.width * fract(index * 0.027);
    p.position += vec3(cos(angle) * radius, sin(angle) * radius, 0.0);
}`;
const attractor = (sign = '') => `vec3 force(Particle p, Context ctx, Parameters inputs) {
    vec3 delta = inputs.center - p.position;
    float distance = max(length(delta), 0.0001);
    return ${sign}delta * (inputs.strength / distance) * clamp(1.0 - distance / inputs.radius, 0.0, 1.0);
}`;

async function until(label, read, condition, timeout = 12000) {
	const expires = Date.now() + timeout;
	let sample;
	for (let index = 0; Date.now() < expires; index++) {
		sample = await read(`${label}-${index}`);
		if (condition(sample)) return sample;
		await delay(60);
	}
	assert.fail(`${label}: ${JSON.stringify(sample)}`);
}

export async function verifyParticleBehaviors({
	page,
	manager,
	post,
	scene,
	captureScreen,
	directory,
	setStage
}) {
	const graph = async () => (await post('snapshot', { scope: 'wholeGraph' })).nodes;
	const get = async (id) =>
		(await graph()).find(({ uuid }) => uuid === (typeof id === 'string' ? id : id.uuid));
	const descendants = async (owner) => {
		const all = await graph();
		const current = all.find((node) => node.uuid === owner.uuid);
		assert(current, 'authored owner is present');
		return all.filter((node) => current.children.includes(node.node_id));
	};
	const param = async (owner, key) => {
		const result = (await descendants(owner)).find(({ decl_id }) => decl_id === key);
		assert(result, `${owner.meta?.label ?? owner.uuid}.${key} is present`);
		return result;
	};
	const read = async (param) => (await get(param)).data.param.value;
	const intent = async (request) => {
		const ack = await post('intent', request);
		assert(ack.success, JSON.stringify(ack));
		return ack;
	};
	const write = (param, value) =>
		intent({ kind: 'setParam', node: param.node_id, value, behaviour: 'Append' });
	const edit = async (owner, field, value) => write(await param(owner, field), value);
	const add = async (kind, label) =>
		(
			await intent({
				kind: 'createUserItem',
				parent: (await get(scene)).node_id,
				node_type: scope + kind,
				label,
				initial_params: []
			})
		).created_node;
	const panel = page.locator('[data-panel-id="particle-editor"]');
	const viewport = panel.getByRole('application', { name: 'Particle 3D viewport' });
	const drawer = panel.getByRole('region', { name: 'Particle GLSL editor' });
	const status = drawer.locator('[data-particle-compile-status]');
	const item = (node) =>
		panel.locator(`[data-tree-node-id="${node.node_id}"] .outliner-item-label`);
	const button = (label) => panel.getByRole('button', { name: label, exact: true });
	const twoStreams = (image) => image.red.count > 30 && image.green.count > 30;
	const ready = (message) => message.startsWith('GLSL behaviors ready');
	const sets = async (owner, fields) => {
		for (const [field, value] of Object.entries(fields)) await edit(owner, field, value);
	};
	const particles = await param(scene, 'particles');
	const reset = () => edit(particles, 'reset', { Trigger: [] });
	const pause = (on) => edit(particles, 'paused', { Bool: on });
	const advance = async () => {
		await pause(false);
		await delay(560);
		await pause(true);
		await delay(160);
	};

	async function open() {
		await manager.getByRole('button', { name: 'Open Particle Editor', exact: true }).click();
		await viewport.getByLabel('Live particle simulation').waitFor({ timeout: 15000 });
	}
	async function showDefinition(definition) {
		await item(definition).click();
		await drawer.waitFor();
	}
	async function declare(name, kind, role) {
		await drawer.getByLabel('GLSL input symbol').fill(name);
		await drawer.getByLabel('GLSL input type').selectOption(kind);
		await drawer.getByLabel('GLSL spatial role').selectOption(role);
		await button('Declare input').click();
		await drawer.getByText(`inputs.${name}`, { exact: true }).waitFor();
	}
	async function applyCode(definition, code, expect) {
		await showDefinition(definition);
		const before = await status.innerText();
		const content = drawer.locator('.cm-content');
		await content.click();
		await page.keyboard.press('Control+a');
		await page.keyboard.insertText(code);
		await button('Apply GLSL behavior').click();
		const parameter = await param(definition, 'source');
		await until(
			'authored source matches editor text',
			() => read(parameter),
			(sample) => sample.Str === code
		);
		return until(
			'native compiler report',
			() => status.innerText(),
			(sample) => sample !== before && expect(sample),
			18000
		);
	}
	async function instantiate(definition) {
		await showDefinition(definition);
		const before = new Set((await descendants(scene)).map(({ uuid }) => uuid));
		await button('Add instance').click();
		const node = await until(
			'instance added through editor',
			() => descendants(scene),
			(nodes) =>
				nodes.some(
					(item) => item.node_type === scope + 'behavior_instance' && !before.has(item.uuid)
				)
		);
		const created = node.find(
			(item) => item.node_type === scope + 'behavior_instance' && !before.has(item.uuid)
		);
		await item(created).waitFor();
		return created;
	}

	setStage('open particle editor and stage two differently tinted emitter groups');
	await open();
	const a = (await descendants(scene)).find((node) => node.node_type === scope + 'emitter');
	const b = await add('emitter', 'Green test stream');
	await pause(true);
	for (const [emitter, x, tint, group] of [
		[a, -1.32, [1, 0, 0, 1], 'Group 1'],
		[b, 1.32, [0, 1, 0, 1], 'Group 2']
	]) {
		await sets(emitter, {
			position: { Vec3: [x, 0, 0] },
			speed: { Float: 0 },
			rate: { Float: 140 },
			lifetime: { Float: 3 },
			birth_color: { Color: tint },
			group: { Enum: group }
		});
	}
	await sets(particles, {
		point_size: { Float: 24 },
		appearance: { Enum: 'Square' },
		fade: { Float: 0 }
	});
	await reset();
	const base = await until('point birth baseline', captureScreen, twoStreams);

	setStage('author and execute a GLSL spiral spawn initializer');
	const spawn = await add('behavior_definition', 'Spiral Spawn');
	await edit(spawn, 'hook', { Enum: 'Spawn' });
	await showDefinition(spawn);
	await declare('width', 'Float', 'None');
	await edit(spawn, 'glsl/width', { Float: 0.48 });
	await applyCode(spawn, spiral, ready);
	const spawnInstance = await instantiate(spawn);
	assert.deepEqual(await read(await param(spawnInstance, 'glsl/width')), { Float: 0.48 });
	await reset();
	const rings = await until(
		'spiral expanded both spawn footprints',
		captureScreen,
		(image) => image.red.count > base.red.count * 3 && image.green.count > base.green.count * 3
	);

	setStage('author one attractor and give its two instances independent Golden inputs');
	const def = await add('behavior_definition', 'Point Attractor');
	await showDefinition(def);
	await declare('center', 'Vec3', 'Center');
	await declare('radius', 'Float', 'Radius');
	await declare('strength', 'Float', 'None');
	await applyCode(def, attractor(), ready);
	const left = await instantiate(def);
	const right = await instantiate(def);
	await sets(left, {
		target: { Enum: 'Group 1' },
		'glsl/center': { Vec3: [-1.32, 1.22, 0] },
		'glsl/radius': { Float: 3.4 },
		'glsl/strength': { Float: 18 }
	});
	await sets(right, {
		target: { Enum: 'Group 2' },
		'glsl/center': { Vec3: [1.32, -1.15, 0] },
		'glsl/radius': { Float: 3.1 }
	});
	const leftStrength = await param(left, 'glsl/strength');
	const rightStrength = await param(right, 'glsl/strength');
	await intent({
		kind: 'setParamControlState',
		node: rightStrength.node_id,
		state: { mode: 'binding', spec: { mode: 'binding' } }
	});
	await edit(rightStrength, 'reference', { Reference: { uuid: leftStrength.uuid } });
	assert.deepEqual(await read(rightStrength), { Float: 18 });
	await showDefinition(def);
	const readyRevision = await until('force program installed', () => status.innerText(), ready);
	await write(leftStrength, { Float: 20 });
	assert.deepEqual(await read(rightStrength), { Float: 20 });
	await delay(180);
	assert.equal(
		await status.innerText(),
		readyRevision,
		'ordinary parameter writes do not request new compilation'
	);
	await item(right).click();
	await button('Frame selected object (F)').click();
	async function drag(name, dx, dy, parameter) {
		const initial = await read(parameter);
		const glyph = viewport.locator(`[data-particle-handle="${name}"]`);
		await glyph.hover();
		const box = await glyph.boundingBox();
		const x = box.x + box.width / 2,
			y = box.y + box.height / 2;
		await page.mouse.move(x, y);
		await page.mouse.down();
		await page.mouse.move(x + dx, y + dy, { steps: 6 });
		await until(
			'gizmo updates canonical input before release',
			() => read(parameter),
			(sample) => JSON.stringify(sample) !== JSON.stringify(initial)
		);
		await page.mouse.up();
		await until(
			'gizmo transaction closed',
			() => viewport.getAttribute('data-edit-active'),
			(sample) => sample === 'false'
		);
		return read(parameter);
	}
	const center = await drag('translation-Y', 0, 25, await param(right, 'glsl/center'));
	const radius = await drag('radius-X', 20, -3, await param(right, 'glsl/radius'));
	assert(center.Vec3[1] < -1.2 && radius.Float > 3.15);
	assert.deepEqual(await read(await param(left, 'glsl/center')), { Vec3: [-1.32, 1.22, 0] });
	assert.deepEqual(await read(await param(left, 'glsl/radius')), { Float: 3.4 });
	await reset();
	const home = await until(
		'held spiral centers',
		captureScreen,
		(image) =>
			twoStreams(image) &&
			Math.abs(image.red.y - rings.red.y) < 3 &&
			Math.abs(image.green.y - rings.green.y) < 3
	);
	await advance();
	const pulled = await until(
		'both attractors move their own group',
		captureScreen,
		(image) => twoStreams(image) && image.red.y < home.red.y - 7 && image.green.y > home.green.y + 7
	);

	setStage('reject invalid GLSL and keep running the previous working GPU program');
	const failure = await applyCode(
		def,
		'vec3 force(Particle p, Context ctx, Parameters inputs) { return missingFunction(inputs.radius); }',
		(message) => message.includes('Previous program still running')
	);
	assert(failure.includes('missingFunction'), failure);
	const held = await captureScreen('invalid-program-held');
	assert.equal(held.rgbaHash, pulled.rgbaHash, 'compile failure does not replace the live pool');
	await reset();
	await advance();
	const stillPulling = await until(
		'last good code still accelerates both streams',
		captureScreen,
		(image) => twoStreams(image) && image.red.y < home.red.y - 7 && image.green.y > home.green.y + 7
	);

	setStage('repair and hot-swap source without resetting state or losing a live binding');
	await applyCode(def, attractor('-'), ready);
	assert.equal(
		(await captureScreen('successful-swap-held')).rgbaHash,
		stillPulling.rgbaHash,
		'successful source swap preserves the held simulation'
	);
	const bound = await param(right, 'glsl/strength');
	assert.equal(bound.uuid, rightStrength.uuid);
	assert.equal((await read(await param(bound, 'reference'))).Reference.uuid, leftStrength.uuid);
	await reset();
	await advance();
	const repelled = await until(
		'repaired program reverses both forces',
		captureScreen,
		(image) => twoStreams(image) && image.red.y > home.red.y + 7 && image.green.y < home.green.y - 7
	);
	await page.screenshot({ path: path.join(directory, 'glsl-editor-dom.png') });

	setStage('save and reopen embedded definitions and instance values through project startup');
	const filename = path.join(directory, 'authored-particle-behaviors.mapgyver');
	assert.equal((await post('project-save', { path: filename })).ok, true);
	const loaded = await post('project-load', { path: filename });
	assert.equal(path.resolve(loaded.path), filename);
	assert.deepEqual(await read(await param(spawn, 'source')), { Str: spiral });
	assert.deepEqual(await read(await param(def, 'source')), { Str: attractor('-') });
	for (const [instance, definition] of [
		[left, def],
		[right, def],
		[spawnInstance, spawn]
	]) {
		assert.equal((await read(await param(instance, 'definition'))).Reference.uuid, definition.uuid);
	}
	assert.deepEqual(await read(await param(right, 'glsl/center')), center);
	assert.deepEqual(await read(await param(right, 'glsl/radius')), radius);
	assert.equal(
		(await read(await param(await param(right, 'glsl/strength'), 'reference'))).Reference.uuid,
		leftStrength.uuid
	);
	await open();
	await showDefinition(def);
	await until('embedded hooks recompiled after reopening', () => status.innerText(), ready, 18000);
	await reset();
	await advance();
	const reopened = await until(
		'reopened project renders the repaired hooks',
		captureScreen,
		(image) => twoStreams(image) && image.red.y > home.red.y + 7 && image.green.y < home.green.y - 7
	);
	return {
		base,
		rings,
		pulled,
		repelled,
		reopened,
		center,
		radius,
		readyRevision,
		saved: filename,
		diagnosticsRecovered: true,
		bindingPreserved: true
	};
}
