import assert from 'node:assert/strict';
import { generateKeyPairSync, sign } from 'node:crypto';
import { test } from 'node:test';
import { buildCatalog, checkedPayload, validateTransition } from '../catalog.mjs';

const release = { version: '1.0.0', asset: 'Sample.golden-extension', sha256: 'a'.repeat(64), withdrawn: false };
const owner = { id: 'lab.sample', publisher: 'Lab', repository: 'Sample', releases: [release] };
const policy = { sequence: 3, publishedAt: '2026-01-01T00:00:00Z', expiresAt: '2026-02-01T00:00:00Z', packages: [owner] };
const now = Date.parse(policy.publishedAt) / 1000;
const inspect = () => ({ manifest: { id: owner.id, version: release.version }, archiveBytes: 123 });
const build = (packages, inspector = inspect) => buildCatalog({ ...policy, packages }, now, inspector);

test('the release URL comes from the registered owner and exact tag', async () => {
	const catalog = await build([owner]);
	const entry = catalog.packages[0].releases[0];
	assert.equal(entry.url, 'https://github.com/Lab/Sample/releases/download/v1.0.0/Sample.golden-extension');
	assert.equal(entry.size, 123);
	assert.deepEqual(entry.manifest, inspect().manifest);
	await assert.rejects(build([{ ...owner, id: 'lab.impostor' }]), /does not belong/);
	await assert.rejects(build([owner], () => ({ manifest: { id: owner.id, version: '1.0.1' } })), /tag differs/);
	await assert.rejects(build([owner, owner]), /Duplicate package/);
	await assert.rejects(build([{ ...owner, releases: [release, release] }]), /Duplicate version/);
	for (const change of [{ asset: '../fake.golden-extension' }, { version: '1.0/evil' }, { sha256: 'bad' }]) {
		await assert.rejects(build([{ ...owner, releases: [{ ...release, ...change }] }]));
	}
	await assert.rejects(buildCatalog(policy, now - 1, inspect), /lifetime/);
	await assert.rejects(buildCatalog(policy, Date.parse(policy.expiresAt) / 1000, inspect), /lifetime/);
});

test('release history reserves the owner and digest even after withdrawal', async () => {
	const old = await build([owner]);
	await assert.rejects(build([{ ...owner, releases: [{ ...release, withdrawn: true }] }]), /previously signed/);
	const next = { ...old, sequence: 4 };
	assert.throws(() => validateTransition(old, old), /sequence/);
	for (const patch of [{ publisher: 'Other' }, { repository: 'https://github.com/Other/Sample' }, { releases: [] }]) {
		assert.throws(() => validateTransition(old, { ...next, packages: [{ ...old.packages[0], ...patch }] }));
	}
	const changed = structuredClone(next);
	changed.packages[0].releases[0].sha256 = 'f'.repeat(64);
	assert.throws(() => validateTransition(old, changed), /Retain/);
	const withdrawal = await buildCatalog({
		...policy, sequence: 4, packages: [{ ...owner, releases: [{ ...release, withdrawn: true }] }]
	}, now, () => assert.fail('A withdrawn asset can be offline'), old);
	validateTransition(old, withdrawal);
	assert.throws(() => validateTransition(withdrawal, { ...next, sequence: 5 }), /withdrawn/);
});

test('the signature covers the exact payload and must match a pinned key', () => {
	const signer = generateKeyPairSync('ed25519');
	const payload = Buffer.from(JSON.stringify(policy));
	const envelope = {
		payload: payload.toString('base64'),
		signature: sign(null, payload, signer.privateKey).toString('base64')
	};
	assert.deepEqual(checkedPayload(envelope, [signer.publicKey]), payload);
	assert.throws(() => checkedPayload(envelope, [generateKeyPairSync('ed25519').publicKey]), /Untrusted/);
	const changed = Buffer.from(payload.toString() + ' ').toString('base64');
	assert.throws(() => checkedPayload({ ...envelope, payload: changed }, [signer.publicKey]), /Untrusted/);
});
