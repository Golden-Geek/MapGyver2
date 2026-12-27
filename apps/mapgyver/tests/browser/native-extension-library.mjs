import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { promisify } from 'node:util';
import { extensionCard, openNativeEditor } from './native-editor.mjs';

const execute = promisify(execFile);
const id = 'studio.slime';
const repository = 'https://github.com/golden-geek/slime';
const version = '1.1.1';
const executable = path.resolve(process.env.MAPGYVER_TEST_BINARY ?? 'target/debug/MapGyver.exe');
const previous = process.env.MAPGYVER_TEST_PREVIOUS_SLIME;
const profilePath = (data) => path.join(data, 'MapGyver', 'extensions', 'profile.json');
let previousDigest;
const native = await openNativeEditor({
	executable,
	prepareProfile: previous ? async (data) => {
		const archive = await readFile(previous);
		previousDigest = createHash('sha256').update(archive).digest('hex');
		const profile = profilePath(data);
		const content = path.join(path.dirname(profile), 'content');
		await mkdir(content, { recursive: true });
		await writeFile(path.join(content, previousDigest + '.golden-extension'), archive);
		await writeFile(profile, JSON.stringify({
			format: 1,
			installed: { [id]: [previousDigest] },
			confirmed: { [id]: previousDigest },
			grants: [{ package: id, digest: previousDigest, permission: { kind: 'gpu', scope: 'compute' } }],
			repositories: { [id]: repository }
		}));
	} : undefined
});

function openInstallLink(target) {
	const query = new URLSearchParams(target);
	return execute(executable, ['mapgyver://extensions/install?' + query], {
		windowsHide: true,
		timeout: 30_000,
		env: { ...process.env, APPDATA: path.join(native.directory, 'data') }
	});
}

try {
	if (previousDigest) {
		await native.page.getByRole('button', { name: '1 extension update', exact: true })
			.waitFor({ timeout: 35_000 });
		console.log('The workbench header reports the available GitHub update.');
	}
	await openInstallLink({ repository, version });

	const dialog = native.page.getByRole('dialog', { name: 'Extensions', exact: true });
	const source = dialog.getByRole('textbox', { name: /Public GitHub repository URL/ });
	await source.waitFor();
	assert.equal(await source.inputValue(), repository);
	const release = dialog.getByRole('combobox', { name: 'Published release' });
	await release.waitFor({ timeout: 30_000 });
	assert.equal(await release.inputValue(), version);
	await release.selectOption('');
	await release.selectOption(version);

	await dialog.getByRole('button', { name: 'Download for Review', exact: true }).click();
	const review = dialog.getByRole('region', { name: 'Review installation' });
	await review.waitFor({ timeout: 45_000 });
	const profile = profilePath(path.join(native.directory, 'data'));
	const before = JSON.parse(await readFile(profile, 'utf8').catch(error => {
		if (error.code === 'ENOENT') return '{}';
		throw error;
	}));
	assert.equal(before.confirmed?.[id], previousDigest);
	const commit = review.getByRole('button', { name: 'Install and enable', exact: true });
	assert(await commit.isDisabled(), 'The web link cannot grant permissions');
	for (const box of await review.getByRole('checkbox', { name: /Required$/ }).all()) {
		await box.check();
	}
	await commit.click();
	await extensionCard(dialog, id).getByText('Active', { exact: true }).waitFor({ timeout: 30_000 });
	const saved = JSON.parse(await readFile(profile, 'utf8'));
	assert.equal(saved.installationLock.packages[id].version, version);
	assert.notEqual(saved.confirmed[id], previousDigest);
	console.log('The running app received the library link, offered the release, and installed it after approval.');

	await dialog.getByRole('button', { name: 'Close', exact: true }).click();
	await openInstallLink({ package: 'lab.safe-frame', version: '1.0.0-alpha.1' });
	await review.waitFor({ timeout: 45_000 });
	await review.getByText(/lab\.safe-frame\s*·\s*Requested/).waitFor();
	assert.match(await review.innerText(), /1\.0\.0-alpha\.1/);
	assert.deepEqual(JSON.parse(await readFile(profile, 'utf8')), saved);
	console.log('A library link prepared the exact add-on from a shared GitHub release without installing it.');
} catch (error) {
	console.error(native.log());
	throw error;
} finally {
	await native.close();
}
