import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import path from 'node:path';
import { clearMatrixScene } from './matrix-scene.mjs';
const { chromium } = createRequire(import.meta.url)('playwright-core');

export async function verifyMatrixCellExtend({ base, edit, post, directory }) {
	const { reference } = await edit({
		kind: 'CreateMedia',
		media_kind: 'Matrix',
		label: 'Matrix Extend'
	});
	await clearMatrixScene(edit, reference.media);
	const matrix = (operation) => edit({ kind: 'Matrix', media: reference.media, edit: operation });
	const {
		items: [{ id: layer }]
	} = await matrix({ kind: 'AddLayers', parent: null, count: 1 });
	const { columns } = await matrix({ kind: 'AddColumns', count: 4 });
	for (const column of [columns[0], columns[2]]) {
		await matrix({ kind: 'CreateCellMedia', layer, column, media_kind: 'SolidColor' });
	}
	const { snapshot: before } = await matrix({ kind: 'Inspect' });
	const original = before.cells.find((cell) => cell.definition.column === columns[0]);
	const override = before.cells.find((cell) => cell.definition.column === columns[2]);
	const browser = await chromium.launch({ headless: true });
	try {
		const page = await browser.newPage({ viewport: { width: 1600, height: 1200 } });
		page.setDefaultTimeout(7000);
		await page.goto(base);
		await page
			.getByRole('tab')
			.filter({ hasText: /^Medias$/ })
			.click();
		await page
			.getByRole('region', { name: 'Medias', exact: true })
			.getByRole('button', { name: 'Matrix Extend', exact: true })
			.click();
		await page
			.getByRole('tab')
			.filter({ hasText: /^Matrix(?::|$)/ })
			.click();
		const grid = page.getByRole('grid', { name: 'Scrollable Matrix grid', exact: true });
		const tile = (index) =>
			grid.locator(`[data-cell-column="${columns[index]}"] [role="gridcell"]`);
		await tile(0).click({ button: 'right', position: { x: 8, y: 35 } });
		await page.getByRole('menuitem', { name: 'Inspect Cell settings', exact: true }).click();
		const extend = page
			.locator('.parameter-inspector')
			.filter({ has: page.getByText('Extend', { exact: true }) })
			.locator('input.number-field');
		await extend.waitFor();
		assert.equal(await extend.inputValue(), '0');
		await extend.fill('3');
		await extend.press('Enter');
		await tile(0).getByText('Extend +3', { exact: true }).waitFor();
		await tile(1).getByText('From Column 1', { exact: true }).waitFor();
		await tile(2).getByTitle('Media set here overrides the extension from Column 1.').waitFor();
		await tile(3).getByText('From Column 1', { exact: true }).waitFor();
		const { snapshot: after } = await matrix({ kind: 'Inspect' });
		assert.equal(after.cells.length, 2, 'extension addresses are derived');
		assert.equal(after.cells.find((cell) => cell.id === original.id).definition.settings.extend, 3);
		assert.deepEqual(
			after.cells.find((cell) => cell.id === override.id),
			override
		);
		await page.getByTitle('Ctrl/Cmd+Z', { exact: true }).click();
		await tile(1).getByText('From Column 1', { exact: true }).waitFor({ state: 'detached' });
		await tile(2).getByText('Media override', { exact: true }).waitFor({ state: 'detached' });
		await page.getByTitle('Ctrl/Cmd+Shift+Z or Ctrl+Y', { exact: true }).click();
		await tile(2).getByText('Media override', { exact: true }).waitFor();
		await tile(3).click({ button: 'right', position: { x: 8, y: 35 } });
		await page.getByRole('menuitem', { name: 'Inspect original Cell', exact: true }).click();
		await extend.waitFor();
		assert.equal(await extend.inputValue(), '3');
		await grid.getByRole('button', { name: 'Play Layer 1 / Column 2', exact: true }).click();
		await tile(1).and(grid.locator('[data-requested="true"]')).waitFor();
		assert.deepEqual((await matrix({ kind: 'Inspect' })).snapshot, after, 'Play is ephemeral');
		const document = path.join(directory, 'matrix-extend.mapgyver');
		assert.equal((await post('/api/ui/project-save', { path: document })).ok, true);
		assert.equal((await post('/api/ui/project-new', {})).ok, true);
		await post('/api/ui/project-load', { path: document });
		assert.deepEqual((await matrix({ kind: 'Inspect' })).snapshot, after);
		const { snapshot: playback } = await matrix({ kind: 'InspectPlayback' });
		assert.equal(playback.desired_column, null);
		assert.deepEqual(playback.layers, []);
		console.log('Matrix Extend Inspector, grid, history, Play and project reload passed');
	} finally {
		await browser.close();
	}
}
