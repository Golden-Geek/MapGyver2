import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { once } from 'node:events';
import { createReadStream } from 'node:fs';
import { mkdir, mkdtemp, readFile, readdir, realpath, stat, writeFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { createRequire } from 'node:module';
import path from 'node:path';
import { pipeline } from 'node:stream/promises';
import { setTimeout as delay } from 'node:timers/promises';
import { promisify } from 'node:util';
import { openInitialScreenHeadless } from './initial-screen-host.mjs';

const [archive, metadata] = process.argv.slice(2);
assert(archive && metadata, 'Usage: web-runtime-provisioning.mjs <runtime.tar.gz> <pins.json>');
const architecture = { x64: 'x86_64', arm64: 'aarch64' }[process.arch];
const platform = { win32: 'pc-windows-msvc', darwin: 'apple-darwin', linux: 'unknown-linux-gnu' }[
	process.platform
];
assert(architecture && platform, 'The browser helper fixture needs a supported desktop target');
const target = `${architecture}-${platform}`;
const pins = JSON.parse(await readFile(metadata, 'utf8'));
assert(pins[target], `Missing the Web runtime pin for ${target}`);
const { package: pin } = pins[target];
const root = path.resolve('target/web-runtime-qualification');
await mkdir(root, { recursive: true });
const directory = await mkdtemp(path.join(root, 'first-use-'));
const manifest = path.join(directory, 'pins.json');
const cache = path.join(directory, 'runtime');
const installed = path.join(cache, pin.sha256);
assert.equal((await stat(archive)).size, pin.bytes);

let downloads = 0;
let clicks = 0;
const distribution = createServer(async (_request, response) => {
	downloads++;
	response.writeHead(200, { 'Content-Length': pin.bytes });
	if (downloads === 1) {
		response.write(Buffer.alloc(256 * 1024));
		await delay(200);
		response.destroy();
		return;
	}
	const cutoff = Math.floor(pin.bytes / 8);
	try {
		for await (const block of createReadStream(archive, { end: cutoff - 1 })) {
			if (!response.write(block)) await once(response, 'drain');
		}
		await delay(2000);
		await pipeline(createReadStream(archive, { start: cutoff }), response);
	} catch (error) {
		response.destroy(error);
	}
});
const site = createServer((request, response) => {
	if (request.url === '/clicked') {
		clicks++;
		return response.writeHead(204).end();
	}
	if (request.url !== '/') return response.writeHead(404).end();
	response.writeHead(200, { 'Content-Type': 'text/html' }).end(`<!doctype html><script>
		addEventListener('click', () => fetch('/clicked', { method: 'POST' }));
	</script>`);
});

for (const server of [distribution, site]) {
	server.listen(0, '127.0.0.1');
	await once(server, 'listening');
}
const runtimeUrl = `http://127.0.0.1:${distribution.address().port}/runtime.tar.gz`;
pins[target].url = runtimeUrl;
await writeFile(manifest, JSON.stringify(pins));

let host;
let token;
let browser;

async function post(route, body) {
	const response = await fetch(host.base + route, {
		method: 'POST',
		headers: {
			'Content-Type': 'application/json',
			...(token ? { Authorization: `Bearer ${token}` } : {})
		},
		body: JSON.stringify(body),
		signal: AbortSignal.timeout(5000)
	});
	const value = await response.json();
	assert(response.ok, JSON.stringify(value));
	return value;
}

async function intent(payload) {
	const ack = await post('/api/ui/intent', payload);
	assert(ack.success, JSON.stringify(ack));
	return ack.result?.value;
}

const media = (payload, operation = 'edit') =>
	intent({ kind: 'invokeAppOperation', namespace: 'mapgyver.media', operation, payload });

async function start(name, frontend = false) {
	const working = path.join(directory, name);
	await mkdir(working);
	host = await openInitialScreenHeadless(working, {
		frontend,
		environment: {
			MAPGYVER_WEB_RUNTIME_EXE: undefined,
			MAPGYVER_WEB_RUNTIME_MANIFEST: manifest,
			MAPGYVER_WEB_RUNTIME_CACHE: cache,
			MAPGYVER_WEB_PROFILE_ROOT: path.join(working, 'profiles'),
			MAPGYVER_WEB_DIAGNOSTICS: '1'
		}
	});
	token = null;
	token = (await post('/api/ui/session', {})).token;
}

async function author() {
	const { reference } = await media({
		kind: 'CreateMedia',
		media_kind: 'Web',
		label: 'Packaged Web'
	});
	await media({
		kind: 'ConfigureChannel',
		reference,
		source: { kind: 'Web', input: { kind: 'Url', url: `http://127.0.0.1:${site.address().port}/` } }
	});
	const { nodes } = await post('/api/ui/snapshot', { scope: 'wholeGraph' });
	const byId = new Map(nodes.map((node) => [node.node_id, node]));
	const channel = nodes.find((node) => node.uuid === reference.channel);
	const parameters = channel.children
		.map((id) => byId.get(id))
		.find((node) => node.decl_id === 'parameters');
	const click = parameters.children
		.map((id) => byId.get(id))
		.find((node) => node.decl_id === 'parameters/web_click');
	return () =>
		intent({ kind: 'setParam', node: click.node_id, value: { Trigger: [] }, behaviour: 'Append' });
}

async function waitFor(condition, failure, timeout = 25000) {
	const deadline = Date.now() + timeout;
	while (!(await condition())) {
		assert(Date.now() < deadline, failure);
		await delay(50);
	}
}

async function stopInstalledHelper() {
	const executable = path.join(installed, pin.executable);
	const helpers =
		process.platform === 'win32'
			? await installedWindowsChildren(executable)
			: await installedUnixChildren(executable);
	assert.equal(helpers.length, 1, 'Exactly one installed helper should be owned by this test host');
	process.kill(helpers[0], 'SIGKILL');
}

async function installedWindowsChildren(executable) {
	const { stdout } = await promisify(execFile)('powershell.exe', [
		'-NoProfile',
		'-Command',
		`Get-CimInstance Win32_Process -Filter 'ParentProcessId = ${host.app.pid}' | ` +
			'Select-Object ProcessId,ExecutablePath | ConvertTo-Json -Compress'
	]);
	return [JSON.parse(stdout || '[]')]
		.flat()
		.filter((child) => child.ExecutablePath?.toLowerCase() === executable.toLowerCase())
		.map((child) => child.ProcessId);
}

async function installedUnixChildren(executable) {
	const paths = [executable, await realpath(executable)];
	const { stdout } = await promisify(execFile)('ps', ['-axww', '-o', 'pid=,ppid=,command=']);
	return stdout.split('\n').flatMap((line) => {
		const row = line.match(/^\s*(\d+)\s+(\d+)\s+(.+)$/);
		if (!row || Number(row[2]) !== host.app.pid) return [];
		const command = row[3];
		return paths.some((file) => command === file || command.startsWith(`${file} `))
			? [Number(row[1])]
			: [];
	});
}

try {
	await start('online', true);
	const { chromium } = createRequire(import.meta.url)('playwright-core');
	browser = await chromium.launch({ headless: true });
	const workbench = await browser.newPage();
	await workbench.goto(host.base);
	await workbench.getByLabel('Video runtime', { exact: true }).waitFor();
	await delay(500);
	assert.equal(downloads, 0, 'A project without Web channels must not request the helper');
	await assert.rejects(stat(cache), { code: 'ENOENT' });
	const click = await author();
	await delay(500);
	assert.equal(downloads, 0, 'Authoring a channel without demand must not start the download');
	await click();
	await waitFor(
		async () => (await media({}, 'web-runtime-status')).kind === 'Unavailable',
		'Missing interruption status'
	);
	await assert.rejects(stat(installed), { code: 'ENOENT' });
	assert.equal(clicks, 0);
	await workbench.getByText(/Downloading Web runtime \([1-9]\d?%\)/).waitFor();
	await waitFor(() => clicks === 1, 'The verified package did not deliver the first click');
	assert.equal(downloads, 2);
	assert.equal((await stat(path.join(installed, pin.executable))).isFile(), true);
	assert.equal((await media({}, 'web-runtime-status')).kind, 'Idle');
	assert.equal(
		(await readdir(cache)).some((entry) => entry.startsWith('install-')),
		false
	);
	await stopInstalledHelper();
	await waitFor(
		() => (host.log().match(/browser helper ready/g) ?? []).length === 2,
		'The cached helper did not restart'
	);
	await click();
	await waitFor(() => clicks === 2, 'The recovered helper did not deliver a click');
	assert.equal(downloads, 2, 'A helper restart should reuse the installed package');
	await browser.close();
	browser = undefined;
	await host.close();
	host = undefined;
	await new Promise((resolve) => distribution.close(resolve));

	await start('offline');
	await (
		await author()
	)();
	await waitFor(() => clicks === 3, 'The cached offline package could not deliver a click');
	assert.equal(downloads, 2);
	assert.equal((await media({}, 'web-runtime-status')).kind, 'Idle');
	console.log(
		'First-use retry, verified install, workbench progress, helper recovery, and offline playback passed'
	);
} catch (error) {
	console.error(host?.log());
	throw error;
} finally {
	await browser?.close();
	try {
		await host?.close();
	} finally {
		for (const server of [distribution, site]) {
			if (server.listening) await new Promise((resolve) => server.close(resolve));
		}
	}
}
