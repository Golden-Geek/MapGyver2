import assert from 'node:assert/strict';
import { mkdir, writeFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openInitialScreenHeadless } from '../headless/initial-screen-host.mjs';

const { chromium } = createRequire(import.meta.url)('playwright-core');
const directory = path.resolve(process.argv[2]);
await mkdir(directory, { recursive: true });
const host = await openInitialScreenHeadless(directory, { frontend: true });
let browser;
let token;
let stage = 'fixture';

async function post(route, body) {
	const response = await fetch(`${host.base}/api/ui/${route}`, {
		method: 'POST',
		signal: AbortSignal.timeout(6000),
		headers: {
			'Content-Type': 'application/json',
			...(token ? { Authorization: `Bearer ${token}` } : {})
		},
		body: JSON.stringify(body)
	});
	const result = await response.json();
	assert(response.ok, JSON.stringify(result));
	return result;
}

async function intent(edit) {
	const ack = await post('intent', edit);
	assert(ack.success, JSON.stringify(ack));
	return ack;
}

const snapshot = () => post('snapshot', { scope: 'wholeGraph' });
const editPreset = async (payload) =>
	(
		await intent({
			kind: 'invokeAppOperation',
			namespace: 'golden.presets',
			operation: 'edit',
			payload
		})
	).result.value;
const stored = async (preset) =>
	(
		await intent({
			kind: 'invokeAppOperation',
			namespace: 'golden.presets',
			operation: 'inspect',
			payload: { kind: 'preset', preset: preset.uuid, after: null, limit: 32 }
		})
	).result.value.rows.filter((row) => row.origin.preset === preset.uuid);
const setValue = (node, value) =>
	intent({ kind: 'setParam', node: node.node_id, value, behaviour: 'Append' });
const create = async (parent, node_type, label) =>
	(await intent({ kind: 'createUserItem', parent, node_type, label, initial_params: [] }))
		.created_node;
const child = (graph, parent, declaration) =>
	graph.nodes.find(
		(node) => parent.children.includes(node.node_id) && node.decl_id === declaration
	);

async function waitFor(read) {
	const deadline = Date.now() + 8000;
	while (Date.now() < deadline) {
		const result = await read();
		if (result) return result;
		await delay(35);
	}
	assert.fail(`Timed out during ${stage}`);
}

try {
	token = (await post('session', {})).token;
	const initial = await snapshot();
	const quality = initial.nodes.find(
		(node) => node.node_type === 'mapgyver.project.render_quality'
	);
	const localSource = child(initial, quality, 'color_precision');
	const groupSource = child(initial, quality, 'prepared_color_provider');
	const inheritedSource = initial.nodes.find((node) => node.decl_id === 'parameters/opacity');
	assert(inheritedSource);
	const { membership: local } = await editPreset({
		kind: 'addMember',
		source: localSource.uuid,
		destination: { kind: 'newGroup', label: 'Member views' }
	});
	const destination = { kind: 'existingGroup', group: local.group };
	const { membership: inherited } = await editPreset({
		kind: 'addMember',
		source: inheritedSource.uuid,
		destination
	});
	const { memberNode: groupMember } = await editPreset({
		kind: 'addMember',
		source: groupSource.uuid,
		destination
	});
	const graph = await snapshot();
	const group = graph.nodes.find((node) => node.uuid === local.group);
	const folder = await create(child(graph, group, 'members').node_id, 'folder', 'Group controls');
	await intent({ kind: 'moveNode', node: groupMember, new_parent: folder.node_id });
	const root = child(graph, group, 'presets').node_id;
	const base = await create(root, 'preset', 'Base look');
	const variation = await create(base.node_id, 'preset', 'Variation');
	await editPreset({
		kind: 'saveSource',
		preset: base.uuid,
		source: inheritedSource.uuid,
		add_to_group: false
	});
	await editPreset({
		kind: 'saveSource',
		preset: variation.uuid,
		source: localSource.uuid,
		add_to_group: false
	});

	browser = await chromium.launch({
		headless: true,
		...(process.env.GOLDEN_UI_BROWSER_PATH
			? { executablePath: process.env.GOLDEN_UI_BROWSER_PATH }
			: { channel: process.platform === 'win32' ? 'msedge' : undefined })
	});
	const page = await browser.newPage({ viewport: { width: 1680, height: 1100 } });
	const errors = [];
	page.on('pageerror', (error) => errors.push(String(error)));
	page.setDefaultTimeout(8000);
	await page.goto(host.base, { waitUntil: 'networkidle' });
	await page.getByRole('button', { name: 'Add panel in this group' }).first().click();
	await page.getByRole('menuitem', { name: 'Presets', exact: true }).hover();
	await page.getByRole('menuitem', { name: 'Preset', exact: true }).click();
	const manager = page.locator('section[aria-label="Presets"]');
	const pane = manager.getByRole('complementary', { name: 'Members' });
	const presetButton = (label) => manager.getByRole('button', { name: label, exact: true });
	await manager.getByRole('button', { name: 'Show members' }).click();
	await manager.getByRole('button', { name: 'Variation', exact: true }).click();
	const allNodes = (await snapshot()).nodes;
	const localMember = allNodes.find((node) => node.uuid === local.member).node_id;
	const inheritedMember = allNodes.find((node) => node.uuid === inherited.member).node_id;

	for (const [view, scope] of [
		['Manager', manager.getByRole('complementary', { name: 'Members' })],
		['Inspector', page.locator('.inspector')]
	]) {
		stage = view;
		const row = (id) => scope.locator(`[data-member-node="${id}"] .row`);
		await row(localMember).and(scope.locator('.row.local')).waitFor();
		assert.equal(await row(inheritedMember).count(), 0);
		assert.equal(await row(groupMember).count(), 0);
		await scope.getByRole('button', { name: 'Show inherited members', exact: true }).click();
		await row(inheritedMember).and(scope.locator('.row.inherited')).waitFor();
		assert.equal(await row(groupMember).count(), 0);
		await scope.getByRole('button', { name: 'Show all group members', exact: true }).click();
		await row(groupMember).and(scope.locator('.row.group-only')).waitFor();
		assert.equal(await scope.locator('.row.local, .row.inherited, .row.group-only').count(), 3);
		await scope.getByRole('button', { name: 'Collapse Group controls' }).click();
		await row(groupMember).waitFor({ state: 'detached' });
		await scope.getByRole('button', { name: 'Expand Group controls' }).click();
		await row(groupMember).waitFor();
		await scope.getByRole('button', { name: 'Show only this preset', exact: true }).click();
		await row(groupMember).waitFor({ state: 'detached' });
		await row(inheritedMember).waitFor({ state: 'detached' });
		await row(localMember).waitFor();
	}

	stage = 'capture the current value of each member in the selected preset view';
	const currentPrecision = { Enum: 'Economy (8-bit)' };
	await setValue(localSource, currentPrecision);
	await pane.getByRole('button', { name: 'Add All', exact: true }).click();
	await waitFor(async () =>
		(await stored(variation)).some((row) => row.value?.Enum === currentPrecision.Enum)
	);
	assert.deepEqual(
		(await stored(variation)).map((row) => row.target.node),
		[localSource.uuid]
	);

	stage = 'capture a group-only member from the selected preset';
	await pane.getByRole('button', { name: 'Show inherited members', exact: true }).click();
	await pane.getByRole('button', { name: 'Show all group members', exact: true }).click();
	const groupRow = pane.locator(`[data-member-node="${groupMember}"] .row`);
	await groupRow
		.getByRole('button', { name: `Add ${groupSource.meta.label} to preset`, exact: true })
		.click();
	await groupRow.and(pane.locator('.row.local')).waitFor();
	assert.deepEqual(
		(await stored(variation)).find((row) => row.target.node === groupSource.uuid).value,
		groupSource.data.param.value
	);

	stage = 'capture from group context menus and undo the bulk edit';
	const groupCapture = await create(root, 'preset', 'Group capture');
	await presetButton(group.meta.label).click();
	await groupRow.locator('.parameter-label').click({ button: 'right' });
	await page.getByRole('menuitem', { name: 'Add to Preset', exact: true }).hover();
	await page.getByRole('menuitem', { name: 'Group capture', exact: true }).click();
	await waitFor(async () => (await stored(groupCapture)).length === 1);
	assert.deepEqual((await stored(groupCapture))[0].value, groupSource.data.param.value);
	await pane.getByRole('button', { name: 'Collapse Group controls' }).click();
	await pane.getByRole('button', { name: 'Add All', exact: true }).click({ button: 'right' });
	await page.getByRole('menuitem', { name: 'Add All', exact: true }).hover();
	await page.getByRole('menuitem', { name: 'Group capture', exact: true }).click();
	await waitFor(async () => (await stored(groupCapture)).length === 3);
	assert.deepEqual(
		(await stored(groupCapture)).find((row) => row.target.node === localSource.uuid).value,
		currentPrecision
	);
	await intent({ kind: 'undo' });
	assert.deepEqual(
		(await stored(groupCapture)).map((row) => row.target.node),
		[groupSource.uuid]
	);
	await pane.getByRole('button', { name: 'Add All', exact: true }).click();
	await page.getByRole('menuitem', { name: 'Group capture', exact: true }).click();
	await waitFor(async () => (await stored(groupCapture)).length === 3);

	stage = 'add authored nodes through the member picker';
	await presetButton('Variation').click();
	await pane.getByRole('button', { name: 'Show only this preset', exact: true }).click();
	for (const [kind, label] of [
		['SolidColor', 'Preset source'],
		['ParticleSystem', 'Preset particles']
	]) {
		await intent({
			kind: 'invokeAppOperation',
			namespace: 'mapgyver.media',
			operation: 'edit',
			payload: { kind: 'CreateMedia', media_kind: kind, label }
		});
	}
	for (const label of ['Preset source', 'Preset particles', 'Render Quality']) {
		await pane.getByRole('button', { name: 'Add member', exact: true }).click();
		const picker = page.getByRole('dialog', { name: 'Add preset member' });
		await picker.getByRole('searchbox').fill(label);
		await picker.getByRole('button', { name: label, exact: true }).click();
		await pane.locator('.row.local').getByRole('button', { name: label, exact: true }).waitFor();
	}

	stage = 'preview points and color in the Inspector';
	const previewLabel = 'Captured values';
	const previewPreset = await create(root, 'preset', previewLabel);
	const nodes = (await snapshot()).nodes;
	const parents = new Map(nodes.flatMap((node) => (node.children ?? []).map((id) => [id, node.node_id])));
	const fixtures = [
		['parameters/crop_size', 'Vec2', [0.4, 0.6], [0.8, 0.9]],
		['solid_mesh/mesh_rotation', 'Vec3', [15, 25, 35], [5, 10, 20]],
		['appearance/birth_color', 'Color', [1, 0, 0.5, 0.5], [0, 1, 0, 1]]
	];
	for (const [declaration, kind, captured, live] of fixtures) {
		const node = nodes.find((entry) => entry.decl_id === declaration);
		assert(node, declaration);
		await setValue(node, { [kind]: captured });
		await editPreset({
			kind: 'saveSource',
			preset: previewPreset.uuid,
			source: node.uuid,
			add_to_group: true
		});
		await setValue(node, { [kind]: live });
	}
	await page.getByRole('button', { name: 'Add panel in this group' }).first().click();
	await page.getByRole('menuitem', { name: 'Edition / Inspection', exact: true }).hover();
	await page.getByRole('menuitem', { name: 'Outliner', exact: true }).click();
	const tab = (name) => page.getByRole('tab').filter({ hasText: new RegExp(`^${name}$`) });
	const inspector = page.locator('.inspector');
	const outliner = page.getByRole('tree', { name: 'Project tree' });
	const treeRow = (id) => outliner.locator(`[data-tree-node-id="${id}"]`);
	for (const [declaration, kind, captured, live] of fixtures) {
		const node = nodes.find((entry) => entry.decl_id === declaration);
		await tab('Outliner').click();
		await page.locator('.outliner-search').fill(node.meta.label);
		const ancestors = [];
		for (let id = parents.get(node.node_id); id !== undefined; id = parents.get(id)) ancestors.unshift(id);
		for (const id of ancestors) {
			const row = treeRow(id);
			if ((await row.getAttribute('aria-expanded')) === 'false') await row.press('ArrowRight');
		}
		await treeRow(node.node_id)
			.getByRole('button', { name: node.meta.label, exact: true })
			.click();
		await tab('Presets').click();
		const parameter = inspector.locator(`.parameter-inspector[data-node-id="${node.node_id}"]`);
		await parameter.waitFor();
		const beforePreview = (await snapshot()).history.current_history_state_id;
		await presetButton(previewLabel).hover();
		if (kind === 'Color') {
			const swatch = parameter.locator('.cp-swatch.preset-preview');
			await swatch.waitFor();
			assert.equal(
				await swatch.evaluate((node) => getComputedStyle(node).backgroundColor),
				'rgba(255, 0, 128, 0.5)'
			);
			await manager.getByRole('button', { name: 'Preview on hover' }).hover();
			await swatch.waitFor({ state: 'detached' });
			assert.equal(
				await parameter
					.locator('.cp-swatch')
					.evaluate((node) => getComputedStyle(node).backgroundColor),
				'rgb(0, 255, 0)'
			);
		} else {
			const editor = parameter.locator('.multi-number-editor');
			await editor.and(parameter.locator('.previewing')).waitFor();
			const fields = editor.locator('input.number-field');
			const values = () =>
				fields.evaluateAll((inputs) => inputs.map((input) => Number(input.value)));
			assert.deepEqual(await values(), captured);
			await fields.first().focus();
			assert.deepEqual(await values(), live);
			await fields.first().press('Enter');
			await manager.getByRole('button', { name: 'Preview on hover' }).hover();
			await editor.and(parameter.locator('.previewing')).waitFor({ state: 'detached' });
			assert.deepEqual(await values(), live);
		}
		const afterPreview = await snapshot();
		assert.equal(afterPreview.history.current_history_state_id, beforePreview);
		assert.deepEqual(afterPreview.nodes.find((entry) => entry.uuid === node.uuid).data.param.value, {
			[kind]: live
		});
	}
	assert.deepEqual(errors, []);
	await writeFile(
		path.join(directory, 'proof.json'),
		JSON.stringify(
			{
				views: ['local', 'inherited', 'all group members'],
				panels: ['Preset Manager', 'Inspector'],
				addedNodes: ['Solid Color', 'Particle System', 'Render Quality'],
				capture: ['current view', 'group-only member', 'group destination picker', 'group context menus', 'Undo'],
				inlinePreview: ['Point 2D', 'Point 3D', 'Color'],
				nestedFolder: folder.uuid
			},
			null,
			2
		)
	);
	console.log('Preset Member List views, capture actions, and inline previews passed.');
} catch (error) {
	throw new Error(`${stage}\n${host.log()}`, { cause: error });
} finally {
	await browser?.close();
	await host.close();
}
