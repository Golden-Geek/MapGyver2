import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { observeRejectedRequests } from './intent-observer.mjs';

const { chromium } = createRequire(import.meta.url)('playwright-core');

export async function verifyCreationCatalogsUi({ base }) {
	const browser = await chromium.launch({ headless: true });
	const page = await browser.newPage({ viewport: { width: 1600, height: 1000 } });
	page.setDefaultTimeout(5000);
	const errors = [];
	page.on('pageerror', (error) => errors.push(String(error)));
	const rejected = observeRejectedRequests(page, () => 'creation catalogs');
	const tab = (name) => page.getByRole('tab').filter({ hasText: new RegExp(`^${name}$`) });
	const panel = (name) => page.locator(`section[aria-label="${name}"]`);
	const expected = {
		Files: ['Picture', 'Video'],
		Generators: ['Solid Color', 'Text', 'Shader', 'Web'],
		Inputs: ['Webcam', 'Kinect v2', 'Shared Texture', 'NDI', 'OMT'],
		Compositing: ['Composition', 'Matrix', 'Sequence', 'Reference'],
		Simulation: ['Particle System']
	};
	const item = (name) => page.getByRole('menuitem', { name, exact: true });
	const labels = async (menu) =>
		(await menu.locator('.gc-context-item-label').allTextContents())
			.map((label) => label.trim())
			.sort();
	async function mediaMenu() {
		await panel('Medias')
			.getByRole('button', { name: 'Add child item', exact: true })
			.first()
			.click();
		await item('Folder').waitFor();
		assert.deepEqual(
			await labels(page.locator('.gc-context-menu:not(.gc-context-submenu)')),
			['Folder', ...Object.keys(expected)].sort()
		);
	}
	try {
		await page.goto(base);
		await tab('Medias').click();
		await mediaMenu();
		for (const [category, entries] of Object.entries(expected)) {
			await item(category).hover();
			await item(entries[0]).waitFor();
			assert.deepEqual(await labels(page.locator('.gc-context-submenu')), [...entries].sort());
		}
		await item('Folder').click();
		await panel('Medias').getByRole('button', { name: 'Folder', exact: true }).click();
		await panel('Medias')
			.getByRole('button', { name: 'Folder', exact: true })
			.click({ button: 'right' });
		await page.getByRole('menuitem', { name: /^Add(?:\s|$)/ }).hover();
		await item('Generators').hover();
		await item('Solid Color').waitFor();
		assert.equal(await page.getByRole('menuitem', { name: 'Channel', exact: true }).count(), 0);
		await page.keyboard.press('Escape');
		await mediaMenu();
		await item('Generators').hover();
		await item('Solid Color').click();
		const mediaPanel = panel('Medias');
		await mediaPanel.getByRole('button', { name: 'Solid Color', exact: true }).waitFor();
		const managerId = await mediaPanel.getByRole('tree').getAttribute('data-node-id');
		assert(managerId);
		await mediaPanel.getByRole('button', { name: 'Folder', exact: true }).click();
		const inspector = page.locator('.inspector[data-panel-id="inspector"]');
		await inspector.locator('.inspector-header').getByText('Folder', { exact: true }).waitFor();
		await inspector.getByTitle('Inspect parent node', { exact: true }).click();
		await inspector.locator(`.inspector-header[data-node-id="${managerId}"]`).waitFor();
		const content = inspector.locator('.inspector-content');
		assert.equal(
			await content.locator('.custom-component, .node-inspector.nested, form').count(),
			0
		);
		assert.equal((await content.innerText()).trim(), '');
		const transportIcons = [];
		const loadedIcon = (image) =>
			image.evaluate(async (element) => {
				await element.decode();
				return element.currentSrc;
			});
		for (const name of ['Shared Texture', 'NDI', 'OMT']) {
			await mediaMenu();
			await item('Inputs').hover();
			const option = item(name);
			const menuIcon = await loadedIcon(option.locator('img'));
			await option.click();
			const row = mediaPanel.locator('.outliner-item-content').filter({
				has: page.getByRole('button', { name, exact: true })
			});
			assert.equal(await loadedIcon(row.locator('.outliner-item-icon')), menuIcon, name);
			transportIcons.push(menuIcon);
		}
		assert.equal(new Set(transportIcons).size, 3, 'each transport should use its own icon');
		await tab('Screens').click();
		const screens = panel('Screens');
		const initial = await screens.getByRole('button', { name: 'Screen', exact: true }).count();
		await screens
			.getByTitle('Create Screen')
			.getByRole('button', { name: 'Add child item' })
			.click();
		await screens
			.getByRole('button', { name: initial ? 'Screen 2' : 'Screen', exact: true })
			.waitFor();
		assert.equal(
			await page
				.getByText(/^(Create Screen|Screen Operation|Screen Script|Media Operation|Media Script)$/)
				.count(),
			0
		);
		assert.deepEqual(errors, []);
		assert.deepEqual(rejected, []);
		console.log(
			JSON.stringify({
				result: 'pass',
				scope:
					'object-only Media/Folder catalogs, distinct transport icons, plain Medias Inspector and direct Screen creation'
			})
		);
	} finally {
		await browser.close();
	}
}
