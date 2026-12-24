import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash, createPublicKey, sign, verify } from 'node:crypto';
import { mkdtempDisposableSync, readFileSync, renameSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { signingKey } from './catalog-key.mjs';

const root = resolve(import.meta.dirname, '../../catalog');
const seed = join(root, 'v1.json');
const backend = process.env.GOLDEN_EXTENSION_ARCHIVE ??
	resolve(root, '../golden/target/debug/golden_extension_archive' + (process.platform === 'win32' ? '.exe' : ''));

function keys() {
	return readFileSync(join(root, 'ed25519.pub'), 'utf8').trim().split(/\s+/).map(key => {
		const raw = Buffer.from(key, 'base64');
		assert.equal(raw.length, 32);
		return createPublicKey({ format: 'jwk', key: { kty: 'OKP', crv: 'Ed25519', x: raw.toString('base64url') } });
	});
}

export function checkedPayload(envelope, trusted) {
	assert.deepEqual(Object.keys(envelope).sort(), ['payload', 'signature']);
	const payload = Buffer.from(envelope.payload, 'base64');
	const signature = Buffer.from(envelope.signature, 'base64');
	assert(trusted.some(key => verify(null, payload, key, signature)), 'Untrusted catalog signature');
	return payload;
}

export function validateTransition(previous, next) {
	assert(next.sequence > previous.sequence, 'Increment the catalog sequence');
	assert(next.publishedAt >= previous.publishedAt, 'Publication time decreased');
	for (const registered of previous.packages) {
		const row = next.packages.find(({ id }) => id === registered.id);
		assert(row && row.publisher === registered.publisher && row.repository === registered.repository,
			'Keep the registered publisher and repository for ' + registered.id);
		for (const old of registered.releases) {
			const current = row.releases.find(item => item.manifest.version === old.manifest.version);
			assert(current && current.sha256 === old.sha256 && current.url === old.url,
				'Retain previous releases and withdraw obsolete versions of ' + row.id);
			assert(!old.withdrawn || current.withdrawn, 'A withdrawn version cannot be republished');
		}
	}
}

function releaseUrl(owner, repo, release) {
	assert.match(owner, /^[a-zA-Z0-9][a-zA-Z0-9-]*$/);
	assert.match(repo, /^[a-zA-Z0-9][a-zA-Z0-9._-]*$/);
	assert.match(release.version, /^[0-9][a-zA-Z0-9.+-]*$/);
	assert.match(release.asset, /^[a-zA-Z0-9][a-zA-Z0-9.+_-]*\.golden-extension$/);
	assert.match(release.sha256, /^[0-9a-f]{64}$/);
	assert.equal(typeof release.withdrawn, 'boolean');
	return 'https://github.com/' + owner + '/' + repo + '/releases/download/v' + release.version + '/' + release.asset;
}

// Inspection reports may contain u64 manifest values beyond JS integer precision.
// Apply the same conversion when preserving a withdrawn release.
function parseMetadata(bytes) {
	return JSON.parse(bytes, (key, value, context) =>
		typeof value === 'number' && Number.isInteger(value) && !Number.isSafeInteger(value)
			? JSON.rawJSON(context.source) : value);
}

async function inspect(url, digest) {
	const response = await fetch(url, { signal: AbortSignal.timeout(60000) });
	assert.equal(response.status, 200, 'Cannot retrieve ' + url);
	const chunks = [];
	let size = 0;
	for await (const chunk of response.body) {
		size += chunk.length;
		assert(size <= 36 * 1024 * 1024, 'Archive exceeds Golden limits');
		chunks.push(chunk);
	}
	const data = Buffer.concat(chunks);
	assert.equal(createHash('sha256').update(data).digest('hex'), digest, 'Unexpected bytes for ' + url);
	using dir = mkdtempDisposableSync(join(tmpdir(), 'mapgyver-inspect-'));
	const archive = join(dir.path, 'package.golden-extension');
	writeFileSync(archive, data);
	const report = execFileSync(backend, ['inspect', archive], { encoding: 'utf8', windowsHide: true, maxBuffer: 8 * 1024 * 1024 });
	const { inspection } = parseMetadata(report);
	assert.equal(inspection.archiveBytes, size);
	assert.equal(inspection.digest, digest);
	return inspection;
}

export async function buildCatalog(policy, now, inspectArchive = inspect, previous = undefined) {
	const { sequence } = policy;
	const publishedAt = Date.parse(policy.publishedAt) / 1000;
	const expiresAt = Date.parse(policy.expiresAt) / 1000;
	assert(Number.isSafeInteger(sequence) && sequence > 0);
	assert(Number.isSafeInteger(publishedAt) && Number.isSafeInteger(expiresAt));
	assert(publishedAt <= now && now < expiresAt && expiresAt - publishedAt <= 180 * 86400, 'Invalid catalog lifetime');
	const packages = [];
	for (const { id, publisher, repository, releases } of policy.packages) {
		assert(!packages.some(item => item.id === id), 'Duplicate package registration');
		assert(releases.length > 0, 'Missing release history');
		const rows = [];
		for (const release of releases) {
			const url = releaseUrl(publisher, repository, release);
			const { version, withdrawn, sha256 } = release;
			assert(!rows.some(row => row.manifest.version === version), 'Duplicate version');
			const old = previous?.packages.find(item => item.id === id)?.releases.find(item =>
				item.url === url && item.sha256 === sha256 && item.manifest.version === version);
			// A withdrawn asset may no longer be downloadable. Retain its signed metadata.
			if (withdrawn) {
				assert(old, 'Only a previously signed release may be withdrawn');
				rows.push({ ...old, withdrawn });
				continue;
			}
			const { manifest, archiveBytes } = await inspectArchive(url, sha256);
			assert.equal(manifest.id, id, 'Archive does not belong to ' + id);
			assert.equal(manifest.version, version, 'Release tag differs from the manifest');
			rows.push({ manifest, url, size: archiveBytes, sha256, withdrawn });
		}
		packages.push({ id, publisher, repository: 'https://github.com/' + publisher + '/' + repository, releases: rows });
	}
	assert(packages.length > 0);
	return { format: 'golden.catalog/1', sequence, publishedAt, expiresAt, packages };
}

async function main(mode, option) {
	assert(['sign', 'verify'].includes(mode) && (!option || (mode === 'sign' && option === '--stdin')),
		'Use catalog.mjs verify or catalog.mjs sign [--stdin]');
	const trusted = keys();
	const prior = checkedPayload(JSON.parse(readFileSync(seed)), trusted);
	const previous = parseMetadata(prior);
	const policy = JSON.parse(readFileSync(join(root, 'releases.json')));
	const next = await buildCatalog(policy, Date.now() / 1000, inspect, previous);
	const payload = Buffer.from(JSON.stringify(next));
	if (mode === 'sign') {
		validateTransition(previous, next);
		const signature = sign(null, payload, signingKey(option === '--stdin'));
		const envelope = { payload: payload.toString('base64'), signature: signature.toString('base64') };
		checkedPayload(envelope, trusted);
		const bytes = JSON.stringify(envelope) + '\n';
		assert(Buffer.byteLength(bytes) <= 2 * 1024 * 1024, 'Catalog exceeds Golden limits');
		using staging = mkdtempDisposableSync(join(root, '.staging-'));
		const file = join(staging.path, 'v1.json');
		writeFileSync(file, bytes, { flag: 'wx', flush: true });
		renameSync(file, seed);
	} else {
		assert(prior.equals(payload), 'Signed catalog differs from the inspected releases');
	}
	console.log('Catalog', next.sequence, next.packages.map(row => row.id), createHash('sha256').update(payload).digest('hex'));
}

if (import.meta.main) await main(...process.argv.slice(2));
