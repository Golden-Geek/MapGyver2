import { execFileSync } from 'node:child_process';
import { createPrivateKey, generateKeyPairSync } from 'node:crypto';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

// Keep the release key out of the repository, the process environment and argv.
// The Windows maintainer account owns the encrypted PKCS#8 file.
function wrap(bytes, protect) {
	if (process.platform !== 'win32') throw new Error('Use a Windows signing account or provide a PKCS#8 key on stdin.');
	const command = [
		"$ErrorActionPreference = 'Stop'",
		"Add-Type -AssemblyName System.Security",
		"$inputBytes = [Convert]::FromBase64String([Console]::In.ReadToEnd())",
		"$result = [Security.Cryptography.ProtectedData]::" + (protect ? 'Protect' : 'Unprotect') +
			"($inputBytes, $null, [Security.Cryptography.DataProtectionScope]::CurrentUser)",
		"[Console]::Out.Write([Convert]::ToBase64String($result))"
	].join('\n');
	const shell = join(process.env.SystemRoot, 'System32/WindowsPowerShell/v1.0/powershell.exe');
	return Buffer.from(execFileSync(shell, ['-NoProfile', '-NonInteractive', '-Command', command], {
		input: bytes.toString('base64'), encoding: 'ascii', windowsHide: true
	}), 'base64');
}

function keyPath() {
	if (!process.env.LOCALAPPDATA) throw new Error('Missing local user data directory.');
	return join(process.env.LOCALAPPDATA, 'Golden-Geek/MapGyverSigning');
}

export function initialize() {
	const dir = keyPath();
	mkdirSync(dir, { recursive: true });
	const { publicKey, privateKey } = generateKeyPairSync('ed25519');
	const encoded = privateKey.export({ type: 'pkcs8', format: 'der' });
	writeFileSync(join(dir, 'catalog-v1.dpapi'), wrap(encoded, true), { flag: 'wx' });
	encoded.fill(0);
	return Buffer.from(publicKey.export({ format: 'jwk' }).x, 'base64url').toString('base64');
}

export function signingKey(stdin) {
	const bytes = stdin ? readFileSync(0) : wrap(readFileSync(join(keyPath(), 'catalog-v1.dpapi')), false);
	try {
		const key = createPrivateKey({ key: bytes, type: 'pkcs8', format: 'der' });
		if (key.asymmetricKeyType !== 'ed25519') throw new Error('Expected an Ed25519 catalog key.');
		return key;
	} finally {
		bytes.fill(0);
	}
}
