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
	await page.getByRole('menuitem', { name: 'Preset Matrix', exact: true }).click();
	await addPanel.first().click();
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
	await page.getByRole('menuitem', { name: 'Presets', exact: true }).click();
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

	stage = 'group Matrix members in their authored nested folders';
	const memberRoot = (await snapshot()).nodes.find(
		(node) => group.children.includes(node.node_id) && node.decl_id === 'members'
	);
	async function createFolder(parent, label) {
		const ack = await intent({ kind: 'createUserItem', parent, node_type: 'folder', label, initial_params: [] });
		return ack.created_node;
	}
	const controlsFolder = await createFolder(memberRoot.node_id, 'Controls');
	const renderingFolder = await createFolder(controlsFolder.node_id, 'Rendering');
	const memberNode = (await snapshot()).nodes.find((node) => node.uuid === membership.member);
	await intent({ kind: 'moveNode', node: memberNode.node_id, new_parent: renderingFolder.node_id });
	await intent({ kind: 'moveNode', node: controlsFolder.node_id, new_parent: memberRoot.node_id });
	const controlsHeader = grid.getByRole('rowheader', { name: 'Controls', exact: true });
	const renderingHeader = grid.getByRole('rowheader', { name: 'Rendering', exact: true });
	const sourceHeader = grid.getByRole('rowheader', { name: source.meta.label, exact: true });
	const rowFor = (name) => grid.getByRole('row').filter({ has: page.getByRole('rowheader', { name, exact: true }) });
	await controlsHeader.waitFor();
	assert.equal(await rowFor('Controls').getAttribute('aria-rowindex'), '2');
	assert.equal(await rowFor('Rendering').getAttribute('aria-rowindex'), '3');
	assert.equal(await rowFor(source.meta.label).getAttribute('aria-rowindex'), '4');
	assert.equal(await rowFor('Controls').getByRole('gridcell').count(), 0);
	assert.equal(await rowFor('Rendering').getByRole('gridcell').count(), 0);
	await cell(4, 3).locator('.inherited').waitFor();
	assert.equal(await cell(4, 3).getByRole('combobox').inputValue(), capturedValue.Enum);
	await controlsHeader.getByRole('button', { name: 'Collapse Controls', exact: true }).click();
	await renderingHeader.waitFor({ state: 'detached' });
	await sourceHeader.waitFor({ state: 'detached' });
	await grid.press('Enter');
	await renderingHeader.waitFor();
	await cell(4, 3).locator('.inherited').waitFor();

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
