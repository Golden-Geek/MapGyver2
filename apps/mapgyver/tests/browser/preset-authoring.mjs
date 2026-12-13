// Exercises the bundled Preset Manager and shared node menus against ordinary MapGyver startup.
import assert from 'node:assert/strict';
import { mkdir, writeFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openInitialScreenHeadless } from '../headless/initial-screen-host.mjs';

const { chromium } = createRequire(import.meta.url)('playwright-core');
const directory = path.resolve(process.argv[2]);
assert(process.env.MAPGYVER_TEST_BINARY, 'Set MAPGYVER_TEST_BINARY to the MapGyver executable.');
await mkdir(path.dirname(directory), { recursive: true });
await mkdir(directory);
const host = await openInitialScreenHeadless(directory, { frontend: true });
let token;
let browser;
let page;
let stage = 'startup';
const errors = [];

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

const snapshot = () => post('snapshot', { scope: 'wholeGraph' });
async function intent(edit) {
	const ack = await post('intent', edit);
	assert(ack.success, JSON.stringify(ack));
	return ack;
}

async function inspect(payload) {
	return (
		await intent({
			kind: 'invokeAppOperation',
			namespace: 'golden.presets',
			operation: 'inspect',
			payload
		})
	).result.value;
}

async function wait(read) {
	const deadline = Date.now() + 8000;
	for (;;) {
		const result = await read();
		if (result) return result;
		assert(Date.now() < deadline, `Timed out during ${stage}`);
		await delay(35);
	}
}

function child(graph, parent, declaration) {
	return graph.nodes.find(
		(node) => parent.children.includes(node.node_id) && node.decl_id === declaration
	);
}

try {
	token = (await post('session', {})).token;
	const initial = await snapshot();
	const managers = initial.nodes.filter((node) => node.node_type === 'preset_manager');
	assert.equal(managers.length, 1);
	const renderQuality = initial.nodes.find(
		(node) => node.node_type === 'mapgyver.project.render_quality'
	);
	assert(renderQuality);
	const source = child(initial, renderQuality, 'color_precision');
	assert(source);
	const initialValue = source.data.param.value;
	const alternateValue = { Enum: 'Economy (8-bit)' };
	assert.notDeepEqual(initialValue, alternateValue);

	browser = await chromium.launch({
		headless: true,
		...(process.env.GOLDEN_UI_BROWSER_PATH
			? { executablePath: process.env.GOLDEN_UI_BROWSER_PATH }
			: { channel: process.platform === 'win32' ? 'msedge' : undefined })
	});
	page = await browser.newPage({ viewport: { width: 1680, height: 1100 } });
	page.setDefaultTimeout(8000);
	page.on('pageerror', (error) => errors.push(String(error)));
	await page.goto(host.base, { waitUntil: 'networkidle' });
	const manager = page.locator('section[aria-label="Preset Manager"]');
	const presetList = manager.getByRole('region', { name: 'Presets' });
	const memberList = manager.getByRole('region', { name: 'Members' });
	const row = (panel, node) =>
		panel.locator(`.outliner-item-content[data-node-id="${node.node_id}"]`);
	const tab = (name) => page.getByRole('tab').filter({ hasText: new RegExp(`^${name}$`) });

	stage = 'open Outliner and add a real parameter through its preset menu';
	await page.getByRole('button', { name: 'Add panel in this group' }).first().click();
	await page.getByRole('menuitem', { name: 'Outliner', exact: true }).click();
	const outliner = page.getByRole('tree', { name: 'Project tree' });
	const inspector = page.locator('.inspector');
	await row(outliner, source)
		.getByRole('button', { name: source.meta.label, exact: true })
		.click({ button: 'right' });
	await page.locator('[data-menu-item-id="node-presets"]').hover();
	await page.locator('[data-menu-item-id="presets-add-new"]').click();
	await manager.waitFor();
	const participation = await wait(async () => {
		const { memberships } = await inspect({ kind: 'forSource', source: source.uuid });
		return memberships[0];
	});
	const created = await snapshot();
	const group = created.nodes.find((node) => node.uuid === participation.group);
	const member = created.nodes.find((node) => node.uuid === participation.member);
	assert(group && member);
	await row(memberList, member).waitFor();

	stage = 'create a preset and capture a provider slot';
	await presetList.getByRole('button', { name: 'Add child item' }).click();
	const folder = child(created, group, 'presets');
	const preset = await wait(async () =>
		(await snapshot()).nodes.find(
			(node) => node.node_type === 'preset' && node.node_id !== folder.node_id
		)
	);
	await manager.getByText('No local state captured').waitFor();
	await manager.getByRole('button', { name: 'Manual Selection' }).click();
	await manager.getByLabel(`Choose slots for ${member.meta.label}`).click();
	await manager.getByRole('checkbox', { name: 'Color precision', exact: true }).last().check();
	await manager.getByRole('button', { name: 'Capture selected' }).click();
	const stored = await wait(async () => {
		const rows = await inspect({ kind: 'preset', preset: preset.uuid, after: null, limit: 32 });
		return rows.localCount === 1 && rows;
	});
	assert.equal(stored.rows[0].target.node, source.uuid);
	assert.deepEqual(stored.rows[0].value, initialValue);

	stage = 'edit sparse member overrides through the Inspector';
	if (!(await inspector.isVisible())) await tab('Inspector').click();
	await inspector.getByRole('combobox', { name: 'Member overrides' }).selectOption(member.uuid);
	await inspector.getByRole('button', { name: 'Override Recall Mode' }).click();
	await wait(async () => {
		const options = await inspect({
			kind: 'memberOptions',
			member: member.uuid,
			preset: preset.uuid
		});
		return (
			options.options.find((option) => option.option.kind === 'recallMode')?.origin === preset.uuid
		);
	});
	await inspector.getByRole('button', { name: 'Use inherited Recall Mode' }).click();
	await wait(async () => {
		const options = await inspect({
			kind: 'memberOptions',
			member: member.uuid,
			preset: preset.uuid
		});
		return (
			options.options.find((option) => option.option.kind === 'recallMode')?.origin === member.uuid
		);
	});

	stage = 'timed recall, live progress and Undo';
	const current = await snapshot();
	const duration = child(current, child(current, group, 'transition'), 'duration');
	await intent({
		kind: 'setParam',
		node: duration.node_id,
		value: { Float: 2.0 },
		behaviour: 'Append'
	});
	await intent({
		kind: 'setParam',
		node: source.node_id,
		value: alternateValue,
		behaviour: 'Append'
	});
	if (!(await manager.isVisible())) await tab('Preset Manager').click();
	await manager.getByRole('button', { name: 'Timed Recall' }).click();
	await manager.getByRole('progressbar', { name: 'Transition progress' }).waitFor();
	await wait(
		async () =>
			JSON.stringify(
				(await snapshot()).nodes.find((node) => node.uuid === source.uuid)?.data.param.value
			) === JSON.stringify(initialValue)
	);
	await intent({ kind: 'undo' });
	assert.deepEqual(
		(await snapshot()).nodes.find((node) => node.uuid === source.uuid).data.param.value,
		alternateValue
	);

	stage = 'create and execute a preset command from the workbench';
	await manager.locator('[title="Add to Preset Manager"] button').click();
	await page.getByRole('menuitem', { name: 'Preset Command', exact: true }).click();
	const commandGraph = await wait(async () => {
		const graph = await snapshot();
		return graph.nodes.some((node) => node.node_type === 'preset_command') && graph;
	});
	const command = commandGraph.nodes.find((node) => node.node_type === 'preset_command');
	for (const [declaration, target] of [
		['preset', preset],
		['member', member]
	]) {
		await intent({
			kind: 'setParam',
			node: child(commandGraph, command, declaration).node_id,
			value: { Reference: { uuid: target.uuid } },
			behaviour: 'Append'
		});
	}
	await inspector.getByRole('button', { name: 'Trigger', exact: true }).click();
	await wait(
		async () =>
			JSON.stringify(
				(await snapshot()).nodes.find((node) => node.uuid === source.uuid)?.data.param.value
			) === JSON.stringify(initialValue)
	);
	await intent({ kind: 'undo' });
	assert.deepEqual(
		(await snapshot()).nodes.find((node) => node.uuid === source.uuid).data.param.value,
		alternateValue
	);

	stage = 'scoped update, recall and removal through the source menu';
	await tab('Outliner').click();
	const openMemberMenu = async () => {
		await row(outliner, source)
			.getByRole('button', { name: source.meta.label, exact: true })
			.click({ button: 'right' });
		await page.locator('[data-menu-item-id="node-presets"]').hover();
		await page.locator(`[data-menu-item-id="${member.uuid}"]`).hover();
	};
	const openPresetMenu = async () => {
		await openMemberMenu();
		await page.locator(`[data-menu-item-id="${preset.uuid}"]`).hover();
	};
	const storedValue = () =>
		inspect({ kind: 'preset', preset: preset.uuid, after: null, limit: 32 });
	await openPresetMenu();
	await page.getByRole('menuitem', { name: 'Update This Element', exact: true }).click();
	await wait(async () => (await storedValue()).rows[0]?.value.Enum === alternateValue.Enum);
	await intent({
		kind: 'setParam',
		node: source.node_id,
		value: initialValue,
		behaviour: 'Append'
	});
	await openPresetMenu();
	await page.getByRole('menuitem', { name: 'Recall This Element Now', exact: true }).click();
	await wait(
		async () =>
			(await snapshot()).nodes.find((node) => node.uuid === source.uuid)?.data.param.value.Enum ===
			alternateValue.Enum
	);
	await openMemberMenu();
	await page.getByRole('menuitem', { name: 'Remove from Group', exact: true }).click();
	await wait(async () => (await storedValue()).localCount === 0);
	await intent({ kind: 'undo' });
	assert.equal((await storedValue()).localCount, 1);
	assert.equal(
		(await inspect({ kind: 'forSource', source: source.uuid })).memberships[0].member,
		member.uuid
	);

	stage = 'save, new and reload retain preset and command identities';
	const document = path.join(directory, 'Preset authoring.mapgyver');
	assert((await post('project-save', { path: document })).ok);
	assert((await post('project-new', {})).ok);
	assert(!(await snapshot()).nodes.some((node) => node.uuid === command.uuid));
	await post('project-load', { path: document });
	const restored = await snapshot();
	for (const item of [managers[0], group, member, preset, command]) {
		assert(
			restored.nodes.some((node) => node.uuid === item.uuid),
			`Missing restored ${item.node_type}`
		);
	}
	const restoredCommand = restored.nodes.find((node) => node.uuid === command.uuid);
	assert.equal(
		child(restored, restoredCommand, 'preset').data.param.value.Reference.uuid,
		preset.uuid
	);
	assert.equal(
		child(restored, restoredCommand, 'member').data.param.value.Reference.uuid,
		member.uuid
	);
	assert.deepEqual((await storedValue()).rows[0].value, alternateValue);

	assert.deepEqual(errors, []);
	await writeFile(
		path.join(directory, 'preset-authoring.json'),
		JSON.stringify(
			{
				passed: true,
				manager: managers[0].uuid,
				group: group.uuid,
				member: member.uuid,
				preset: preset.uuid,
				command: command.uuid,
				source: source.uuid
			},
			null,
			2
		)
	);
	console.log(
		'Bundled preset authoring, scoped node menus, command execution, Undo and Save/New/Load passed.'
	);
} catch (error) {
	await page
		?.screenshot({ path: path.join(directory, 'preset-authoring-failure.png') })
		.catch(() => {});
	throw new Error(`${stage}\n${host.log()}`, { cause: error });
} finally {
	await browser?.close();
	await host.close();
}
