import assert from 'node:assert/strict';
import { mkdtemp } from 'node:fs/promises';
import path from 'node:path';
import { chromium } from 'playwright-core';
import { openInitialScreenHeadless } from '../headless/initial-screen-host.mjs';

const directory = await mkdtemp(path.resolve('target/screen-disabled-preview-'));
const host = await openInitialScreenHeadless(directory, { frontend: true });
let browser;
try {
	browser = await chromium.launch({ headless: true });
	const page = await browser.newPage({ viewport: { width: 1440, height: 1000 } });
	await page.goto(host.base);
	const tab = (label) => page.getByRole('tab').filter({ hasText: label });
	await tab(/^Screens$/).click();
	await page
		.getByRole('region', { name: 'Screens', exact: true })
		.getByRole('button', { name: 'Screen', exact: true })
		.click();
	await tab(/^Screen Warping/).click();
	const preview = page.getByRole('region', { name: 'Screen preview', exact: true });
	await preview.waitFor();
	const notice = preview.getByRole('status').filter({
		hasText: 'Screen disabled, enable it to show content'
	});
	assert.equal(await notice.count(), 0);
	await page
		.locator('.inspector-header')
		.getByRole('switch', { name: 'Toggle node enabled' })
		.click();
	await notice.waitFor({ state: 'visible' });
	await page.getByTitle('Ctrl/Cmd+Z', { exact: true }).click();
	await notice.waitFor({ state: 'detached' });
	console.log('Screen Warping shows the disabled notice and clears it on undo');
} finally {
	await browser?.close();
	await host.close();
}
