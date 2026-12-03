import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { setTimeout as delay } from 'node:timers/promises';
import { screenParameterControls } from './screen-parameters.mjs';

const { chromium } = createRequire(import.meta.url)('playwright-core');

export async function verifyInnerWarpUi({ base, post }) {
	const browser = await chromium.launch({ headless: true });
	try {
		const page = await browser.newPage({ viewport: { width: 1600, height: 1000 } });
		page.setDefaultTimeout(8000);
		const errors = [];
		page.on('pageerror', (error) => errors.push(String(error)));
		let holdGrid = false;
		let sendHeldGrid;
		await page.routeWebSocket('**', (socket) => {
			const server = socket.connectToServer();
			socket.onMessage((message) => {
				const { intent } = JSON.parse(String(message));
				if (
					holdGrid &&
					intent?.namespace === 'mapgyver.screens' &&
					intent.payload?.edit?.handle?.kind === 'Grid'
				) {
					assert.equal(sendHeldGrid, undefined, 'only one geometry edit should be in flight');
					sendHeldGrid = () => server.send(message);
				} else server.send(message);
			});
		});
		const invoke = async (payload) => {
			const ack = await post('/api/ui/intent', {
				kind: 'invokeAppOperation',
				namespace: 'mapgyver.screens',
				operation: 'edit',
				payload
			});
			assert(ack.success, JSON.stringify(ack));
			return ack.result.value;
		};
		const { screen, surface: reference } = await invoke({
			kind: 'CreateScreen',
			label: 'Warp review'
		});
		assert.equal(reference.screen, screen);
		await invoke({ kind: 'RenameSurface', reference, label: 'Warp review surface' });
		const inspect = async () => (await invoke({ kind: 'InspectSurface', reference })).snapshot;
		const waitForWarp = async (test) => {
			const deadline = Date.now() + 5000;
			for (;;) {
				const snapshot = await inspect();
				if (test(snapshot.inner_warp)) return snapshot;
				assert(
					Date.now() < deadline,
					`timed out waiting for the warp edit: ${JSON.stringify(snapshot.inner_warp)}`
				);
				await delay(30);
			}
		};
		const waitForGrid = async (x, y, offsets) => {
			const deadline = Date.now() + 5000;
			for (;;) {
				const grid = (await inspect()).inner_warp.grid;
				if (grid.x === x && grid.y === y) {
					assert.equal(grid.offsets.length, offsets);
					return;
				}
				assert(Date.now() < deadline, `expected a ${x} × ${y} grid, got ${grid.x} × ${grid.y}`);
				await delay(40);
			}
		};
		await page.goto(base);
		await page
			.getByRole('tab')
			.filter({ hasText: /^Screens$/ })
			.click();
		await page
			.locator('section[aria-label="Screens"]')
			.getByRole('button', { name: (await inspect()).label, exact: true })
			.click();
		await page
			.getByRole('tab')
			.filter({ hasText: /^Screen Warping(?::|$)/ })
			.click();
		const warping = page.locator('section[aria-label^="Screen Warping"]');
		const controls = screenParameterControls(page);
		const settings = page
			.locator('.inspector')
			.getByRole('switch', { name: 'Inner Warp', exact: true });
		await settings.click();
		const modes = controls.choice('Mode');
		assert.equal(
			await warping.getByRole('combobox').count(),
			0,
			'warp settings belong in the Inspector'
		);
		const outline = warping.getByRole('group', { name: 'Surface mapping controls' });
		const ready = () =>
			page.waitForFunction(
				() =>
					document
						.querySelector('section[aria-label^="Screen Warping"]')
						?.getAttribute('aria-busy') === 'false'
			);
		const corners = warping.getByRole('button', { name: 'Corners', exact: true });
		const inner = warping.getByRole('button', { name: 'Inner', exact: true });
		const gridHandle = warping.locator('button[aria-label="Grid handle 2, 1"]');
		const corner = warping.locator('button[aria-label="Warp corner 1"]');
		const gridCorner = warping.locator('button[aria-label="Grid handle 1, 1"]');
		const passive = warping.locator('.inner-handles .passive-handle');
		const perspective = outline.locator('.corner-guide');
		await modes.selectOption('Grid');
		await controls.number('Grid X').waitFor();
		await controls.number('Grid Y').waitFor();
		await passive.first().waitFor();
		assert.equal(await passive.count(), 9);
		assert.equal(await gridHandle.count(), 0);
		await perspective.waitFor();
		const passiveSize = (await passive.first().boundingBox()).width;
		assert(await corner.isEnabled());
		await inner.click();
		assert.equal(await corner.count(), 0);
		assert.equal(await passive.count(), 0);
		assert(await gridHandle.isEnabled());
		assert((await gridHandle.boundingBox()).width > passiveSize);
		await perspective.waitFor();
		const drag = async (handle, x, y) => {
			const a = await handle.boundingBox(),
				rect = await outline.boundingBox();
			assert(a && rect);
			await page.mouse.move(a.x + a.width / 2, a.y + a.height / 2);
			await page.mouse.down();
			await page.mouse.move(rect.x + rect.width * x, rect.y + rect.height * y, { steps: 8 });
			await page.mouse.up();
			await ready();
		};
		const line = outline.locator('polyline.inner-line').first();
		const before = await line.getAttribute('points');
		const handleBounds = await gridHandle.boundingBox();
		const outlineBounds = await outline.boundingBox();
		assert(handleBounds && outlineBounds);
		holdGrid = true;
		await page.mouse.move(
			handleBounds.x + handleBounds.width / 2,
			handleBounds.y + handleBounds.height / 2
		);
		await page.mouse.down();
		await page.mouse.move(
			outlineBounds.x + outlineBounds.width * 0.51,
			outlineBounds.y + outlineBounds.height * 0.06
		);
		const deadline = Date.now() + 5000;
		while (!sendHeldGrid && Date.now() < deadline) await delay(20);
		assert(sendHeldGrid, 'the first grid edit should be held by the test');
		await page.mouse.move(
			outlineBounds.x + outlineBounds.width * 0.52,
			outlineBounds.y + outlineBounds.height * 0.11
		);
		await page.mouse.up();
		assert.equal((await inspect()).inner_warp.grid.offsets[1].y, 0);
		assert.notEqual(
			await line.getAttribute('points'),
			before,
			'guide follows the pointer through release before authoring'
		);
		assert.equal(await outline.getAttribute('data-geometry-presentation'), 'pending');
		holdGrid = false;
		sendHeldGrid();
		await ready();
		const grid = (await inspect()).inner_warp.grid;
		assert(Math.abs(grid.offsets[1].y - 0.11) < 0.01);
		await page.getByTitle('Ctrl/Cmd+Z', { exact: true }).click();
		await ready();
		assert.equal((await inspect()).inner_warp.grid.offsets[1].y, 0);
		await controls.setNumber('Grid X', 4);
		await waitForGrid(4, 2, 15);
		await controls.setNumber('Grid Y', 3);
		await waitForGrid(4, 3, 20);
		await warping.getByRole('button', { name: 'Grid handle 5, 4', exact: true }).waitFor();
		await ready();
		const originalQuad = (await inspect()).definition.quad;
		await drag(gridCorner, 0.09, 0.06);
		const deformed = await waitForWarp(({ grid }) => Math.abs(grid.offsets[0].x - 0.09) < 0.01);
		assert.deepEqual(deformed.definition.quad, originalQuad);
		assert(Math.abs(deformed.warp_guides.outline[0].x - 0.09) < 0.01);
		await gridCorner.dblclick({ delay: 35 });
		await waitForWarp(({ grid }) => grid.offsets[0].x === 0 && grid.offsets[0].y === 0);
		await page.getByTitle('Ctrl/Cmd+Z', { exact: true }).click();
		await waitForWarp(({ grid }) => grid.offsets[0].x === deformed.inner_warp.grid.offsets[0].x);
		const warpedBorder = outline.locator('polygon[data-surface-drop-target]');
		await page.waitForFunction(
			() =>
				document
					.querySelector('section[aria-label^="Screen Warping"] polygon[data-surface-drop-target]')
					?.getAttribute('points')
					?.split(' ').length > 4
		);
		const points = await warpedBorder.getAttribute('points');
		assert(points.split(' ').length > 4);
		await corners.click();
		assert.equal(await gridCorner.count(), 0);
		assert.equal(await passive.count(), 20);
		assert(await corner.isEnabled());
		assert.equal(await warpedBorder.getAttribute('points'), points);
		await perspective.waitFor();
		const inspector = page.locator('.inspector');
		await inspector.getByRole('switch', { name: 'Grid Handles', exact: true }).waitFor();
		await modes.selectOption('CustomPoints');
		await controls.number('Grid X').waitFor({ state: 'hidden' });
		await controls.number('Grid Y').waitFor({ state: 'hidden' });
		await inspector
			.getByRole('switch', { name: 'Grid Handles', exact: true })
			.waitFor({ state: 'hidden' });
		const pointFolder = inspector.getByRole('switch', { name: 'Warp Points', exact: true });
		await pointFolder.waitFor();
		const custom = await inspect();
		await invoke({
			kind: 'ConfigureSurface',
			reference,
			definition: { ...custom.definition, crop: { x: 0.1, y: 0.12, width: 0.8, height: 0.67 } }
		});
		await page
			.getByRole('tab')
			.filter({ hasText: /^Surface Source(?::|$)/ })
			.click();
		const source = page.locator('section[aria-label^="Surface Source"]').first();
		const sourceReady = () =>
			page.waitForFunction(
				() =>
					document
						.querySelector('section[aria-label^="Surface Source"]')
						?.getAttribute('aria-busy') === 'false'
			);
		const toolbar = source.getByRole('toolbar', { name: 'View navigation' });
		const cropTool = toolbar.getByRole('button', { name: 'Crop', exact: true });
		const pointsTool = toolbar.getByRole('button', { name: 'Custom Points', exact: true });
		for (const tool of [cropTool, pointsTool]) {
			assert.equal((await tool.textContent()).trim(), '');
			await tool.locator('img').waitFor();
		}
		assert.equal(await cropTool.getAttribute('aria-pressed'), 'true');
		const sourceView = source.getByRole('application', { name: 'Surface source view' });
		await sourceView.evaluate((element) => (element.style.width = '15rem'));
		assert(await toolbar.evaluate((element) => element.scrollWidth <= element.clientWidth));
		const rows = await toolbar
			.locator(':scope > div')
			.evaluateAll((sections) => sections.map((section) => section.getBoundingClientRect().top));
		assert(new Set(rows).size > 1, 'toolbar sections share several rows in a narrow editor');
		await sourceView.evaluate((element) => (element.style.width = ''));
		await pointsTool.click();
		assert.equal(await pointsTool.getAttribute('aria-pressed'), 'true');
		assert.equal(await source.getByRole('button', { name: /^(Add|Remove) Point$/ }).count(), 0);
		const placement = source.getByRole('button', { name: 'Source warp placement area' });
		await placement.click({ position: { x: 20, y: 20 } });
		assert.equal((await inspect()).inner_warp.custom_points.length, 0);
		await page.evaluate(() => {
			document.addEventListener(
				'pointerup',
				(event) => {
					const element = document.querySelector('[aria-label="Source warp placement area"]');
					if (!element) return;
					const rect = element.getBoundingClientRect();
					document.body.dataset.testAnchor = JSON.stringify({
						x: (event.clientX - rect.x) / rect.width,
						y: (event.clientY - rect.y) / rect.height
					});
				},
				{ once: true, capture: true }
			);
		});
		const bounds = await placement.boundingBox();
		assert(bounds);
		await placement.dblclick({
			position: { x: bounds.width * 0.4, y: bounds.height * 0.55 },
			delay: 35
		});
		const pointHandle = source.getByRole('button', { name: 'Source warp point 1' });
		await pointHandle.waitFor();
		const [point] = (await inspect()).inner_warp.custom_points;
		const anchor = JSON.parse(await page.locator('body').getAttribute('data-test-anchor'));
		assert(anchor, 'recorded the placement pointer on the live crop');
		assert(Math.abs(point.source.x - anchor.x) < 0.00001);
		assert(Math.abs(point.source.y - anchor.y) < 0.00001);
		await page.getByTitle('Ctrl/Cmd+Z', { exact: true }).click();
		await pointHandle.waitFor({ state: 'hidden' });
		assert.equal((await inspect()).inner_warp.custom_points.length, 0);
		await page.getByTitle('Ctrl/Cmd+Shift+Z or Ctrl+Y', { exact: true }).click();
		await pointHandle.waitFor();
		assert.deepEqual((await inspect()).inner_warp.custom_points, [point]);
		await pointFolder.click();
		await inspector.getByRole('switch', { name: 'Warp Point', exact: true }).waitFor();
		await pointHandle.click({ trial: true });
		await sourceReady();
		const anchorBounds = await pointHandle.boundingBox();
		const cropBounds = await placement.boundingBox();
		assert(anchorBounds && cropBounds);
		await page.mouse.move(
			anchorBounds.x + anchorBounds.width / 2,
			anchorBounds.y + anchorBounds.height / 2
		);
		await page.mouse.down();
		await page.mouse.move(
			cropBounds.x + cropBounds.width * 0.48,
			cropBounds.y + cropBounds.height * 0.57,
			{ steps: 6 }
		);
		await page.mouse.up();
		await sourceReady();
		const relocatedSnapshot = await waitForWarp(
			({ custom_points: [point] }) => Math.abs(point?.source.x - 0.48) < 0.015
		);
		const [relocated] = relocatedSnapshot.inner_warp.custom_points;
		assert.equal(relocated.id, point.id);
		assert.deepEqual(relocated.destination, point.destination);
		await pointHandle.dblclick({ delay: 35 });
		await pointHandle.waitFor({ state: 'hidden' });
		assert.equal((await inspect()).inner_warp.custom_points.length, 0);
		await page.getByTitle('Ctrl/Cmd+Z', { exact: true }).click();
		await pointHandle.waitFor();
		assert.deepEqual((await inspect()).inner_warp.custom_points, [relocated]);
		await page
			.getByRole('tab')
			.filter({ hasText: /^Screen Warping(?::|$)/ })
			.click();
		await inner.click();
		const destinationHandle = warping.getByRole('button', { name: 'Custom warp handle 1' });
		await drag(destinationHandle, 0.46, 0.6);
		const [moved] = (await inspect()).inner_warp.custom_points;
		assert.deepEqual(moved.source, relocated.source);
		assert(Math.abs(moved.destination.x - 0.46) < 0.01);
		await destinationHandle.dblclick({ delay: 35 });
		await waitForWarp(
			({ custom_points: [point] }) =>
				point?.destination.x === relocated.source.x && point.destination.y === relocated.source.y
		);
		await modes.selectOption('Grid');
		await controls.number('Grid X').waitFor();
		assert.equal(await controls.number('Grid X').inputValue(), '4');
		assert.equal(await controls.number('Grid Y').inputValue(), '3');
		await pointFolder.waitFor({ state: 'hidden' });
		assert.deepEqual(errors, []);
	} finally {
		await browser.close();
	}
}
