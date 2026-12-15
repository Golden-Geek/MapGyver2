import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import path from 'node:path';
import { clearMatrixScene } from './matrix-scene.mjs';
const { chromium } = createRequire(import.meta.url)('playwright-core');

export async function verifyMatrixCellExtend({ base, edit, post, directory, page: nativePage }) {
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
	const { group } = await matrix({ kind: 'AddColumnGroup', parent: null, label: 'Empty Group' });
	await matrix({
		kind: 'DropColumnItem',
		item: { kind: 'Group', id: group },
		target: { kind: 'Before', item: { kind: 'Column', id: columns[2] } }
	});
	for (const column of [columns[0], columns[2]]) {
		await matrix({ kind: 'CreateCellMedia', layer, column, media_kind: 'SolidColor' });
	}
	const { snapshot: before } = await matrix({ kind: 'Inspect' });
	const original = before.cells.find((cell) => cell.definition.column === columns[0]);
	const override = before.cells.find((cell) => cell.definition.column === columns[2]);
	const browser = nativePage ? null : await chromium.launch({ headless: true });
	try {
		const page = nativePage ?? (await browser.newPage({ viewport: { width: 1600, height: 1200 } }));
		page.setDefaultTimeout(7000);
		if (nativePage) await page.setViewportSize({ width: 1600, height: 1200 });
		else await page.goto(base);
		await page
			.getByRole('tab')
			.filter({ hasText: /^Medias$/ })
			.click();
		const manager = page.getByRole('region', { name: 'Medias', exact: true });
		const matrixRow = manager.getByRole('treeitem', { name: 'Matrix Extend', exact: true });
		await matrixRow.getByRole('button', { name: 'Matrix Extend', exact: true }).click();
		assert.equal(await matrixRow.getAttribute('aria-expanded'), null, 'Matrix is a leaf in Medias');
		const search = manager.getByPlaceholder('Search media…');
		await search.fill('Layer 1');
		await matrixRow.waitFor({ state: 'detached' });
		await search.clear();
		await matrixRow.waitFor();
		await page
			.getByRole('tab')
			.filter({ hasText: /^Matrix(?::|$)/ })
			.click();
		const grid = page.getByRole('grid', { name: 'Scrollable Matrix grid', exact: true });
		const tile = (index) =>
			grid.locator(`[data-cell-column="${columns[index]}"] [role="gridcell"]`);
		const grip = grid.getByRole('slider', { name: 'Extend Layer 1 / Column 1', exact: true });
		const handleAt = (index) =>
			grid
				.locator(`[data-cell-column="${columns[index]}"]`)
				.getByRole('slider', { name: 'Extend Layer 1 / Column 1', exact: true });
		const hoverHandle = async () => {
			const box = await grip.boundingBox();
			assert(box);
			const y = box.y + box.height / 2;
			await page.mouse.move(box.x - 12, y);
			return { x: box.x + box.width / 2, y };
		};
		const moveTo = async (index, y) => {
			const end = await tile(index).boundingBox();
			assert(end);
			await page.mouse.move(end.x + end.width / 2, y, { steps: 6 });
		};
		const dragTo = async (index) => {
			const start = await hoverHandle();
			await page.mouse.move(start.x, start.y);
			await page.mouse.down();
			await moveTo(index, start.y);
			return start.y;
		};
		await tile(0).click({ button: 'right', position: { x: 8, y: 35 } });
		await page.getByRole('menuitem', { name: 'Inspect Cell settings', exact: true }).click();
		const extend = page
			.locator('.parameter-inspector')
			.filter({ has: page.getByText('Extend', { exact: true }) })
			.locator('input.number-field');
		await extend.waitFor();
		assert.equal(await extend.inputValue(), '0');
		await page.mouse.move(0, 0);
		await page.waitForFunction(
			(handle) => getComputedStyle(handle).opacity === '0',
			await grip.elementHandle()
		);
		await tile(0).hover();
		await page.waitForFunction(
			(handle) => getComputedStyle(handle).opacity === '1',
			await grip.elementHandle()
		);
		const endTile = tile(3);
		await page.emulateMedia({ reducedMotion: 'reduce' });
		assert.deepEqual(
			await endTile.evaluate((node) => [
				getComputedStyle(node, '::before').transitionDuration,
				getComputedStyle(node.querySelector('.extend-preview-fill')).transitionDuration
			]),
			['0s', '0s, 0s']
		);
		await page.emulateMedia({ reducedMotion: 'no-preference' });
		await endTile.evaluate((node) => {
			node.addEventListener('transitionend', (event) => {
				const target = event.target;
				if (
					target === node &&
					event.pseudoElement === '::before' &&
					event.propertyName === '--matrix-extension-fill'
				) {
					node.dataset.faceTransitions = String(Number(node.dataset.faceTransitions ?? 0) + 1);
				}
				if (
					target === node.querySelector('.extend-preview-fill') &&
					event.propertyName === 'background-color'
				) {
					node.dataset.previewTransitions = String(Number(node.dataset.previewTransitions ?? 0) + 1);
				}
			});
		});
		const waitForColors = (count) =>
			endTile
				.and(grid.locator(`[data-face-transitions="${count}"][data-preview-transitions="${count}"]`))
				.waitFor();
		const dragY = await dragTo(3);
		await tile(2).and(grid.locator('[data-extend-preview="override"]')).waitFor();
		await endTile.and(grid.locator('[data-extend-preview="span"]')).waitFor();
		await waitForColors(1);
		await moveTo(1, dragY);
		await endTile.and(grid.locator(':not([data-extend-preview])')).waitFor();
		await waitForColors(2);
		await moveTo(3, dragY);
		await waitForColors(3);
		await endTile.getByText('From Column 1', { exact: true }).waitFor();
		await handleAt(3).getByText('+3', { exact: true }).waitFor();
		assert.equal(await extend.inputValue(), '0', 'the drag previews before writing');
		await page.mouse.up();
		await tile(0).getByText('Extend +3', { exact: true }).waitFor();
		await tile(1).getByText('From Column 1', { exact: true }).waitFor();
		await tile(2).getByTitle('Media set here overrides the extension from Column 1.').waitFor();
		await tile(3).getByText('From Column 1', { exact: true }).waitFor();
		await tile(1).click({ position: { x: 8, y: 55 } });
		await tile(1).and(grid.locator('[aria-selected="true"]')).waitFor();
		await extend.waitFor();
		assert.equal(await extend.inputValue(), '3', 'Inherited slot inspects its original Cell');
		await tile(1).press('Delete');
		assert.equal(
			(await matrix({ kind: 'Inspect' })).snapshot.cells.find((cell) => cell.id === original.id)
				?.media,
			original.media,
			'Delete on an inherited slot does not remove its origin'
		);
		assert.equal(await tile(0).getAttribute('aria-selected'), 'false');
		assert.equal(
			await grid.getByRole('rowheader', { name: 'Layer 1' }).getAttribute('aria-selected'),
			'false'
		);
		assert.equal(
			await grid.getByRole('button', { name: 'Add Media to Layer 1 / Column 2' }).count(),
			0,
			'Inherited media does not show the empty-slot add button'
		);
		await tile(2).click({ position: { x: 8, y: 55 } });
		await tile(2).and(grid.locator('[aria-selected="true"]')).waitFor();
		await page.waitForFunction(() =>
			Array.from(document.querySelectorAll('.parameter-inspector')).some(
				(parameter) =>
					parameter.querySelector('.parameter-label')?.textContent?.trim() === 'Extend' &&
					parameter.querySelector('input.number-field')?.value === '0'
			)
		);
		await handleAt(3).waitFor();
		assert.equal(await handleAt(0).count(), 0, 'only the last cell has the handle');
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
		await dragTo(1);
		await tile(0).getByText('Extend +1', { exact: true }).waitFor();
		await tile(3).and(grid.locator('[data-extend-preview="removed"]')).waitFor();
		await handleAt(1).getByText('+1', { exact: true }).waitFor();
		await page.keyboard.press('Escape');
		await page.mouse.up();
		await tile(0).getByText('Extend +3', { exact: true }).waitFor();
		assert.deepEqual((await matrix({ kind: 'Inspect' })).snapshot, after);
		await dragTo(1);
		await page.mouse.up();
		await tile(2).getByText('Media override', { exact: true }).waitFor({ state: 'detached' });
		await handleAt(1).press('ArrowRight');
		await handleAt(2).waitFor();
		await page.waitForFunction(
			(handle) => document.activeElement === handle,
			await handleAt(2).elementHandle()
		);
		assert.equal(
			await grid.locator(`[data-cell-column="${columns[2]}"]`).getByRole('slider').count(),
			2
		);
		await page.keyboard.press('End');
		await tile(2).getByText('Media override', { exact: true }).waitFor();
		await handleAt(3).waitFor();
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
		const { columns: added } = await matrix({ kind: 'AddColumns', count: 32 });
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
		await grip.waitFor();
		const start = await hoverHandle();
		const right = await grid.evaluate(
			(element) => element.getBoundingClientRect().left + element.clientWidth
		);
		await page.mouse.move(start.x, start.y);
		await page.mouse.down();
		await page.mouse.move(right - 3, start.y, { steps: 6 });
		const last = grid.locator(`[data-cell-column="${added.at(-1)}"] [data-extend-preview="span"]`);
		await last.waitFor({ timeout: 15000 });
		await grid
			.locator(`[data-cell-column="${added.at(-1)}"]`)
			.getByRole('slider', { name: 'Extend Layer 1 / Column 1', exact: true })
			.getByText('+35', { exact: true })
			.waitFor();
		await page.mouse.up();
		await grid
			.locator(`[data-cell-column="${added.at(-1)}"]`)
			.getByText('From Column 1', { exact: true })
			.waitFor();
		const scrolled = (await matrix({ kind: 'Inspect' })).snapshot;
		assert.equal(
			scrolled.cells.find((cell) => cell.id === original.id).definition.settings.extend,
			35
		);
		assert.equal(await tile(0).count(), 0, 'the origin is outside the viewport');
		const endpoint = await hoverHandle();
		const previous = grid.locator(`[data-cell-column="${added.at(-2)}"]`);
		const previousTile = await previous.getByRole('gridcell').boundingBox();
		assert(previousTile);
		await page.mouse.move(endpoint.x, endpoint.y);
		await page.mouse.down();
		await page.mouse.move(previousTile.x + previousTile.width / 2, endpoint.y, { steps: 6 });
		await previous
			.getByRole('slider', { name: 'Extend Layer 1 / Column 1', exact: true })
			.getByText('+34', { exact: true })
			.waitFor();
		await page.mouse.up();
		await last.waitFor({ state: 'detached' });
		await previous
			.getByRole('slider', { name: 'Extend Layer 1 / Column 1', exact: true })
			.waitFor();
		const shortened = (await matrix({ kind: 'Inspect' })).snapshot;
		assert.equal(
			shortened.cells.find((cell) => cell.id === original.id).definition.settings.extend,
			34
		);
		await grid.evaluate((element) => (element.scrollLeft = 0));
		await tile(2).click({ position: { x: 8, y: 55 } });
		await tile(2).and(grid.locator('[aria-selected="true"]')).waitFor();
		await tile(2).press('Delete');
		await tile(2).getByText('From Column 1', { exact: true }).waitFor();
		const removed = (await matrix({ kind: 'Inspect' })).snapshot;
		assert.deepEqual(
			removed.cells,
			shortened.cells.filter((cell) => cell.id !== override.id)
		);
		await page.getByTitle('Ctrl/Cmd+Z', { exact: true }).click();
		await tile(2).getByText('Media override', { exact: true }).waitFor();
		assert.deepEqual((await matrix({ kind: 'Inspect' })).snapshot, shortened);
		await page.getByTitle('Ctrl/Cmd+Shift+Z or Ctrl+Y', { exact: true }).click();
		await tile(2).getByText('From Column 1', { exact: true }).waitFor();
		assert.deepEqual((await matrix({ kind: 'Inspect' })).snapshot, removed);
		console.log(
			'Matrix Extend hover, endpoint drag, offscreen origin, conflict preview, cancel, keyboard, history, Play, project reload and Delete passed'
		);
	} finally {
		await browser?.close();
	}
}
