import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { readFile, writeFile } from 'node:fs/promises';
import path from 'node:path';

export async function sha256(file) {
	return createHash('sha256')
		.update(await readFile(file))
		.digest('hex');
}

export async function standaloneAuthorTool(bundle, output, host) {
	const windows = process.platform === 'win32';
	const toolchain = JSON.parse(await readFile(path.join(bundle, 'toolchain.json'), 'utf8'));
	assert.equal(toolchain.platform, process.platform);
	assert.equal(toolchain.arch, process.arch);
	assert.equal(toolchain.node, process.versions.node);

	const inventoryPath = path.join(bundle, 'SHA256SUMS');
	const inventory = await readFile(inventoryPath, 'utf8');
	for (const entry of inventory.trimEnd().split(/\r?\n/)) {
		const match = /^([a-f0-9]{64}) {2}(.+)$/.exec(entry);
		assert(match, 'Malformed author toolkit inventory');
		const [, expected, name] = match;
		const relative = path.relative(bundle, path.resolve(bundle, name));
		assert(
			relative &&
				relative !== '..' &&
				!relative.startsWith('..' + path.sep) &&
				!path.isAbsolute(relative)
		);
		assert.equal(await sha256(path.join(bundle, relative)), expected, name);
	}
	const cli = path.join(bundle, 'node_modules', '@golden', 'extension-tool', 'cli.mjs');
	const node = toolchain.bundledNode
		? path.join(bundle, 'bin', windows ? 'node.exe' : 'node')
		: process.execPath;
	const authorEnv = {
		...process.env,
		[windows ? 'Path' : 'PATH']: windows
			? path.join(process.env.SystemRoot, 'System32')
			: '/usr/bin:/bin'
	};
	for (const name of Object.keys(authorEnv)) {
		if (name.toUpperCase() === 'PATH' && windows && name !== 'Path') delete authorEnv[name];
	}
	for (const name of [
		'NODE_PATH',
		'NODE_OPTIONS',
		'GOLDEN_EXTENSION_ARCHIVE',
		'GOLDEN_EXTENSION_TEST',
		'GOLDEN_EXTENSION_SDK_ARCHIVE'
	])
		delete authorEnv[name];

	async function run(label, executable, args, environment = process.env) {
		const result = spawnSync(executable, args, {
			cwd: output,
			env: environment,
			encoding: 'utf8',
			windowsHide: true,
			timeout: 180000
		});
		const log = (result.stdout ?? '') + (result.stderr ?? '');
		await writeFile(path.join(output, label + '.log'), log);
		assert.ifError(result.error);
		assert.equal(result.status, 0, label + '\n' + log);
		return result.stdout;
	}
	const tool = async (label, args) =>
		JSON.parse(await run(label, node, [cli, ...args, '--host', host, '--json'], authorEnv));

	return { run, tool, authorTool: { ...toolchain, inventory: await sha256(inventoryPath) } };
}
