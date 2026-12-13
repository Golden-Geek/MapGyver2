import assert from 'node:assert/strict';
import { mkdtemp } from 'node:fs/promises';
import path from 'node:path';
import { chromium } from 'playwright-core';
import { openInitialScreenHeadless } from '../headless/initial-screen-host.mjs';
import { observeRejectedRequests } from './intent-observer.mjs';

const directory = await mkdtemp(path.resolve('target/sequence-row-drag-'));
const host = await openInitialScreenHeadless(directory, { frontend: true });
let browser;
try {
	browser = await chromium.launch();
	const page = await browser.newPage({ viewport: { width: 1600, height: 1000 } });
	page.setDefaultTimeout(7500);
	const rejected = observeRejectedRequests(page, () => 'Sequence row drag');
	const errors = [];
	page.on('pageerror', (error) => errors.push(String(error)));
	await page.goto(host.base);
	const tab = (label) => page.getByRole('tab').filter({ hasText: new RegExp('^' + label + '$') });
	await tab('Medias').click();
	const medias = page.getByRole('region', { name: 'Medias', exact: true });
	await medias.getByRole('button', { name: 'Add child item', exact: true }).first().click();
	await page.getByRole('menuitem', { name: 'Compositing', exact: true }).hover();
	await page.getByRole('menuitem', { name: 'Sequence', exact: true }).click();
	await medias.getByRole('button', { name: 'Sequence', exact: true }).click();
	await tab('Sequence Editor').click();
	const editor = page.getByRole('group', { name: 'Sequence timeline' });
	const layerName = (name) => page.getByRole('button', { name, exact: true });
	const row = (name) => editor.locator('.row').filter({ has: layerName(name) });
	async function addLayer(name) {
		await editor.getByRole('group', { name: 'Add layer' }).getByRole('button').click();
		await page.getByRole('menuitem', { name, exact: true }).click();
		await row(name).waitFor();
	}
	await addLayer('Media Layer');
	await addLayer('Layer Group');
	const media = row('Media Layer');
	const group = row('Layer Group');
	const groupBody = group.locator('xpath=following-sibling::div[1]');
	const groupEnd = group
		.locator('xpath=..')
		.locator('xpath=following-sibling::*[1][@data-sequence-group-end]');
	const card = media.locator('.label');
	const lane = media.locator('.track');
	const lanePosition = { x: 80, y: 20 };
	const groupLane = group.locator('.track');
	const groupMiddle = { x: 80, y: (await groupLane.boundingBox()).height / 2 };

	// A click on blank lane space selects the row. Its controls still own their clicks.
	await group.getByRole('button', { name: 'Layer Group', exact: true }).click();
	await lane.click({ position: lanePosition });
	assert.equal(
		await media
			.getByRole('button', { name: 'Media Layer', exact: true })
			.getAttribute('aria-current'),
		'true'
	);
	await page.locator('.inspector-header').getByText('Media Layer', { exact: true }).waitFor();
	await group.getByRole('button', { name: 'Collapse or expand group' }).click();
	assert.equal(
		await media
			.getByRole('button', { name: 'Media Layer', exact: true })
			.getAttribute('aria-current'),
		'true'
	);

	// Drag from below the name into the middle of the group's lane, even when it is folded.
	await card.dragTo(groupLane, { sourcePosition: { x: 80, y: 38 }, targetPosition: groupMiddle });
	const nested = groupBody.getByRole('button', { name: 'Media Layer', exact: true });
	await nested.waitFor();
	assert.equal(await editor.locator(':scope > div > .row').count(), 1);

	// The group is now the last (and only) root row. Drop beneath it to move out at root.
	await lane.dragTo(groupEnd, { sourcePosition: lanePosition });
	await nested.waitFor({ state: 'detached' });
	assert.deepEqual(await editor.locator(':scope > div > .row .name').allTextContents(), [
		'Layer Group',
		'Media Layer'
	]);
	await page.getByTitle('Ctrl/Cmd+Z', { exact: true }).click();
	await nested.waitFor();
	await page.getByTitle('Ctrl/Cmd+Shift+Z or Ctrl+Y', { exact: true }).click();
	await nested.waitFor({ state: 'detached' });

	// The name remains a drag handle, and the top edge still inserts before a group.
	await media.getByRole('button', { name: 'Media Layer', exact: true }).dragTo(groupLane, {
		targetPosition: { x: 80, y: 2 }
	});
	await editor
		.locator(':scope > div > .row .name')
		.first()
		.filter({ hasText: 'Media Layer' })
		.waitFor();

	assert.deepEqual(rejected, []);
	assert.deepEqual(errors, []);
	console.log(
		'Sequence row selection, card and lane drags, bottom-of-list ungrouping, and Undo/Redo passed.'
	);
} finally {
	await browser?.close();
	await host.close();
}
