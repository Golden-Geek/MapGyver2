import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import { createServer } from 'node:net';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';

const binary = process.argv[2];
assert(binary, 'Expected the packaged MapGyver executable');

const listener = createServer().listen(0, '127.0.0.1');
await once(listener, 'listening');
const address = `127.0.0.1:${listener.address().port}`;
await new Promise((done, fail) => listener.close((error) => (error ? fail(error) : done())));

const directory = await mkdtemp(join(tmpdir(), 'mapgyver-package-startup-'));
const shutdown = join(directory, 'stop');
const app = spawn(resolve(binary), ['--headless', '--no-remote', '--automation-shutdown-file', shutdown], {
	env: { ...process.env, XDG_DATA_HOME: directory, GC_UI_BIND: address },
	stdio: ['ignore', 'pipe', 'pipe']
});
let log = '';
for (const stream of [app.stdout, app.stderr]) {
	stream.on('data', (data) => {
		log = (log + data).slice(-4096);
	});
}
const closed = new Promise((done) => {
	app.once('error', (error) => {
		log += error.message;
	});
	app.once('close', done);
});

const watchdog = setTimeout(() => app.kill('SIGKILL'), 45000);
try {
	const url = `http://${address}`;
	const deadline = performance.now() + 30000;
	for (;;) {
		assert(app.pid && app.exitCode === null && app.signalCode === null, 'Packaged app exited before readiness');
		const health = await fetch(`${url}/api/ui/health`, { signal: AbortSignal.timeout(1000) })
			.then((response) => response.ok && response.json())
			.catch(() => null);
		if (health?.backend_ready && health.engine_read_model_ready) break;
		assert(performance.now() < deadline, 'Packaged app did not become ready');
		await delay(100);
	}
	const page = await fetch(url, { signal: AbortSignal.timeout(5000) });
	assert(page.ok, `Packaged workbench returned HTTP ${page.status}`);
	assert.match(await page.text(), /\/_app\/immutable\//, 'The packaged workbench was missing');
	await writeFile(shutdown, 'stop');
	assert.equal(await closed, 0, 'Packaged app did not shut down normally');
	console.log('Packaged MapGyver started, served its workbench, and shut down normally');
} catch (error) {
	console.error(log);
	throw error;
} finally {
	if (app.exitCode === null && app.signalCode === null) app.kill('SIGKILL');
	await closed;
	clearTimeout(watchdog);
	await rm(directory, { recursive: true, force: true });
}
