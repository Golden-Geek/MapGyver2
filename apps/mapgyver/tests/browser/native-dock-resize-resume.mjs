import assert from 'node:assert/strict';
import { pathToFileURL } from 'node:url';
import { openNativeEditor } from './native-editor.mjs';

/** Use real Dockview input and model Windows delivering the release to another app. */
export async function verifyDockResizeResume(page) {
	const manager = page.locator('[data-panel-id="media-manager"]');
	await page.locator('[data-content-panel-id="media-manager"]').click();
	await manager.getByRole('button', { name: 'Add child item', exact: true }).click();
	await page.getByRole('menuitem', { name: 'Simulation', exact: true }).hover();
	await page.getByRole('menuitem', { name: 'Particle System', exact: true }).click();
	await manager.getByRole('button', { name: 'Open Particle Editor', exact: true }).click();
	const panel = page.locator('[data-panel-id="particle-editor"]');
	const preview = panel.getByLabel('Live particle simulation');
	const installed = panel.locator('[data-preview-installed="true"]');
	await installed.waitFor({ timeout: 15000 });
	const aperture = panel.getByRole('application', { name: 'Particle 3D viewport' });
	const width = () => aperture.evaluate((element) => element.getBoundingClientRect().width);
	const cdp = await page.context().newCDPSession(page);
	const originalSession = await preview.getAttribute('data-preview-session');
	assert(originalSession);
	async function beginResize() {
		const group = panel.locator('xpath=ancestor::*[contains(@class,"dv-groupview")][1]');
		const box = await group.boundingBox();
		assert(box);
		const sashes = await page
			.locator('.dv-sash.dv-enabled')
			.evaluateAll((elements) =>
				elements.map((element) => element.getBoundingClientRect().toJSON())
			);
		const right = sashes.find(
			({ x, width, height }) => height > 150 && Math.abs(x + width / 2 - box.x - box.width) < 10
		);
		assert(right, 'The fixture needs an enabled right-hand dock sash');
		const x = right.x + right.width / 2;
		const y = right.y + right.height / 2;
		const before = await width();
		await page.mouse.move(x, y);
		await page.mouse.down();
		await page.mouse.move(x - 40, y, { steps: 5 });
		const resized = await width();
		assert(Math.abs(resized - before) > 20, 'Held primary mouse button resizes the panel');
		return { x, y, resized };
	}
	try {
		const missedRelease = await beginResize();
		await cdp.send('Input.dispatchMouseEvent', {
			type: 'mouseMoved',
			x: missedRelease.x + 20,
			y: missedRelease.y,
			button: 'none',
			buttons: 0
		});
		assert.equal(await width(), missedRelease.resized, 'Unpressed motion must not resume a drag');
		await page.mouse.up();

		const lostFocus = await beginResize();
		await page.evaluate(() => window.dispatchEvent(new Event('blur')));
		await page.mouse.move(lostFocus.x + 40, lostFocus.y, { steps: 4 });
		assert.equal(await width(), lostFocus.resized, 'Window blur must end the current sash drag');
		await page.mouse.up();

		const normal = await beginResize();
		await page.mouse.up();
		await page.mouse.move(normal.x + 40, normal.y, { steps: 4 });
		assert.equal(
			await width(),
			normal.resized,
			'A subsequent resize can start and finish normally'
		);
		await installed.waitFor();
		await page.locator('[data-native-preview-retirement-layer]').waitFor({ state: 'detached' });
		assert.equal(await preview.getAttribute('data-preview-session'), originalSession);
		return {
			missedRelease: true,
			blur: true,
			subsequentResize: true,
			previewSessionRetained: true
		};
	} finally {
		await page.mouse.up();
		await cdp.detach();
	}
}

if (process.argv[1] && pathToFileURL(process.argv[1]).href === import.meta.url) {
	const native = await openNativeEditor();
	try {
		console.log(JSON.stringify(await verifyDockResizeResume(native.page)));
	} finally {
		await native.close();
	}
}
