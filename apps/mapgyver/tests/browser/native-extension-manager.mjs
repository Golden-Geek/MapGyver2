import assert from 'node:assert/strict';
import { execFile, spawn } from 'node:child_process';
import { once } from 'node:events';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { createServer } from 'node:net';
import path from 'node:path';
import { createInterface } from 'node:readline';
import { setTimeout as delay } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';
import { extensionCard, extensionDetails, openNativeEditor } from './native-editor.mjs';
import { openInitialScreenHeadless } from '../headless/initial-screen-host.mjs';

const execute = promisify(execFile);
const [toolDirectory, evidenceDirectory, mode] = process.argv.slice(2);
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
const otherId = 'studio.manager-second';
const otherSource = path.join(directory, 'second');
const otherArchive = path.join(directory, 'second.golden-extension');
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

async function verifyDevelopment(dialog, updateDigest) {
	const button = (name) => dialog.getByRole('button', { name, exact: true });
	if ((await extensionDetails(dialog, id).getAttribute('aria-expanded')) === 'false') {
		await extensionDetails(dialog, id).click();
	}
	await dialog.getByRole('heading', { name: 'Greeting 2.0.0' }).waitFor();
	await button('Development').click();
	assert.equal(await dialog.getByRole('textbox', { name: 'Package ID' }).inputValue(), id);
	await dialog.getByRole('checkbox', { name: /project read.*read-level/ }).check();
	await button('Start Development').click();
	const address = dialog.getByRole('textbox', { name: 'Connection address' });
	await address.waitFor();
	const connect = await address.inputValue();
	assert(/^golden-dev:\/\/127\.0\.0\.1:\d+\/[a-f0-9]{32}$/.test(connect), 'Expected a local development address');
	const installedProfile = await readFile(profilePath, 'utf8');
	const liveSource = (await readFile(entry, 'utf8')).replace('version: "2.0.0"', 'version: "3.0.0"');
	await writeFile(entry, liveSource);
	const env = { ...process.env, PATH: system };
	for (const name of ['NODE_OPTIONS', 'NODE_PATH', 'GOLDEN_EXTENSION_ARCHIVE', 'GOLDEN_EXTENSION_TEST', 'GOLDEN_EXTENSION_SDK_ARCHIVE'])
		delete env[name];
	const author = spawn(path.join(tool, 'bin', 'node.exe'), [
		path.join(tool, 'node_modules', '@golden', 'extension-tool', 'cli.mjs'),
		'dev', source, '--connect', connect, '--json'
	], { cwd: directory, windowsHide: true, env });
	const exited = once(author, 'close');
	exited.catch(() => {});
	const events = [];
	const output = createInterface({ input: author.stdout });
	output.on('line', (line) => events.push(JSON.parse(line)));
	let stderr = '';
	author.stderr.on('data', (data) => { stderr += data; });
	const watchdog = setTimeout(() => author.kill(), 45_000);
	const status = dialog.getByRole('status', { name: 'Development status' });
	const expectPhase = (message) => status.filter({ hasText: message }).waitFor({ timeout: 12_000 });
	const activeDigest = async (origin) => {
		const active = dialog.getByText(`Active ${origin} archive`);
		await active.waitFor();
		return active.locator('code').textContent();
	};
	try {
		await expectPhase('Development revision applied');
		const first = await activeDigest('development');
		assert.notEqual(first, updateDigest.slice(0, 12));
		assert.equal(await readFile(profilePath, 'utf8'), installedProfile);

		await writeFile(entry, 'const broken: = 1;\n' + liveSource);
		await expectPhase('Development revision failed');
		await dialog.getByText('Diagnostic details', { exact: true }).click();
		const location = dialog.getByText(/^extension\.ts:1:\d+$/).first();
		await location.waitFor();
		const sourceLocation = await location.textContent();
		await dialog.getByText('Correct the TypeScript syntax.', { exact: true }).waitFor();
		assert.equal(await activeDigest('development'), first);

		const brokenActivation = liveSource.replace('activate(ctx) {', 'activate(ctx) {\n    throw new Error("Broken activation");');
		const activationLine = brokenActivation.split('\n').findIndex((line) => line.includes('throw new Error')) + 1;
		await writeFile(entry, brokenActivation);
		await dialog.getByRole('alert').filter({ hasText: /extension behavior/i }).waitFor();
		const activationDetails = dialog.getByText('Diagnostic details', { exact: true });
		if (!(await activationDetails.evaluate((summary) => summary.parentElement.open))) {
			await activationDetails.click();
		}
		const mappedActivation = dialog.getByText(new RegExp(`^extension\\.ts:${activationLine}:\\d+$`));
		await mappedActivation.waitFor();
		const activationLocation = await mappedActivation.textContent();
		assert.equal(await activeDigest('development'), first);

		await writeFile(entry, liveSource.replace('version: "3.0.0"', 'version: "3.0.1"'));
		await expectPhase('Development revision applied');
		const recovered = await activeDigest('development');
		assert.notEqual(recovered, first);
		assert.equal(await readFile(profilePath, 'utf8'), installedProfile);

		// The session belongs to the host, so the dialog can close while the watcher runs.
		await button('Close').click();
		const page = dialog.page();
		await page.getByRole('button', { name: 'Open File menu' }).click();
		await page.getByRole('menuitem', { name: 'Manage Extensions…' }).click();
		await button('Development').click();
		await expectPhase('Development revision applied');
		assert.equal(await activeDigest('development'), recovered);
		await button('Stop Development').click();
		await button('Start Development').waitFor();
		assert.deepEqual(await exited, [0, null], stderr);
		assert(events.some(({ event }) => event === 'buildFailed'));
		assert(events.some(({ event }) => event === 'rejected'));
		assert.equal(events.at(-1)?.event, 'detached');
		assert.equal(await readFile(profilePath, 'utf8'), installedProfile);
		await button('Installed').click();
		await extensionCard(dialog, id).getByText('Active', { exact: true }).waitFor();
		return { first, recovered, sourceLocation, activationLocation, restored: updateDigest, authorDetached: true };
	} catch (error) {
		await writeFile(path.join(directory, 'development-failure.txt'), await dialog.innerText());
		await writeFile(path.join(directory, 'author-events.json'), JSON.stringify(events, null, 2));
		throw error;
	} finally {
		clearTimeout(watchdog);
		if (author.exitCode === null && author.signalCode === null) author.kill();
		await exited;
	}
}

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
		await native.page.getByRole('button', { name: 'Open File menu' }).click({ timeout: 30_000 });
		await native.page.getByRole('menuitem', { name: 'Manage Extensions…' }).click();
		const dialog = native.page.getByRole('dialog', { name: 'Extensions', exact: true });
		await dialog.waitFor();
		return { ...native, dialog };
	} catch (error) {
		await writeFile(path.join(directory, 'manager-startup.log'), native.log());
		await native.page.screenshot({ path: path.join(directory, 'manager-startup.png') }).catch(() => {});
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
const entry = path.join(source, 'extension.ts');
const description = 'Publishes a greeting feature for other extensions to use in layered projects.';
const presentation = {
	author: 'Studio Nord',
	summary: 'A greeting for your workbench',
	tags: ['Utilities'],
	website: 'https://example.com/greeting',
	icon: 'assets/greeting.png',
	screenshots: [{ path: 'assets/greeting.png', caption: 'Greeting preview' }]
};
const preview = Buffer.from(
	'iVBORw0KGgoAAAANSUhEUgAAACAAAAAgCAIAAAD8GO2jAAAAfUlEQVR42mPUtIpkoCVgYqAxGLVg4C1gwSoaX7OMDLMWtkQR5QPyTMelkYlapuPSPpqKyExFBNMG8XHGRInpxCgY6DggGAIEFbCQl31GS9OhbAHBdE1qtmAiI++QlOkY8TdbkNMoeRYzUeI6qllAScQw0dR0wnEwmtGGgwUAxNojduHlvz0AAAAASUVORK5CYII=',
	'base64'
);
await writeFile(path.join(source, presentation.icon), preview);
await writeFile(entry, (await readFile(entry, 'utf8')).replace('  version:', [
	`  description: ${JSON.stringify(description)},`,
	`  presentation: ${JSON.stringify(presentation)},`,
	`  assets: ${JSON.stringify([presentation.icon])},`,
	'  version:'
].join('\n')));
const v1 = (await cli('pack', source, '--host', sdk, '--out', baseline)).inspection.digest;
await cli('create', otherSource, '--id', otherId, '--host', sdk);
const otherEntry = path.join(otherSource, 'extension.ts');
await writeFile(otherEntry, (await readFile(otherEntry, 'utf8')).replace('name: "Greeting"', 'name: "Status Meter"'));
await cli('pack', otherSource, '--host', sdk, '--out', otherArchive);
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
const launchDirectory = path.join(directory, 'launch-install');
await mkdir(launchDirectory);
const firstRegistry = path.join(launchDirectory, 'installed.json');
const updatedRegistry = path.join(launchDirectory, 'updated.json');
const launch = await openInitialScreenHeadless(launchDirectory, {
	executable,
	environment,
	launchArgs: [
		'--install-extension', baseline,
		'--export-extension-registry', firstRegistry,
		'--install-extension', update,
		'--export-extension-registry', updatedRegistry
	]
});
const requested = [
	{ kind: 'projectRead', scope: 'read-level', required: true },
	{ kind: 'projectObserve', scope: 'observe-level', required: false }
];
try {
	const initial = JSON.parse(await readFile(firstRegistry, 'utf8'));
	const updated = JSON.parse(await readFile(updatedRegistry, 'utf8'));
	assert.deepEqual(initial.status.active[id].selection, { package: id, digest: v1 });
	assert.deepEqual(updated.status.active[id].selection, { package: id, digest: v2 });
	assert.deepEqual(updated.plan.active[id].grants, requested);
} finally {
	await launch.close();
}

const desktop = await openManager();
let desktopCandidates, development;
try {
	const { dialog, app, base } = desktop;
	const button = (name) => dialog.getByRole('button', { name, exact: true });
	const card = extensionCard(dialog, id);
	const details = extensionDetails(dialog, id);
	const search = dialog.getByRole('searchbox', { name: 'Search extensions' });
	const install = async (archive, heading) => {
		await button('Install from File…').click();
		await pick(app, 'Install and enable Golden extension', 'FilePath', archive);
		await dialog.getByRole('heading', { name: heading, exact: true }).waitFor({ timeout: 15_000 });
	};
	await dialog.getByText('No extensions installed.').waitFor();
	await button('Available').click();
	await dialog.getByRole('heading', { name: 'No community library connected' }).waitFor();
	await button('Installed').click();
	const before = await snapshot(base);
	await install(baseline, 'Greeting 1.0.0');
	await dialog.getByText(description, { exact: true }).waitFor();
	await card.getByRole('button', { name: 'Open website for Greeting' }).waitFor();
	await card.getByText(presentation.summary).waitFor();
	const screenshot = card.getByRole('img', { name: 'Greeting preview' });
	await screenshot.scrollIntoViewIfNeeded();
	await screenshot.evaluate((img) => img.decode());
	await card.locator('.extension-icon img').evaluate((img) => img.decode());
	const contents = dialog.getByRole('region', { name: 'Package contents', exact: true });
	await contents.getByText('Declares authored type Greeting', { exact: true }).waitFor();
	await contents.getByText(`Publishes feature ${contract}`, { exact: true }).waitFor();
	await extensionCard(dialog, id).getByText('Active', { exact: true }).waitFor();
	assert.deepEqual((await readProfile()).confirmed, { [id]: v1 });

	await install(otherArchive, 'Status Meter 1.0.0');
	await extensionDetails(dialog, otherId).click();
	await extensionCard(dialog, otherId).locator('.extension-icon svg').waitFor();
	await dialog.getByRole('status').filter({ hasText: /^2 installed$/ }).waitFor();
	const cardBounds = await card.boundingBox();
	const iconBounds = await card.locator('.extension-icon').boundingBox();
	assert(cardBounds && iconBounds && iconBounds.x - cardBounds.x < 32, 'Card artwork should align to the leading edge.');
	await dialog.screenshot({ path: path.join(directory, 'installed-grid.png'), animations: 'disabled' });
	await search.fill('greting nord utilties layered');
	await dialog.getByRole('status').filter({ hasText: /^1 of 2 installed$/ }).waitFor();
	await extensionCard(dialog, otherId).waitFor({ state: 'hidden' });
	await search.fill('quartz');
	await dialog.getByRole('heading', { name: 'No matching extensions' }).waitFor();
	await button('Clear search').click();
	await details.focus();
	await details.press('Enter');
	await card.getByRole('heading', { name: 'Greeting 1.0.0' }).waitFor();
	assert.equal(await details.getAttribute('aria-expanded'), 'true');
	await dialog.screenshot({ path: path.join(directory, 'expanded-release.png'), animations: 'disabled' });
	await details.press('Enter');
	assert.equal(await details.getAttribute('aria-expanded'), 'false');
	await button('Remove Status Meter').click();
	await button('Remove Extension').click();
	await extensionCard(dialog, otherId).waitFor({ state: 'hidden' });

	await install(update, 'Greeting 2.0.0');
	assert.deepEqual((await readProfile()).confirmed, { [id]: v2 });
	assert.deepEqual((await readProfile()).grants, [
		{ package: id, digest: v2, permission: { kind: 'projectRead', scope: 'read-level' } },
		{ package: id, digest: v2, permission: { kind: 'projectObserve', scope: 'observe-level' } }
	]);
	const version = card.getByRole('combobox', { name: 'Installed version' });
	await version.selectOption({ label: '1.0.0' });
	await card.getByRole('heading', { name: 'Greeting 1.0.0' }).waitFor();
	await button('Update').click();
	await card.getByRole('button', { name: 'Update to 2.0.0' }).waitFor();
	assert.deepEqual((await readProfile()).confirmed, { [id]: v1 });
	await card.getByRole('button', { name: 'Update to 2.0.0' }).click();
	await card.getByRole('heading', { name: 'Greeting 2.0.0' }).waitFor();
	await extensionCard(dialog, id).getByText('Active', { exact: true }).waitFor();
	await button('Export Host SDK…').click();
	await pick(app, 'Choose SDK parent folder', 'Folder', directory);
	await dialog.getByText(sdkDirectory, { exact: true }).waitFor();
	assert.deepEqual(await readFile(path.join(sdkDirectory, 'sdk.json')), await readFile(sdk));
	assert.deepEqual((await readProfile()).confirmed, { [id]: v2 });
	if (mode === '--development') development = await verifyDevelopment(dialog, v2);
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
} catch (error) {
	await Promise.allSettled([
		desktop.page.locator('body').innerText({ timeout: 1000 })
			.then((body) => writeFile(path.join(directory, 'manager-failure.txt'), body)),
		desktop.page.screenshot({ path: path.join(directory, 'manager-failure.png'), timeout: 3000 }),
		writeFile(path.join(directory, 'manager-failure.log'), desktop.log())
	]);
	throw error;
} finally {
	await desktop.close();
}

const headless = await readHeadless();
assert.deepEqual(headless.status.active[id].selection, { package: id, digest: v2 });
assert.deepEqual(headless.plan.active[id].grants, requested);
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
	await extensionDetails(dialog, id).click();
	await dialog.getByRole('heading', { name: 'Greeting 2.0.0' }).waitFor();
	await dialog.locator('.permission').filter({ hasText: 'read-level' })
		.getByRole('button', { name: 'Revoke…', exact: true }).click();
	await dialog.getByRole('button', { name: 'Revoke Approval', exact: true }).click();
	await extensionCard(dialog, id).getByText('Unavailable', { exact: true }).waitFor();
	assert.deepEqual((await readProfile()).grants, [
		{ package: id, digest: v2, permission: { kind: 'projectObserve', scope: 'observe-level' } }
	]);
	await dialog.getByRole('button', { name: 'Disable', exact: true }).click();
	await extensionCard(dialog, id).getByText('Disabled', { exact: true }).waitFor();
	await dialog.getByRole('button', { name: 'Remove Greeting', exact: true }).click();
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
	development,
	launchInstall: { first: v1, updated: v2, grants: requested },
	headless: headless.status.active[id],
	revoked: true,
	removed: true
};
await writeFile(path.join(directory, 'verification.json'), JSON.stringify(report, null, 2) + '\n');
console.log(JSON.stringify(report));
