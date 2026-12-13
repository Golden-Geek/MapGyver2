import assert from 'node:assert/strict';

export async function verifyRecorderOutliner({ page, tracks, inspect }) {
	const toolbar = page.getByRole('group', { name: 'Recorder controls' });
	const settingsButton = toolbar.getByRole('button', { name: 'Open Recorder and settings' });
	const panel = page.locator('section[data-panel-id="recorder"]');
	const list = panel.getByRole('list', { name: 'Video tracks' });
	const settings = page.getByText('Reset render time on start', { exact: true }).first();
	const background = panel.getByRole('button', { name: 'Open Recorder settings', exact: true });
	const recorderTab = page.locator('.gc-dv-tab[data-panel-type="recorder"]');
	const mediasTab = page.locator('.gc-dv-tab[data-panel-type="mediaManager"]');
	const inspectorTab = page.locator('.gc-dv-tab[data-panel-type="inspector"]');
	const undo = page.getByTitle('Ctrl/Cmd+Z', { exact: true });
	const addTrack = panel.getByRole('button', { name: 'Add video track', exact: true });
	const addSource = panel.getByRole('button', { name: 'Add selected source as a track' });
	const record = toolbar.getByRole('button', { name: 'Record', exact: true });

	await settingsButton.waitFor();
	assert.equal(await toolbar.getByRole('button').count(), 2);
	await mediasTab.click();
	const medias = page.locator('section[data-panel-id="media-manager"]');
	const mediaDock = await medias.boundingBox();
	await settingsButton.click();
	await settings.waitFor();
	await page.getByText('Folder organization', { exact: true }).waitFor();
	await page.getByText('If video file exists', { exact: true }).waitFor();
	await list.waitFor();
	const panelDock = await panel.boundingBox();
	assert.equal(panelDock.x, mediaDock.x);
	assert.equal(panelDock.width, mediaDock.width);
	assert.deepEqual(
		await list.locator('.outliner-item-label').allTextContents(),
		tracks.map((track) => track.label)
	);
	await record.and(page.locator(':enabled')).waitFor();
	assert.equal((await inspect()).status.phase, 'idle', 'Settings does not start a take');

	const track = list.getByRole('button', { name: tracks[0].label, exact: true });
	await track.click();
	await settings.waitFor({ state: 'hidden' });
	await list
		.locator('.outliner-item-content.selected')
		.getByRole('button', { name: tracks[0].label })
		.waitFor();
	await background.click({ position: { x: 16, y: 120 } });
	await settings.waitFor();

	await recorderTab.getByRole('button', { name: 'Close panel' }).click();
	await panel.waitFor({ state: 'detached' });
	await settingsButton.click();
	await list.waitFor();
	assert.equal((await panel.boundingBox()).width, mediaDock.width);

	await addTrack.click();
	const blank = list.getByRole('button', { name: 'Video Track', exact: true });
	await blank.waitFor();
	assert.equal((await inspect()).tracks.length, 3);
	await record.and(page.locator(':disabled')).waitFor();
	assert.equal(await record.getAttribute('title'), 'Choose a source for Video Track');
	await undo.click();
	await blank.waitFor({ state: 'detached' });
	await record.and(page.locator(':enabled')).waitFor();

	await mediasTab.click();
	await medias.getByRole('button', { name: tracks[0].label, exact: true }).click();
	await recorderTab.click();
	await addSource.click();
	const added = list.getByRole('listitem').nth(2);
	await added.waitFor();
	assert((await inspect()).tracks[2].label.startsWith(tracks[0].label));
	await undo.click();
	await added.waitFor({ state: 'detached' });
	assert.deepEqual((await inspect()).tracks, tracks);

	await mediasTab.click();
	await panel.waitFor({ state: 'hidden' });

	// A Medias tab recreated through the panel menu does not have the default ID.
	// Restore that layout with the Recorder and Inspector closed in this browser context.
	await recorderTab.getByRole('button', { name: 'Close panel' }).click();
	await inspectorTab.getByRole('button', { name: 'Close panel' }).click();
	await page.waitForFunction(() => {
		const key = Object.keys(localStorage).find((key) => key.endsWith('layout.v1'));
		if (!key) return false;
		const layout = localStorage.getItem(key);
		const panels = layout && JSON.parse(layout).payload.panels;
		return !!panels && !panels.recorder && !panels.inspector;
	});
	await page.evaluate(() => {
		const key = Object.keys(localStorage).find((key) => key.endsWith('layout.v1'));
		const layout = localStorage.getItem(key);
		localStorage.setItem(key, layout.replaceAll('"media-manager"', '"mediaManager-1"'));
	});
	await page.reload();
	const recreatedMedias = page.locator('section[data-panel-id="mediaManager-1"]');
	await recreatedMedias.waitFor();
	assert.equal(await recorderTab.count(), 0);
	assert.equal(await inspectorTab.count(), 0);
	const recreatedDock = await recreatedMedias.boundingBox();
	await settingsButton.click();
	await panel.waitFor();
	await settings.waitFor();
	assert.equal((await panel.boundingBox()).x, recreatedDock.x);
	assert.equal(
		await recorderTab.evaluate((tab) =>
			Boolean(tab.closest('.dv-groupview')?.querySelector('[data-panel-type="mediaManager"]'))
		),
		true
	);
	assert.equal(await recorderTab.count(), 1);
	await mediasTab.click();
	await panel.waitFor({ state: 'hidden' });
	return toolbar;
}
