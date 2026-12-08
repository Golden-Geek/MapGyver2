import assert from 'node:assert/strict';
import { mkdir, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openNativeEditor } from './native-editor.mjs';
import { verifyMatrixScopeControls } from './matrix-scope-controls.mjs';

const directory = path.resolve(process.argv[2]);
await mkdir(directory);
assert(process.env.MAPGYVER_TEST_BINARY, 'Select the successfully compiled current app');
const native = await openNativeEditor();
const { page } = native;
const errors = [],
	checks = [];
page.on('pageerror', (error) => errors.push(String(error)));
const sent = [];
const client = await page.context().newCDPSession(page);
client.on('Network.webSocketFrameSent', ({ response }) => {
	try {
		const frame = JSON.parse(response.payloadData);
		if (frame.kind === 'intent') sent.push(frame.intent);
		if (frame.kind === 'intentBatch') sent.push(...frame.intents);
	} catch {}
});
await client.send('Network.enable');
let token;
async function post(route, body) {
	const response = await fetch(native.base + route, {
		method: 'POST',
		signal: AbortSignal.timeout(10000),
		headers: {
			'Content-Type': 'application/json',
			...(token ? { Authorization: `Bearer ${token}` } : {})
		},
		body: JSON.stringify(body)
	});
	const value = await response.json();
	assert(response.ok, `${route}: ${JSON.stringify(value)}`);
	return value;
}
async function edit(payload) {
	const ack = await post('/api/ui/intent', {
		kind: 'invokeAppOperation',
		namespace: 'mapgyver.media',
		operation: 'edit',
		payload
	});
	assert(ack.success, JSON.stringify(ack));
	return ack.result.value;
}
async function wait(read, ready) {
	const deadline = Date.now() + 10000;
	for (;;) {
		const value = await read();
		if (ready(value)) return value;
		assert(Date.now() < deadline, JSON.stringify(value));
		await delay(50);
	}
}

async function verifyMatrixNavigation() {
	const label = 'Matrix navigation controls';
	const { reference } = await edit({ kind: 'CreateMedia', media_kind: 'Matrix', label });
	const matrix = (operation) => edit({ kind: 'Matrix', media: reference.media, edit: operation });
	const initial = (await matrix({ kind: 'Inspect' })).snapshot;
	const original = initial.columns.at(-1).id;
	const [row, other] = initial.items.slice(0, 2);
	const { group: firstGroup } = await matrix({
		kind: 'AddColumnGroup',
		parent: null,
		label: 'Transport Group A'
	});
	const { group: nestedGroup } = await matrix({
		kind: 'AddColumnGroup',
		parent: firstGroup,
		label: 'Nested Group'
	});
	const {
		columns: [first, second]
	} = await matrix({ kind: 'AddColumns', parent: nestedGroup, count: 2 });
	const {
		columns: [standalone]
	} = await matrix({ kind: 'AddColumns', parent: null, count: 1 });
	const { group: secondGroup } = await matrix({
		kind: 'AddColumnGroup',
		parent: null,
		label: 'Transport Group B'
	});
	const {
		columns: [third]
	} = await matrix({ kind: 'AddColumns', parent: secondGroup, count: 1 });
	const { group: nestedSecond } = await matrix({
		kind: 'AddColumnGroup',
		parent: secondGroup,
		label: 'Second nested Group'
	});
	const {
		columns: [fourth]
	} = await matrix({ kind: 'AddColumns', parent: nestedSecond, count: 1 });

	await page
		.getByRole('tab')
		.filter({ hasText: /^Medias$/ })
		.click();
	await page
		.locator('[data-panel-id="media-manager"]')
		.getByRole('button', { name: label, exact: true })
		.click();
	await page
		.getByRole('tab')
		.filter({ hasText: /^Matrix(?::|$)/ })
		.click();
	await page
		.getByRole('tab')
		.filter({ hasText: /^Matrix: Matrix navigation controls$/ })
		.waitFor();
	const grid = page.getByRole('grid', { name: 'Scrollable Matrix grid', exact: true });
	const toolbar = grid.getByRole('toolbar', { name: 'Matrix actions', exact: true });
	await toolbar.waitFor();
	const bands = grid.getByRole('toolbar', { name: 'Matrix Group navigation', exact: true });
	const rowButton = (row, direction) =>
		grid.locator(`[data-matrix-navigation-row="${row}"]`).getByRole('button', {
			name: new RegExp(`^${direction} `)
		});
	await rowButton(1, 'Next').waitFor();
	const [rootPair, innerPair, columnPair, rootHeader, innerHeader, columnHeader, toolbarBox] =
		await Promise.all([
			rowButton(0, 'Next').boundingBox(),
			rowButton(1, 'Next').boundingBox(),
			rowButton('columns', 'Next').boundingBox(),
			grid.locator(`[data-column-group-id="${firstGroup}"]`).boundingBox(),
			grid.locator(`[data-column-group-id="${nestedGroup}"]`).boundingBox(),
			grid
				.locator(`[data-column-id="${original}"][role="columnheader"] .column-state`)
				.boundingBox(),
			toolbar.boundingBox()
		]);
	const centerY = (box) => box.y + box.height / 2;
	for (const [pair, header] of [
		[rootPair, rootHeader],
		[innerPair, innerHeader],
		[columnPair, columnHeader]
	]) {
		assert(Math.abs(centerY(pair) - centerY(header)) < 4, 'pair aligns with its header row');
		assert(
			Math.abs(pair.x + pair.width - (toolbarBox.x + toolbarBox.width)) < 8,
			'pair is at the right edge of the Matrix corner'
		);
	}
	assert.equal(await bands.getByRole('button').count(), 4);
	assert.equal(await toolbar.getByRole('button').count(), 3);
	const groupIds = [firstGroup, nestedGroup, secondGroup];
	const groupColors = () =>
		Promise.all(
			groupIds.map((group) =>
				grid
					.locator(`[data-column-group-id="${group}"]`)
					.evaluate((node) => getComputedStyle(node).backgroundColor)
			)
		);
	const idleColors = await groupColors();
	const highlightedGroups = (...expected) =>
		wait(groupColors, (colors) =>
			colors.every(
				(color, index) => (color !== idleColors[index]) === expected.includes(groupIds[index])
			)
		);
	const playback = async () => (await matrix({ kind: 'InspectPlayback' })).snapshot;
	const controls = new Map([
		['Previous Column Group', 'previous_column_group'],
		['Next Column Group', 'next_column_group'],
		['Previous Column', 'previous_column'],
		['Next Column', 'next_column'],
		['Trigger Stop All', 'stop_all']
	]);
	const graph = await post('/api/ui/snapshot', { scope: 'wholeGraph' });
	const byId = new Map(graph.nodes.map((node) => [node.node_id, node]));
	const parametersFor = (uuid) =>
		graph.nodes
			.find((node) => node.uuid === uuid)
			.children.map((id) => byId.get(id))
			.find((node) => node?.decl_id === 'parameters');
	const parameters = parametersFor(reference.media);
	const triggerIds = new Map();
	for (const [name, field] of controls) {
		const button = grid.getByRole('button', { name, exact: true });
		const trigger = parameters.children
			.map((id) => byId.get(id))
			.find((node) => node?.decl_id === `parameters/${field}`);
		assert(trigger, `${name} has an authored Parameter on the selected Matrix`);
		assert.equal(await button.textContent(), '');
		assert(await button.getAttribute('title'));
		assert.equal(await button.getAttribute('data-owner-uuid'), reference.media);
		assert.equal(await button.getAttribute('data-matrix-control'), field);
		assert.equal(Number(await button.getAttribute('data-parameter-id')), trigger.node_id);
		assert.equal(await button.getAttribute('data-parameter-uuid'), trigger.uuid);
		triggerIds.set(name, trigger.node_id);
	}
	const pulseButton = async (button, parameter, key) => {
		await wait(() => button.isEnabled(), Boolean);
		const before = sent.length;
		if (key) await button.press(key);
		else await button.click();
		await wait(
			() => sent.slice(before),
			(intents) =>
				intents.some(
					(intent) =>
						intent.kind === 'setParam' &&
						intent.node === parameter &&
						Array.isArray(intent.value?.Trigger)
				)
		);
	};
	const pulse = (name, key) =>
		pulseButton(grid.getByRole('button', { name, exact: true }), triggerIds.get(name), key);
	const step = async (name, column, key) => {
		await pulse(name, key);
		await wait(playback, (state) => state.desired_column === column);
	};
	const nextTo = async (source, field, target, key) => {
		assert.equal(
			await grid.locator(`[data-owner-uuid="${source}"][data-matrix-control="${field}"]`).count(),
			0
		);
		const trigger = parametersFor(source)
			.children.map((id) => byId.get(id))
			.find((node) => node?.decl_id === `parameters/${field}`);
		assert(trigger);
		await grid
			.locator(`[data-column-id="${source}"][role="columnheader"] .column-label button`)
			.click();
		const button = page
			.locator(`.parameter-inspector[data-node-id="${trigger.node_id}"]`)
			.getByRole('button', { name: 'Trigger', exact: true });
		await pulseButton(button, trigger.node_id, key);
		await wait(playback, (state) => state.desired_column === target);
	};
	await matrix({ kind: 'LaunchColumn', column: original, mode: 'Cut' });
	await nextTo(original, 'next_sibling', first);
	await highlightedGroups(firstGroup, nestedGroup);
	await nextTo(first, 'next_sibling', second, 'Enter');
	await highlightedGroups(firstGroup, nestedGroup);
	await nextTo(second, 'previous_sibling', first, 'Space');
	await matrix({ kind: 'LaunchColumn', column: original, mode: 'Cut' });
	await step('Next Column Group', first);
	await step('Next Column Group', standalone);
	await highlightedGroups();
	await step('Next Column Group', third);
	await highlightedGroups(secondGroup);
	await step('Previous Column Group', standalone);
	await step('Previous Column Group', first, 'Enter');
	await step('Previous Column Group', original);
	await step('Next Column Group', first);
	await highlightedGroups(firstGroup, nestedGroup);
	const middleStep = async (direction, column) => {
		const button = rowButton(1, direction);
		if (direction === 'Previous') await button.press('Enter');
		else await button.click();
		await wait(playback, (state) => state.desired_column === column);
	};
	await middleStep('Next', standalone);
	await middleStep('Next', third);
	await middleStep('Next', fourth);
	await middleStep('Previous', third);
	await middleStep('Previous', standalone);
	await middleStep('Previous', first);
	await matrix({ kind: 'UngroupColumns', group: nestedSecond });
	await middleStep('Next', standalone); // A lone intermediate Group must still step forward.
	await middleStep('Previous', first);
	await step('Next Column', second);
	await step('Previous Column', first);
	const { group: deeper } = await matrix({
		kind: 'AddColumnGroup',
		parent: nestedGroup,
		label: 'Temporary deeper Group'
	});
	await rowButton(2, 'Next').waitFor();
	const { group: fourthLevel } = await matrix({ kind: 'AddColumnGroup', parent: deeper });
	const { group: fifthLevel } = await matrix({ kind: 'AddColumnGroup', parent: fourthLevel });
	const deepestPair = rowButton(4, 'Next');
	await deepestPair.scrollIntoViewIfNeeded();
	const deepestBar = grid.locator(`[data-column-group-id="${fifthLevel}"]`);
	assert(
		Math.abs(centerY(await deepestPair.boundingBox()) - centerY(await deepestBar.boundingBox())) <
			4,
		'overflowing navigation rows scroll together with the group headers'
	);
	await matrix({ kind: 'RemoveColumnGroup', group: deeper });
	await rowButton(2, 'Next').waitFor({ state: 'detached' });
	await pulse('Trigger Stop All', 'Space');
	await wait(playback, (state) => state.desired_column === null && state.layers.length === 0);
	await highlightedGroups();
	checks.push(
		'Matrix navigation steps past whole groups and through uncovered columns, even with one intermediate group; header rows follow depth changes'
	);

	const { reference: source } = await edit({
		kind: 'CreateMedia',
		media_kind: 'SolidColor',
		label: 'Layer transport source'
	});
	await matrix({
		kind: 'SetCells',
		assignments: [
			{ layer: row.id.id, column: original, source },
			{ layer: row.id.id, column: third, source },
			{ layer: other.id.id, column: second, source }
		]
	});
	await matrix({ kind: 'LaunchColumn', column: original, mode: 'Cut' });
	await matrix({ kind: 'LaunchCell', layer: other.id.id, column: second, mode: 'Cut' });
	const initialPlayback = await playback();
	const otherPlayback = initialPlayback.layers.find((request) => request.layer === other.id.id);
	assert(otherPlayback);
	const layerHeader = grid.getByRole('rowheader', { name: row.label, exact: true });
	const layerParameters = parametersFor(row.id.id);
	for (const [field, name, key, column, inspector] of [
		['next_cell', 'Next Cell', 'Enter', third, false],
		['previous_cell', 'Previous Cell', undefined, original, false],
		['next_cell', 'Next Cell', undefined, third, true]
	]) {
		const trigger = layerParameters.children
			.map((id) => byId.get(id))
			.find((node) => node?.decl_id === `parameters/${field}`);
		assert(trigger);
		let button;
		if (inspector) {
			await layerHeader.locator('.row-title-label').click();
			button = page
				.locator(`.parameter-inspector[data-node-id="${trigger.node_id}"]`)
				.getByRole('button', { name: 'Trigger', exact: true });
		} else {
			button = layerHeader.getByRole('button', { name: `${name} on ${row.label}`, exact: true });
			assert.equal(Number(await button.getAttribute('data-parameter-id')), trigger.node_id);
			assert.equal(await button.getAttribute('data-parameter-uuid'), trigger.uuid);
		}
		const history = (await post('/api/ui/snapshot', { scope: 'wholeGraph' })).history;
		await pulseButton(button, trigger.node_id, key);
		const state = await wait(playback, (state) =>
			state.layers.some((request) => request.layer === row.id.id && request.column === column)
		);
		assert.equal(state.desired_column, original);
		assert.equal(state.launch_id, initialPlayback.launch_id);
		assert.deepEqual(
			state.layers.find((request) => request.layer === other.id.id),
			otherPlayback
		);
		assert.deepEqual((await post('/api/ui/snapshot', { scope: 'wholeGraph' })).history, history);
	}
	checks.push(
		'Layer row-header and Inspector stepping fire the same Parameters and preserve the Column anchor, other Layer and Undo history'
	);

	const {
		columns: [lastChild]
	} = await matrix({ kind: 'AddColumns', parent: firstGroup, count: 1 });
	const groupHeader = grid.locator(`[data-column-group-id="${firstGroup}"]`);
	const groupParameters = parametersFor(firstGroup);
	for (const [field, name, key, column, inspector] of [
		['play', 'Play Transport Group A', undefined, first, false],
		['next_child', 'Next Child of Transport Group A', 'Enter', lastChild, true],
		['previous_child', 'Previous Child of Transport Group A', 'Space', first, true],
		['next_child', 'Next Child of Transport Group A', undefined, lastChild, true]
	]) {
		const trigger = groupParameters.children
			.map((id) => byId.get(id))
			.find((node) => node?.decl_id === `parameters/${field}`);
		assert(trigger);
		let button;
		if (inspector) {
			assert.equal(await groupHeader.getByRole('button', { name, exact: true }).count(), 0);
			await groupHeader.getByRole('button', { name: 'Transport Group A', exact: true }).click();
			button = page
				.locator(`.parameter-inspector[data-node-id="${trigger.node_id}"]`)
				.getByRole('button', { name: 'Trigger', exact: true });
		} else {
			button = groupHeader.getByRole('button', { name, exact: true });
			assert.equal(Number(await button.getAttribute('data-parameter-id')), trigger.node_id);
			assert.equal(await button.getAttribute('data-parameter-uuid'), trigger.uuid);
		}
		const history = (await post('/api/ui/snapshot', { scope: 'wholeGraph' })).history;
		await pulseButton(button, trigger.node_id, key);
		await wait(playback, (state) => state.desired_column === column);
		assert.deepEqual((await post('/api/ui/snapshot', { scope: 'wholeGraph' })).history, history);
	}
	checks.push(
		'Group Play in the header and Inspector Previous/Next pulses step direct children, including a nested Group as one step'
	);
}

let failure;
try {
	token = (await post('/api/ui/session', {})).token;
	const { reference } = await edit({
		kind: 'CreateMedia',
		media_kind: 'Matrix',
		label: 'Typed Matrix controls'
	});
	const matrix = (operation) => edit({ kind: 'Matrix', media: reference.media, edit: operation });
	const original = (await matrix({ kind: 'Inspect' })).snapshot;
	const row = original.items[0].id.id;
	const column = original.columns[1].id;
	await matrix({
		kind: 'ConfigureCell',
		layer: row,
		column,
		settings: {
			position: [0, 0],
			size: null,
			fit_mode: 'Fit',
			opacity: 1,
			enabled: true
		}
	});
	const playback = async () => (await matrix({ kind: 'InspectPlayback' })).snapshot;
	const tab = (name) => page.getByRole('tab').filter({ hasText: new RegExp(`^${name}(?::|$)`) });
	await tab('Medias').click();
	await page
		.locator('[data-panel-id="media-manager"]')
		.getByRole('button', { name: 'Typed Matrix controls', exact: true })
		.click();
	await tab('Matrix').click();
	const button = page.getByRole('button', { name: 'Trigger Stop All', exact: true });
	await button.waitFor();
	const parameter = Number(await button.getAttribute('data-parameter-id'));
	assert(Number.isSafeInteger(parameter) && parameter > 0);
	assert(await button.getAttribute('data-parameter-uuid'));
	assert.equal(
		await page.getByRole('button', { name: 'Matrix runtime details', exact: true }).count(),
		0
	);
	assert.equal(await page.locator('.runtime-feedback').count(), 0);
	const sparseColumn = original.columns[2].id;
	const sparse = page
		.getByRole('gridcell')
		.filter({
			has: page.locator('.source-label')
		})
		.and(page.locator(`[title="${original.items[0].label} / ${original.columns[2].label}"]`));
	assert.equal(original.cells.length, 0);
	await sparse.dblclick({ position: { x: 24, y: 24 } });
	await wait(playback, (value) => value.layers.some((entry) => entry.column === sparseColumn));
	const afterFirst = (await matrix({ kind: 'Inspect' })).snapshot;
	const created = afterFirst.cells.find(
		(cell) => cell.layer === row && cell.definition.column === sparseColumn
	);
	assert(created && created.media === null, 'double-click materializes a normal empty Cell');
	assert.equal(afterFirst.cells.length, 2);
	const pulse = await matrix({ kind: 'LaunchCell', layer: row, column: sparseColumn, mode: 'Cut' });
	assert.equal(pulse.kind, 'MatrixControlInvoked');
	assert.equal(pulse.owner, created.id);
	assert.equal(typeof pulse.parameter, 'string');
	for (const name of ['Trigger Cell', 'Trigger Cell (Cut)']) {
		const bounds = await sparse.boundingBox();
		assert(bounds);
		await sparse.click({ button: 'right', position: { x: 8, y: bounds.height - 8 } });
		await page.getByRole('menuitem', { name, exact: true }).click();
		await wait(playback, (value) => value.layers.some((entry) => entry.column === sparseColumn));
	}
	assert.equal((await matrix({ kind: 'Inspect' })).snapshot.cells.length, 2);
	await button.click();
	await wait(playback, (value) => value.layers.length === 0);
	checks.push(
		'sparse Cell double-click, both context actions and transport share real control ownership without duplicate Cells'
	);
	const file = path.join(directory, 'authored.mapgyver');
	await post('/api/ui/project-save', { path: file });
	const history = (await post('/api/ui/snapshot', { scope: 'wholeGraph' })).history;
	await matrix({ kind: 'LaunchColumn', column: original.columns[0].id, mode: 'Cut' });
	await matrix({ kind: 'LaunchCell', layer: row, column, mode: 'Cut' });
	assert.equal((await playback()).layers.length, 1);
	await button.click();
	await wait(
		() => sent,
		(intents) =>
			intents.some(
				(intent) =>
					intent.kind === 'setParam' &&
					intent.node === parameter &&
					Array.isArray(intent.value?.Trigger)
			)
	);
	await wait(playback, (value) => value.desired_column === null && value.layers.length === 0);
	checks.push(
		'bundled Stop All widget invokes its real Parameter and clears Column plus independent Cell'
	);
	for (let cycle = 0; cycle < 30; cycle++) {
		await matrix({ kind: 'LaunchCell', layer: row, column, mode: 'Cut' });
		const ack = await post('/api/ui/intent', {
			kind: 'setParam',
			node: parameter,
			value: { Trigger: [] },
			behaviour: 'Append'
		});
		assert(ack.success, JSON.stringify(ack));
		assert.equal((await playback()).layers.length, 0);
	}
	assert.deepEqual((await post('/api/ui/snapshot', { scope: 'wholeGraph' })).history, history);
	checks.push('30 rapid direct-parameter transport stop cycles preserve authored history');
	await post('/api/ui/project-load', { path: file });
	await page.reload();
	assert.equal((await playback()).desired_column, null);
	assert.equal((await playback()).layers.length, 0);
	await tab('Medias').click();
	await page
		.locator('[data-panel-id="media-manager"]')
		.getByRole('button', { name: 'Typed Matrix controls', exact: true })
		.click();
	await tab('Matrix').click();
	await button.waitFor();
	await matrix({ kind: 'LaunchCell', layer: row, column, mode: 'Cut' });
	await button.click();
	await wait(playback, (value) => value.layers.length === 0);
	checks.push('project reload neither replays controls nor loses the real Stop All widget');
	checks.push(await verifyMatrixScopeControls({ page, matrix, wait, sent }));
	await verifyMatrixNavigation();
	assert.deepEqual(errors, []);
	await page.screenshot({ path: path.join(directory, 'stop-all.png') });
} catch (error) {
	failure = error;
} finally {
	await native.close();
	await writeFile(
		path.join(directory, 'result.json'),
		JSON.stringify(
			{
				result: failure ? 'failed' : 'pass',
				pid: native.app.pid,
				checks,
				errors,
				failure: failure ? String(failure.stack ?? failure) : null,
				limit:
					'Functional bundled WebView and HTTP Parameter control check; no GPU timing or native final-use retirement qualification.'
			},
			null,
			2
		)
	);
}
if (failure) throw failure;
console.log(JSON.stringify({ result: 'pass', checks }));
