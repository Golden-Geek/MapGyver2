import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { setTimeout as delay } from 'node:timers/promises';
import { isDeepStrictEqual } from 'node:util';
import { observeRejectedRequests } from './intent-observer.mjs';
const { chromium } = createRequire(import.meta.url)('playwright-core');

export async function verifyMatrixDragUi({ base, edit }) {
	const { reference } = await edit({
		kind: 'CreateMedia',
		media_kind: 'Matrix',
		label: 'Drag grid'
	});
	const matrix = (operation) => edit({ kind: 'Matrix', media: reference.media, edit: operation });
	const inspect = async () => (await matrix({ kind: 'Inspect' })).snapshot;
	const initial = await inspect();
	const [a, b, c] = initial.items;
	await matrix({
		kind: 'CreateCellMedia',
		layer: a.id.id,
		column: initial.columns[0].id,
		media_kind: 'SolidColor'
	});
	const {
		items: [group]
	} = await matrix({ kind: 'AddGroup', parent: null, label: 'Stack' });
	const browser = await chromium.launch({ headless: true });
	const page = await browser.newPage({ viewport: { width: 1600, height: 1200 } });
	page.setDefaultTimeout(7000);
	const errors = [];
	page.on('pageerror', (error) => errors.push(String(error)));
	const rejected = observeRejectedRequests(page, () => 'Matrix drag sorting');
	async function wait(read, predicate) {
		const deadline = Date.now() + 7000;
		while (true) {
			const value = await read();
			if (predicate(value)) return value;
			assert(Date.now() < deadline, JSON.stringify(value));
			await delay(25);
		}
	}
	try {
		await page.goto(base);
		await page
			.getByRole('tab')
			.filter({ hasText: /^Medias$/ })
			.click();
		await page
			.getByRole('region', { name: 'Medias', exact: true })
			.getByRole('button', { name: 'Drag grid', exact: true })
			.click();
		await page
			.getByRole('tab')
			.filter({ hasText: /^Matrix(?::|$)/ })
			.click();
		const grid = page.getByRole('grid', { name: 'Scrollable Matrix grid', exact: true });
		const row = (id) => grid.locator(`[data-matrix-drop="Item"][data-row-id="${id}"]`);
		const column = (id) => grid.locator(`[data-matrix-drop="Column"][data-column-id="${id}"]`);
		const band = (id) => grid.locator(`[data-column-group-id="${id}"]`);
		const insertion = grid.locator('xpath=..').locator('[data-matrix-column-insertion]');
		async function drag(
			source,
			target,
			position,
			predicate,
			{ sourceX = 20, sourceY = 30, checkHint } = {}
		) {
			const before = await inspect();
			await page.waitForFunction(
				({ rows, columns }) => {
					const ids = (kind, key) =>
						[...document.querySelectorAll(`[data-matrix-drop="${kind}"]`)].map(
							(element) => element.dataset[key]
						);
					return (
						JSON.stringify(ids('Item', 'rowId')) === JSON.stringify(rows) &&
						JSON.stringify(ids('Column', 'columnId')) === JSON.stringify(columns)
					);
				},
				{ rows: before.items.map((row) => row.id.id), columns: before.columns.map(({ id }) => id) }
			);
			await wait(
				() => source.getAttribute('draggable'),
				(value) => value === 'true'
			);
			const sourceBounds = await source.boundingBox(),
				targetBounds = await target.boundingBox();
			await page.mouse.move(sourceBounds.x + sourceX, sourceBounds.y + sourceY);
			await page.mouse.down();
			await page.mouse.move(targetBounds.x + position.x, targetBounds.y + position.y, { steps: 5 });
			await page.mouse.move(targetBounds.x + position.x, targetBounds.y + position.y);
			await checkHint?.(target, targetBounds);
			await page.mouse.up();
			assert.equal(await insertion.count(), 0, 'Drop clears the insertion guide');
			const after = await wait(inspect, predicate);
			assert.notDeepEqual(after, before);
			assert.deepEqual(
				after.cells,
				before.cells,
				'moving rows/Columns retains exact owned Cell/media identities'
			);
			await page.getByTitle('Ctrl/Cmd+Z', { exact: true }).click();
			await wait(inspect, (state) => isDeepStrictEqual(state, before));
			await page.getByTitle('Ctrl/Cmd+Shift+Z or Ctrl+Y', { exact: true }).click();
			await wait(inspect, (state) => isDeepStrictEqual(state, after));
		}
		await drag(
			row(c.id.id),
			row(b.id.id),
			{ x: 40, y: 4 },
			(state) => state.items[1].id.id === c.id.id
		);
		await drag(
			row(a.id.id),
			row(group.id),
			{ x: 40, y: 16 },
			(state) => state.items.find((row) => row.id.id === a.id.id).parent === group.id
		);
		await drag(
			row(b.id.id),
			row(group.id),
			{ x: 40, y: 16 },
			(state) => state.items.find((row) => row.id.id === b.id.id).parent === group.id
		);
		await drag(
			row(b.id.id),
			row(a.id.id),
			{ x: 40, y: 4 },
			(state) => state.items.filter((row) => row.parent === group.id)[0].id.id === b.id.id
		);
		await drag(
			row(group.id),
			row(c.id.id),
			{ x: 40, y: 4 },
			(state) => state.items[0].id.id === group.id,
			{ sourceX: 64, sourceY: 16 }
		);
		await drag(
			row(a.id.id),
			grid.getByRole('toolbar', { name: 'Matrix actions', exact: true }),
			{ x: 200, y: 25 },
			(state) => state.items.at(-1).id.id === a.id.id && state.items.at(-1).parent === null
		);
		await drag(
			column(initial.columns[2].id),
			column(initial.columns[1].id),
			{ x: 3, y: 20 },
			(state) => state.columns[1].id === initial.columns[2].id
		);
		await drag(
			column(initial.columns[0].id),
			column(initial.columns[2].id),
			{ x: 115, y: 20 },
			(state) => state.columns[0].id === initial.columns[2].id
		);
		assert.equal((await matrix({ kind: 'InspectPlayback' })).snapshot.desired_column, null);
		const beforeCancel = await inspect();
		const bounds = await row(c.id.id).boundingBox();
		await page.mouse.move(bounds.x + 20, bounds.y + 30);
		await page.mouse.down();
		await page.mouse.move(bounds.x + 60, bounds.y + 50, { steps: 5 });
		await page.keyboard.press('Escape');
		await page.mouse.up();
		assert.deepEqual(await inspect(), beforeCancel, 'Escape cancels an unfinished drag');
		assert.equal(await grid.locator('[data-matrix-drop-position]').count(), 0);
		await grid.getByRole('button', { name: 'Launch Column 1', exact: true }).click();
		const playback = await wait(
			async () => (await matrix({ kind: 'InspectPlayback' })).snapshot,
			(state) => state.desired_column === initial.columns[0].id
		);
		await drag(
			column(initial.columns[1].id),
			column(initial.columns[2].id),
			{ x: 3, y: 20 },
			(state) => state.columns[0].id === initial.columns[1].id
		);
		assert.equal(
			(await matrix({ kind: 'InspectPlayback' })).snapshot.desired_column,
			playback.desired_column
		);
		const [first, second, movingColumn] = initial.columns.map(({ id }) => id);
		const { group: outer } = await matrix({ kind: 'AddColumnGroup', parent: null, label: 'Show' });
		const { group: nested } = await matrix({
			kind: 'AddColumnGroup',
			parent: outer,
			label: 'Scenes'
		});
		for (const [id, parent] of [
			[first, outer],
			[second, nested]
		]) {
			await matrix({ kind: 'MoveColumnItem', item: { kind: 'Column', id }, parent, after: null });
		}
		const outerBand = band(outer);
		const nestedBand = band(nested);
		await nestedBand.waitFor();
		await wait(
			() => grid.getAttribute('aria-colcount'),
			(count) => count === String(initial.columns.length + 2)
		);
		const { width: outerWidth } = await outerBand.boundingBox();
		const near = (actual, expected) => Math.abs(actual - expected) < 2;
		const checkEdge = (side) => async (target, bounds) => {
			assert.equal(await target.getAttribute('data-matrix-drop-position'), side);
			const guide = await insertion.boundingBox();
			const heading = await column(first).boundingBox();
			assert(guide && heading);
			assert(near(guide.x + guide.width / 2, bounds.x + (side === 'right' ? bounds.width : 0)));
			assert(near(guide.y, bounds.y), 'Guide begins at the target Group level');
			assert(near(guide.y + guide.height, heading.y + heading.height));
			assert(guide.height > bounds.height, 'Guide spans the Column header below the Group');
		};
		const checkInside = async (target) => {
			assert.equal(await target.getAttribute('data-matrix-drop-position'), 'inside');
			assert.equal(await insertion.count(), 0);
		};
		const groupFacts = (state) => ({
			outer: state.column_groups.find((group) => group.id === outer),
			nested: state.column_groups.find((group) => group.id === nested),
			moving: state.columns.find((column) => column.id === movingColumn)
		});
		await drag(
			column(movingColumn),
			outerBand,
			{ x: outerWidth - 4, y: 12 },
			(state) => {
				const { outer, moving } = groupFacts(state);
				return moving.parent === null && moving.axis_index === outer.axis_start + outer.axis_count;
			},
			{
				sourceY: 12,
				checkHint: async (target, bounds) => {
					await checkEdge('right')(target, bounds);
					await page.screenshot({ path: 'target/matrix-column-group-insertion.png' });
				}
			}
		);
		await drag(
			column(movingColumn),
			outerBand,
			{ x: 4, y: 12 },
			(state) => {
				const { outer, moving } = groupFacts(state);
				return moving.parent === null && moving.axis_index + 1 === outer.axis_start;
			},
			{ sourceY: 12, checkHint: checkEdge('left') }
		);
		await drag(
			column(movingColumn),
			outerBand,
			{ x: outerWidth / 4, y: 12 },
			(state) => groupFacts(state).moving.parent === outer,
			{ sourceY: 12, checkHint: checkInside }
		);
		await drag(
			column(movingColumn),
			nestedBand,
			{ x: 4, y: 12 },
			(state) => {
				const { nested, moving } = groupFacts(state);
				return moving.parent === outer && moving.axis_index + 1 === nested.axis_start;
			},
			{ sourceY: 12, checkHint: checkEdge('left') }
		);
		const beforeInvalid = await inspect();
		await outerBand.hover({ position: { x: 20, y: 12 } });
		await page.mouse.down();
		await nestedBand.hover();
		await nestedBand.hover();
		assert.equal(await nestedBand.getAttribute('data-matrix-drop-position'), null);
		assert.equal(await insertion.count(), 0);
		await page.mouse.up();
		assert.deepEqual(await inspect(), beforeInvalid, 'A Group cannot move into its descendant');
		await drag(
			nestedBand,
			outerBand,
			{ x: 4, y: 12 },
			(state) => {
				const { outer, nested } = groupFacts(state);
				return (
					nested.parent === null &&
					nested.ordinal + 1 === outer.ordinal &&
					state.columns.find((column) => column.id === second).parent === nested.id
				);
			},
			{ sourceY: 12, checkHint: checkEdge('left') }
		);
		const { items: added } = await matrix({ kind: 'AddLayers', parent: null, count: 128 });
		const beforeLargeDrag = await inspect();
		await wait(
			() => grid.getAttribute('aria-rowcount'),
			(count) => count === String(beforeLargeDrag.items.length + 2)
		);
		const moving = await row(c.id.id).boundingBox();
		await page.mouse.move(moving.x + 20, moving.y + 30);
		await page.mouse.down();
		await page.mouse.move(moving.x + 60, moving.y + 50, { steps: 5 });
		await grid.evaluate((element) => {
			element.scrollTop = element.scrollHeight;
			element.dispatchEvent(new Event('scroll'));
		});
		await wait(
			() => row(c.id.id).count(),
			(count) => count === 0
		);
		const destination = row(added.at(-1).id);
		await destination.waitFor();
		const landing = await destination.boundingBox();
		assert(
			(await grid.getByRole('rowheader').count()) < 30,
			'held drag does not mount the whole Matrix'
		);
		await page.mouse.move(landing.x + 40, landing.y + landing.height - 4, { steps: 5 });
		await page.mouse.move(landing.x + 40, landing.y + landing.height - 4);
		await page.mouse.up();
		const reordered = await wait(inspect, (state) => state.items.at(-1).id.id === c.id.id);
		await page.getByTitle('Ctrl/Cmd+Z', { exact: true }).click();
		await wait(inspect, (state) => isDeepStrictEqual(state, beforeLargeDrag));
		await page.getByTitle('Ctrl/Cmd+Shift+Z or Ctrl+Y', { exact: true }).click();
		await wait(inspect, (state) => isDeepStrictEqual(state, reordered));

		await matrix({ kind: 'AddColumns', parent: outer, count: 40 });
		await wait(
			() => grid.getAttribute('aria-colcount'),
			(count) => Number(count) === initial.columns.length + 42
		);
		const beforeClippedDrag = await inspect();
		// The wide Group is cut off by both the viewport and the virtualized axis page.
		const viewport = await grid.boundingBox();
		const groupBounds = await outerBand.boundingBox();
		const edge = await grid.evaluate((element) => element.clientWidth);
		assert(groupBounds.x + groupBounds.width > viewport.x + edge);
		await column(second).hover({ position: { x: 30, y: 12 } });
		await page.mouse.down();
		await page.mouse.move(viewport.x + edge - 6, groupBounds.y + 12, { steps: 5 });
		await page.mouse.move(viewport.x + edge - 6, groupBounds.y + 12);
		await checkInside(outerBand);
		await page.keyboard.press('Escape');
		await page.mouse.up();
		assert.deepEqual(await inspect(), beforeClippedDrag);
		assert.equal(await grid.locator('[data-matrix-drop-position]').count(), 0);
		assert.deepEqual(errors, []);
		assert.deepEqual(rejected, []);
		await page.screenshot({ path: 'target/m07-drag-ui.png' });
		console.log(
			JSON.stringify({
				result: 'pass',
				scope:
					'Layer/Group before/inside/root drags, Column and Column Group sibling/inside guides and placement, descendant rejection, subtree retention, exact one-step Undo/Redo, Escape cancellation, stable playback and bounded drag lifetime',
				browser: browser.version()
			})
		);
	} catch (error) {
		await page.screenshot({ path: 'target/m07-drag-ui-failure.png' }).catch(() => {});
		console.error(
			JSON.stringify({
				errors,
				rejected,
				body: (await page.locator('body').innerText()).slice(-5000)
			})
		);
		throw error;
	} finally {
		await browser.close();
	}
}
