import { createHash, createPublicKey, verify } from 'node:crypto';
import { createReadStream } from 'node:fs';
import { readFile, rm, writeFile } from 'node:fs/promises';
import { join } from 'node:path';

const [directory, tag, repository, version] = process.argv.slice(2);
const publicKey = process.env.MAPGYVER_UPDATE_PUBLIC_KEY;
if (
	!directory ||
	!/^\d+\.\d+\.\d+b[1-9]\d*$/.test(tag ?? '') ||
	!/^[\w.-]+\/[\w.-]+$/.test(repository ?? '') ||
	tag.replace('b', '-beta.') !== version ||
	!publicKey
) {
	throw new Error(
		'Expected the release directory, beta tag, GitHub repository, version, and updater public key.'
	);
}

const targets = {
	'windows-x86_64': 'windows-x64-setup.exe',
	'windows-aarch64': 'windows-arm64-setup.exe',
	'darwin-x86_64': 'macos-x86_64.app.tar.gz',
	'darwin-aarch64': 'macos-arm64.app.tar.gz'
};

function decodedLines(encoded) {
	return Buffer.from(encoded.trim(), 'base64').toString('utf8').trimEnd().split(/\r?\n/);
}

// Tauri wraps a Minisign public key and signature in base64. Node verifies the
// Ed25519 signature over the package hash and separately over the trusted comment.
const publicBytes = Buffer.from(decodedLines(publicKey)[1], 'base64');
if (publicBytes.length !== 42) throw new Error('Invalid Tauri updater public key.');
const key = createPublicKey({
	key: Buffer.concat([Buffer.from('302a300506032b6570032100', 'hex'), publicBytes.subarray(10)]),
	format: 'der',
	type: 'spki'
});

const platforms = {};
for (const [platform, suffix] of Object.entries(targets)) {
	const asset = `MapGyver2-${tag}-${suffix}`;
	const path = join(directory, asset);
	const signature = (await readFile(`${path}.sig`, 'utf8')).trim();
	const [, encodedSignature, comment, globalSignature] = decodedLines(signature);
	const signed = Buffer.from(encodedSignature, 'base64');
	const trustedComment = comment.replace(/^trusted comment: /, '');
	const hash = createHash('blake2b512');
	for await (const chunk of createReadStream(path)) hash.update(chunk);
	if (
		signed.length !== 74 ||
		signed.subarray(0, 2).toString() !== 'ED' ||
		!signed.subarray(2, 10).equals(publicBytes.subarray(2, 10)) ||
		!trustedComment.split('\t').includes(`version:${version}`) ||
		!verify(null, hash.digest(), key, signed.subarray(10)) ||
		!verify(
			null,
			Buffer.concat([signed.subarray(10), Buffer.from(trustedComment)]),
			key,
			Buffer.from(globalSignature, 'base64')
		)
	) {
		throw new Error(`The updater signature did not verify for ${asset}.`);
	}
	platforms[platform] = {
		url: `https://github.com/${repository}/releases/download/${tag}/${asset}`,
		signature
	};
}

await writeFile(
	join(directory, 'desktop-update.json'),
	JSON.stringify({ version, platforms }, null, 2) + '\n'
);
for (const suffix of Object.values(targets))
	await rm(join(directory, `MapGyver2-${tag}-${suffix}.sig`));
