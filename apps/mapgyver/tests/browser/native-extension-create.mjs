import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdir, readFile, readdir, writeFile } from 'node:fs/promises';
import path from 'node:path';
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
const evidence = path.resolve(evidenceDirectory);
const parent = path.join(evidence, 'app projects');
const id = 'studio.greeting';
const project = path.join(parent, id);
const cliProject = path.join(evidence, 'cli project');
const host = path.join(evidence, 'host.json');
const archive = path.join(evidence, 'greeting.golden-extension');
const executable = path.resolve(process.env.MAPGYVER_TEST_BINARY ?? 'target/debug/MapGyver.exe');
const system = path.join(process.env.SystemRoot, 'System32');
const env = { ...process.env };
for (const key of Object.keys(env)) {
	if (
		/^(PATH|NODE_OPTIONS|NODE_PATH|GOLDEN_EXTENSION_ARCHIVE|GOLDEN_EXTENSION_SDK_ARCHIVE)$/i.test(
			key
		)
	)
		delete env[key];
}
env.PATH = system;
const run = (file, args, options = {}) =>
	execute(file, args, { cwd: evidence, windowsHide: true, timeout: 25_000, ...options });
const cli = async (...args) => {
	const result = await run(
		path.join(tool, 'bin', 'node.exe'),
		[path.join(tool, 'node_modules', '@golden', 'extension-tool', 'cli.mjs'), ...args, '--json'],
		{ env }
	);
	return JSON.parse(result.stdout);
};

async function inventory(root) {
	const entries = await readdir(root, { withFileTypes: true, recursive: true });
	return Promise.all(
		entries.map(async (entry) => {
			const file = path.join(entry.parentPath, entry.name);
			const name = path.relative(root, file).split(path.sep).join('/');
			if (entry.isDirectory()) return [name, null];
			assert(entry.isFile(), name);
			return [
				name,
				createHash('sha256')
					.update(await readFile(file))
					.digest('hex')
			];
		})
	).then((files) => files.sort(([left], [right]) => left.localeCompare(right)));
}

await mkdir(evidence);
await mkdir(parent);
const native = await openNativeEditor({
	environment: {
		GOLDEN_EXTENSION_TOOL_ROOT: undefined,
		LOCALAPPDATA: path.join(evidence, 'local')
	},
	onLogData: (data) => process.stderr.write(data)
});
const { app, page } = native;
try {
	const openCreate = async () => {
		await page.getByRole('button', { name: 'Open File menu' }).click();
		await page.getByRole('menuitem', { name: 'Create Extension…' }).click();
	};
	await openCreate();
	const dialog = page.getByRole('dialog', { name: 'Create Extension', exact: true });
	const packageId = dialog.getByLabel('Package ID');
	const choose = dialog.getByRole('button', { name: 'Choose Folder…' });
	const parentTitle = 'Choose extension parent folder';
	const picker = (title, folder) =>
		run(path.join(system, 'WindowsPowerShell', 'v1.0', 'powershell.exe'), [
			'-NoProfile',
			'-NonInteractive',
			'-File',
			fileURLToPath(new URL('../native/select-extension-folder.ps1', import.meta.url)),
			'-ProcessId',
			String(app.pid),
			'-Title',
			title,
			...(folder ? ['-Folder', folder] : [])
		]);

	await packageId.fill('invalid');
	await choose.click();
	const error = dialog.getByRole('alert');
	await error.waitFor();
	assert.match(await error.textContent(), /Enter a package ID/);
	await packageId.fill(id);

	await choose.click();
	await picker('Choose the Golden extension tool bundle', tool);
	await picker(parentTitle);
	assert.deepEqual(await readdir(parent), []);

	await choose.click();
	await picker(parentTitle, parent);
	const complete = page.getByRole('dialog', { name: 'Extension Created' });
	await complete.getByText(project, { exact: true }).waitFor({ timeout: 20_000 });
	await complete.getByRole('button', { name: 'Done' }).click();

	const beforeConflict = await inventory(project);
	await openCreate();
	await packageId.fill(id);
	await choose.click();
	await picker(parentTitle, parent);
	await error.waitFor({ timeout: 20_000 });
	assert.match(await error.textContent(), /Choose a new or empty project directory/);
	assert.deepEqual(await inventory(project), beforeConflict);
	await dialog.getByRole('button', { name: 'Cancel' }).click();
} finally {
	await native.close();
}

await run(executable, ['--export-extension-host', host], { env });
const appHost = path.join(project, 'host-sdk', 'sdk.json');
assert.deepEqual(await readFile(appHost), await readFile(host));
const created = await cli('create', cliProject, '--id', id, '--host', host);
assert.equal(created.package, id);
const files = await inventory(project);
assert.deepEqual(files, await inventory(cliProject));

const tested = await cli('test', project, '--host', appHost);
const packed = await cli('pack', project, '--host', appHost, '--out', archive);
const validated = await cli('validate', archive, '--host', appHost);
assert(tested.authorTest.tests.length > 0);
assert.equal(validated.compatibility.compatible, true);
assert.equal(validated.inspection.manifest.id, id);
assert.equal(packed.inspection.digest, tested.inspection.digest);
assert.equal(validated.inspection.digest, packed.inspection.digest);

const report = {
	package: id,
	project,
	hostDigest: created.hostDigest,
	files,
	tests: tested.authorTest.tests,
	archiveDigest: validated.inspection.digest
};
await writeFile(path.join(evidence, 'verification.json'), JSON.stringify(report, null, 2) + '\n');
console.log(JSON.stringify(report));
