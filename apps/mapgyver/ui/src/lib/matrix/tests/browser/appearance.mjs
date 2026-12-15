import assert from 'node:assert/strict';

/** Presentation only: production grid, ordinary selection and renderer-state declarations. */
/** @param {import('playwright-core').Page} page */
export async function gridAppearanceChecks(page) {
	await page.getByRole('button', { name: 'Show Matrix grid', exact: true }).click();
	const editor = page.getByLabel('Grid editor A', { exact: true });
	const grid = editor.getByRole('grid');
	const cell = grid.locator('[role="gridcell"][title="Layer A / Column A"]');
	const empty = grid.locator('[role="gridcell"][title="Layer A / Column B"]');
	const other = grid.locator('[role="gridcell"][title="Layer B / Column A"]');
	const headingCard = grid.locator('.heading').first();
	const columnLine = headingCard.locator('.column-playback');
	const columnLineHandle = await columnLine.elementHandle();
	assert(columnLineHandle);
	const groupCard = grid.locator('.band').first();
	const toggleCell = page.getByRole('button', { name: 'Toggle Cell launch', exact: true });
	const toggleColumn = page.getByRole('button', { name: 'Toggle Column launch', exact: true });
	await page.getByRole('button', { name: 'Set grid custom colors', exact: true }).click();
	await page.mouse.move(0, 0);
	await page.waitForFunction(
		(node) => node?.classList.contains('custom-color'),
		await cell.elementHandle()
	);
	const before = await cell.boundingBox();
	assert(before);
	const styles = () =>
		cell.evaluate((node) => {
			const style = getComputedStyle(node, '::before');
			return {
				radius: parseFloat(style.borderRadius),
				border: style.borderColor,
				borderImage: style.borderImageSource,
				shadow: style.boxShadow,
				transform: style.transform,
				backgroundImage: style.backgroundImage,
				filter: getComputedStyle(node).filter,
				transition: style.transitionDuration,
				fill: style.backgroundColor
			};
		});
	const idle = await styles();
	assert(idle.radius >= 6 && idle.radius <= 8, 'Timeline-like relative-unit corners');
	assert.notEqual(idle.shadow, 'none', 'Populated Cells start as raised cards');
	await cell.hover({ position: { x: before.width * 0.8, y: before.height * 0.75 } });
	const hover = await styles();
	assert.equal(hover.transform, idle.transform, 'Hover does not lift a Cell');
	assert.equal(hover.shadow, idle.shadow, 'Hover does not deepen the Cell shadow');
	assert.equal(hover.filter, 'none', 'Hover does not brighten the Cell');
	assert.deepEqual(await cell.boundingBox(), before, 'Hover leaves hit bounds unchanged');
	await page.mouse.move(0, 0);
	await page.waitForFunction(
		({ node, baseline }) => node && getComputedStyle(node, '::before').borderColor === baseline,
		{ node: await cell.elementHandle(), baseline: idle.border }
	);
	assert.equal(
		await empty.evaluate((node) => getComputedStyle(node, '::before').boxShadow),
		'none',
		'Empty slots stay quiet'
	);
	const [layer, column, band] = await Promise.all(
		['[role="rowheader"][aria-label="Layer A"]', '.heading', '.band'].map((selector) =>
			grid
				.locator(selector)
				.first()
				.evaluate((node) => {
					const style = getComputedStyle(node);
					return { radius: parseFloat(style.borderRadius), shadow: style.boxShadow };
				})
		)
	);
	for (const header of [layer, column, band]) {
		assert.equal(header.radius, idle.radius, 'Headers and Cell cards share a corner treatment');
		assert.equal(
			header.shadow,
			idle.shadow,
			'Headers and Cell cards share their resting elevation'
		);
	}
	const wrap = await grid.locator('.column-wrap').first().boundingBox();
	const group = await grid.locator('.band').first().boundingBox();
	const heading = await grid.locator('.heading').first().boundingBox();
	assert(wrap && group && heading);
	assert(wrap.y < group.y && wrap.y + wrap.height > heading.y + heading.height);
	assert(wrap.x < group.x && wrap.x < heading.x, 'Column Group wraps its band and member headings');
	assert.equal(
		await grid
			.locator('.column-wrap')
			.first()
			.evaluate((node) => getComputedStyle(node).pointerEvents),
		'none'
	);
	await toggleCell.click();
	await page.waitForFunction(
		(node) => {
			if (node?.getAttribute('data-active') !== 'true') return false;
			const offset = new DOMMatrix(getComputedStyle(node, '::before').transform).m42;
			const rem = parseFloat(getComputedStyle(document.documentElement).fontSize);
			return Math.abs(offset + 0.15 * rem) < 0.00001;
		},
		await cell.elementHandle()
	);
	assert.equal(await cell.getAttribute('data-submitted'), 'true');
	assert(await headingCard.evaluate((node) => node.classList.contains('submitted')));
	assert.equal(
		await headingCard.getByRole('img', { name: 'Renderer submitted this mix' }).count(),
		0
	);
	assert.equal(await other.getAttribute('data-active'), 'false');
	assert.deepEqual(
		await cell.boundingBox(),
		before,
		'Elevation cannot change hit bounds or preview placement'
	);
	const playing = await styles();
	assert.equal(playing.fill, idle.fill, 'Active feedback preserves authored color');
	assert.notEqual(playing.shadow, idle.shadow, 'Playing Cells cast a stronger shadow');
	assert(!playing.shadow.includes('inset'), 'Playing Cells do not gain a separate border');
	assert.equal(playing.border, idle.border, 'Playing Cells keep their normal contour');
	assert.equal(await cell.locator('.cell-markers, .cell-request-marker').count(), 0);
	await cell.click({ position: { x: before.width * 0.8, y: before.height * 0.75 } });
	assert.equal(await cell.getAttribute('aria-selected'), 'true');
	await page.waitForFunction(
		(node) =>
			node && getComputedStyle(node, '::before').borderColor === getComputedStyle(node).borderColor,
		await cell.elementHandle()
	);
	const selected = await styles();
	assert.notEqual(selected.border, idle.border, 'Selection changes the face border color');
	assert.equal(selected.borderImage, 'none', 'Selection contour is visible on the face');
	assert.equal(selected.backgroundImage, 'none', 'Selection leaves the face free of overlays');
	assert.equal(selected.fill, idle.fill, 'Selection preserves the authored fill');
	assert.notEqual(selected.shadow, idle.shadow, 'Selection and active feedback coexist');
	const checkColumnHeader = async () => {
		const [title, launch, stop, card] = await Promise.all([
			headingCard.getByRole('button', { name: 'Column A', exact: true }).boundingBox(),
			headingCard.getByRole('button', { name: 'Launch Column A', exact: true }).boundingBox(),
			headingCard.getByRole('button', { name: 'Stop Column A', exact: true }).boundingBox(),
			headingCard.boundingBox()
		]);
		assert(title && launch && stop && card);
		assert(title.x + title.width <= launch.x && launch.x + launch.width <= stop.x);
		assert(Math.abs(title.y + title.height / 2 - (launch.y + launch.height / 2)) < 1);
		assert.equal(launch.y, stop.y);
		assert(stop.x + stop.width < card.x + card.width);
	};
	await checkColumnHeader();
	assert.equal(await headingCard.locator('.playback-rail').count(), 0);
	assert.equal(await columnLine.evaluate((node) => getComputedStyle(node).opacity), '0');
	await toggleColumn.click();
	await page.waitForFunction((node) => {
		const opacity = Number(getComputedStyle(node).opacity);
		return opacity > 0 && opacity < 1;
	}, columnLineHandle);
	assert.equal(await cell.getAttribute('data-submitted'), 'false');
	assert.equal(await cell.getAttribute('data-active'), 'true');
	assert.equal(await other.getAttribute('data-active'), 'false', 'A disabled Layer stays inactive');
	assert.equal(await other.getAttribute('data-requested'), 'true');
	assert.equal(await other.locator('.cell-request-marker').count(), 0);
	assert.equal(await empty.getAttribute('data-active'), 'false');
	assert(await headingCard.evaluate((node) => node.classList.contains('requested')));
	assert.equal(await headingCard.getByRole('img', { name: 'Requested column' }).count(), 0);
	assert.equal(await groupCard.getAttribute('data-group-requested'), 'true');
	assert.equal(await groupCard.getByRole('img', { name: 'Requested group' }).count(), 0);
	await checkColumnHeader();
	const playingColumn = await styles();
	assert.equal(
		playingColumn.shadow,
		selected.shadow,
		'Column and Cell launches use the same shadow'
	);
	assert.equal(
		playingColumn.transform,
		selected.transform,
		'Column and Cell launches lift equally'
	);
	const cellRail = cell.locator('.playback-rail');
	const [card, bar] = await Promise.all([cell.boundingBox(), cellRail.boundingBox()]);
	assert(card && bar, 'The active Cell shows a playback rail');
	assert(bar.x > card.x && bar.x + bar.width < card.x + card.width);
	assert(bar.y + bar.height < card.y + card.height);
	assert.equal(await cellRail.evaluate((node) => getComputedStyle(node).pointerEvents), 'none');
	await page.waitForFunction((node) => getComputedStyle(node).opacity === '1', columnLineHandle);
	assert.equal(await headingCard.locator('.playback-rail').count(), 0);
	assert.equal(await columnLine.evaluate((node) => getComputedStyle(node).pointerEvents), 'none');
	assert.equal(await other.locator('.playback-rail').count(), 0);
	await toggleColumn.click();
	await page.waitForFunction((node) => {
		const opacity = Number(getComputedStyle(node).opacity);
		const fill = node.querySelector('[data-matrix-weight="incoming"]');
		return fill && opacity > 0 && opacity < 1 && new DOMMatrix(getComputedStyle(fill).transform).m11 === 1;
	}, columnLineHandle);
	await page.waitForFunction((node) => getComputedStyle(node).opacity === '0', columnLineHandle);
	await toggleCell.click();
	await toggleCell.click();
	await page.waitForFunction(
		({ node, baseline }) =>
			node?.getAttribute('data-active') === 'false' &&
			getComputedStyle(node, '::before').boxShadow === baseline.shadow &&
			getComputedStyle(node, '::before').transform === baseline.transform,
		{
			node: await cell.elementHandle(),
			baseline: { shadow: idle.shadow, transform: idle.transform }
		}
	);
	assert.equal(
		await cell.getAttribute('aria-selected'),
		'true',
		'Interrupted playback paint does not change selection'
	);
	await page.emulateMedia({ reducedMotion: 'reduce' });
	assert.equal((await styles()).transition, '0s');
	assert.equal(
		await columnLine.evaluate((node) => getComputedStyle(node).transitionDuration),
		'0s'
	);
	await page.emulateMedia({ reducedMotion: 'no-preference' });
	const previous = await page.evaluate(() => document.documentElement.style.cssText);
	for (const { width, font, header, panel, text } of [
		{ width: 1000, font: 16, header: '#181818', panel: '#1f2021', text: '#bababa' },
		{ width: 600, font: 20, header: '#f0f0f0', panel: '#ffffff', text: '#202020' }
	]) {
		await page.setViewportSize({ width, height: 800 });
		await page.evaluate(
			({ font, header, panel, text }) => {
				const root = document.documentElement;
				root.style.fontSize = `${font}px`;
				root.style.setProperty('--gc-color-header', header);
				root.style.setProperty('--gc-color-panel', panel);
				root.style.setProperty('--gc-color-text', text);
			},
			{ font, header, panel, text }
		);
		await editor.evaluate((node) => {
			node.style.maxInlineSize = '28rem';
		});
		await cell.scrollIntoViewIfNeeded();
		await checkColumnHeader();
		const box = await cell.boundingBox();
		assert(box && box.width > 0 && box.height > 0);
		assert.equal(await cell.getAttribute('aria-selected'), 'true');
		assert.equal(Math.round((await styles()).radius * 10), Math.round(font * 0.44 * 10));
	}
	await page.evaluate((style) => {
		document.documentElement.style.cssText = style;
	}, previous);
	await page.setViewportSize({ width: 1000, height: 800 });
}
