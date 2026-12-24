import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { createHash } from 'node:crypto';
import { cp, mkdir, readFile, readdir, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';

const [, , sdkDirectory, outputDirectory] = process.argv;
assert(
	sdkDirectory && outputDirectory,
	'Supply the exported SDK directory and a fresh output directory'
);

const root = fileURLToPath(new URL('../../../../', import.meta.url));
const fixtures = fileURLToPath(new URL('../fixtures/extensions/', import.meta.url));
const sdk = path.resolve(sdkDirectory);
const output = path.resolve(outputDirectory);
const host = path.join(sdk, 'sdk.json');
const backend = path.join(
	root,
	'golden',
	'target',
	'debug',
	'golden_extension_archive' + (process.platform === 'win32' ? '.exe' : '')
);
const cli = path.join(root, 'golden', 'packages', 'golden-extension-tool', 'cli.mjs');
const execute = promisify(execFile);
const digest = async (file) =>
	createHash('sha256')
		.update(await readFile(file))
		.digest('hex');
const proof = { sdkDigest: await digest(host), packages: {} };
const guestAssets = { 'chalk-dots': 'chalk.wasm', 'pressure-marks': 'render.wasm' };

await mkdir(output);

async function prepareGuest(name, asset) {
	const project = path.join(output, 'authors', name);
	const guest = path.join(output, 'guests', name);
	await mkdir(guest, { recursive: true });
	await cp(path.join(fixtures, name), project, { recursive: true });
	const manifest = await readFile(path.join(sdk, 'wasm_guest_Cargo.toml'), 'utf8');
	await writeFile(path.join(guest, 'Cargo.toml'), manifest + '\n[workspace]\n');
	await cp(path.join(sdk, 'wasm_guest.rs'), path.join(guest, 'wasm_guest.rs'));
	await cp(path.join(project, 'guest.rs'), path.join(guest, 'guest.rs'));
	const target = path.join(guest, 'target');
	const manifestPath = path.join(guest, 'Cargo.toml');
	await execute('cargo', ['generate-lockfile', '--offline', '--manifest-path', manifestPath], {
		cwd: root
	});
	await execute(
		'cargo',
		[
			'build',
			'--locked',
			'--offline',
			'--release',
			'--target',
			'wasm32-unknown-unknown',
			'--target-dir',
			target,
			'--manifest-path',
			manifestPath
		],
		{ cwd: root }
	);
	await cp(
		path.join(target, 'wasm32-unknown-unknown', 'release', 'golden_extension_guest.wasm'),
		path.join(project, asset)
	);
	return project;
}

async function pack(name, dependencies = []) {
	const project = guestAssets[name]
		? await prepareGuest(name, guestAssets[name])
		: path.join(fixtures, name);
	const archive = path.join(output, name + '.golden-extension');
	const { stdout } = await execute(
		process.execPath,
		[
			cli,
			'pack',
			project,
			'--host',
			host,
			'--out',
			archive,
			'--json',
			...dependencies.flatMap((id) => ['--dependency', path.join(output, id + '.golden-extension')])
		],
		{
			cwd: root,
			windowsHide: true,
			env: {
				...process.env,
				GOLDEN_EXTENSION_ARCHIVE: process.env.GOLDEN_EXTENSION_ARCHIVE ?? backend
			}
		}
	);
	const { inspection, compatibility, build } = JSON.parse(stdout);
	assert.equal(compatibility.compatible, true, name);
	assert.equal(build.typecheck, 'valid', name);
	assert.equal(inspection.digest, await digest(archive), name);
	proof.packages[name] = { id: inspection.manifest.id, digest: inspection.digest };
	console.log(name + ' ' + inspection.digest);
}

for (const entry of (await readdir(fixtures, { withFileTypes: true })).sort((a, b) =>
	a.name.localeCompare(b.name)
)) {
	if (!entry.isDirectory()) continue;
	const declaration = await readFile(path.join(fixtures, entry.name, 'extension.ts'), 'utf8').catch(
		(error) => {
			if (error.code === 'ENOENT') return '';
			throw error;
		}
	);
	if (/['"]mapgyver\.media\.source['"]/.test(declaration)) await pack(entry.name);
}
await pack('rig-motion', ['inspection-rig']);
await pack('rig-clearance', ['inspection-rig']);
await writeFile(path.join(output, 'proof.json'), JSON.stringify(proof, null, 2) + '\n');
