import assert from 'node:assert/strict';
import { openNativeEditor } from './native-editor.mjs';

const native = await openNativeEditor();
const { page } = native;
const errors = [];
page.on('pageerror', (error) => errors.push(String(error)));

try {
	await page.getByRole('button', { name: 'Open File menu' }).waitFor();
	assert(await page.evaluate(() => window.__GOLDEN_DESKTOP_UPDATES__));
	const live = await page.evaluate(() => window.__TAURI_INTERNALS__.invoke('check_app_update'));
	assert(live === null || typeof live.version === 'string');

	// Keep the normal WebView and engine. Substitute release and transfer results at the IPC boundary.
	await page.evaluate(() => {
		const nativeFetch = window.fetch;
		let downloadCount = 0;
		let finish;
		const fixture = { checks: 0, installs: 0, manual: 0, saveDialogs: 0 };
		window.updateFixture = fixture;
		window.fetch = async (input, options) => {
			const command = String(input).match(/^http:\/\/ipc\.localhost\/([a-z_]+)$/)?.[1];
			const reply = (value, failed = false) =>
				new Response(JSON.stringify(value), {
					headers: { 'content-type': 'application/json', 'tauri-response': failed ? 'error' : 'ok' }
				});
			switch (command) {
				case 'check_app_update':
					fixture.checks++;
					if (fixture.checks === 1) return reply('Could not check for updates. Offline.', true);
					return reply({
						version: '99.0.0',
						notes:
							'## Fixes\n\n- Smoother playback\n- [Release details](https://example.com)\n\n<img src=x onerror=alert(1)>',
						can_install: true
					});
				case 'download_app_update': {
					downloadCount++;
					const { progress, version } = JSON.parse(options.body);
					if (version !== '99.0.0') throw new Error('Unexpected download version');
					const id = Number(progress.split(':')[1]);
					window.__TAURI_INTERNALS__.runCallback(id, {
						index: 0,
						message: { event: 'downloading', bytes: 1048576, total: 4194304 }
					});
					if (downloadCount < 3)
						return new Promise((resolve) => {
							finish = () =>
								resolve(
									downloadCount === 1 ? reply(false) : reply('Signature verification failed.', true)
								);
						});
					return reply(true);
				}
				case 'cancel_app_update_download':
					finish();
					return reply(null);
				case 'install_app_update':
					fixture.installs++;
					return reply('The installer could not be opened.', true);
				case 'open_app_update_download':
					fixture.manual++;
					finish?.();
					return reply(null);
				case 'save_file_dialog':
					fixture.saveDialogs++;
					return reply(null);
				default:
					return nativeFetch(input, options);
			}
		};
	});

	await page.getByRole('button', { name: 'Open File menu' }).click();
	await page.getByRole('menuitem', { name: 'Check for Updates…' }).click();
	const dialog = page.getByRole('dialog');
	await dialog
		.getByRole('alert')
		.getByText(/Offline/)
		.waitFor();
	await dialog.getByRole('button', { name: 'Open Releases in Browser' }).click();
	await dialog.getByRole('button', { name: 'Retry Check' }).click();
	await dialog.getByRole('heading', { name: 'Fixes' }).waitFor();
	assert.equal(await dialog.locator('a, img').count(), 0);
	await page.keyboard.press('Escape');
	await dialog.waitFor({ state: 'hidden' });
	await page.getByRole('button', { name: 'Update available' }).click();

	await dialog.getByRole('button', { name: 'Download Update', exact: true }).click();
	await dialog.locator('progress[value="25"]').waitFor();
	await dialog.getByText(/1\.0 MB\s*\/\s*4\.0 MB \(25%\)/).waitFor();
	await dialog.getByRole('button', { name: 'Cancel Download' }).click();
	await dialog.getByRole('button', { name: 'Download Update', exact: true }).click();
	await dialog.getByRole('button', { name: 'Download in Browser' }).click();
	await dialog.getByRole('alert').getByText('Signature verification failed.').waitFor();
	await dialog.getByRole('button', { name: 'Retry Update' }).click();

	const uiSession = await fetch(`${native.base}/api/ui/session`, {
		method: 'POST',
		headers: { 'content-type': 'application/json' },
		body: '{}'
	});
	const { token } = await uiSession.json();
	const created = await fetch(`${native.base}/api/ui/intent`, {
		method: 'POST',
		headers: { 'content-type': 'application/json', authorization: `Bearer ${token}` },
		body: JSON.stringify({
			kind: 'invokeAppOperation',
			namespace: 'mapgyver.media',
			operation: 'edit',
			payload: { kind: 'CreateMedia', media_kind: 'SolidColor', label: 'Unsaved update test' }
		})
	});
	assert((await created.json()).success);
	const saveAndInstall = dialog.getByRole('button', { name: 'Save, Install & Restart' });
	await saveAndInstall.click();
	await page.waitForFunction(() => window.updateFixture.saveDialogs === 1);
	assert.equal(await page.evaluate(() => window.updateFixture.installs), 0);
	await dialog.getByRole('button', { name: 'Close update dialog' }).click();
	await page.keyboard.press('Control+z');
	await page.getByRole('button', { name: 'Update ready' }).click();

	await dialog.getByRole('button', { name: 'Install & Restart', exact: true }).click();
	await dialog.getByRole('alert').getByText('The installer could not be opened.').waitFor();
	assert(await dialog.getByRole('button', { name: 'Install & Restart', exact: true }).isEnabled());
	assert.deepEqual(await page.evaluate(() => window.updateFixture), {
		checks: 2,
		installs: 1,
		manual: 2,
		saveDialogs: 1
	});
	assert.deepEqual(errors, []);
	console.log(
		'Native update check, changelog, progress, cancellation, retry and browser fallback passed.'
	);
} finally {
	await native.close();
}
