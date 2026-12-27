// Run from the workspace with a freshly built Windows desktop host.
import assert from 'node:assert/strict';
import { createHash, createPublicKey, verify } from 'node:crypto';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { extensionCard, openNativeEditor } from './native-editor.mjs';

const seed = JSON.parse(await readFile('catalog/library-seed.json', 'utf8'));
const keys = (await readFile('catalog/ed25519.pub', 'utf8')).trim().split(/\s+/).map(key =>
	createPublicKey({ format: 'jwk', key: {
		kty: 'OKP', crv: 'Ed25519', x: Buffer.from(key, 'base64').toString('base64url')
	} })
);
function signedIndex(envelope) {
	const bytes = Buffer.from(envelope.payload, 'base64');
	const signature = Buffer.from(envelope.signature, 'base64');
	if (keys.some(key => verify(null, bytes, key, signature))) {
		return { digest: createHash('sha256').update(bytes).digest('hex'), payload: JSON.parse(bytes) };
	}
	return null;
}
async function cachedIndex(cache) {
	try {
		return signedIndex(JSON.parse(await readFile(cache, 'utf8')));
	} catch (error) {
		if (error.code !== 'ENOENT') throw error;
		return null;
	}
}
const embedded = signedIndex(seed);
assert(embedded, 'The embedded catalog must be signed by a trusted key');
const { packages, sequence } = embedded.payload;
const expected = new Map([
	['studio.slime', ['gpu:compute']],
	['studio.point-cloud', ['file:scene-files', 'gpu:sprites']],
	['studio.previs', ['gpu:triangles', 'service:plan']]
]);

for (const [id, permissions] of expected) {
	const row = packages.find(item => item.id === id);
	const release = row?.releases.find(item => !item.withdrawn);
	assert(release, 'Review the qualification set for ' + id);
	const native = await openNativeEditor({
		prepareProfile: async data => {
			// A corrupt cache must never prevent access to the verified seed.
			const root = path.join(data, 'MapGyver');
			await mkdir(root, { recursive: true });
			await writeFile(path.join(root, 'extension-catalog-library-v1.json'),
				JSON.stringify({ ...seed, signature: Buffer.alloc(64).toString('base64') }));
		}
	});
	const { page } = native;
	const profile = path.join(native.directory, 'data', 'MapGyver', 'extensions', 'profile.json');
	const cache = path.join(native.directory, 'data', 'MapGyver', 'extension-catalog-library-v1.json');
	const dialog = page.getByRole('dialog', { name: 'Extensions', exact: true });
	try {
		await page.getByRole('button', { name: 'Open File menu' }).click();
		await page.getByRole('menuitem', { name: /Manage Extensions/ }).click();
		await dialog.getByRole('button', { name: 'Available', exact: true }).click();
		const selector = dialog.getByRole('combobox', { name: 'Release of ' + id, exact: true });
		await selector.selectOption(release.manifest.version, { timeout: 15000 });
		const listedIndex = await cachedIndex(cache);
		if (process.env.MAPGYVER_TEST_LIVE_CATALOG === '1') {
			assert(listedIndex && listedIndex.payload.sequence >= sequence, 'Expected a current signed catalog in the cache');
		}
		const card = dialog.getByRole('article').filter({ hasText: id });
		await card.getByRole('button', { name: /Review install/ }).click();
		const review = dialog.getByRole('region', { name: 'Review installation' });
		await review.waitFor({ timeout: 45000 });
		const reviewedIndex = await cachedIndex(cache);
		const text = await review.innerText();
		assert(text.includes('Official') && text.includes(row.publisher) && text.includes(release.sha256), text);
		const before = await readFile(profile, 'utf8').catch(error => {
			if (error.code !== 'ENOENT') throw error;
			return '{}';
		});
		assert.deepEqual(JSON.parse(before).installed ?? {}, {});
		const commit = review.getByRole('button', { name: 'Install and enable' });
		assert(await commit.isDisabled());
		assert.deepEqual(release.manifest.permissions.filter(p => p.required).map(p => p.kind + ':' + p.scope).sort(), permissions);
		const approvals = review.getByRole('checkbox', { name: /Required$/ });
		assert.equal(await approvals.count(), permissions.length);
		for (const box of await approvals.all()) await box.check();
		await commit.click();
		await extensionCard(dialog, id).getByText('Active', { exact: true }).waitFor({ timeout: 30000 });
		const saved = JSON.parse(await readFile(profile, 'utf8'));
		assert.equal(saved.confirmed[id], release.sha256);
		const lock = saved.installationLock.packages[id];
		assert.equal(lock.digest, release.sha256);
		assert.equal(lock.version, release.manifest.version);
		assert.equal(lock.provenance.kind, 'official');
		assert([embedded.digest, listedIndex?.digest, reviewedIndex?.digest].includes(lock.provenance.index));
		assert.equal(lock.provenance.publisher, row.publisher);
		assert.deepEqual(saved.grants.map(g => g.permission.kind + ':' + g.permission.scope).sort(), permissions);
		console.log('Confirmed', id, lock.version, lock.digest, lock.provenance.index);
	} catch (error) {
		console.error(await dialog.innerText({ timeout: 1000 }).catch(() => ''), native.log());
		throw error;
	} finally {
		await native.close();
	}
}
