// Exercises the bundled Presets panel and shared node menus against ordinary MapGyver startup.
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
	const manager = page.locator('section[aria-label="Presets"]');
	const presetList = manager.getByRole('tree', { name: 'Manager items' });
	const memberList = manager.getByRole('complementary', { name: 'Members' });
	const row = (panel, node) =>
		panel.locator(`.outliner-item-content[data-node-id="${node.node_id}"]`);
	const tab = (name) => page.getByRole('tab').filter({ hasText: new RegExp(`^${name}$`) });

	stage = 'create a group and its first preset in the Presets panel';
	const addPanel = async (category, name) => {
		await page.getByRole('button', { name: 'Add panel in this group' }).first().click();
		await page.getByRole('menuitem', { name: category, exact: true }).hover();
		await page.getByRole('menuitem', { name, exact: true }).click();
	};
	await addPanel('Presets', 'Preset');
	await manager.getByRole('searchbox').waitFor();
	const inspector = page.locator('.inspector');
	const initialAddGroup = manager.locator('[title="Add preset group"] button');
	assert.equal(await initialAddGroup.getAttribute('aria-expanded'), null);
	await initialAddGroup.click();
	const group = await wait(async () =>
		(await snapshot()).nodes.find((node) => node.node_type === 'preset_group')
	);
	await row(presetList, group).getByRole('button', { name: group.meta.label, exact: true }).click({ button: 'right' });
	await page.getByRole('menuitem', { name: 'Add Preset', exact: true }).click();
	const preset = await wait(async () =>
		(await snapshot()).nodes.find((node) => node.node_type === 'preset')
	);
	const presetButton = () => row(presetList, preset).getByRole('button', { name: preset.meta.label, exact: true });
	const chooseLoadMode = async (container, label) => {
		await container.getByRole('button', { name: /^Load Mode for / }).click();
		await page.getByRole('menuitem', { name: label, exact: true }).click();
	};
	for (const [item, color] of [
		[group, { r: 0.3, g: 0.55, b: 0.8, a: 1 }],
		[preset, { r: 0.7, g: 0.43, b: 0.9, a: 1 }]
	]) {
		const itemRow = row(presetList, item);
		await itemRow.getByRole('button', { name: item.meta.label, exact: true }).click({ button: 'right' });
		await page.getByRole('menuitem', { name: 'Set Color', exact: true }).waitFor();
		await page.keyboard.press('Escape');
		await intent({
			kind: 'patchMeta', node: item.node_id,
			patch: { presentation: { ...item.meta.presentation, color } }
		});
		await itemRow.and(presetList.locator('.custom-color')).waitFor();
	}
	const groupAddPosition = await row(presetList, group).locator('[title="Add Preset"] button').boundingBox();
	const presetAddPosition = await row(presetList, preset).locator('[title="Add Preset"] button').boundingBox();
	assert(Math.abs(groupAddPosition.x - presetAddPosition.x) < 1, 'Add Preset buttons share the same right edge');
	for (const [name, accent] of [['Load', 'rgb(120, 184, 237)'], ['Direct Load', 'rgb(149, 170, 241)']]) {
		const control = manager.getByRole('button', { name: name + ' ' + preset.meta.label, exact: true });
		assert.equal((await control.innerText()).trim(), '');
		assert((await control.boundingBox()).width <= 21, 'Trigger should fit in the compact row');
		assert.equal(await control.evaluate((element) => getComputedStyle(element).backgroundColor), 'rgba(0, 0, 0, 0)');
		assert.notEqual(await control.evaluate((element) => getComputedStyle(element).color), accent);
		await control.hover();
		assert.equal(await control.evaluate((element) => getComputedStyle(element).color), accent);
	}
	const presetMenu = async (label) => {
		await presetButton().click({ button: 'right' });
		await page.getByRole('menuitem', { name: label, exact: true }).click();
	};
	await presetMenu('Save');
	await page.getByRole('dialog', { name: 'Save preset' }).getByText('This preset is empty.').waitFor();
	await page.getByRole('button', { name: 'Cancel', exact: true }).click();

	stage = 'save a parameter directly through the node menu';
	await addPanel('Edition / Inspection', 'Outliner');
	const outliner = page.getByRole('tree', { name: 'Project tree' });
	const sourceMenu = async () => {
		await row(outliner, source).getByRole('button', { name: source.meta.label, exact: true }).click({ button: 'right' });
	};
	await sourceMenu();
	const rootMenu = page.getByRole('menu');
	await rootMenu.getByRole('menuitem', { name: 'Save to Preset', exact: true }).waitFor();
	const labels = await rootMenu.getByRole('menuitem').allTextContents();
	assert(!labels.some((label) => label.includes('Export as JSON')));
	const position = (name) => labels.findIndex((label) => label.trim().startsWith(name));
	assert(position('Save to Preset') < position('Copy OSC Address'));
	assert(position('Copy OSC Address') < position('Copy Script Address'));
	assert(position('Copy Script Address') < position('Watch in Inspector'));
	await page.getByRole('menuitem', { name: 'Save to Preset', exact: true }).hover();
	await page.locator(`[data-menu-item-id="${group.uuid}"]`).hover();
	await page.locator(`[data-menu-item-id="${preset.uuid}"]`).click();
	const participation = await wait(async () =>
		(await inspect({ kind: 'forSource', source: source.uuid })).memberships[0]
	);
	const member = (await snapshot()).nodes.find((node) => node.uuid === participation.member);
	assert(member);
	if (!(await manager.isVisible())) await tab('Presets').click();
	assert.equal(await manager.getByRole('button', { name: 'Show members' }).getAttribute('aria-pressed'), 'false');
	await manager.getByRole('button', { name: 'Show members' }).click();
	await presetButton().click();
	await memberList.locator('.row.local').waitFor();
	const stored = await wait(async () => {
		const rows = await inspect({ kind: 'preset', preset: preset.uuid, after: null, limit: 32 });
		return rows.localCount === 1 && rows;
	});
	assert.equal(stored.rows[0].target.node, source.uuid);
	assert.deepEqual(stored.rows[0].value, initialValue);

	stage = 'retain and identify the Members pane when selection moves';
	const shownPreset = memberList.getByRole('heading', { name: `${group.meta.label} / ${preset.meta.label}`, exact: true });
	await shownPreset.waitFor();
	await presetButton().click({ modifiers: ['ControlOrMeta'] });
	assert.equal(await row(presetList, preset).and(presetList.locator('.selected')).count(), 0);
	await shownPreset.waitFor();
	await memberList.locator('.row.local').waitFor();
	const groupRow = row(presetList, group);
	const groupButton = groupRow.getByRole('button', { name: group.meta.label, exact: true });
	await groupButton.click();
	const shownGroup = memberList.getByRole('heading', { name: group.meta.label, exact: true });
	await shownGroup.waitFor();
	await groupButton.click({ modifiers: ['ControlOrMeta'] });
	assert.equal(await groupRow.and(presetList.locator('.selected')).count(), 0);
	await shownGroup.waitFor();
	await memberList.getByRole('button', { name: 'Add folder', exact: true }).waitFor();
	await presetButton().click();
	await tab('Outliner').click();
	const dragSource = row(outliner, source).getByRole('button', { name: source.meta.label, exact: true });
	await dragSource.click();
	await tab('Presets').click();
	await shownPreset.waitFor();
	assert.equal(await row(presetList, preset).and(presetList.locator('.selected')).count(), 0);
	await tab('Outliner').click();
	await intent({ kind: 'setParam', node: source.node_id, value: alternateValue, behaviour: 'Append' });
	const dragPreset = row(outliner, preset).getByRole('button', { name: preset.meta.label, exact: true });
	await dragPreset.scrollIntoViewIfNeeded();
	stage = 'drag the current parameter value onto a preset row';
	const transfer = await page.evaluateHandle(() => new DataTransfer());
	try {
		const event = { dataTransfer: transfer, bubbles: true, cancelable: true };
		await dragSource.dispatchEvent('dragstart', event);
		await dragPreset.dispatchEvent('dragover', event);
		assert.match(await row(outliner, preset).getAttribute('class'), /drop-inside/);
		await dragPreset.dispatchEvent('drop', event);
		await dragSource.dispatchEvent('dragend', event);
	} finally {
		await transfer.dispose();
	}
	await wait(async () =>
		(await inspect({ kind: 'preset', preset: preset.uuid, after: null, limit: 32 })).rows[0]?.value.Enum === alternateValue.Enum
	);
	await intent({ kind: 'undo' });
	await intent({ kind: 'undo' });
	await tab('Presets').click();
	await presetButton().click();

	stage = 'create, rename and organize folders in the shared Members list';
	await row(presetList, group).getByRole('button', { name: group.meta.label, exact: true }).click();
	const memberRoot = child(await snapshot(), group, 'members');
	async function addFolder(list, label) {
		await memberList.getByRole('button', { name: 'Add folder', exact: true }).click();
		const folder = await wait(async () => {
			const nodes = (await snapshot()).nodes;
			const root = nodes.find((node) => node.uuid === memberRoot.uuid);
			return nodes.find((node) => root.children.includes(node.node_id) && node.node_type === 'folder' && node.meta.label === 'Folder');
		});
		const folderRow = list.locator(`[data-member-node="${folder.node_id}"]`);
		const folderButton = folderRow.getByRole('button', { name: 'Folder', exact: true });
		const editor = folderRow.getByRole('textbox', { name: 'Rename Folder', exact: true });
		await folderButton.click();
		assert.equal(await editor.count(), 0);
		assert.equal(await inspector.getByRole('button', { name: 'Add folder', exact: true }).count(), 1);
		await folderButton.dblclick();
		await editor.fill(label);
		await editor.press('Enter');
		await memberList.getByRole('button', { name: label, exact: true }).waitFor();
		return folder;
	}
	const memberFolder = await addFolder(inspector, 'Look controls');
	const nestedFolder = await addFolder(memberList, 'Rendering');
	const memberRow = (node) => memberList.locator(`[data-member-node="${node.node_id}"]`);
	const folderColor = { r: 0.85, g: 0.24, b: 0.48, a: 1 };
	await intent({
		kind: 'patchMeta', node: memberFolder.node_id,
		patch: { presentation: { ...memberFolder.meta.presentation, color: folderColor } }
	});
	for (const list of [memberList, inspector]) {
		const coloredFolder = list.locator(`[data-member-node="${memberFolder.node_id}"] .folder[style*="--folder-color"]`);
		await coloredFolder.waitFor();
		const neutralFolder = list.locator(`[data-member-node="${nestedFolder.node_id}"] .folder`);
		assert.notEqual(
			await coloredFolder.evaluate((element) => getComputedStyle(element).backgroundColor),
			await neutralFolder.evaluate((element) => getComputedStyle(element).backgroundColor)
		);
	}
	async function moveInto(node, folder) {
		const sourceRow = memberRow(node);
		const targetRow = memberRow(folder);
		await targetRow.scrollIntoViewIfNeeded();
		const target = await targetRow.boundingBox();
		const dataTransfer = await page.evaluateHandle(() => new DataTransfer());
		try {
			const event = { dataTransfer, clientY: target.y + target.height / 2, bubbles: true, cancelable: true };
			await sourceRow.dispatchEvent('dragstart', event);
			await targetRow.dispatchEvent('dragover', event);
			assert.match(await targetRow.getAttribute('class'), /drop-on/);
			await targetRow.dispatchEvent('drop', event);
		} finally {
			await sourceRow.dispatchEvent('dragend');
			await dataTransfer.dispose();
		}
		await wait(async () =>
			(await snapshot()).nodes.find((candidate) => candidate.uuid === folder.uuid)?.children?.includes(node.node_id)
		);
	}
	await moveInto(nestedFolder, memberFolder);
	await moveInto(member, nestedFolder);
	await memberList.getByRole('button', { name: 'Collapse Look controls', exact: true }).click();
	await memberRow(member).waitFor({ state: 'detached' });
	await memberList.getByRole('button', { name: 'Expand Look controls', exact: true }).click();
	await memberRow(member).waitFor();
	await presetButton().click();
	await memberList.getByText('Look controls', { exact: true }).waitFor();
	await memberList.getByText('Rendering', { exact: true }).waitFor();
	for (const list of [memberList, inspector]) {
		const folder = list.locator(`[data-member-node="${nestedFolder.node_id}"]`);
		const folderButton = folder.getByRole('button', { name: 'Rendering', exact: true });
		const folderEditor = folder.getByRole('textbox', { name: 'Rename Rendering', exact: true });
		await folderButton.click();
		assert.equal(await folderEditor.count(), 0);
		assert.equal(await inspector.getByRole('button', { name: 'Rendering', exact: true }).count(), 1);
		await folderButton.dblclick();
		await folderEditor.fill('Discard this name');
		await folderEditor.press('Escape');
		await folderButton.waitFor();
	}
	await memberList.locator('.row.local').waitFor();

	stage = 'group and preset load modes follow the source value type';
	const loadModeOptions = async (container, name) => {
		const button = container.getByRole('button', { name: 'Load Mode for ' + name, exact: true });
		await button.click();
		await page.getByRole('menuitem', { name: 'Set at Start', exact: true }).waitFor();
		const options = await page.getByRole('menu').locator('[role="menuitem"], .gc-context-separator').evaluateAll(
			(items) => items.map((item) => item.matches('hr') ? '|' : item.textContent.trim())
		);
		await page.keyboard.press('Escape');
		return options;
	};
	await row(presetList, group).getByRole('button', { name: group.meta.label, exact: true }).click();
	const groupMode = memberList.getByRole('button', { name: 'Load Mode for ' + member.meta.label, exact: true });
	await wait(async () => (await groupMode.getAttribute('title'))?.includes('Set at Start'));
	const discreteModes = ['Set at Start', 'Set at End', 'Set at %', '|', 'Disabled'];
	assert.deepEqual(await loadModeOptions(memberList, member.meta.label), discreteModes);
	await presetButton().click();
	await wait(async () => (await groupMode.getAttribute('title'))?.includes('Inherit'));
	assert.deepEqual(await loadModeOptions(memberList, member.meta.label), ['Inherit', '|', ...discreteModes]);

	stage = 'edit sparse member overrides through the Inspector';
	if (!(await inspector.isVisible())) await tab('Inspector').click();
	await inspector.getByRole('switch', { name: 'Members', exact: true }).waitFor();
	const presetGraph = await snapshot();
	for (const declaration of ['load', 'direct_load']) {
		const trigger = child(presetGraph, presetGraph.nodes.find((node) => node.uuid === preset.uuid), declaration);
		await inspector.locator(`.parameter-inspector[data-node-id="${trigger.node_id}"] button.trigger:not(.icon-only)`).waitFor();
	}
	await chooseLoadMode(inspector, 'Set at %');
	await inspector.locator('.detail').filter({ hasText: 'Set at %' }).getByRole('spinbutton').waitFor();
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
	await chooseLoadMode(inspector, 'Inherit');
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

	stage = 'preview fills the value editor without changing history';
	await tab('Outliner').click();
	await row(outliner, source).getByRole('button', { name: source.meta.label, exact: true }).click();
	if (!(await manager.isVisible())) await tab('Presets').click();
	const previewButton = manager.getByRole('button', { name: 'Preview on hover' });
	assert.equal(await previewButton.getAttribute('aria-pressed'), 'true');
	await presetButton().hover();
	const preview = inspector.locator('.parameter-wrapper > .preset-preview-value.fill');
	await preview.waitFor();
	const size = await preview.evaluate((element) => {
		const outer = element.parentElement.getBoundingClientRect();
		const inner = element.getBoundingClientRect();
		return [Math.abs(outer.width - inner.width), Math.abs(outer.height - inner.height)];
	});
	assert(size.every((difference) => difference <= 2), JSON.stringify(size));
	await previewButton.hover();
	await preview.waitFor({ state: 'hidden' });

	stage = 'timed load, live progress and Undo';
	await intent({
		kind: 'invokeAppOperation', namespace: 'golden.presets', operation: 'edit',
		payload: { kind: 'setMemberOption', preset: null, member: member.uuid,
			option: { kind: 'recallMode' }, value: { Enum: 'end' } }
	});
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
	if (!(await manager.isVisible())) await tab('Presets').click();
	await row(presetList, preset).getByRole('button', { name: 'Load ' + preset.meta.label, exact: true }).click();
	await manager.getByRole('progressbar', { name: 'Transition progress' }).waitFor();
	await row(presetList, preset).locator('button[aria-current="true"]').waitFor();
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

	await manager.getByRole('button', { name: 'Direct Load ' + preset.meta.label, exact: true }).click();
	await wait(async () =>
		JSON.stringify((await snapshot()).nodes.find((node) => node.uuid === source.uuid)?.data.param.value) ===
		JSON.stringify(initialValue)
	);
	await intent({ kind: 'undo' });

	stage = 'add a group directly from the Presets panel';
	const addGroup = manager.locator('[title="Add preset group"] button');
	assert.equal(await addGroup.getAttribute('aria-expanded'), null);
	await addGroup.click();
	const addedGroup = await wait(async () =>
		(await snapshot()).nodes.find(
			(node) => node.node_type === 'preset_group' && node.uuid !== group.uuid
		)
	);
	await inspector.and(page.locator(`[data-inspected-uuid="${addedGroup.uuid}"]`)).waitFor();

	stage = 'create and execute a preset command from the Inspector';
	await inspector.getByRole('button', { name: 'Inspect parent node', exact: true }).click();
	await inspector.and(page.locator(`[data-inspected-uuid="${managers[0].uuid}"]`)).waitFor();
	await inspector.getByRole('button', { name: 'Add child item', exact: true }).first().click();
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
	const execute = child(commandGraph, command, 'trigger');
	await inspector.locator(`.parameter-inspector[data-node-id="${execute.node_id}"] button.trigger`).click();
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

	stage = 'save through Last Loaded and remove the member through the source menu';
	await tab('Outliner').click();
	const storedValue = (uuid = preset.uuid) => inspect({ kind: 'preset', preset: uuid, after: null, limit: 32 });
	await sourceMenu();
	await page.getByRole('menuitem', { name: 'Save to Preset', exact: true }).hover();
	await page.getByRole('menuitem', { name: 'Last Loaded', exact: true }).click();
	await wait(async () => (await storedValue()).rows[0]?.value.Enum === alternateValue.Enum);
	await tab('Presets').click();
	await row(presetList, preset).locator('[title="Add Preset"] button').click();
	const variation = await wait(async () => {
		const graph = await snapshot();
		const parent = graph.nodes.find((node) => node.uuid === preset.uuid);
		return graph.nodes.find(
			(node) => node.node_type === 'preset' && parent?.children?.includes(node.node_id)
		);
	});
	const variationRow = row(presetList, variation);
	await variationRow.getByRole('button', { name: variation.meta.label, exact: true }).click();
	assert.equal(await memberList.locator('.row.inherited').count(), 0);
	await memberList.getByRole('button', { name: 'Show inherited members' }).click();
	const inheritedRow = memberList.locator('.row.inherited');
	await inheritedRow.waitFor();
	await chooseLoadMode(inheritedRow, 'Set at %');
	const variationMode = inheritedRow.getByRole('button', { name: /^Load Mode for / });
	await wait(async () => (await variationMode.getAttribute('title'))?.includes('Set at %'));
	await memberList.getByRole('button', { name: 'Show all group members' }).click();
	await memberList.getByRole('button', { name: 'Show only this preset' }).click();
	assert.match(await variationMode.getAttribute('title'), /Set at %/);
	assert.equal((await storedValue(variation.uuid)).rows[0].origin.preset, preset.uuid);
	await tab('Outliner').click();
	await intent({
		kind: 'invokeAppOperation', namespace: 'golden.presets', operation: 'edit',
		payload: { kind: 'recall', preset: variation.uuid, mode: 'immediate', scope: { kind: 'all' } }
	});
	const outlinerSearch = page.locator('.outliner-panel').getByPlaceholder('Search...');
	await outlinerSearch.fill('preset');
	await row(outliner, variation).locator('button[aria-current="true"]').waitFor();
	await row(outliner, preset).waitFor();
	await row(outliner, preset).locator('button[aria-current="true"]').waitFor({ state: 'detached' });
	await outlinerSearch.clear();
	await sourceMenu();
	await page.getByRole('menuitem', { name: 'Remove from Preset', exact: true }).hover();
	await page.getByRole('menuitem', { name: 'Last Loaded', exact: true }).click();
	await wait(async () => (await storedValue(variation.uuid)).rows.length === 0);
	assert.equal((await storedValue()).localCount, 1);
	assert.equal((await inspect({ kind: 'forSource', source: source.uuid })).memberships.length, 1);
	await intent({ kind: 'undo' });
	assert.equal((await storedValue(variation.uuid)).rows.length, 1);
	await sourceMenu();
	await page.getByRole('menuitem', { name: 'Remove from Group', exact: true }).hover();
	await page.locator(`[data-menu-item-id="${group.uuid}"]`).click();
	await wait(async () => (await storedValue()).localCount === 0);
	await intent({ kind: 'undo' });
	assert.equal((await storedValue()).localCount, 1);
	assert.equal(
		(await inspect({ kind: 'forSource', source: source.uuid })).memberships[0].member,
		member.uuid
	);

	stage = 'remove all memberships and restore both groups with one Undo';
	const secondPresetRoot = child(await snapshot(), addedGroup, 'presets');
	await tab('Presets').click();
	await row(presetList, addedGroup).locator('[title="Add Preset"] button').click();
	const secondPreset = await wait(async () => {
		const graph = await snapshot();
		const parent = graph.nodes.find((node) => node.uuid === secondPresetRoot.uuid);
		return graph.nodes.find(
			(node) => node.node_type === 'preset' && parent?.children?.includes(node.node_id)
		);
	});
	await row(presetList, secondPreset).getByRole('button', { name: secondPreset.meta.label, exact: true }).click();
	await memberList.getByRole('button', { name: 'Add member', exact: true }).click();
	const picker = page.getByRole('dialog', { name: 'Add preset member' });
	await picker.getByRole('searchbox').fill(source.meta.label);
	await row(picker, source).getByRole('button', { name: source.meta.label, exact: true }).click();
	await wait(async () => (await storedValue(secondPreset.uuid)).localCount === 1);
	await tab('Outliner').click();
	await sourceMenu();
	await page.getByRole('menuitem', { name: 'Remove from All', exact: true }).click();
	await wait(async () => !(await inspect({ kind: 'forSource', source: source.uuid })).memberships.length);
	assert.equal((await storedValue()).localCount, 0);
	assert.equal((await storedValue(secondPreset.uuid)).localCount, 0);
	await intent({ kind: 'undo' });
	assert.equal((await inspect({ kind: 'forSource', source: source.uuid })).memberships.length, 2);
	assert.equal((await storedValue()).localCount, 1);
	assert.equal((await storedValue(secondPreset.uuid)).localCount, 1);

	stage = 'paint a numeric preview on the slider and its field';
	const opacity = initial.nodes.find((node) =>
		node.decl_id === 'parameters/opacity' && node.data.param?.value.Float === 1
	);
	assert(opacity);
	const { created_node: opacityPreset } = await intent({
		kind: 'createUserItem', parent: secondPresetRoot.node_id, node_type: 'preset',
		label: 'Opacity test', initial_params: []
	});
	const setFloat = (node, value) => intent({
		kind: 'setParam', node: node.node_id, value: { Float: value }, behaviour: 'Append'
	});
	const capturedOpacity = 0.251234;
	const roundedOpacity = 0.251;
	await setFloat(opacity, capturedOpacity);
	await intent({
		kind: 'invokeAppOperation', namespace: 'golden.presets', operation: 'edit',
		payload: { kind: 'saveSource', preset: opacityPreset.uuid, source: opacity.uuid, add_to_group: true }
	});
	await setFloat(opacity, 0.9);
	await tab('Presets').click();
	await row(presetList, addedGroup).getByRole('button', { name: addedGroup.meta.label, exact: true }).click();
	const opacityMode = memberList.getByRole('button', { name: 'Load Mode for Opacity', exact: true });
	assert.match(await opacityMode.getAttribute('title'), /Interpolate/);
	assert.deepEqual(await loadModeOptions(memberList, 'Opacity'), ['Interpolate', ...discreteModes]);
	const opacityFixtureRow = row(presetList, opacityPreset);
	await opacityFixtureRow.getByRole('button', { name: 'Opacity test', exact: true }).click();
	await wait(async () => (await opacityMode.getAttribute('title'))?.includes('Inherit'));
	assert.deepEqual(await loadModeOptions(memberList, 'Opacity'), ['Inherit', '|', 'Interpolate', ...discreteModes]);
	const dashboard = initial.nodes.find((node) => node.node_type === 'dashboard');
	const { created_node: dashboardPage } = await intent({
		kind: 'createUserItem', parent: dashboard.node_id, node_type: 'dashboard_page',
		label: 'Opacity preview', initial_params: []
	});
	await intent({ kind: 'createDashboardNodeWidget', parent: dashboardPage.node_id, target: opacity.node_id });
	await page.getByRole('button', { name: 'Add panel in this group' }).nth(2).click();
	await page.getByRole('menuitem', { name: 'General', exact: true }).hover();
	await page.getByRole('menuitem', { name: 'Dashboard', exact: true }).click();
	await tab('Presets').click();
	const opacityRow = row(presetList, opacityPreset);
	await opacityRow.getByRole('button', { name: 'Opacity test', exact: true }).hover();
	const painter = page.locator('.dashboard-node-widget-parameter-editor .number-property-container.previewing');
	await painter.waitFor();
	const previewSlider = painter.getByRole('slider');
	assert.equal(await previewSlider.getAttribute('aria-valuenow'), String(capturedOpacity));
	assert.equal((await previewSlider.locator('.slider-label').innerText()).trim(), 'Opacity test');
	assert.equal(Number(await painter.getByRole('spinbutton').inputValue()), roundedOpacity);
	assert.equal((await snapshot()).nodes.find((node) => node.uuid === opacity.uuid).data.param.value.Float, 0.9);
	await previewButton.hover();
	await painter.waitFor({ state: 'detached' });

	stage = 'round the Outliner preview of a numeric member';
	const showMembers = manager.getByRole('button', { name: 'Show members' });
	if ((await showMembers.getAttribute('aria-pressed')) === 'true') await showMembers.click();
	await memberList.waitFor({ state: 'hidden' });
	await page.locator('.dashboard-node-widget-parameter-editor').getByRole('slider').hover();
	await opacityRow
		.locator('.preset-preview-value')
		.getByText(String(roundedOpacity), { exact: true })
		.waitFor();
	await previewButton.hover();

	stage = 'keep the Matrix live value while its preset previews elsewhere';
	await page.getByRole('button', { name: 'Add panel in this group' }).nth(1).click();
	await page.getByRole('menuitem', { name: 'Presets', exact: true }).hover();
	await page.getByRole('menuitem', { name: 'Preset Matrix', exact: true }).click();
	const matrix = page.locator('section[aria-label="Preset Matrix"]');
	const opacityHeader = matrix.getByRole('columnheader', { name: 'Opacity test', exact: true });
	const liveOpacity = matrix.getByRole('group', { name: 'Live value for Opacity', exact: true });
	const liveSlider = liveOpacity.getByRole('slider');
	const liveInput = liveOpacity.getByRole('spinbutton');
	const opacityColumnIndex = await opacityHeader.getAttribute('aria-colindex');
	const storedOpacity = matrix
		.getByRole('row').filter({
			has: page.getByRole('group', { name: 'Live value for Opacity', exact: true })
		})
		.locator(`[role="gridcell"][aria-colindex="${opacityColumnIndex}"]`)
		.getByRole('spinbutton');
	await liveInput.waitFor();
	assert.equal(Number(await liveInput.inputValue()), 0.9);
	assert.equal(Number(await storedOpacity.inputValue()), roundedOpacity);
	await opacityHeader.hover();
	await painter.waitFor();
	assert.equal(Number(await painter.getByRole('spinbutton').inputValue()), roundedOpacity);
	assert.equal(Number(await liveInput.inputValue()), 0.9);
	assert.equal(Number(await liveSlider.getAttribute('aria-valuenow')), 0.9);
	assert.equal(await liveOpacity.locator('.previewing').count(), 0);
	assert((await storedOpacity.boundingBox()).width < (await liveInput.boundingBox()).width);
	assert((await opacityHeader.boundingBox()).width >= 175);
	await matrix.screenshot({ path: path.join(directory, 'preset-matrix-live-values.png') });

	stage = 'name the hovered preset when its slider value is inherited';
	await intent({
		kind: 'createUserItem', parent: opacityPreset.node_id, node_type: 'preset',
		label: 'Opacity variation', initial_params: []
	});
	await matrix.getByRole('columnheader', { name: 'Opacity variation', exact: true }).hover();
	await painter.locator('.slider.inherited-preview').getByText('Opacity variation', { exact: true }).waitFor();
	assert.equal(await previewSlider.getAttribute('aria-valuenow'), String(capturedOpacity));
	assert.equal(Number(await painter.getByRole('spinbutton').inputValue()), roundedOpacity);
	await previewButton.hover();
	await painter.waitFor({ state: 'detached' });

	stage = 'distinguish concurrent progress and move the current marker on load';
	const timingGraph = await snapshot();
	const secondDuration = child(timingGraph, child(timingGraph, addedGroup, 'transition'), 'duration');
	await setFloat(duration, 5);
	await setFloat(secondDuration, 5);
	await intent({ kind: 'setParam', node: source.node_id, value: initialValue, behaviour: 'Append' });
	await row(presetList, preset).getByRole('button', { name: 'Load ' + preset.meta.label, exact: true }).click();
	const firstRow = row(presetList, preset);
	const firstProgress = firstRow.getByRole('progressbar', { name: 'Transition progress' });
	const opacityProgress = opacityRow.getByRole('progressbar', { name: 'Transition progress' });
	await firstProgress.and(firstRow.locator('.latest')).waitFor();
	await manager.getByRole('button', { name: 'Load Opacity test', exact: true }).click();
	await opacityProgress.and(opacityRow.locator('.latest')).waitFor();
	await opacityRow.locator('[aria-current=true]').waitFor();
	await firstProgress.and(firstRow.locator(':not(.latest)')).waitFor();
	assert.equal(
		await firstProgress.evaluate((element) => getComputedStyle(element).getPropertyValue('--load-color').trim()),
		'#75bafe'
	);
	const pink = await opacityProgress.evaluate((element) => {
		const style = getComputedStyle(element);
		return ['--load-color', '--gc-color-accent'].map((property) => style.getPropertyValue(property).trim());
	});
	assert.equal(pink[0], pink[1]);

	stage = 'save, new and reload retain preset and command identities';
	const document = path.join(directory, 'Preset authoring.mapgyver');
	assert((await post('project-save', { path: document })).ok);
	assert((await post('project-new', {})).ok);
	assert(!(await snapshot()).nodes.some((node) => node.uuid === command.uuid));
	await post('project-load', { path: document });
	const restored = await snapshot();
	for (const item of [managers[0], group, memberFolder, nestedFolder, member, preset, variation, command, secondPreset]) {
		assert(
			restored.nodes.some((node) => node.uuid === item.uuid),
			`Missing restored ${item.node_type}`
		);
	}
	const restoredFolder = restored.nodes.find((node) => node.uuid === memberFolder.uuid);
	const restoredNested = restored.nodes.find((node) => node.uuid === nestedFolder.uuid);
	const restoredMember = restored.nodes.find((node) => node.uuid === member.uuid);
	assert(restoredFolder.children.includes(restoredNested.node_id));
	assert.equal(restoredFolder.meta.label, 'Look controls');
	assert.deepEqual(restoredFolder.meta.presentation.color, folderColor);
	assert.equal(restoredNested.meta.label, 'Rendering');
	assert(restoredNested.children.includes(restoredMember.node_id));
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
				nestedMemberFolders: true,
				preset: preset.uuid,
				command: command.uuid,
				source: source.uuid
			},
			null,
			2
		)
	);
	console.log(
		'Bundled preset authoring, node menus, full-width preview, command execution, and Save/New/Load passed.'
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
