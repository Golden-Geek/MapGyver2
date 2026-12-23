import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { extensionCard, openNativeEditor } from './native-editor.mjs';

const id = 'studio.slime';
const repository = 'https://github.com/golden-geek/slime';
const oldArchive = await readFile('extensions/slime/dist/Slime-1.1.0.golden-extension');
const oldDigest = createHash('sha256').update(oldArchive).digest('hex');
const extensionProfile = (data) => path.join(data, 'MapGyver', 'extensions');
const readProfile = async (directory) =>
	JSON.parse(
		await readFile(
			path.join(extensionProfile(path.join(directory, 'data')), 'profile.json'),
			'utf8'
		)
	);

async function openManager(page) {
	await page.getByRole('button', { name: 'Open File menu' }).click();
	await page.getByRole('menuitem', { name: /Manage Extensions/ }).click();
	const dialog = page.getByRole('dialog', { name: 'Extensions', exact: true });
	await dialog.waitFor();
	return dialog;
}

const clean = await openNativeEditor();
try {
	const dialog = await openManager(clean.page);
	await dialog.getByRole('button', { name: 'Install from Git URL…' }).click();
	await dialog
		.getByRole('textbox', { name: 'Public GitHub repository URL' })
		.fill(repository + '.git');
	await dialog.getByRole('button', { name: 'Download for Review' }).click();
	const enable = dialog.getByRole('button', { name: 'Enable', exact: true });
	await enable.waitFor({ timeout: 45_000 });
	const staged = await readProfile(clean.directory);
	assert.equal(staged.repositories[id], repository);
	assert.equal(staged.confirmed[id], undefined);
	await enable.click();
	await extensionCard(dialog, id).getByText('Active', { exact: true }).waitFor();
	assert((await readProfile(clean.directory)).confirmed[id]);
	console.log('Installed a GitHub release after review.');
} finally {
	await clean.close();
}

const existing = await openNativeEditor({
	prepareProfile: async (data) => {
		const profile = extensionProfile(data);
		const content = path.join(profile, 'content');
		await mkdir(content, { recursive: true });
		await writeFile(path.join(content, oldDigest + '.golden-extension'), oldArchive);
		await writeFile(
			path.join(profile, 'profile.json'),
			JSON.stringify({
				format: 1,
				installed: { [id]: [oldDigest] },
				confirmed: { [id]: oldDigest },
				grants: [{ package: id, digest: oldDigest, permission: { kind: 'gpu', scope: 'compute' } }],
				repositories: { [id]: repository }
			})
		);
	}
});
try {
	const dialog = await openManager(existing.page);
	const card = extensionCard(dialog, id);
	await card.getByText('Active', { exact: true }).waitFor();
	const update = card.getByRole('button', { name: /^Review update to / });
	await update.waitFor({ timeout: 30_000 });
	await update.click();
	const apply = dialog.getByRole('button', { name: 'Update', exact: true });
	await apply.waitFor({ timeout: 45_000 });
	const staged = await readProfile(existing.directory);
	assert.equal(staged.confirmed[id], oldDigest);
	assert.equal(staged.installed[id].length, 2);
	await apply.click();
	await apply.waitFor({ state: 'hidden' });
	const updated = await readProfile(existing.directory);
	assert.equal(updated.repositories[id], repository);
	assert.equal(
		updated.confirmed[id],
		staged.installed[id].find((digest) => digest !== oldDigest)
	);
	assert(updated.installed[id].includes(oldDigest));
	console.log('Detected and applied a newer GitHub release while keeping the previous archive.');
} finally {
	await existing.close();
}
