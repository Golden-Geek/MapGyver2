import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { setTimeout as delay } from 'node:timers/promises';
import { CHANNELS } from './channels-inspector.mjs';
import { observeRejectedRequests } from './intent-observer.mjs';
import { screenParameterControls } from './screen-parameters.mjs';

const { chromium } = createRequire(import.meta.url)('playwright-core');

export async function verifyWorkbenchUi({ base, post, edit, inspectMedia }) {
	const browser = await chromium.launch({ headless: true });
	const page = await browser.newPage({ viewport: { width: 1600, height: 1000 } });
	page.setDefaultTimeout(5000);
	const errors = [];
	page.on('pageerror', (error) => errors.push(String(error)));
	let stage = 'startup';
	const rejected = observeRejectedRequests(page, () => stage);
	const tab = (label) => page.getByRole('tab').filter({ hasText: new RegExp(`^${label}(?::|$)`) });
	const region = (name) => page.locator(`section[aria-label="${name}"]`);
	async function wait(read, predicate) {
		const deadline = Date.now() + 7000;
		while (true) {
			const value = await read();
			if (predicate(value)) return value;
			assert(Date.now() < deadline, `${stage}: ${JSON.stringify(value)}`);
			await delay(25);
		}
	}
	async function inspectScreens() {
		const ack = await post('/api/ui/intent', {
			kind: 'invokeAppOperation',
			namespace: 'mapgyver.screens',
			operation: 'edit',
			payload: { kind: 'InspectManager' }
		});
		assert(ack.success, JSON.stringify(ack));
		return ack.result.value.snapshot;
	}
	const controls = screenParameterControls(page);
	async function createMenu(name, category, parent = region('Medias')) {
		await parent.getByRole('button', { name: 'Add child item', exact: true }).first().click();
		if (category) await page.getByRole('menuitem', { name: category, exact: true }).hover();
		await page.getByRole('menuitem', { name, exact: true }).click();
	}
	async function assertCanvas(name) {
		const panel = region(name);
		const outer = await panel.boundingBox();
		const canvas = await panel.locator('.editor-canvas').boundingBox();
		assert(
			canvas.width >= outer.width * 0.95 && canvas.height >= outer.height * 0.8,
			`${name} uses its panel`
		);
		assert.equal(
			await panel.locator('input:not([aria-label="Zoom"]),select,fieldset').count(),
			0,
			`${name} parameters belong in Inspector`
		);
	}
	try {
		await page.goto(base);
		stage = 'media tree folder creation and inspector';
		await tab('Medias').click();
		await createMenu('Folder');
		const mediaTree = region('Medias');
		const mediaRow = (label) => mediaTree.getByRole('treeitem', { name: label, exact: true });
		const selectMedia = (label) =>
			mediaRow(label).getByRole('button', { name: label, exact: true }).click();
		async function createMedia(kind, name, category, parent = null) {
			const before = new Set((await inspectMedia()).media.map(({ id }) => id));
			await createMenu(name, category, parent ?? undefined);
			const created = (state) =>
				state.media.find(({ id, media_kind }) => media_kind === kind && !before.has(id));
			return created(await wait(inspectMedia, created));
		}
		await selectMedia('Folder');
		await controls.rename('Folder', 'Clips');
		const solid = await createMedia('SolidColor', 'Solid Color', 'Generators', mediaRow('Clips'));
		await selectMedia(solid.label);
		const channels = page.locator(CHANNELS);
		const channelTitle = channels.locator('.title-text').filter({ hasText: /^Channel 1$/ });
		await channelTitle.dblclick();
		await channels.locator('input.node-title-input').fill('Nested channel');
		await channels.locator('input.node-title-input').press('Enter');
		await wait(
			inspectMedia,
			({ media }) => media.find(({ id }) => id === solid.id)?.channels[0].label === 'Nested channel'
		);
		assert.equal(await mediaRow('Nested channel').count(), 0);
		await page.screenshot({ path: 'target/mapgyver-workbench-media.png' });

		stage = 'Screens tree and full-panel warping';
		await tab('Screens').click();
		const screens = region('Screens');
		if (!(await inspectScreens()).screens.length) {
			await screens
				.getByTitle('Create Screen', { exact: true })
				.getByRole('button', { name: 'Add child item', exact: true })
				.click();
		}
		const {
			screens: [screen]
		} = await wait(inspectScreens, ({ screens }) => screens.length > 0);
		await screens.getByRole('button', { name: screen.label, exact: true }).click();
		await controls.choice('Target').waitFor();
		await controls.rename(screen.label, 'Main output');
		await wait(inspectScreens, (value) => value.screens[0]?.label === 'Main output');
		await screens.getByRole('button', { name: screen.surfaces[0].label, exact: true }).click();
		await tab('Screen Warping').click();
		const managerBounds = await screens.boundingBox();
		const editorBounds = await region('Screen Warping').boundingBox();
		assert(editorBounds.width > managerBounds.width * 1.5, 'Default layout prioritizes the editor');
		await assertCanvas('Screen Warping');
		await page.screenshot({ path: 'target/mapgyver-workbench-screen.png' });
		await tab('Surface Source').click();
		await assertCanvas('Surface Source');
		await controls.rename(screen.surfaces[0].label, 'Mapped surface');
		await wait(
			inspectScreens,
			(value) => value.screens[0]?.surfaces[0]?.label === 'Mapped surface'
		);

		stage = 'composition canvas follows the selected media';
		await tab('Medias').click();
		const composition = await createMedia('Composition', 'Composition', 'Compositing');
		await selectMedia(composition.label);
		await tab('Composition').click();
		const compositionPanel = region('Composition');
		await wait(
			() => compositionPanel.getAttribute('data-composition-channel'),
			(value) => value === composition.channels[0].reference.channel
		);
		await assertCanvas('Composition');
		await page.screenshot({ path: 'target/mapgyver-workbench-composition.png' });

		stage = 'matrix grid and unlaunched selection';
		await tab('Medias').click();
		const matrix = await createMedia('Matrix', 'Matrix', 'Compositing');
		await selectMedia(matrix.label);
		await tab('Matrix').click();
		const grid = region('Matrix').getByRole('grid', {
			name: 'Scrollable Matrix grid',
			exact: true
		});
		await grid.waitFor();
		const gridBounds = await grid.boundingBox();
		const matrixBounds = await region('Matrix').boundingBox();
		assert(gridBounds.width >= matrixBounds.width * 0.9, 'Matrix grid fills the panel width');
		await page.screenshot({ path: 'target/mapgyver-workbench-matrix.png' });

		stage = 'Matrix column application inspector';
		const { snapshot } = await edit({
			kind: 'Matrix',
			media: matrix.id,
			edit: { kind: 'Inspect' }
		});
		const column = snapshot.columns[0];
		await grid.locator(`[role="columnheader"][data-column-id="${column.id}"]`).click();
		await controls.parameter('App file').locator('input.path-input').waitFor();
		assert.equal(
			(await edit({ kind: 'Matrix', media: matrix.id, edit: { kind: 'InspectPlayback' } })).snapshot
				.desired_column,
			null
		);

		stage = 'project replacement disposes editor selections';
		await page.getByRole('button', { name: 'Open File menu', exact: true }).click();
		await page
			.getByRole('menuitem')
			.filter({ has: page.getByText('New', { exact: true }) })
			.click();
		await wait(inspectMedia, (value) => value.media.length === 0);
		await page.locator('.gc-loading-overlay').waitFor({ state: 'detached' });
		await tab('Matrix').click();
		await grid.waitFor({ state: 'detached' });
		assert.deepEqual(rejected, []);
		assert.deepEqual(errors, []);
		console.log(
			JSON.stringify({
				result: 'pass',
				scope:
					'nested media creation, typed Channels Inspector, Screen and Surface editing, Composition targeting, Matrix column Application Inspector, project New',
				browser: browser.version(),
				page_errors: errors.length,
				rejected_requests: rejected.length
			})
		);
	} catch (error) {
		console.error(
			JSON.stringify({
				failed_stage: stage,
				page_errors: errors,
				rejected_requests: rejected,
				body: (await page.locator('body').innerText()).slice(-6500)
			})
		);
		await page.screenshot({ path: 'target/mapgyver-workbench-failure.png' });
		throw error;
	} finally {
		await browser.close();
	}
}
