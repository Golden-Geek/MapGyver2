import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { createHash, randomUUID } from 'node:crypto';
import { once } from 'node:events';
import { createReadStream } from 'node:fs';
import { mkdir, mkdtemp, readFile, writeFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { release } from 'node:os';
import path from 'node:path';
import { createInterface } from 'node:readline';
import { setTimeout as delay } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { observeNativeAdapter } from './native-adapter.mjs';
import { openNativeEditor } from './native-editor.mjs';
import { analyzeWebCadence } from './web-cadence-result.mjs';

const [engine = 'webgl', warmup = '30', duration = '120'] = process.argv.slice(2);
assert(process.platform === 'win32' && ['webgl', 'webgpu'].includes(engine));
assert(Number.isInteger(+warmup) && +warmup >= 1 && +warmup <= 30);
assert(Number.isInteger(+duration) && +duration >= 1 && +duration <= 120);
const warmupMs = Number(warmup) * 1000;
const sampleMs = Number(duration) * 1000;
const extent = { width: 1920, height: 1080 };
const marker = { bits: 20, origin: [48, 270], step: 96, sentinel: [960, 810], threshold: 128 };
const python = process.env.MAPGYVER_TEST_PYTHON ?? 'python';
const executable = path.resolve(
	process.env.MAPGYVER_NATIVE_OBSERVER ?? 'target/debug/native_qualification.exe'
);
const application = path.resolve(process.env.MAPGYVER_TEST_BINARY ?? 'target/debug/MapGyver.exe');
const fixtureRoot = fileURLToPath(new URL('../fixtures/web/', import.meta.url));
const windowStateScript = fileURLToPath(
	new URL('../native_output/window_state.py', import.meta.url)
);
const root = path.resolve('target/mapgyver-web-cadence');
await mkdir(root, { recursive: true });
const directory = await mkdtemp(path.join(root, `${engine}-`));
console.log(directory);

function run(executable, args) {
	return JSON.parse(
		execFileSync(executable, args, { encoding: 'utf8', windowsHide: true, timeout: 5000 })
	);
}

async function fingerprint(file) {
	if (!file) return undefined;
	const sha256 = createHash('sha256');
	for await (const chunk of createReadStream(file)) sha256.update(chunk);
	return { path: path.resolve(file), sha256: sha256.digest('hex') };
}

// Read the same machine counter as the independent consumer. Its exact read lies between
// the page's request and response timestamps. Keep the process alive across both clock probes.
const clock = spawn(
	python,
	[
		'-u',
		'-c',
		'import ctypes,sys; ticks=ctypes.c_longlong(); read=ctypes.windll.kernel32.QueryPerformanceCounter\nfor line in sys.stdin:\n if not read(ctypes.byref(ticks)): raise OSError("QPC failed")\n print(ticks.value)'
	],
	{ windowsHide: true, stdio: ['pipe', 'pipe', 'inherit'] }
);
const clockRows = createInterface({ input: clock.stdout });
const clockExit = once(clock, 'close');

const sender = `MapGyverWebCadence-${randomUUID()}`;
let source;
let pageError;
let startPage;
const canStart = new Promise((resolve) => (startPage = resolve));
const routes = new Map(
	[
		`/${engine}.html`,
		'/fixture.css',
		'/fixture.js',
		'/webgl.js',
		'/webgpu.js',
		'/frame-timing.js'
	].map((route) => [route, route.slice(1)])
);
const fixture = createServer(async (request, response) => {
	try {
		const route = new URL(request.url, 'http://localhost').pathname;
		if (route === '/clock') {
			const observation = once(clockRows, 'line');
			clock.stdin.write('\n');
			const [qpc] = await observation;
			return response.writeHead(200).end(qpc);
		}
		if (route === '/start') {
			await canStart;
			return response
				.writeHead(200, { 'Content-Type': 'application/json' })
				.end(JSON.stringify({ warmupMs, sampleMs }));
		}
		if ((route === '/frames' || route === '/error') && request.method === 'POST') {
			const chunks = [];
			let size = 0;
			for await (const chunk of request) {
				size += chunk.length;
				assert(size < 2 ** 20, 'bounded source evidence');
				chunks.push(chunk);
			}
			const body = Buffer.concat(chunks).toString('utf8');
			if (route === '/frames') {
				assert.equal(source, undefined, 'only one page may provide source evidence');
				source = JSON.parse(body);
			} else pageError = Error(body);
			return response.writeHead(204).end();
		}
		const file = routes.get(route);
		if (!file) return response.writeHead(404).end();
		const contents = await readFile(path.join(fixtureRoot, file));
		const type = { '.css': 'text/css', '.html': 'text/html', '.js': 'text/javascript' }[
			path.extname(file)
		];
		response.writeHead(200, { 'Content-Type': `${type}; charset=utf-8` });
		response.end(contents);
	} catch (error) {
		pageError = error;
		response.writeHead(500).end();
	}
});
fixture.listen(0, '127.0.0.1');
await once(fixture, 'listening');

let native;
let consumer;
let exited;
let token;
let stderr = '';
async function post(route, body) {
	const response = await fetch(native.base + route, {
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

async function edit(namespace, payload) {
	const result = await post('/api/ui/intent', {
		kind: 'invokeAppOperation',
		namespace: `mapgyver.${namespace}`,
		operation: 'edit',
		payload
	});
	assert(result.success, JSON.stringify(result));
	return result.result.value;
}

async function waitFor(probe, milliseconds, message) {
	const deadline = Date.now() + milliseconds;
	while (true) {
		if (pageError) throw pageError;
		const result = await probe();
		if (result) return result;
		assert(Date.now() < deadline, `${message}\n${stderr}\n${native?.log()}`);
		await delay(100);
	}
}

async function stopConsumer() {
	if (!consumer || consumer.stdin.writableEnded) return;
	if (consumer.exitCode === null) consumer.stdin.end('stop\n');
	try {
		const [code] = await Promise.race([
			exited,
			delay(15000, null, { ref: false }).then(() => {
				throw Error('Spout receiver drain timed out');
			})
		]);
		assert.equal(code, 0, stderr);
	} finally {
		if (consumer.exitCode === null) {
			consumer.kill();
			await exited;
		}
	}
}

function workbenchWindows() {
	return run(python, [windowStateScript, String(native.app.pid), '--main']);
}

try {
	native = await openNativeEditor({
		environment: { MAPGYVER_WEB_PROFILE_ROOT: path.join(directory, 'profiles') }
	});
	const minimize = native.page.getByRole('button', { name: 'Minimize app', exact: true });
	await minimize.waitFor({ timeout: 15000 });
	token = (await post('/api/ui/session', {})).token;
	const { reference } = await edit('media', {
		kind: 'CreateMedia',
		media_kind: 'Web',
		label: 'Numbered Web frames'
	});
	await edit('media', {
		kind: 'ConfigureMediaResolution',
		media: reference.media,
		size: { kind: 'Fixed', extent }
	});
	await edit('media', {
		kind: 'ConfigureChannel',
		reference,
		source: {
			kind: 'Web',
			input: {
				kind: 'Url',
				url: `http://127.0.0.1:${fixture.address().port}/${engine}.html?qualify`
			}
		}
	});
	const { screen, surface } = await edit('screens', {
		kind: 'CreateScreen',
		label: '1080p60 Screen'
	});
	const { snapshot } = await edit('screens', { kind: 'InspectSurface', reference: surface });
	await edit('screens', {
		kind: 'ConfigureSurface',
		reference: surface,
		definition: { ...snapshot.definition, source: reference }
	});
	await edit('screens', {
		kind: 'ConfigureScreen',
		screen,
		definition: {
			enabled: true,
			anti_aliasing: 'Raw',
			frame_rate: { kind: 'Explicit', fps: 60 },
			target: { kind: 'Spout', sender, extent }
		}
	});

	const hardware = run(executable, ['--role', 'hardware']);
	const adapter = await observeNativeAdapter(native.page, hardware);
	const tabs = native.page.getByRole('tab');
	for (const name of [
		'Screen Warping',
		'Surface Source',
		'Media Preview',
		'Composition',
		'Matrix',
		'Web Interaction'
	]) {
		const editor = tabs.filter({ hasText: new RegExp(`^${name}(?::|$)`) });
		while (await editor.count())
			await editor.first().getByRole('button', { name: 'Close panel', exact: true }).click();
	}
	await native.page.waitForFunction(() => !document.querySelector('.native-preview'));
	const visible = workbenchWindows().filter((window) => window.visible && !window.minimized);
	assert.equal(visible.length, 1, 'one visible workbench must own the preview panels');
	const [{ hwnd }] = visible;
	await minimize.click();
	const before = await waitFor(
		() => workbenchWindows().find((window) => window.hwnd === hwnd && window.minimized),
		5000,
		'Workbench did not minimize'
	);

	const consumerDirectory = path.join(directory, 'consumer');
	await mkdir(consumerDirectory);
	consumer = spawn(
		executable,
		[
			'--role',
			'consumer',
			'--adapter',
			String(adapter.index),
			'--name',
			sender,
			'--width',
			String(extent.width),
			'--height',
			String(extent.height),
			'--instance',
			randomUUID(),
			'--directory',
			consumerDirectory,
			'--max-seconds',
			String(+warmup + +duration + 30),
			'--max-frames',
			'16384',
			'--binary-frame-code',
			JSON.stringify(marker)
		],
		{ windowsHide: true, stdio: ['pipe', 'pipe', 'pipe'] }
	);
	exited = once(consumer, 'close');
	consumer.stderr.on('data', (data) => (stderr += data));
	const [ready] = await once(consumer.stdout, 'data');
	assert(ready.toString().includes('"kind":"ready"'), ready.toString());
	startPage();
	await waitFor(() => source, warmupMs + sampleMs + 25000, 'No page frame cohort reported');
	const windows = workbenchWindows();
	const after = windows.find((window) => window.hwnd === hwnd);
	await writeFile(path.join(directory, 'source.json'), JSON.stringify(source));
	assert(
		after?.minimized,
		`Workbench ${before.hwnd} must still be minimized: ${JSON.stringify(windows)}`
	);
	await stopConsumer();
	const rows = (await readFile(path.join(consumerDirectory, 'consumer.jsonl'), 'utf8'))
		.trim()
		.split('\n')
		.map(JSON.parse);
	const metrics = analyzeWebCadence(source, rows);
	const [appBinary, observer, developmentRuntime] = await Promise.all([
		fingerprint(application),
		fingerprint(executable),
		fingerprint(process.env.MAPGYVER_WEB_RUNTIME_EXE)
	]);
	const report = {
		pid: native.app.pid,
		engine,
		sender,
		extent,
		adapter,
		warmupMs,
		sampleMs,
		inputs: { os: release(), architecture: process.arch, appBinary, observer, developmentRuntime },
		editor: { before, after },
		metrics
	};
	await writeFile(path.join(directory, 'report.json'), JSON.stringify(report, null, 2));
	console.log(JSON.stringify(report));
	if (!metrics.meetsBudgets) process.exitCode = 1;
} catch (error) {
	await writeFile(path.join(directory, 'failure.txt'), `${error.stack}\n${native?.log() ?? ''}`);
	throw error;
} finally {
	startPage();
	try {
		await stopConsumer();
	} finally {
		fixture.closeAllConnections();
		fixture.close();
		clock.stdin.end();
		await Promise.all([clockExit, native?.close()]);
	}
}
