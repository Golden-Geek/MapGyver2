import assert from 'node:assert/strict';
import { execFile, spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { once } from 'node:events';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { createServer } from 'node:net';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { promisify } from 'node:util';
import { extensionCard, extensionDetails, openNativeEditor } from './native-editor.mjs';
import { verifyAuthoredControls, readAuthoredControls } from './extension-authored-controls.mjs';

const [fixture, levelArchive, evidenceDirectory, mode, portableTool] = process.argv.slice(2);
assert(
	fixture && levelArchive && evidenceDirectory,
	'Supply the Level fixture binary, archive, and a fresh evidence directory.'
);
const directory = path.resolve(evidenceDirectory);
const executable = path.resolve(fixture);
const archive = path.resolve(levelArchive);
const digest = createHash('sha256')
	.update(await readFile(archive))
	.digest('hex');
const environment = {
	GOLDEN_LEVEL_WORKBENCH_FIXTURE: '1',
	GOLDEN_EXTENSION_FIXTURE_GATE: directory,
	APPDATA: path.join(directory, 'profile'),
	LOCALAPPDATA: path.join(directory, 'local')
};
const document = path.join(directory, 'provider-choice.json');
const contract = 'fixture.level.transform@1';
const defaultProvider = 'fixture.core:identity';
const double = 'studio.levels:double';
const commandId = 'fixture.core:apply-level';
const commandLabel = 'Apply Level transform';
const withControls = mode === '--authored-controls';
const withRuntimeDiagnostics = mode === '--runtime-diagnostics';

async function post(base, route, body, token) {
	const response = await fetch(`${base}/api/ui/${route}`, {
		method: 'POST',
		headers: {
			'Content-Type': 'application/json',
			...(token ? { Authorization: `Bearer ${token}` } : {})
		},
		body: JSON.stringify(body),
		signal: AbortSignal.timeout(6000)
	});
	const result = await response.json();
	assert(response.ok, `${route} returned ${response.status}: ${JSON.stringify(result)}`);
	return result;
}

async function api(base) {
	const session = await post(base, 'session', {});
	const request = (route, body) => post(base, route, body, session.token);
	const snapshot = () => request('snapshot', { scope: 'wholeGraph' });
	const intent = async (value) => {
		const ack = await request('intent', value);
		assert(ack.success, JSON.stringify(ack));
		return ack;
	};
	const apply = async () => {
		const { nodes } = await snapshot();
		const target = nodes.find((node) => node.node_type === 'level');
		assert(target);
		const ack = await intent({
			kind: 'invokeAppOperation',
			namespace: 'golden.extension-command',
			operation: 'invoke',
			payload: { id: commandId, target: target.uuid }
		});
		return ack.result.value;
	};
	return { request, snapshot, intent, apply };
}

async function waitForChoice(client, expected, undoLength) {
	const deadline = Date.now() + 8000;
	for (;;) {
		const graph = await client.snapshot();
		const node = graph.nodes.find((entry) => entry.decl_id === 'level_transform');
		if (
			node?.data.param?.value.Enum === expected &&
			(undoLength === undefined || graph.history.undo_len === undoLength)
		)
			return graph;
		assert(
			Date.now() < deadline,
			`Timed out waiting for ${expected}: ${JSON.stringify(node?.data.param?.value)}`
		);
		await delay(40);
	}
}

async function verifyCommandPlacements(page, client) {
	const initial = await client.snapshot();
	const level = initial.nodes.find((node) => node.node_type === 'level');
	assert(level);
	const valueNode = initial.nodes.find(
		(node) => level.children.includes(node.node_id) && node.decl_id === 'value'
	);
	assert(valueNode);
	const baseline = initial.history.undo_len;
	const waitForLevel = async (value, history) => {
		const deadline = Date.now() + 8000;
		for (;;) {
			const graph = await client.snapshot();
			const actual = graph.nodes.find((node) => node.uuid === valueNode.uuid)?.data.param?.value
				.Float;
			if (actual === value && graph.history.undo_len === history) return;
			assert(
				Date.now() < deadline,
				`Level is ${actual} with ${graph.history.undo_len} undo entries`
			);
			await delay(40);
		}
	};
	const toolbar = page
		.getByRole('group', { name: 'Extension commands' })
		.getByRole('button', { name: commandLabel });
	await toolbar.waitFor();
	assert(await toolbar.isDisabled());
	const row = page.locator(`[data-tree-node-id="${level.node_id}"]`);
	const menu = page.getByRole('button', { name: 'Open Commands menu' });
	const command = page.getByRole('menuitem', { name: commandLabel, exact: false });
	const verify = async (invoke) => {
		await invoke();
		await waitForLevel(6, baseline + 1);
		await page.keyboard.press('Control+z');
		await waitForLevel(3, baseline);
	};
	await verify(async () => {
		await row.click({ button: 'right' });
		await command.click();
	});
	await row.getByText(level.meta.label, { exact: true }).click();
	await verify(() => toolbar.click());
	await verify(async () => {
		await menu.click();
		await command.click();
	});

	const showShortcuts = async () => {
		await menu.click();
		await page.getByRole('menuitem', { name: 'Command Shortcuts…' }).click();
	};
	await showShortcuts();
	const dialog = page.getByRole('dialog', { name: 'Command Shortcuts' });
	const button = (name) => dialog.getByRole('button', { name, exact: true });
	assert.equal(await dialog.getByRole('alert').textContent(), 'Ctrl+Z is assigned to Undo.');
	assert(await button('Save Shortcut').isDisabled());
	await page.screenshot({ path: path.join(directory, 'command-shortcut-conflict.png') });
	await dialog.getByRole('textbox', { name: 'Shortcut' }).press('Control+j');
	await button('Save Shortcut').click();
	await dialog.getByText('Assigned Ctrl+J', { exact: true }).waitFor();
	await button('Close').click();
	await verify(() => page.keyboard.press('Control+j'));
	await page.reload();
	await toolbar.waitFor();
	assert.equal(await toolbar.getAttribute('title'), `${commandLabel} (Ctrl+J)`);
	await row.getByText(level.meta.label, { exact: true }).click();
	await verify(() => page.keyboard.press('Control+j'));
	await showShortcuts();
	await button('Clear Shortcut').click();
	await dialog.getByText('Assigned None', { exact: true }).waitFor();
	await button('Close').click();
	assert.equal(await toolbar.getAttribute('title'), commandLabel);
	return {
		id: commandId,
		placements: ['nodeContext', 'toolbar', 'menu'],
		conflict: 'Ctrl+Z',
		assigned: 'Ctrl+J',
		assignmentSurvivedReload: true
	};
}

async function headlessApply() {
	const listener = createServer().listen(0, '127.0.0.1');
	await once(listener, 'listening');
	const port = listener.address().port;
	await new Promise((resolve) => listener.close(resolve));
	const stop = path.join(directory, 'headless.stop');
	const child = spawn(
		executable,
		['--headless', '--no-frontend', '--no-remote', '--automation-shutdown-file', stop],
		{
			windowsHide: true,
			env: { ...process.env, ...environment, GC_UI_BIND: `127.0.0.1:${port}` },
			stdio: ['ignore', 'pipe', 'pipe']
		}
	);
	let log = '';
	for (const stream of [child.stdout, child.stderr])
		stream.on('data', (data) => {
			log += data;
		});
	const exited = once(child, 'close');
	const watchdog = setTimeout(() => child.kill(), 30_000);
	try {
		let client;
		const deadline = Date.now() + 15_000;
		while (!client) {
			assert.equal(child.exitCode, null, log);
			try {
				client = await api(`http://127.0.0.1:${port}`);
			} catch (error) {
				if (Date.now() >= deadline) throw error;
				await delay(40);
			}
		}
		assert.equal((await client.request('project-load', { path: document })).path, document);
		await waitForChoice(client, double);
		const receipt = await client.apply();
		const controls = withControls ? readAuthoredControls(await client.snapshot()) : undefined;
		return { receipt, controls };
	} finally {
		await writeFile(stop, 'stop');
		try {
			assert.deepEqual(await exited, [0, null], log);
			await writeFile(path.join(directory, 'headless.log'), log);
		} finally {
			clearTimeout(watchdog);
		}
	}
}

async function verifyRuntimeDiagnostics(dialog, client) {
	assert(portableTool, 'Supply the portable author tool for the runtime diagnostic scenario.');
	const tool = path.resolve(portableTool);
	const node = path.join(tool, 'bin', 'node.exe');
	const cli = path.join(tool, 'node_modules', '@golden', 'extension-tool', 'cli.mjs');
	const project = path.join(directory, 'source');
	const sdk = path.join(directory, 'host.json');
	const entry = path.join(project, 'extension.ts');
	const execute = promisify(execFile);
	const env = { ...process.env, PATH: path.join(process.env.SystemRoot, 'System32') };
	for (const name of ['NODE_OPTIONS', 'NODE_PATH', 'GOLDEN_EXTENSION_ARCHIVE', 'GOLDEN_EXTENSION_TEST', 'GOLDEN_EXTENSION_SDK_ARCHIVE'])
		delete env[name];
	const options = { cwd: directory, windowsHide: true, env, timeout: 25_000 };
	await execute(executable, ['--export-extension-host', sdk], { ...options, env: { ...env, ...environment } });
	await execute(node, [cli, 'create', project, '--id', 'studio.levels', '--host', sdk, '--starter', 'level'], options);
	const original = await readFile(entry, 'utf8');
	await writeFile(path.join(project, 'fault.ts'), 'export function fault(): never {\n  throw new Error("Runtime fixture");\n}\n');
	await writeFile(entry, 'import { fault } from "./fault"\n' + original
		.replace('version: "1.0.0"', 'version: "2.0.0"')
		.replace('({ value }) => ({ value: value * 2 })', '() => fault()'));

	const button = (name) => dialog.getByRole('button', { name, exact: true });
	await button('Installed').click();
	await extensionDetails(dialog, 'studio.levels').click();
	await dialog.getByText('Requested permissions', { exact: true }).waitFor();
	await button('Development').click();
	await button('Start Development').click();
	const address = dialog.getByRole('textbox', { name: 'Connection address' });
	await address.waitFor();
	const author = spawn(node, [cli, 'dev', project, '--connect', await address.inputValue(), '--json'], {
		cwd: directory, windowsHide: true, env
	});
	const exit = once(author, 'close');
	exit.catch(() => {});
	author.stdout.resume();
	let errorLog = '';
	author.stderr.on('data', (data) => { errorLog += data; });
	const watchdog = setTimeout(() => author.kill(), 45_000);
	const applied = dialog.getByRole('status', { name: 'Development status' })
		.filter({ hasText: 'Development revision applied' });
	try {
		await applied.waitFor();
		const active = dialog.getByText('Active development archive').locator('code');
		const faultedDigest = await active.textContent();
		assert(faultedDigest);
		const graph = await client.snapshot();
		const target = graph.nodes.find((node) => node.node_type === 'level');
		const rejected = await client.request('intent', {
			kind: 'invokeAppOperation',
			namespace: 'golden.extension-command',
			operation: 'invoke',
			payload: { id: commandId, target: target.uuid }
		});
		assert.equal(rejected.success, false);
		assert.equal(rejected.error_code, 'guest_fault');
		assert.equal(rejected.history.undo_len, graph.history.undo_len);
		await dialog.getByRole('alert', { name: 'Extension runtime error' }).waitFor();
		await dialog.getByText('Runtime source location', { exact: true }).click();
		const source = dialog.getByText(/^fault\.ts:2:\d+$/);
		await source.waitFor();
		const runtimeSource = await source.textContent();

		await writeFile(entry, original.replace('version: "1.0.0"', 'version: "2.0.1"')
			.replace('value * 2', 'value * 2.5'));
		await active.filter({ hasNotText: faultedDigest }).waitFor();
		await applied.waitFor();
		await dialog.getByRole('alert', { name: 'Extension runtime error' }).waitFor({ state: 'detached' });
		const repaired = await client.apply();
		assert.equal(repaired.output.value, 7.5);
		await client.intent({ kind: 'undo' });
		await button('Stop Development').click();
		await button('Start Development').waitFor();
		assert.deepEqual(await exit, [0, null], errorLog);
		await button('Installed').click();
		await extensionCard(dialog, 'studio.levels').getByText('Active', { exact: true }).waitFor();
		return { runtimeSource, failedWithoutEdit: true, recovered: repaired.output.value };
	} finally {
		clearTimeout(watchdog);
		if (author.exitCode === null && author.signalCode === null) author.kill();
		await exit;
	}
}

await mkdir(directory);
let frontend;
let native;
let selected;
let fallback;
let commands;
let controls;
let runtimeDiagnostics;
try {
	native = await openNativeEditor({
		executable,
		launchArguments: [
			'--install-extension',
			archive,
			'--enable-extension',
			'studio.levels',
			digest
		],
		appDataDirectory: environment.APPDATA,
		environment,
		prepareFrontend: async (port) => {
			const { build, preview } = await import('vite');
			const { svelte } = await import('@sveltejs/vite-plugin-svelte');
			const root = path.resolve('golden/packages/golden-ui/tests/browser/fixture');
			const outDir = path.join(directory, 'frontend');
			await build({
				configFile: false,
				root,
				logLevel: 'warn',
				plugins: [svelte({ configFile: false })],
				define: { LEVEL_FIXTURE_BACKEND_PORT: JSON.stringify(port) },
				build: {
					outDir,
					emptyOutDir: false,
					rollupOptions: { input: path.join(root, 'project-provider.html') }
				}
			});
			frontend = await preview({
				configFile: false,
				root,
				logLevel: 'warn',
				build: { outDir },
				preview: { host: '127.0.0.1', port: 0, strictPort: true }
			});
			return `http://127.0.0.1:${frontend.httpServer.address().port}/project-provider.html`;
		}
	});
	const { page, base } = native;
	page.setDefaultTimeout(15_000);
	const client = await api(base);
	const dialog = page.getByRole('dialog', { name: 'Extensions', exact: true });
	const button = (name) => dialog.getByRole('button', { name, exact: true });
	const showRegistry = async () => {
		await button('Registry').click();
		await dialog.getByRole('button', { name: contract, exact: true }).click();
	};
	const openManager = async () => {
		await page.getByRole('button', { name: 'Open File menu' }).click();
		await page.getByRole('menuitem', { name: 'Manage Extensions…' }).click();
		await showRegistry();
	};
	const choose = dialog.getByRole('combobox', { name: 'Requested provider' });
	const effective = dialog
		.locator('dt')
		.filter({ hasText: /^Effective provider$/ })
		.locator('xpath=following-sibling::dd[1]');
	await openManager();
	assert.equal(await choose.inputValue(), '');
	assert.equal(await effective.textContent(), defaultProvider);
	const baseline = (await client.snapshot()).history.undo_len;
	await choose.selectOption(double);
	assert.equal((await waitForChoice(client, double)).history.undo_len, baseline + 1);
	selected = await client.apply();
	assert.deepEqual(selected, {
		requested: double,
		implementation: double,
		status: 'selected',
		output: { value: 6 }
	});
	await button('Close').click();
	await page.keyboard.press('Control+z');
	await waitForChoice(client, double, baseline + 1);
	await page.keyboard.press('Control+z');
	await waitForChoice(client, 'default', baseline);
	await page.keyboard.press('Control+y');
	await waitForChoice(client, double);
	commands = await verifyCommandPlacements(page, client);
	if (withControls) controls = await verifyAuthoredControls(page, client);
	await openManager();
	assert.equal(await choose.inputValue(), double);
	assert.equal(await effective.textContent(), double);
	if (withRuntimeDiagnostics) runtimeDiagnostics = await verifyRuntimeDiagnostics(dialog, client);
	await button('Installed').click();
	if (!withRuntimeDiagnostics) await extensionDetails(dialog, 'studio.levels').click();
	await button('Disable').click();
	await extensionCard(dialog, 'studio.levels').getByText('Disabled', { exact: true }).waitFor();
	await showRegistry();
	await dialog
		.getByText('The requested provider is unavailable. Using the default.', { exact: true })
		.waitFor();
	assert.equal(await choose.inputValue(), double);
	assert.equal(await effective.textContent(), defaultProvider);
	fallback = await client.apply();
	assert.deepEqual(fallback, {
		requested: double,
		implementation: defaultProvider,
		status: 'fallback',
		output: { value: 3 }
	});
	assert((await client.request('project-save', { path: document })).ok);
	await page.screenshot({ path: path.join(directory, 'provider-fallback.png') });
	await choose.selectOption('');
	await waitForChoice(client, 'default');
	assert.equal((await client.apply()).status, 'default');
} catch (error) {
	if (native) {
		await writeFile(
			path.join(directory, 'workbench-failure.txt'),
			await native.page.locator('body').innerText()
		);
		await native.page.screenshot({
			path: path.join(directory, 'workbench-failure.png'),
			mask: [native.page.getByRole('textbox', { name: 'Connection address' })]
		});
	}
	throw error;
} finally {
	try {
		await native?.close();
	} finally {
		if (frontend) {
			frontend.httpServer.closeAllConnections();
			await new Promise((resolve) => frontend.httpServer.close(resolve));
		}
	}
}

const headless = await headlessApply();
assert.deepEqual(headless.receipt, fallback);
assert.deepEqual(headless.controls, controls?.saved);
const report = {
	contract,
	digest,
	commands,
	controls,
	runtimeDiagnostics,
	selected,
	fallback,
	headless: headless.receipt
};
await writeFile(path.join(directory, 'verification.json'), JSON.stringify(report, null, 2) + '\n');
console.log(JSON.stringify(report));
