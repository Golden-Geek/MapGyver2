// Focused normal-app preset workflow; hardware qualification is separate.
import assert from 'node:assert/strict';
import { mkdir, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openNativeEditor } from './native-editor.mjs';

const directory = path.resolve(process.argv[2]);
await mkdir(directory, { recursive: true });
const native = await openNativeEditor({ development: process.env.MAPGYVER_TEST_DEV === '1' });
const { page } = native;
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
	assert(response.ok);
	return response.json();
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
async function until(read, message) {
	const deadline = Date.now() + 10000;
	for (;;) {
		const result = await read();
		if (result) return result;
		assert(Date.now() < deadline, message);
		await delay(50);
	}
}
try {
	token = (await post('/api/ui/session', {})).token;
	const { reference } = await edit({
		kind: 'CreateMedia',
		media_kind: 'Matrix',
		label: 'Preset check'
	});
	const { reference: solid } = await edit({
		kind: 'CreateMedia',
		media_kind: 'SolidColor',
		label: 'Non-Matrix check'
	});
	const matrix = (operation) => edit({ kind: 'Matrix', media: reference.media, edit: operation });
	async function selectMedia(label) {
		await page
			.getByRole('tab')
			.filter({ hasText: /^Medias$/ })
			.click();
		await page
			.getByRole('region', { name: 'Medias', exact: true })
			.getByRole('button', { name: label, exact: true })
			.click();
	}
	async function showMatrix() {
		await selectMedia('Preset check');
		await page
			.getByRole('tab')
			.filter({ hasText: /^Matrix(?::|$)/ })
			.click();
	}
	const inspector = page.locator('.inspector');
	const node = (scope, label) =>
		scope.locator(
			`.node-inspector.container:has(> .node-header > .node-title .title-text:text-is(${JSON.stringify(label)}))`
		);
	async function expand(container) {
		const title = container.locator('> .node-header > .node-title');
		await title.waitFor();
		if ((await title.getAttribute('aria-checked')) === 'false') await title.press('Enter');
	}
	async function presets() {
		const { snapshot } = await matrix({
			kind: 'InspectViewport',
			selection: null,
			viewport: { row_start: 0, row_count: 10, axis_start: 0, axis_count: 10 }
		});
		return snapshot.presets;
	}
	const configurations = node(inspector, 'Configurations');
	await selectMedia('Non-Matrix check');
	await inspector.and(page.locator(`[data-inspected-uuid="${solid.media}"]`)).waitFor();
	assert.equal(await configurations.count(), 0);
	await showMatrix();
	await page.locator('[role="rowheader"][data-row-id]').first().waitFor();
	assert.equal(
		await page.getByRole('button', { name: 'Matrix configurations', exact: true }).count(),
		0
	);
	await configurations.getByRole('button', { name: 'Capture configuration', exact: true }).click();
	const preset = await until(
		async () => (await presets())[0],
		'Inspector did not capture a preset'
	);
	const configuration = node(configurations, preset.label);
	await expand(configuration);
	const { page: members } = await matrix({
		kind: 'Preset',
		edit: { kind: 'InspectMembers', preset: preset.id, after: null, count: 32 }
	});
	const member = node(configuration, members.members[0].label);
	await expand(member);
	await member
		.locator('.parameter-label')
		.filter({ hasText: /^Member$/ })
		.waitFor();
	await member
		.locator('.parameter-label')
		.filter({ hasText: /^Order$/ })
		.waitFor();
	const enabledField = (scope) =>
		scope
			.locator('.parameter-inspector')
			.filter({ has: page.locator('.parameter-label', { hasText: /^Enabled$/ }) })
			.getByRole('checkbox');
	const enabled = enabledField(member);
	await enabled.uncheck();
	await configuration.getByRole('button', { name: 'Recall configuration', exact: true }).click();
	const changedRow = await until(async () => {
		const { snapshot } = await matrix({ kind: 'Inspect' });
		const row = snapshot.items.find((item) => item.label === members.members[0].label);
		return row?.settings.enabled === false ? row : null;
	}, 'Recall did not use the edited member Enabled parameter');
	await enabled.check();
	await configuration.getByRole('button', { name: 'Recall configuration', exact: true }).click();
	await until(async () => {
		const { snapshot } = await matrix({ kind: 'Inspect' });
		return (
			snapshot.items.find((item) => item.id.id === changedRow.id.id)?.settings.enabled === true
		);
	}, 'Recall did not restore the layer');
	const configurationId = await configuration.getAttribute('data-node-id');
	const rename = inspector.locator(`[data-node-id="${configurationId}"] > .node-header input`);
	await configuration.locator('> .node-header .title-text').dblclick();
	await rename.fill('Main show');
	await rename.press('Enter');
	await until(async () => (await presets())[0]?.label === 'Main show', 'Rename was not committed');
	const main = node(configurations, 'Main show');
	await page.screenshot({ path: path.join(directory, 'preset-member-inspector.png') });
	const { snapshot: original } = await matrix({ kind: 'Inspect' });
	const column = original.columns[0].id;
	const row = original.items.find((item) => item.id.kind === 'Layer').id;
	await matrix({ kind: 'MoveItem', item: row, parent: null, after: original.items.at(-1).id });
	await main.getByRole('button', { name: 'Recall configuration', exact: true }).click();
	const recalled = await until(async () => {
		const { snapshot } = await matrix({ kind: 'Inspect' });
		return snapshot.items[0].id.id === original.items[0].id.id ? snapshot : null;
	}, 'Inspector recall did not restore the row order');
	assert.deepEqual(
		recalled.items.map((item) => item.id),
		original.items.map((item) => item.id)
	);
	assert.deepEqual(recalled.cells, original.cells);
	assert.equal(recalled.columns[0].id, column);
	const expectedRows = original.items.map((item) => item.id.id);
	async function visibleRowsMatch() {
		const deadline = Date.now() + 10000;
		for (;;) {
			const rows = await page
				.locator('[role="rowheader"][data-row-id]')
				.evaluateAll((nodes) => nodes.map((node) => node.getAttribute('data-row-id')));
			if (JSON.stringify(rows) === JSON.stringify(expectedRows)) return;
			assert(Date.now() < deadline, `Visible rows did not follow recall: ${JSON.stringify(rows)}`);
			await delay(50);
		}
	}
	await visibleRowsMatch();
	const project = path.join(directory, 'presets.mapgyver');
	assert((await post('/api/ui/project-save', { path: project })).ok);
	await post('/api/ui/project-load', { path: project });
	await page.getByRole('banner').getByText('presets.mapgyver', { exact: true }).waitFor();
	await showMatrix();
	await main.getByRole('button', { name: 'Recall configuration', exact: true }).waitFor();
	await expand(main);
	const reloadedMember = node(main, members.members[0].label);
	await expand(reloadedMember);
	assert(await enabledField(reloadedMember).isChecked());
	await visibleRowsMatch();
	const result = {
		result: 'pass',
		pid: native.app.pid,
		preset,
		checks: [
			'no Matrix cogwheel, Matrix-only Inspector collection and Inspector capture',
			'generic Inspector renaming and member Enabled editing',
			'Inspector recall applies edited Enabled and restores visible row order',
			'stable Cells',
			'save/reload and reselect Matrix'
		],
		qualification: 'focused normal-use only'
	};
	await matrix({ kind: 'AddLayers', parent: null, count: 70 });
	const { preset: pagingPreset } = await matrix({
		kind: 'Preset',
		edit: { kind: 'Capture', label: 'Member paging' }
	});
	const { page: firstPage } = await matrix({
		kind: 'Preset',
		edit: { kind: 'InspectMembers', preset: pagingPreset, after: null, count: 32 }
	});
	const { page: secondPage } = await matrix({
		kind: 'Preset',
		edit: { kind: 'InspectMembers', preset: pagingPreset, after: firstPage.next, count: 32 }
	});
	const paging = node(configurations, 'Member paging');
	await expand(paging);
	await paging.getByRole('button', { name: 'Next members', exact: true }).click();
	await paging.getByRole('button', { name: 'Previous members', exact: true }).click();
	await paging.getByRole('button', { name: 'Next members', exact: true }).click();
	const offscreen = secondPage.members[0];
	const offscreenMember = node(paging, offscreen.label);
	await expand(offscreenMember);
	const current = (await matrix({ kind: 'Inspect' })).snapshot;
	const target = current.items.find((item) => item.label === offscreen.label).id.id;
	assert.equal(await page.locator(`[role="rowheader"][data-row-id="${target}"]`).count(), 0);
	await enabledField(offscreenMember).uncheck();
	await enabledField(offscreenMember).check();
	await paging.getByRole('button', { name: 'Update from current Matrix', exact: true }).click();
	await until(async () => {
		const { page } = await matrix({
			kind: 'Preset',
			edit: { kind: 'InspectMembers', preset: pagingPreset, after: null, count: 32 }
		});
		return page.members[0].id !== firstPage.members[0].id;
	}, 'Inspector update did not replace captured members');
	await paging.getByRole('button', { name: 'Delete configuration', exact: true }).click();
	await until(async () => (await presets()).length === 1, 'Inspector did not delete the preset');
	result.checks.push(
		'next/previous member pages',
		'offscreen member editing with generic parameters',
		'Inspector update and delete'
	);
	await page.screenshot({ path: path.join(directory, 'matrix-presets.png') });
	await writeFile(path.join(directory, 'result.json'), JSON.stringify(result, null, 2));
	console.log(JSON.stringify(result));
} catch (error) {
	await page.screenshot({ path: path.join(directory, 'failed-native-check.png') }).catch(() => {});
	throw error;
} finally {
	await native.close();
}
