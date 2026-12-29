import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { mkdir, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openInitialScreenHeadless } from '../headless/initial-screen-host.mjs';

const directory = path.resolve(process.argv[2]);
assert(process.env.MAPGYVER_TEST_BINARY, 'Set MAPGYVER_TEST_BINARY to the MapGyver executable.');
await mkdir(path.dirname(directory), { recursive: true });
await mkdir(directory);
const host = await openInitialScreenHeadless(directory, { frontend: true });
const { chromium } = createRequire(import.meta.url)('playwright-core');
let token;
let browser;
let page;
let stage = 'setup';
const errors = [];

async function post(route, payload) {
	const response = await fetch(`${host.base}/api/ui/${route}`, {
		method: 'POST',
		signal: AbortSignal.timeout(6000),
		headers: { 'Content-Type': 'application/json', ...(token && { Authorization: `Bearer ${token}` }) },
		body: JSON.stringify(payload)
	});
	const result = await response.json();
	assert(response.ok, JSON.stringify(result));
	return result;
}

async function intent(payload) {
	const result = await post('intent', payload);
	assert(result.success, JSON.stringify(result));
	return result;
}

const snapshot = () => post('snapshot', { scope: 'wholeGraph' });
const operation = async (operation, payload) => (await intent({
	kind: 'invokeAppOperation', namespace: 'golden.presets', operation, payload
})).result.value;

async function until(read, expected) {
	const deadline = Date.now() + 5000;
	while ((await read()) !== expected) {
		assert(Date.now() < deadline, `Timed out at ${stage}`);
		await delay(40);
	}
}

try {
	token = (await post('session', {})).token;
	const label = 'Enablement test video';
	await intent({
		kind: 'invokeAppOperation', namespace: 'mapgyver.media', operation: 'edit',
		payload: { kind: 'CreateMedia', media_kind: 'Video', label }
	});
	const video = (await snapshot()).nodes.find((item) => item.meta.label === label);
	const { membership } = await operation('edit', {
		kind: 'addMember', source: video.uuid, destination: { kind: 'newGroup', label: 'Enablement test' }
	});
	const graph = await snapshot();
	const group = graph.nodes.find((item) => item.uuid === membership.group);
	const presets = graph.nodes.find((item) => group.children.includes(item.node_id) && item.decl_id === 'presets');
	const { created_node: preset } = await intent({
		kind: 'createUserItem', parent: presets.node_id, node_type: 'preset', label: 'Enabled cue', initial_params: []
	});
	const target = { node: video.uuid, aspect: 'node-enabled' };
	const slot = { target, member: membership.member };
	const inspect = () => operation('inspect', { kind: 'preset', preset: preset.uuid, after: null, limit: 32 });
	const flag = async () => (await inspect()).rows.find((item) => item.target.aspect === target.aspect)?.value?.Bool;
	const live = async () => (await snapshot()).nodes.find((item) => item.uuid === video.uuid).meta.enabled;

	browser = await chromium.launch({
		headless: true,
		...(process.env.GOLDEN_UI_BROWSER_PATH
			? { executablePath: process.env.GOLDEN_UI_BROWSER_PATH }
			: { channel: process.platform === 'win32' ? 'msedge' : undefined })
	});
	page = await browser.newPage({ viewport: { width: 1800, height: 900 } });
	page.setDefaultTimeout(7500);
	page.on('pageerror', (error) => errors.push(String(error)));
	await page.goto(host.base, { waitUntil: 'networkidle' });
	const addPanel = page.getByRole('button', { name: 'Add panel in this group' });
	await addPanel.first().click();
	await page.getByRole('menuitem', { name: 'Edition / Inspection', exact: true }).hover();
	await page.getByRole('menuitem', { name: 'Outliner', exact: true }).click();
	await page.locator('.outliner-panel').getByPlaceholder('Search...').fill(label);
	await page.getByRole('tree', { name: 'Project tree' }).getByRole('button', { name: label, exact: true }).click();
	await addPanel.nth(1).click();
	await page.getByRole('menuitem', { name: 'Presets', exact: true }).hover();
	await page.getByRole('menuitem', { name: 'Preset Matrix', exact: true }).click();
	const panel = page.getByRole('region', { name: 'Preset Matrix', exact: true });
	const header = panel.getByRole('columnheader', { name: 'Enabled cue', exact: true });
	const dot = page.locator(`.inspector[data-inspected-uuid="${video.uuid}"] .inspector-header .enable-button`);
	const hideLive = panel.getByRole('button', { name: 'Hide live values' });
	if (await hideLive.count()) await hideLive.click();
	await header.waitFor();
	stage = 'drag the Enabled dot';
	await dot.dragTo(header.locator('.column-header-label'));
	await until(flag, true);
	assert.equal((await inspect()).localCount, 1);
	assert.equal(await live(), true);

	stage = 'edit the saved checkbox';
	await panel.getByRole('button', { name: 'Expand ' + label, exact: true }).click();
	const enabledRow = panel.getByRole('row').filter({ has: page.getByRole('rowheader', { name: 'Enabled', exact: true }) });
	await enabledRow.getByRole('checkbox').uncheck();
	await until(flag, false);

	stage = 'preview in both directions';
	await dot.hover();
	await header.locator('.preset-preview-value').getByText('Disabled', { exact: true }).waitFor();
	await header.locator('.column-header-label').hover();
	await dot.and(page.locator('[data-preset-preview="disabled"]')).waitFor();
	assert.equal(await dot.getAttribute('aria-checked'), 'true');
	assert.equal(await live(), true);

	stage = 'recall and Undo';
	await operation('edit', { kind: 'recall', preset: preset.uuid, mode: 'immediate', scope: { kind: 'slot', slot } });
	assert.equal(await live(), false);
	await intent({ kind: 'undo' });
	assert.equal(await live(), true);

	stage = 'right-click to save Enabled';
	await dot.click({ button: 'right' });
	await page.getByRole('menuitem', { name: 'Save to Preset', exact: true }).hover();
	await page.getByRole('menuitem', { name: 'Enablement test', exact: true }).hover();
	await page.getByRole('menuitem', { name: 'Enabled cue', exact: true }).click();
	await until(flag, true);
	assert.equal((await inspect()).localCount, 1);

	stage = 'right-click to remove only Enabled';
	await dot.click({ button: 'right' });
	await page.getByRole('menuitem', { name: 'Remove from Preset', exact: true }).hover();
	await page.getByRole('menuitem', { name: 'Enablement test', exact: true }).hover();
	await page.getByRole('menuitem', { name: 'Enabled cue', exact: true }).click();
	await until(async () => (await inspect()).rows[0]?.state, 'excluded');
	assert.equal(await live(), true);
	assert.deepEqual(errors, []);
	await writeFile(path.join(directory, 'enabled-browser.json'), JSON.stringify({
		drag: true, editedSavedFlag: true, presetPreviewToDot: true, dotPreviewToPreset: true,
		recall: true, undo: true, rightClickSave: true, rightClickRemove: true
	}, null, 2));
	console.log('Enabled dot capture, editing, hover, recall, Undo, and menu passed.');
} catch (error) {
	await page?.screenshot({ path: path.join(directory, 'failure.png') }).catch(() => {});
	throw new Error(`${stage}\n${host.log()}`, { cause: error });
} finally {
	await browser?.close();
	await host.close();
}
