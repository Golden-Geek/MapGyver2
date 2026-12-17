import assert from 'node:assert/strict';
import { mkdir, writeFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import path from 'node:path';
import { openInitialScreenHeadless } from '../headless/initial-screen-host.mjs';

const { chromium } = createRequire(import.meta.url)('playwright-core');
const directory = path.resolve(process.argv[2]);
assert(process.env.MAPGYVER_TEST_BINARY, 'Set MAPGYVER_TEST_BINARY to the MapGyver executable.');
await mkdir(path.dirname(directory), { recursive: true });
await mkdir(directory);
const host = await openInitialScreenHeadless(directory, { frontend: true });
let browser;
let page;
let token;
let stage = 'fixture';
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
const operation = (operation, payload) =>
	intent({ kind: 'invokeAppOperation', namespace: 'golden.presets', operation, payload });

async function intent(edit) {
	const ack = await post('intent', edit);
	assert(ack.success, JSON.stringify(ack));
	return ack;
}

async function preset(parent, label) {
	const ack = await intent({
		kind: 'createUserItem',
		parent,
		node_type: 'preset',
		label,
		initial_params: []
	});
	return ack.created_node;
}

try {
	token = (await post('session', {})).token;
	const initial = await snapshot();
	const quality = initial.nodes.find(
		(node) => node.node_type === 'mapgyver.project.render_quality'
	);
	const source = initial.nodes.find(
		(node) => quality.children.includes(node.node_id) && node.decl_id === 'color_precision'
	);
	const capturedValue = source.data.param.value;
	const alternateValue = { Enum: 'Economy (8-bit)' };
	assert.notDeepEqual(capturedValue, alternateValue);
	const dashboard = initial.nodes.find((node) => node.node_type === 'dashboard');
	assert(dashboard);
	const dashboardPage = await intent({
		kind: 'createUserItem',
		parent: dashboard.node_id,
		node_type: 'dashboard_page',
		label: 'Preview controls',
		initial_params: []
	});
	await intent({
		kind: 'createDashboardNodeWidget',
		parent: dashboardPage.created_node.node_id,
		target: source.node_id
	});
	const added = await operation('edit', {
		kind: 'addMember',
		source: source.uuid,
		destination: { kind: 'newGroup', label: 'Matrix test' }
	});
	const { membership } = added.result.value;
	const scopedSlot = { member: membership.member, target: { node: source.uuid, aspect: null } };
	await intent({
		kind: 'invokeAppOperation',
		namespace: 'mapgyver.media',
		operation: 'edit',
		payload: { kind: 'CreateMedia', media_kind: 'SolidColor', label: 'Preset color source' }
	});
	await intent({
		kind: 'invokeAppOperation',
		namespace: 'mapgyver.media',
		operation: 'edit',
		payload: { kind: 'CreateMedia', media_kind: 'ParticleSystem', label: 'Preset vector source' }
	});
	const graph = await snapshot();
	const colorSource = graph.nodes.find(
		(node) =>
			node.decl_id === 'parameters/rgba' &&
			node.data.kind === 'parameter' &&
			Object.hasOwn(node.data.param.value, 'Color')
	);
	assert(colorSource);
	const group = graph.nodes.find((node) => node.uuid === membership.group);
	const colorMember = await operation('edit', {
		kind: 'addMember',
		source: colorSource.uuid,
		destination: { kind: 'existingGroup', group: group.uuid }
	});
	const colorSlot = {
		member: colorMember.result.value.membership.member,
		target: { node: colorSource.uuid, aspect: null }
	};
	const vec2 = initial.nodes.find((node) =>
		node.data.kind === 'parameter' && !node.data.param.read_only &&
		Object.hasOwn(node.data.param.value, 'Vec2')
	);
	const vec3 = graph.nodes.find((node) =>
		node.decl_id?.endsWith('/mesh_rotation') && node.data.kind === 'parameter' &&
		Object.hasOwn(node.data.param.value, 'Vec3')
	);
	assert(vec2 && vec3, 'Expected editable 2D and 3D parameters');
	const vectorSlots = [];
	for (const vector of [vec2, vec3]) {
		const added = await operation('edit', {
			kind: 'addMember',
			source: vector.uuid,
			destination: { kind: 'existingGroup', group: group.uuid }
		});
		vectorSlots.push({
			member: added.result.value.membership.member,
			target: { node: vector.uuid, aspect: null }
		});
	}
	const folder = graph.nodes.find(
		(node) => group.children.includes(node.node_id) && node.decl_id === 'presets'
	);
	const base = await preset(folder.node_id, 'Scene base');
	const childPreset = await preset(base.node_id, 'Scene variation');
	for (let index = 1; index <= 36; index++) await preset(folder.node_id, `Scene ${index}`);
	let rowCount = 4;
	for (const node of initial.nodes) {
		if (rowCount >= 58) break;
		if (
			node.uuid === source.uuid ||
			node.uuid === vec2.uuid ||
			node.data.kind !== 'parameter' ||
			node.data.param.read_only ||
			Object.hasOwn(node.data.param.value, 'Trigger')
		)
			continue;
		const eligible = await operation('inspect', { kind: 'forSource', source: node.uuid });
		if (!eligible.result.value.eligible) continue;
		await operation('edit', {
			kind: 'addMember',
			source: node.uuid,
			destination: { kind: 'existingGroup', group: group.uuid }
		});
		rowCount++;
	}
	assert(rowCount >= 24, `Expected a vertically scrollable Matrix, got ${rowCount} members`);
	await operation('edit', {
		kind: 'capture',
		preset: base.uuid,
		mode: { kind: 'manualSelection', members: [], slots: [scopedSlot, colorSlot, ...vectorSlots] }
	});
	await operation('edit', { kind: 'recall', preset: base.uuid, mode: 'immediate', scope: { kind: 'all' } });
	await intent({
		kind: 'setParam',
		node: source.node_id,
		value: alternateValue,
		behaviour: 'Append'
	});

	browser = await chromium.launch({
		headless: true,
		...(process.env.GOLDEN_UI_BROWSER_PATH
			? { executablePath: process.env.GOLDEN_UI_BROWSER_PATH }
			: { channel: process.platform === 'win32' ? 'msedge' : undefined })
	});
	page = await browser.newPage({ viewport: { width: 1680, height: 900 } });
	page.setDefaultTimeout(8000);
	page.on('pageerror', (error) => errors.push(String(error)));
	await page.goto(host.base, { waitUntil: 'networkidle' });
	const addPanel = page.getByRole('button', { name: 'Add panel in this group' });
	await addPanel.first().click();
	await page.getByRole('menuitem', { name: 'Edition / Inspection', exact: true }).hover();
	await page.getByRole('menuitem', { name: 'Outliner', exact: true }).click();
	const outliner = page.getByRole('tree', { name: 'Project tree' });
	await page.locator('.outliner-panel').getByPlaceholder('Search...').fill(source.meta.label);
	await outliner
		.locator(`.outliner-item-content[data-node-id="${source.node_id}"]`)
		.getByRole('button', { name: source.meta.label, exact: true })
		.click();
	const field = page.locator(`.inspector .parameter-inspector[data-node-id="${source.node_id}"]`);
	await field.waitFor();
	await addPanel.nth(1).click();
	await page.getByRole('menuitem', { name: 'Presets', exact: true }).hover();
	await page.getByRole('menuitem', { name: 'Preset Matrix', exact: true }).click();
	await addPanel.first().click();
	await page.getByRole('menuitem', { name: 'General', exact: true }).hover();
	await page.getByRole('menuitem', { name: 'Dashboard', exact: true }).click();
	const widget = page.locator('.dashboard-node-widget-parameter-editor');
	await widget.waitFor();
	const panel = page.getByRole('region', { name: 'Preset Matrix', exact: true });
	const grid = panel.getByRole('grid', { name: 'Preset cells' });
	const cell = (row, column) =>
		grid.locator(`[aria-rowindex="${row}"] [role="gridcell"][aria-colindex="${column}"]`);
	const variation = grid.getByRole('columnheader', { name: 'Scene variation' });
	const baseHeader = grid.getByRole('columnheader', { name: 'Scene base', exact: true });
	await baseHeader.and(grid.locator('[aria-current=true]')).waitFor();
	const meters = await grid.evaluate((element) => ({
		rows: element.getAttribute('aria-rowcount'),
		columns: element.getAttribute('aria-colcount')
	}));
	assert.equal(Number(meters.rows), rowCount + 1);
	assert.equal(Number(meters.columns), 39);

	stage = 'preview in controls and the Presets panel without covering Matrix headers';
	const historyBeforePreview = (await snapshot()).history;
	assert.equal(await panel.getByRole('combobox', { name: 'Group', exact: true }).count(), 0);
	await variation.hover();
	const incoming = field.locator('.preset-preview-value.inherited');
	const dashboardIncoming = widget.locator('.preset-preview-value.inherited');
	await incoming.getByText(capturedValue.Enum).waitFor();
	await dashboardIncoming.getByText(capturedValue.Enum).waitFor();
	assert.match(await incoming.getAttribute('title'), /Inherited from Scene base/);
	await field.hover();
	await incoming.waitFor({ state: 'hidden' });
	await dashboardIncoming.waitFor({ state: 'hidden' });
	await addPanel.first().click();
	await page.getByRole('menuitem', { name: 'Presets', exact: true }).hover();
	await page.getByRole('menuitem', { name: 'Preset', exact: true }).click();
	const manager = page.getByRole('region', { name: 'Presets', exact: true });
	const savedPreview = manager.locator('.preset-preview-value.inherited').getByText(capturedValue.Enum);
	const headerPreviews = grid.getByRole('columnheader').locator('.preset-preview-value');
	await field.hover();
	await savedPreview.waitFor();
	assert.equal(await headerPreviews.count(), 0);
	await page.getByRole('tab').filter({ hasText: /^Preset Matrix$/ }).hover();
	await savedPreview.waitFor({ state: 'hidden' });
	await grid.getByRole('rowheader', { name: source.meta.label, exact: true }).getByText(source.meta.label).hover();
	await savedPreview.waitFor();
	assert.equal(await headerPreviews.count(), 0);
	await page.getByRole('tab').filter({ hasText: /^Preset Matrix$/ }).hover();
	await savedPreview.waitFor({ state: 'hidden' });
	const afterPreview = await snapshot();
	assert.deepEqual(afterPreview.history, historyBeforePreview);
	assert.deepEqual(
		afterPreview.nodes.find((node) => node.uuid === source.uuid).data.param.value,
		alternateValue
	);

	stage = 'edit the stored cell and verify isolated authoring';
	const selected = cell(2, 3);
	await selected.locator('.inherited').waitFor();
	const editor = selected.getByRole('combobox');
	assert.equal(await editor.isDisabled(), true);
	await selected.getByRole('button', { name: 'Override inherited value' }).click();
	await editor.selectOption(alternateValue.Enum);
	assert.deepEqual(
		(await snapshot()).nodes.find((node) => node.uuid === source.uuid).data.param.value,
		alternateValue
	);
	const menuAction = async (label) => {
		await selected.locator('.matrix-cell').click({ button: 'right' });
		await page.getByRole('menuitem', { name: label, exact: true }).click();
	};
	await menuAction('Exclude');
	await selected.getByText('Excluded', { exact: true }).waitFor();
	await menuAction('Restore inheritance');
	await selected.locator('.inherited').waitFor();
	await menuAction('Set');
	await field.getByRole('combobox').locator('option:checked').filter({ hasText: capturedValue.Enum })
		.waitFor({ state: 'attached' });
	await menuAction('Save');
	await selected.getByRole('combobox').selectOption(capturedValue.Enum);
	await menuAction('Restore inheritance');
	await selected.locator('.inherited').waitFor();

	stage = 'edit a stored color above the frozen headers without changing the grid layout';
	const colorCell = grid
		.getByRole('row')
		.filter({ has: page.getByRole('rowheader', { name: colorSource.meta.label, exact: true }) })
		.locator('[aria-colindex="2"]');
	const swatch = colorCell.getByRole('button', { name: 'Open color picker' });
	await swatch.waitFor();
	const cellBounds = await colorCell.boundingBox();
	await swatch.click();
	const picker = page.getByRole('dialog', { name: 'Color picker', exact: true });
	await picker.waitFor();
	assert(await picker.evaluate((element) => element.matches(':popover-open')));
	assert.equal(
		await picker.evaluate((element) => getComputedStyle(element, '::backdrop').backgroundColor),
		'rgba(0, 0, 0, 0)'
	);
	await picker.evaluate((element) =>
		Promise.all(element.getAnimations().map((animation) => animation.finished))
	);
	assert.deepEqual(await colorCell.boundingBox(), cellBounds);
	const bounds = await picker.boundingBox();
	const anchor = await swatch.boundingBox();
	const viewport = page.viewportSize();
	assert(bounds && anchor && viewport);
	assert(bounds.x >= 0 && bounds.x + bounds.width <= viewport.width);
	assert(bounds.y >= 0 && bounds.y + bounds.height <= viewport.height);
	assert(bounds.x < anchor.x + anchor.width && bounds.x + bounds.width > anchor.x);
	const distance = Math.max(bounds.y - anchor.y - anchor.height, anchor.y - bounds.y - bounds.height);
	assert(distance >= 0 && distance <= 12, 'Picker opens just above or below the swatch');
	await picker.getByLabel('Hex color').fill('ff0000');
	await page.keyboard.press('Escape');
	await page.locator('.cp-dialog').waitFor({ state: 'detached' });
	assert(await swatch.evaluate((element) => element === document.activeElement));
	await swatch.click();
	assert.equal(await picker.getByLabel('Hex color').inputValue(), 'ff0000');
	assert.equal(await selected.getAttribute('aria-selected'), 'false');
	await selected.locator('.matrix-cell').click();
	assert.equal(await selected.getAttribute('aria-selected'), 'true');
	await page.locator('.cp-dialog').waitFor({ state: 'detached' });
	assert.deepEqual(
		(await snapshot()).nodes.find((node) => node.uuid === colorSource.uuid).data.param.value,
		colorSource.data.param.value
	);

	stage = 'fit the live, local and inherited vector editors within their rows';
	const assertVectorRows = async (live) => {
		await page.waitForFunction((live) => {
			const grid = document.querySelector('[aria-label="Preset cells"]');
			const row = (index) => grid.querySelector(`[role="row"][aria-rowindex="${index}"]`);
			for (const [index, dimensions] of [[4, 2], [5, 3]]) {
				const current = row(index);
				const bounds = current?.getBoundingClientRect();
				const next = row(index + 1)?.getBoundingClientRect();
				if (!bounds || !next || bounds.bottom > next.top) return false;
				const editors = current.querySelectorAll(
					'.live-value .multi-number-editor, [aria-colindex="2"] .multi-number-editor, [aria-colindex="3"] .multi-number-editor'
				);
				if (editors.length !== (live ? 3 : 2)) return false;
				for (const editor of editors) {
					const card = editor.closest('.live-value, .matrix-cell').getBoundingClientRect();
					const fields = editor.querySelectorAll('.single-number-editor');
					if (fields.length !== dimensions) return false;
					for (const field of fields) {
						const fieldBounds = field.getBoundingClientRect();
						if (fieldBounds.top < card.top || fieldBounds.bottom > card.bottom) return false;
					}
				}
			}
			return row(5).getBoundingClientRect().height > row(4).getBoundingClientRect().height;
		}, live);
	};
	await assertVectorRows(true);
	await grid.getByRole('button', { name: 'Hide live values' }).click();
	await assertVectorRows(false);
	await grid.getByRole('button', { name: 'Show live values' }).click();
	await assertVectorRows(true);

	stage = 'keep direct parameter members on a single row';
	assert.equal(await grid.getByRole('button', { name: `Expand ${source.meta.label}` }).count(), 0);
	assert.equal(await grid.getByRole('rowheader', { name: source.meta.label, exact: true }).count(), 1);
	assert.equal(Number(await grid.getAttribute('aria-rowcount')), rowCount + 1);

	stage = 'virtualize both axes and navigate with the keyboard';
	const first = await grid.getByRole('gridcell').count();
	assert(first < (rowCount * 38) / 3, `Mounted too many cells at the origin: ${first}`);
	await grid.focus();
	await grid.press('Control+End');
	const last = cell(rowCount + 1, 39);
	await last.waitFor();
	await last.getByRole('button', { name: 'Save current value' }).waitFor();
	assert.equal(await grid.getAttribute('aria-activedescendant'), await last.getAttribute('id'));
	await cell(2, 2).waitFor({ state: 'detached' });
	const far = await grid.getByRole('gridcell').count();
	assert(far < (rowCount * 38) / 3, `Mounted too many cells at the end: ${far}`);

	stage = 'follow the last loaded preset column';
	await grid.press('Control+Home');
	await operation('edit', { kind: 'recall', preset: base.uuid, mode: 'immediate', scope: { kind: 'all' } });
	await baseHeader.and(grid.locator('[aria-current=true]')).waitFor();
	await operation('edit', { kind: 'recall', preset: childPreset.uuid, mode: 'immediate', scope: { kind: 'all' } });
	await variation.and(grid.locator('[aria-current=true]')).waitFor();
	assert.equal(await baseHeader.getAttribute('aria-current'), null);
	assert(await cell(2, 3).locator('.matrix-cell.last-loaded').isVisible());

	stage = 'follow the last selected preset group and lock the panel';
	const second = await operation('edit', {
		kind: 'addMember',
		source: source.uuid,
		destination: { kind: 'newGroup', label: 'Second Matrix group' }
	});
	const secondGraph = await snapshot();
	const secondGroup = secondGraph.nodes.find((node) => node.uuid === second.result.value.membership.group);
	const secondFolder = secondGraph.nodes.find(
		(node) => secondGroup.children.includes(node.node_id) && node.decl_id === 'presets'
	);
	await preset(secondFolder.node_id, 'Second Matrix preset');
	const matrixTab = page.getByRole('tab').filter({ hasText: /^Preset Matrix$/ });
	await matrixTab.getByRole('button', { name: 'Lock panel content', exact: true }).click();
	const search = manager.getByRole('searchbox');
	await search.fill(secondGroup.meta.label);
	await manager.getByRole('button', { name: secondGroup.meta.label, exact: true }).click();
	assert.equal(await grid.getAttribute('aria-colcount'), '39');
	await matrixTab.getByRole('button', { name: 'Unlock panel content', exact: true }).click();
	await grid.getByRole('columnheader', { name: 'Second Matrix preset' }).waitFor();
	await search.fill(group.meta.label);
	await manager.getByRole('button', { name: group.meta.label, exact: true }).click();
	await grid.getByRole('columnheader', { name: 'Scene base' }).waitFor();

	stage = 'drag Matrix members and folders into nested folders and show folder colors';
	const memberRoot = (await snapshot()).nodes.find(
		(node) => group.children.includes(node.node_id) && node.decl_id === 'members'
	);
	async function createFolder(parent, label) {
		const ack = await intent({ kind: 'createUserItem', parent, node_type: 'folder', label, initial_params: [] });
		return ack.created_node;
	}
	const controlsFolder = await createFolder(memberRoot.node_id, 'Controls');
	const renderingFolder = await createFolder(memberRoot.node_id, 'Rendering');
	const memberGraph = await snapshot();
	const memberNode = memberGraph.nodes.find((node) => node.uuid === membership.member);
	const controlsPresentation = memberGraph.nodes.find((node) => node.node_id === controlsFolder.node_id).meta.presentation;
	await intent({ kind: 'moveNode', node: controlsFolder.node_id, new_parent: memberRoot.node_id });
	await intent({
		kind: 'moveNode', node: renderingFolder.node_id, new_parent: memberRoot.node_id,
		new_prev_sibling: controlsFolder.node_id
	});
	const controlsHeader = grid.getByRole('rowheader', { name: 'Controls', exact: true });
	const renderingHeader = grid.getByRole('rowheader', { name: 'Rendering', exact: true });
	const sourceHeader = grid.getByRole('rowheader', { name: source.meta.label, exact: true });
	const rowFor = (name) => grid.getByRole('row').filter({ has: page.getByRole('rowheader', { name, exact: true }) });
	await controlsHeader.waitFor();
	const draggable = (header) => header.locator('[draggable=true]');
	async function dragToRow(source, target) {
		const box = await target.boundingBox();
		await draggable(source).dragTo(target, { targetPosition: { x: 25, y: box.height / 2 } });
	}
	await dragToRow(renderingHeader, controlsHeader);
	await controlsHeader.getByRole('button', { name: 'Collapse Controls', exact: true }).waitFor();
	await dragToRow(sourceHeader, renderingHeader);
	await renderingHeader.getByRole('button', { name: 'Collapse Rendering', exact: true }).waitFor();
	const movedGraph = await snapshot();
	const controlsChildren = movedGraph.nodes.find((node) => node.node_id === controlsFolder.node_id).children;
	const renderingChildren = movedGraph.nodes.find((node) => node.node_id === renderingFolder.node_id).children;
	assert(controlsChildren.includes(renderingFolder.node_id));
	assert(renderingChildren.includes(memberNode.node_id));
	const neutralBand = await controlsHeader.evaluate((element) => getComputedStyle(element).backgroundColor);
	await intent({
		kind: 'patchMeta', node: controlsFolder.node_id,
		patch: {
			presentation: { ...controlsPresentation, color: { r: 0.22, g: 0.65, b: 0.88, a: 1 } }
		}
	});
	await controlsHeader.and(grid.locator('[style*="--folder-color"]')).waitFor();
	assert.notEqual(await controlsHeader.evaluate((element) => getComputedStyle(element).backgroundColor), neutralBand);
	assert.equal(await renderingHeader.evaluate((element) => getComputedStyle(element).backgroundColor), neutralBand);
	assert.equal(await rowFor('Controls').getAttribute('aria-rowindex'), '2');
	assert.equal(await rowFor('Rendering').getAttribute('aria-rowindex'), '3');
	assert.equal(await rowFor(source.meta.label).getAttribute('aria-rowindex'), '4');
	assert.equal(await rowFor('Controls').getByRole('gridcell').count(), 0);
	assert.equal(await rowFor('Rendering').getByRole('gridcell').count(), 0);
	await cell(4, 3).locator('.inherited').waitFor();
	assert.equal(await cell(4, 3).getByRole('combobox').inputValue(), capturedValue.Enum);
	const folderFrames = grid.locator('.folder-frame');
	assert.equal(await folderFrames.count(), 2);
	const outerFrame = await folderFrames.nth(0).boundingBox();
	const innerFrame = await folderFrames.nth(1).boundingBox();
	const childBox = await sourceHeader.boundingBox();
	assert(outerFrame.x < innerFrame.x && outerFrame.y < innerFrame.y);
	assert(outerFrame.x + outerFrame.width > innerFrame.x + innerFrame.width);
	assert(innerFrame.y + innerFrame.height >= childBox.y + childBox.height - 2);
	assert(outerFrame.y + outerFrame.height >= innerFrame.y + innerFrame.height);

	const collapse = controlsHeader.getByRole('button', { name: 'Collapse Controls', exact: true });
	await collapse.hover();
	await page.mouse.down();
	assert.equal(await controlsHeader.evaluate((element) => getComputedStyle(element).boxShadow), 'none');
	await page.mouse.move(outerFrame.x + 40, outerFrame.y + 10);
	await page.mouse.up();

	async function sampleFolderHeight(button) {
		return button.evaluate(async (element) => {
			const frame = element.closest('.canvas').querySelector('.folder-frame');
			const heights = [frame.getBoundingClientRect().height];
			const start = performance.now();
			element.click();
			while (performance.now() - start < 230) {
				await new Promise(requestAnimationFrame);
				heights.push(frame.getBoundingClientRect().height);
			}
			return heights;
		});
	}
	const closing = await sampleFolderHeight(collapse);
	const folded = closing.at(-1);
	assert(closing.some((height) => height < closing[0] - 1 && height > folded + 1));
	await renderingHeader.waitFor({ state: 'detached' });
	await sourceHeader.waitFor({ state: 'detached' });
	const expand = controlsHeader.getByRole('button', { name: 'Expand Controls', exact: true });
	const opening = await sampleFolderHeight(expand);
	assert.equal(opening.at(-1), closing[0]);
	assert(opening.some((height) => height > folded + 1 && height < opening.at(-1) - 1));
	await renderingHeader.waitFor();
	await cell(4, 3).locator('.inherited').waitFor();
	await page.emulateMedia({ reducedMotion: 'reduce' });
	await grid.press('Enter');
	await renderingHeader.waitFor({ state: 'detached' });
	await grid.press('Enter');
	await renderingHeader.waitFor();

	stage = 'drag a member out of its folder and undo the move';
	const rootHeader = grid.locator('.corner');
	await draggable(sourceHeader).dragTo(rootHeader, { targetPosition: { x: 24, y: 16 } });
	await sourceHeader.waitFor({ state: 'detached' });
	assert((await snapshot()).nodes.find((node) => node.node_id === memberRoot.node_id).children.includes(memberNode.node_id));
	await intent({ kind: 'undo' });
	await sourceHeader.waitFor();
	assert((await snapshot()).nodes.find((node) => node.node_id === renderingFolder.node_id).children.includes(memberNode.node_id));

	stage = 'reorder and nest preset columns, then drag one back to the root';
	const sceneOne = grid.getByRole('columnheader', { name: 'Scene 1', exact: true });
	const sceneTwo = grid.getByRole('columnheader', { name: 'Scene 2', exact: true });
	const sceneOneId = Number(await sceneOne.getAttribute('data-node-id'));
	const sceneTwoId = Number(await sceneTwo.getAttribute('data-node-id'));
	const sceneOneBox = await sceneOne.boundingBox();
	await draggable(sceneTwo).dragTo(sceneOne, { targetPosition: { x: 5, y: sceneOneBox.height / 2 } });
	await page.waitForFunction(([one, two]) => {
		const column = (id) => document.querySelector(`.column-header[data-node-id="${id}"]`);
		return Number(column(two)?.getAttribute('aria-colindex')) < Number(column(one)?.getAttribute('aria-colindex'));
	}, [sceneOneId, sceneTwoId]);
	await draggable(sceneTwo).dragTo(sceneOne);
	await sceneTwo.and(grid.locator('[aria-describedby]')).waitFor();
	assert((await snapshot()).nodes.find((node) => node.node_id === sceneOneId).children.includes(sceneTwoId));
	await draggable(sceneTwo).dragTo(rootHeader, { targetPosition: { x: 24, y: 16 } });
	await sceneTwo.waitFor({ state: 'detached' });
	assert((await snapshot()).nodes.find((node) => node.node_id === folder.node_id).children.includes(sceneTwoId));

	stage = 'drag Inspector parameters and nodes into presets';
	const presetManager = (await snapshot()).nodes.find((node) => node.node_type === 'preset_manager');
	const inspectorGroup = (await intent({
		kind: 'createUserItem', parent: presetManager.node_id, node_type: 'preset_group',
		label: 'Inspector drops', initial_params: []
	})).created_node;
	const inspectorGraph = await snapshot();
	const inspectorGroupChildren = inspectorGraph.nodes.find((node) => node.node_id === inspectorGroup.node_id).children;
	const inspectorPresets = inspectorGraph.nodes.find((node) =>
		inspectorGroupChildren.includes(node.node_id) && node.decl_id === 'presets'
	);
	const inspectorPreset = await preset(inspectorPresets.node_id, 'Inspector capture');
	await search.fill('Inspector drops');
	await manager.getByRole('button', { name: 'Inspector drops', exact: true }).click();
	const inspectorCapture = grid.getByRole('columnheader', { name: 'Inspector capture', exact: true });
	await inspectorCapture.waitFor();
	assert.equal(await grid.getByRole('rowheader').count(), 0);

	async function inspectOutlinerNode(node) {
		await page.getByRole('tab').filter({ hasText: /^Outliner$/ }).click();
		await page.locator('.outliner-panel').getByPlaceholder('Search...').fill(node.meta.label);
		await outliner.locator(`.outliner-item-content[data-node-id="${node.node_id}"]`)
			.getByRole('button', { name: node.meta.label, exact: true }).click();
	}
	const liveSource = (await snapshot()).nodes.find((node) => node.uuid === source.uuid);
	await inspectOutlinerNode(liveSource);
	await field.locator('[draggable=true]').dragTo(inspectorCapture);
	await sourceHeader.waitFor();
	const parameterCapture = (await operation('inspect', {
		kind: 'preset', preset: inspectorPreset.uuid, after: null, limit: 32
	})).result.value;
	assert.equal(parameterCapture.localCount, 1);
	assert.equal(parameterCapture.rows[0].target.node, source.uuid);
	assert.deepEqual(parameterCapture.rows[0].value, liveSource.data.param.value);

	await intent({
		kind: 'invokeAppOperation', namespace: 'mapgyver.media', operation: 'edit',
		payload: { kind: 'CreateMedia', media_kind: 'Video', label: 'Inspector preset video' }
	});
	const video = (await snapshot()).nodes.find((node) => node.meta.label === 'Inspector preset video');
	await inspectOutlinerNode(video);
	const videoTitle = page.locator(`.inspector[data-inspected-uuid="${video.uuid}"] .inspector-header .title-text[draggable=true]`);
	await videoTitle.dragTo(rootHeader, { targetPosition: { x: 24, y: 16 } });
	await grid.getByRole('rowheader', { name: video.meta.label, exact: true }).waitFor();
	const membershipOnly = (await operation('inspect', {
		kind: 'preset', preset: inspectorPreset.uuid, after: null, limit: 32
	})).result.value;
	assert.equal(membershipOnly.localCount, 1);
	const videoMembership = (await operation('inspect', {
		kind: 'forSource', source: video.uuid
	})).result.value.memberships.find((item) => item.group === inspectorGroup.uuid);
	assert(videoMembership);
	await videoTitle.dragTo(inspectorCapture);
	await rowFor(video.meta.label).getByText(/^\d+ values?$/).waitFor();
	const videoCapture = (await operation('inspect', {
		kind: 'preset', preset: inspectorPreset.uuid, after: null, limit: 32
	})).result.value;
	assert(videoCapture.rows.some((item) => item.origin.member === videoMembership.member));
	assert.equal((await operation('inspect', {
		kind: 'forSource', source: video.uuid
	})).result.value.memberships.filter((item) => item.group === inspectorGroup.uuid).length, 1);

	stage = 'clear Matrix data on project replacement';
	await post('project-new', {});
	await panel.getByText('Add members and presets to a group to view its Matrix.').waitFor();
	assert.equal(await panel.getByRole('gridcell').count(), 0);
	assert.deepEqual(errors, []);
	await writeFile(
		path.join(directory, 'preset-matrix.json'),
		JSON.stringify(
			{
				passed: true,
				rows: rowCount,
				columns: 38,
				colorPickerOutsideClick: true,
				variableRowHeights: true,
				nestedMemberFolders: true,
				originMounted: first,
				endMounted: far
			},
			null,
			2
		)
	);
	console.log(
		`Bundled preset preview and Matrix passed with ${rowCount} rows, 38 columns and ${first}/${far} mounted cells.`
	);
} catch (error) {
	await page
		?.screenshot({ path: path.join(directory, 'preset-matrix-failure.png') })
		.catch(() => {});
	throw new Error(`${stage}\n${host.log()}`, { cause: error });
} finally {
	await browser?.close();
	await host.close();
}
