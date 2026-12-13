import { CHANNELS } from './channels-inspector.mjs';
import assert from 'node:assert/strict';
import { mkdir, mkdtemp } from 'node:fs/promises';
import path from 'node:path';
import { chromium } from 'playwright-core';
import { openInitialScreenHeadless } from '../headless/initial-screen-host.mjs';

const root = path.resolve('target/mapgyver-kinect-v2');
await mkdir(root, { recursive: true });
const host = await openInitialScreenHeadless(await mkdtemp(path.join(root, 'run-')), {
	frontend: true
});
let browser;
try {
	browser = await chromium.launch({ headless: true });
	const page = await browser.newPage({ viewport: { width: 1600, height: 1100 } });
	page.setDefaultTimeout(10000);
	const errors = [];
	page.on('pageerror', (error) => errors.push(String(error)));
	await page.goto(host.base);
	await page
		.getByRole('tab')
		.filter({ hasText: /^Medias$/ })
		.click();
	const manager = page.locator('section[aria-label="Medias"]');
	await manager.getByRole('button', { name: 'Add child item', exact: true }).first().click();
	await page.getByRole('menuitem', { name: 'Inputs', exact: true }).hover();
	await page.getByRole('menuitem', { name: 'Kinect v2', exact: true }).click();
	await manager.getByRole('button', { name: 'Kinect v2', exact: true }).click();
	const channels = page.locator(CHANNELS);
	await channels.getByRole('button', { name: 'Add child item', exact: true }).click();
	const entries = channels.locator(
		':scope > .node-inspector-content > .node-inspector-children > .node-inspector-children-wrapper > .node-inspector'
	);
	const field = (channel, label) =>
		entries
			.nth(channel)
			.locator('.parameter-inspector')
			.filter({ has: page.getByText(label, { exact: true }) });
	const stream = (channel) => field(channel, 'Stream').locator('select');

	for (const label of ['Brightness', 'Contrast', 'Saturation']) await field(0, label).waitFor();
	await stream(1).selectOption('Depth');
	await field(1, 'Min Depth').waitFor();
	await field(1, 'Max Depth').waitFor();
	await field(1, 'Brightness').waitFor({ state: 'hidden' });
	const gradient = field(1, 'Depth Gradient').locator('select');
	assert.deepEqual(await gradient.locator('option').allTextContents(), [
		'Black to White',
		'White to Black',
		'White to Transparent',
		'Rainbow',
		'Heat'
	]);
	await gradient.selectOption('Heat');
	await stream(1).selectOption('IR');
	await gradient.waitFor({ state: 'hidden' });
	await stream(1).selectOption('User Masks');
	await field(1, 'User Mask').locator('select').selectOption('White');
	await stream(1).selectOption('Depth');
	await gradient.waitFor();
	assert.equal(await gradient.inputValue(), 'Heat');
	assert.equal(await stream(0).inputValue(), 'RGB');
	assert.deepEqual(errors, []);
	console.log(
		'Kinect v2 creation, per-channel stream selection, Inspector controls and retained gradient passed.'
	);
} finally {
	try {
		await browser?.close();
	} finally {
		await host.close();
	}
}
