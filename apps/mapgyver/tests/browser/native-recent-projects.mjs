// Run with the ordinary bundled host, or add --dev to exercise the live frontend.
import assert from 'node:assert/strict';
import { mkdir, unlink } from 'node:fs/promises';
import path from 'node:path';
import { openNativeEditor } from './native-editor.mjs';

const native = await openNativeEditor({ development: process.argv.includes('--dev') });
const { page, base, directory } = native;
const storageKey = 'golden_ui.mapgyver.recent-projects.v1';
const fileMenu = page.getByRole('button', { name: 'Open File menu' });
const openRecent = page.getByRole('menuitem', { name: 'Open Recent...', exact: true });
const rows = page.locator('.gc-context-submenu [role="menuitem"]');
const recentFile = (file) => rows.and(page.getByTitle(file, { exact: true }));
const projectTitle = page.locator('.project-title');
const loading = page.locator('.gc-loading-overlay');
const pageErrors = [];
page.on('pageerror', (error) => pageErrors.push(String(error)));
let token;

async function post(operation, body) {
	const res = await fetch(`${base}/api/ui/${operation}`, {
		method: 'POST',
		headers: {
			'Content-Type': 'application/json',
			...(token ? { Authorization: `Bearer ${token}` } : {})
		},
		body: JSON.stringify(body),
		signal: AbortSignal.timeout(5000)
	});
	const result = await res.json();
	assert(res.ok, JSON.stringify(result));
	return result;
}

const waitForMostRecent = (file) =>
	page.waitForFunction(
		([key, file]) => JSON.parse(localStorage.getItem(key))?.payload[0] === file,
		[storageKey, file]
	);

async function showRecent(expected) {
	await loading.waitFor({ state: 'detached' });
	await fileMenu.click();
	await openRecent.click();
	await recentFile(expected[0]).waitFor();
	assert.deepEqual(await rows.evaluateAll((items) => items.map((item) => item.title)), expected);
}

async function openFile(file) {
	await recentFile(file).click();
	await waitForMostRecent(file);
	await loading.waitFor({ state: 'detached' });
	const snapshot = await post('snapshot', { scope: 'wholeGraph' });
	assert.equal(snapshot.project_file.current_path, file);
}

try {
	token = (await post('session', {})).token;
	await fileMenu.waitFor({ timeout: 30_000 });
	await fileMenu.click();
	assert(await openRecent.isDisabled());
	await page.keyboard.press('Escape');
	await openRecent.waitFor({ state: 'hidden' });

	const files = [];
	for (let index = 0; index < 11; index++) {
		const folder = path.join(directory, `folder-${index}`);
		await mkdir(folder);
		const name = index === 1 || index === 2 ? 'Same name' : `Project ${index}`;
		const file = path.join(folder, `${name}.mapgyver`);
		await post('project-save', { path: file });
		files.push(file);
	}
	await post('project-new', {});
	await projectTitle.getByText('Untitled', { exact: true }).waitFor();
	await page.evaluate(
		([key, file]) => {
			localStorage.removeItem(key);
			localStorage.setItem(
				'golden_ui.mapgyver.project-path.v1',
				JSON.stringify({ version: 1, payload: file })
			);
		},
		[storageKey, files[0]]
	);
	await page.reload();
	await showRecent([files[0]]);
	await recentFile(files[0]).click();
	await loading.waitFor({ state: 'detached' });
	assert.equal(
		(await post('snapshot', { scope: 'wholeGraph' })).project_file.current_path,
		files[0]
	);

	for (const file of files.slice(1)) {
		await post('project-load', { path: file });
		await waitForMostRecent(file);
	}
	const expected = files.slice(1).reverse();
	await showRecent(expected);
	assert.match(await recentFile(files[1]).innerText(), /folder-1/);
	assert.match(await recentFile(files[2]).innerText(), /folder-2/);
	await openFile(files[1]);
	const reordered = [files[1], ...expected.filter((file) => file !== files[1])];

	await fileMenu.click();
	await page.getByRole('menuitem', { name: /^New\b/ }).click();
	await projectTitle.getByText('Untitled', { exact: true }).waitFor();
	await loading.waitFor({ state: 'detached' });
	await page.reload();
	await showRecent(reordered);
	await openFile(files[1]);

	const missing = files[2];
	await unlink(missing);
	await showRecent(reordered);
	await recentFile(missing).click();
	await page.getByRole('status', { name: 'Project load failed' }).waitFor();
	assert.equal(
		(await post('snapshot', { scope: 'wholeGraph' })).project_file.current_path,
		files[1]
	);
	await showRecent(reordered);
	assert.deepEqual(pageErrors, []);
	console.log(
		'Open Recent passed empty state, legacy path, ordering, reload, and missing file checks.'
	);
} catch (error) {
	console.error(page.url(), pageErrors, native.log().slice(-3000));
	throw error;
} finally {
	await native.close();
}
