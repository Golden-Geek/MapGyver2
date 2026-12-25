import assert from 'node:assert/strict';
import { generateKeyPairSync, sign } from 'node:crypto';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { buildCatalog, checkedPayload, validateTransition } from '../catalog.mjs';

const [output] = process.argv.slice(2);
assert(output, 'Pass a fresh output directory for the staging catalogs');
const directory = resolve(output);
const policy = JSON.parse(readFileSync(new URL('./fixtures/previs-releases.json', import.meta.url), 'utf8'));
const now = Math.floor(Date.now() / 1000);
const verified = await buildCatalog({
	...policy,
	sequence: 1,
	publishedAt: new Date(now * 1000).toISOString(),
	expiresAt: new Date((now + 7 * 86400) * 1000).toISOString()
}, now);

const previs = { id: 'studio.previs', range: '^0.30.0-alpha.21', source: { kind: 'official' } };
const mechanisms = {
	id: 'lab.mechanisms',
	range: '^1.0.0-alpha.1',
	source: { kind: 'git', url: 'https://github.com/golden-geek/prevismechanisms' }
};
const expectedDependencies = {
	'studio.previs': [],
	'lab.sections': [mechanisms],
	'lab.mechanisms': [previs],
	'lab.organic-growth': [previs],
	'lab.safe-frame': [previs],
	'lab.joint-motion': [{ ...previs, range: '^0.30.0-alpha.22' }]
};
for (const { id, releases } of verified.packages) {
	for (const { manifest, sha256, size } of releases) {
		const dependencies = (manifest.dependencies ?? []).map(({ id, range, source, optional }) => {
			assert(!optional, 'These qualification releases use required edges');
			return { id, range, source };
		});
		assert.deepEqual(dependencies, expectedDependencies[id], 'Unexpected dependencies for ' + id);
		console.log(id, manifest.version, sha256, size, 'bytes');
	}
}

const { privateKey, publicKey } = generateKeyPairSync('ed25519');
mkdirSync(directory);
const rawKey = Buffer.from(publicKey.export({ format: 'jwk' }).x, 'base64url');
writeFileSync(join(directory, 'ed25519.pub'), rawKey.toString('base64') + '\n', { flag: 'wx' });
const official = {
	...verified,
	sequence: 2,
	packages: verified.packages.filter(({ id }) => id !== 'lab.mechanisms')
};
// The Git profile has yet to be registered. A registered package would use its
// official provenance even when the user enters its canonical Git URL.
const git = { ...verified, packages: official.packages.filter(({ id }) => id !== 'lab.sections') };
validateTransition(git, official);
for (const [file, index] of [
	['git-profile.json', git],
	['official-profile.json', official]
]) {
	const payload = Buffer.from(JSON.stringify(index));
	const envelope = {
		payload: payload.toString('base64'),
		signature: sign(null, payload, privateKey).toString('base64')
	};
	checkedPayload(envelope, [publicKey]);
	writeFileSync(join(directory, file), JSON.stringify(envelope) + '\n', { flag: 'wx' });
}
