import assert from 'node:assert/strict';
import { mkdir, writeFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import path from 'node:path';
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
	(await intent({ kind: 'invokeAppOperation', namespace: 'golden.presets', operation: 'edit', payload })).result.value;
const create = async (parent, node_type, label) =>
	(await intent({ kind: 'createUserItem', parent, node_type, label, initial_params: [] })).created_node;
const child = (graph, parent, declaration) =>
	graph.nodes.find((node) => parent.children.includes(node.node_id) && node.decl_id === declaration);

try {
	token = (await post('session', {})).token;
	const initial = await snapshot();
	const quality = initial.nodes.find((node) => node.node_type === 'mapgyver.project.render_quality');
	const localSource = child(initial, quality, 'color_precision');
	const groupSource = child(initial, quality, 'prepared_color_provider');
	const inheritedSource = initial.nodes.find((node) => node.decl_id === 'parameters/opacity');
	assert(inheritedSource);
	const { membership: local } = await editPreset({
		kind: 'addMember', source: localSource.uuid, destination: { kind: 'newGroup', label: 'Member views' }
	});
	const destination = { kind: 'existingGroup', group: local.group };
	const { membership: inherited } = await editPreset({ kind: 'addMember', source: inheritedSource.uuid, destination });
	const { memberNode: groupMember } = await editPreset({ kind: 'addMember', source: groupSource.uuid, destination });
	const graph = await snapshot();
	const group = graph.nodes.find((node) => node.uuid === local.group);
	const folder = await create(child(graph, group, 'members').node_id, 'folder', 'Group controls');
	await intent({ kind: 'moveNode', node: groupMember, new_parent: folder.node_id });
	const root = child(graph, group, 'presets').node_id;
	const base = await create(root, 'preset', 'Base look');
	const variation = await create(base.node_id, 'preset', 'Variation');
	await editPreset({ kind: 'saveSource', preset: base.uuid, source: inheritedSource.uuid, add_to_group: false });
	await editPreset({ kind: 'saveSource', preset: variation.uuid, source: localSource.uuid, add_to_group: false });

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

	stage = 'add authored nodes through the member picker';
	const pane = manager.getByRole('complementary', { name: 'Members' });
	for (const [kind, label] of [['SolidColor', 'Preset source'], ['ParticleSystem', 'Preset particles']]) {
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
	assert.deepEqual(errors, []);
	await writeFile(path.join(directory, 'proof.json'), JSON.stringify({
		views: ['local', 'inherited', 'all group members'],
		panels: ['Preset Manager', 'Inspector'],
		addedNodes: ['Solid Color', 'Particle System', 'Render Quality'],
		nestedFolder: folder.uuid
	}, null, 2));
	console.log('Preset Member List views passed in the Manager and Inspector.');
} catch (error) {
	throw new Error(`${stage}\n${host.log()}`, { cause: error });
} finally {
	await browser?.close();
	await host.close();
}
