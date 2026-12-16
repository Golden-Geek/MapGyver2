import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { once } from 'node:events';
import { mkdir, readFile, readdir, writeFile } from 'node:fs/promises';
import { createServer } from 'node:net';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';

const [binary, archive, output] = process.argv.slice(2);
assert(binary && archive && output, 'Usage: node native-extension-launch.mjs MAPGYVER ARCHIVE NEW_DIRECTORY');
const directory = path.resolve(output);
await mkdir(directory);
const app = path.resolve(binary);
const filename = path.resolve(archive);
const profile = path.join(directory, 'profile');
const registry = path.join(directory, 'registry.json');
const reviewPath = path.join(directory, 'review.json');
const packageId = 'studio.payload-audit';
const digest = createHash('sha256').update(await readFile(filename)).digest('hex');

async function launch(name, flags, expected = 0) {
	const listener = createServer().listen(0, '127.0.0.1');
	await once(listener, 'listening');
	const port = listener.address().port;
	await new Promise((resolve) => listener.close(resolve));
	const stop = path.join(directory, `${name}.stop`);
	const child = spawn(app, ['--headless', '--no-frontend', '--no-remote', '--show-output',
		'--automation-shutdown-file', stop, ...flags], {
		windowsHide: true,
		stdio: ['ignore', 'pipe', 'pipe'],
		env: { ...process.env, [process.platform === 'win32' ? 'APPDATA' : 'XDG_DATA_HOME']: profile,
			GC_UI_BIND: `127.0.0.1:${port}` }
	});
	let log = '';
	for (const stream of [child.stdout, child.stderr]) stream.on('data', (data) => { log += data; });
	const closed = once(child, 'close');
	const watchdog = setTimeout(() => child.kill(), 25000);
	try {
		if (expected === 0) {
			const deadline = Date.now() + 15000;
			while (true) {
				assert(child.exitCode === null && Date.now() < deadline, `host startup failed\n${log}`);
				const health = await fetch(`http://127.0.0.1:${port}/api/ui/health`, {
					signal: AbortSignal.timeout(500)
				}).catch(() => null);
				if (health?.ok) break;
				await delay(25);
			}
			await writeFile(stop, 'shutdown\n', { flag: 'wx' });
		}
		const [status] = await closed;
		if (expected === 0) assert.equal(status, 0, log);
		else assert(status !== 0 && status !== null && log.includes(expected), log);
	} finally {
		clearTimeout(watchdog);
		if (child.exitCode === null && child.signalCode === null) child.kill();
		await closed;
		await writeFile(path.join(directory, `${name}.log`), log);
	}
}

await launch('review', ['--install-extension', filename, '--review-extension-native', packageId, digest, reviewPath]);
const review = JSON.parse(await readFile(reviewPath, 'utf8'));
assert.deepEqual(review.reviewed.selection, { package: packageId, digest });
assert.match(review.warning, /operating-system privileges/);
assert.equal(review.reviewed.target.dependencies[0].path, 'payload/reference.txt');

await launch('unapproved', ['--enable-extension', packageId, digest], 'requires local approval for this revision');
const binaryDigest = review.reviewed.target.executable.sha256;
await launch('changed-digest', ['--approve-extension-native', reviewPath, digest], 'executable digest does not match');
await launch('enabled', ['--approve-extension-native', reviewPath, binaryDigest, '--enable-extension', packageId, digest,
	'--export-extension-registry', registry]);
const report = JSON.parse(await readFile(registry, 'utf8'));
assert.equal(report.status.active[packageId].selection.digest, digest);
let extensionProfileFound = false;
for (const entry of await readdir(profile)) {
	const extensions = await readdir(path.join(profile, entry, 'extensions')).catch((error) => {
		if (error.code === 'ENOENT' || error.code === 'ENOTDIR') return null;
		throw error;
	});
	if (extensions === null) continue;
	extensionProfileFound = true;
	assert(extensions.every((name) => !name.startsWith('native-run-')), 'MapGyver left a native run directory');
}
assert(extensionProfileFound, 'MapGyver did not create an extension profile');
console.log(JSON.stringify({ result: 'pass', package: packageId, digest, scope: 'MapGyver local review, trust refusal, activation and orderly native retirement' }));
