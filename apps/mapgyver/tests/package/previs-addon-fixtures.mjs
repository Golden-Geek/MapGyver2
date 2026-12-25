import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { promisify } from 'node:util';

const values = process.argv.slice(2);
assert.equal(
	values.length,
	6,
	'Supply the add-on checkout, Golden CLI, host SDK JSON, Previs archive, Previs SDK directory and a fresh output directory'
);
const [sources, tool, sdk, publisher, publisherSdk, output] = values.map((value) => resolve(value));
const run = promisify(execFile);
const digest = async (path) =>
	createHash('sha256')
		.update(await readFile(path))
		.digest('hex');
const packages = ['mechanisms', 'organic-growth', 'safe-frame', 'joint-motion', 'sections'];
const proof = {
	sdkDigest: await digest(sdk),
	publisherDigest: await digest(publisher),
	packages: {}
};

await mkdir(output);
const repeated = join(output, 'repeat');
await mkdir(repeated);

async function pack(name, destination) {
	const archive = join(destination, name + '.golden-extension');
	const args = [
		join(sources, 'tools', 'pack.mjs'),
		name,
		tool,
		sdk,
		publisher,
		publisherSdk,
		archive
	];
	if (name === 'sections') args.push(join(destination, 'mechanisms.golden-extension'));
	try {
		const { stdout } = await run(process.execPath, args, { windowsHide: true });
		console.log(stdout.trim());
	} catch (error) {
		if (error.stdout) console.error(error.stdout.trim());
		if (error.stderr) console.error(error.stderr.trim());
		throw error;
	}
	return digest(archive);
}

for (const name of packages) {
	const first = await pack(name, output);
	const second = await pack(name, repeated);
	assert.equal(second, first, `The ${name} provider archive must rebuild byte for byte`);
	proof.packages[name] = { id: 'lab.' + name, digest: first };
}
await writeFile(join(output, 'proof.json'), JSON.stringify(proof, null, 2) + '\n');
