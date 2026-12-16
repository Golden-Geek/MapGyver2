import assert from 'node:assert/strict';
import { execFile, spawn } from 'node:child_process';
import { once } from 'node:events';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { createServer } from 'node:net';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';
import { openNativeEditor } from './native-editor.mjs';

const execute = promisify(execFile);
const [toolDirectory, evidenceDirectory] = process.argv.slice(2);
assert(
	toolDirectory && evidenceDirectory,
	'Supply a portable author tool and a fresh evidence directory.'
);
const tool = path.resolve(toolDirectory);
const directory = path.resolve(evidenceDirectory);
const appData = path.join(directory, 'profile');
const environment = { LOCALAPPDATA: path.join(directory, 'local') };
const executable = path.resolve(process.env.MAPGYVER_TEST_BINARY ?? 'target/debug/MapGyver.exe');
const id = 'studio.manager-proof';
const contract = id + '.greet@1';
const profilePath = path.join(appData, 'MapGyver', 'extensions', 'profile.json');
const sdk = path.join(directory, 'host.json');
const source = path.join(directory, 'source');
const baseline = path.join(directory, 'greeting-v1.golden-extension');
const update = path.join(directory, 'greeting-v2.golden-extension');
const system = path.join(process.env.SystemRoot, 'System32');
const run = (file, args) =>
	execute(file, args, { cwd: directory, windowsHide: true, timeout: 25_000 });
const cli = async (...args) =>
	JSON.parse(
		(
			await run(path.join(tool, 'bin', 'node.exe'), [
				path.join(tool, 'node_modules', '@golden', 'extension-tool', 'cli.mjs'),
				...args,
				'--json'
			])
		).stdout
	);
const readProfile = async () => JSON.parse(await readFile(profilePath, 'utf8'));

async function post(base, route, body, token) {
	const response = await fetch(base + route, {
		method: 'POST',
		headers: {
			'Content-Type': 'application/json',
			...(token ? { Authorization: `Bearer ${token}` } : {})
		},
		body: JSON.stringify(body),
		signal: AbortSignal.timeout(3000)
	});
	assert(response.ok, `${route} returned ${response.status}`);
	return response.json();
}

async function snapshot(base) {
	const { token } = await post(base, '/api/ui/session', {});
	return post(base, '/api/ui/snapshot', { scope: 'wholeGraph' }, token);
}

async function readHeadless() {
	const listener = createServer().listen(0, '127.0.0.1');
	await once(listener, 'listening');
	const port = listener.address().port;
	await new Promise((resolve) => listener.close(resolve));
	const stop = path.join(directory, 'headless.stop');
	const registry = path.join(directory, 'headless-registry.json');
	const app = spawn(
		executable,
		[
			'--headless',
			'--no-frontend',
			'--no-remote',
			'--automation-shutdown-file',
			stop,
			'--export-extension-registry',
			registry
		],
		{
			windowsHide: true,
			env: { ...process.env, ...environment, APPDATA: appData, GC_UI_BIND: `127.0.0.1:${port}` },
			stdio: ['ignore', 'pipe', 'pipe']
		}
	);
	let log = '';
	for (const stream of [app.stdout, app.stderr])
		stream.on('data', (data) => {
			log += data;
		});
	const exited = once(app, 'close');
	const watchdog = setTimeout(() => app.kill(), 25_000);
	try {
		const deadline = Date.now() + 15_000;
		for (;;) {
			assert.equal(app.exitCode, null, log);
			try {
				await snapshot(`http://127.0.0.1:${port}`);
				return JSON.parse(await readFile(registry, 'utf8'));
			} catch (error) {
				if (Date.now() >= deadline) throw error;
				await delay(50);
			}
		}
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

async function openManager() {
	const native = await openNativeEditor({ appDataDirectory: appData, environment });
	try {
		await native.page.getByRole('button', { name: 'Open File menu' }).click();
		await native.page.getByRole('menuitem', { name: 'Manage Extensions…' }).click();
		const dialog = native.page.getByRole('dialog', { name: 'Extensions', exact: true });
		await dialog.waitFor();
		return { ...native, dialog };
	} catch (error) {
		await native.close();
		throw error;
	}
}

const pick = (app, title, mode, value) =>
	run(path.join(system, 'WindowsPowerShell', 'v1.0', 'powershell.exe'), [
		'-NoProfile',
		'-NonInteractive',
		'-File',
		fileURLToPath(new URL('../native/select-extension-path.ps1', import.meta.url)),
		'-ProcessId',
		String(app.pid),
		'-Title',
		title,
		`-${mode}`,
		value
	]);

await mkdir(directory);
await run(executable, ['--export-extension-host', sdk]);
await cli('create', source, '--id', id, '--host', sdk);
const v1 = (await cli('pack', source, '--host', sdk, '--out', baseline)).inspection.digest;
const entry = path.join(source, 'extension.ts');
await writeFile(
	entry,
	(await readFile(entry, 'utf8'))
		.replace('version: "1.0.0"', 'version: "2.0.0"')
		.replace('label: "Greeting"', 'label: "Updated Greeting"')
		.replace(
			'permissions: [],',
			`permissions: [
    { kind: "projectRead", scope: "read-level", required: true },
    { kind: "projectObserve", scope: "observe-level", required: false }
  ],`
		)
);
const v2 = (await cli('pack', source, '--host', sdk, '--out', update)).inspection.digest;
const sdkDirectory = path.join(directory, 'golden-host-sdk');

const desktop = await openManager();
let desktopCandidates;
try {
	const { dialog, app, base } = desktop;
	const button = (name) => dialog.getByRole('button', { name, exact: true });
	const install = async (archive, version) => {
		await button('Install…').click();
		await pick(app, 'Install Golden extension', 'FilePath', archive);
		await dialog.getByRole('heading', { name: `Greeting ${version}` }).waitFor({ timeout: 15_000 });
	};
	await dialog.getByText('No extensions installed.').waitFor();
	const before = await snapshot(base);
	await install(baseline, '1.0.0');
	assert.deepEqual((await readProfile()).confirmed, {});
	await button('Apply').click();
	await dialog.getByRole('button', { name: `${id} Active`, exact: true }).waitFor();
	assert.deepEqual((await readProfile()).confirmed, { [id]: v1 });

	await install(update, '2.0.0');
	assert.equal(await button('Apply Update').isEnabled(), false);
	assert.deepEqual((await readProfile()).confirmed, { [id]: v1 });
	await dialog.getByRole('checkbox', { name: /project read.*read-level/ }).check();
	await button('Save Approvals').click();
	await dialog.getByText('Approvals saved.', { exact: true }).waitFor();
	assert.deepEqual((await readProfile()).confirmed, { [id]: v1 });
	assert.deepEqual((await readProfile()).grants, [
		{ package: id, digest: v2, permission: { kind: 'projectRead', scope: 'read-level' } }
	]);
	await button('Apply Update').click();
	await dialog.getByRole('button', { name: `${id} Active`, exact: true }).waitFor();
	await button('Export Host SDK…').click();
	await pick(app, 'Choose SDK parent folder', 'Folder', directory);
	await dialog.getByText(sdkDirectory, { exact: true }).waitFor();
	assert.deepEqual(await readFile(path.join(sdkDirectory, 'sdk.json')), await readFile(sdk));
	assert.deepEqual((await readProfile()).confirmed, { [id]: v2 });
	const after = await snapshot(base);
	assert.equal(after.history.current_history_state_id, before.history.current_history_state_id);
	await button('Registry').click();
	await dialog
		.getByRole('navigation', { name: 'Contracts' })
		.getByRole('button', { name: contract, exact: true })
		.click();
	await dialog.getByRole('heading', { name: contract, exact: true }).waitFor();
	desktopCandidates = await dialog
		.getByRole('list', { name: 'Available implementations' })
		.getByRole('listitem')
		.allTextContents();
	assert.deepEqual(desktopCandidates, [id + ':greet']);
} finally {
	await desktop.close();
}

const headless = await readHeadless();
assert.deepEqual(headless.status.active[id].selection, { package: id, digest: v2 });
assert.deepEqual(headless.plan.active[id].grants, [
	{ kind: 'projectRead', scope: 'read-level', required: true }
]);
assert.deepEqual(
	headless.plan.contributions
		.filter((entry) => entry.key.contract === contract && entry.declaration.kind === 'provide')
		.map((entry) => entry.key.implementation)
		.sort(),
	desktopCandidates
);
const reopened = await openManager();
try {
	const { dialog } = reopened;
	await dialog.getByRole('button', { name: `${id} Active`, exact: true }).click();
	await dialog.getByRole('heading', { name: 'Greeting 2.0.0' }).waitFor();
	await dialog.getByRole('button', { name: 'Revoke…', exact: true }).click();
	await dialog.getByRole('button', { name: 'Revoke Approval', exact: true }).click();
	await dialog.getByRole('button', { name: `${id} Enabled · Unavailable`, exact: true }).waitFor();
	assert.deepEqual((await readProfile()).grants, []);
	await dialog.getByRole('button', { name: 'Disable', exact: true }).click();
	await dialog.getByRole('button', { name: `${id} Installed · Disabled`, exact: true }).waitFor();
	await dialog.getByRole('button', { name: 'Remove…', exact: true }).click();
	await dialog.getByRole('button', { name: 'Remove Extension', exact: true }).click();
	await dialog.getByText('No extensions installed.').waitFor();
	assert.deepEqual((await readProfile()).installed, {});
	assert.deepEqual((await readProfile()).confirmed, {});
} finally {
	await reopened.close();
}

const report = {
	package: id,
	v1,
	v2,
	contract,
	desktopCandidates,
	headless: headless.status.active[id],
	revoked: true,
	removed: true
};
await writeFile(path.join(directory, 'verification.json'), JSON.stringify(report, null, 2) + '\n');
console.log(JSON.stringify(report));
