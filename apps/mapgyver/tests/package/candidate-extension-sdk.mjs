import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { cp, mkdir, readFile, readdir, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { sha256, standaloneAuthorTool } from './standalone-author-tool.mjs';

const [host, bundle, output, checkout] = process.argv.slice(2).map((value) => path.resolve(value));
assert(
	host && bundle && output && checkout,
	'Pass the candidate executable, portable author tool, fresh output directory and clean build checkout'
);
const repository = fileURLToPath(new URL('../../../../', import.meta.url));
const fixtures = fileURLToPath(new URL('../fixtures/extensions/', import.meta.url));
const outside = (directory, target) => {
	const relative = path.relative(directory, target);
	return path.isAbsolute(relative) || relative === '..' || relative.startsWith('..' + path.sep);
};
for (const source of [repository, checkout]) {
	assert(outside(source, output), 'Use an output directory outside both source checkouts');
}
assert(!outside(checkout, host), 'Use the executable built in the recorded source checkout');

const git = (directory, args) =>
	execFileSync('git', ['-C', directory, ...args], { encoding: 'utf8', windowsHide: true }).trim();
const golden = path.join(checkout, 'golden');
const pins = {
	mapgyver: git(checkout, ['rev-parse', 'HEAD']),
	golden: git(golden, ['rev-parse', 'HEAD'])
};
assert.equal(pins.golden, git(checkout, ['rev-parse', 'HEAD:golden']));
for (const directory of [checkout, golden]) {
	git(directory, ['diff', '--quiet', '--ignore-submodules=dirty', 'HEAD', '--']);
	assert.equal(git(directory, ['ls-files', '--others', '--exclude-standard']), '', directory);
}

await mkdir(output);
const sdk = path.join(output, 'host-sdk');
const repeat = path.join(output, 'host-sdk-repeat');
const raw = path.join(output, 'host.json');
const profile = path.join(output, 'export-profile');
await mkdir(profile);
const archiveDirectory = path.join(output, 'archives');
const authorDirectory = path.join(output, 'authors');
await mkdir(archiveDirectory);
await mkdir(authorDirectory);

const { run, tool, authorTool } = await standaloneAuthorTool(
	bundle,
	output,
	path.join(sdk, 'sdk.json')
);
const hostDigest = await sha256(host);
const exportEnv = {
	...process.env,
	APPDATA: profile,
	LOCALAPPDATA: profile,
	XDG_DATA_HOME: profile
};
await run('export-sdk', host, ['--export-extension-sdk', sdk], exportEnv);
await run('export-sdk-repeat', host, ['--export-extension-sdk', repeat], exportEnv);
await run('export-host', host, ['--export-extension-host', raw], exportEnv);

const expected = [
	'REFERENCE.md',
	'contracts.d.ts',
	'examples.json',
	'sdk.json',
	'wasm_guest.rs',
	'wasm_guest_Cargo.toml'
];
assert.deepEqual((await readdir(sdk)).sort(), expected);
assert.deepEqual((await readdir(repeat)).sort(), expected);
const fileDigests = {};
for (const file of expected) {
	const pathInSdk = path.join(sdk, file);
	assert.deepEqual(await readFile(pathInSdk), await readFile(path.join(repeat, file)), file);
	fileDigests[file] = await sha256(pathInSdk);
}
const readJson = async (file) => JSON.parse(await readFile(file, 'utf8'));
const description = await readJson(path.join(sdk, 'sdk.json'));
assert.deepEqual(description, await readJson(raw));
const media = description.contracts.find(
	({ descriptor }) => descriptor.key === 'mapgyver.media.source@2'
);
assert.equal(media?.availability.kind, 'available');
assert(media.descriptor.minor >= 22, 'The candidate must support staged generation inspection');
const fields = media.descriptor.contribution.root.fields;
const generation = fields.find(({ name }) => name === 'generation');
assert(generation.schema.fields.some(({ name }) => name === 'repairs'));
assert(generation.schema.fields.some(({ name }) => name === 'inspection'));
const geometry = fields.find(({ name }) => name === 'geometry');
assert(geometry.schema.fields.some(({ name }) => name === 'duplicateRows'));
assert(geometry.schema.fields.some(({ name }) => name === 'duplicateKeys'));
assert(geometry.schema.fields.some(({ name }) => name === 'duplicateIndex'));
assert(geometry.schema.fields.some(({ name }) => name === 'surface'));
assert(geometry.schema.fields.some(({ name }) => name === 'rasterInputs'));
assert(geometry.schema.fields.some(({ name }) => name === 'uniformChoices'));
assert(geometry.schema.fields.some(({ name }) => name === 'optionalUniforms'));
assert(
	geometry.schema.fields
		.find(({ name }) => name === 'views')
		.schema.item.fields.some(({ name }) => name === 'resolveFallback')
);
assert(
	geometry.schema.fields
		.find(({ name }) => name === 'camera')
		.schema.fields.some(({ name }) => name === 'focus')
);
const triangles = description.contracts.find(
	({ descriptor }) => descriptor.key === 'golden.video.triangles@1'
);
assert.equal(triangles?.availability.kind, 'available');
assert(triangles.descriptor.minor >= 2);
const proposals = fields.find(({ name }) => name === 'proposals');
assert(proposals.schema.fields.some(({ name }) => name === 'timelineAppend'));
const tools = proposals.schema.fields.find(({ name }) => name === 'tools');
assert(tools.schema.item.fields.some(({ name }) => name === 'poseSamples'));
assert(tools.schema.item.fields.some(({ name }) => name === 'trackInputs'));
assert(tools.schema.item.fields.some(({ name }) => name === 'reviewedService'));
const contracts = await readFile(path.join(sdk, 'contracts.d.ts'), 'utf8');
assert(
	contracts.includes('mapgyver.media.source@2') &&
		contracts.includes('repairs') &&
		contracts.includes('"bind"') &&
		contracts.includes('duplicateRows') &&
		contracts.includes('duplicateKeys') &&
		contracts.includes('duplicateIndex') &&
		contracts.includes('rasterInputs') &&
		contracts.includes('uniformChoices') &&
		contracts.includes('optionalUniforms') &&
		contracts.includes('"surface-choice"') &&
		contracts.includes('"bounds-size"') &&
		contracts.includes('timelineAppend') &&
		contracts.includes('poseSamples') &&
		contracts.includes('trackInputs') &&
		contracts.includes('reviewedService') &&
		contracts.includes('"focus"?')
);

const packs = [
	['inspection-rig', []],
	['palette-tool', []],
	['exposure-tool', []],
	['rig-motion', ['inspection-rig']],
	['rig-clearance', ['inspection-rig']]
];
const archives = {};
for (const [name, dependencies] of packs) {
	const author = path.join(authorDirectory, name);
	await cp(path.join(fixtures, name), author, { recursive: true });
	const archive = path.join(archiveDirectory, name + '.golden-extension');
	const { inspection, compatibility, build } = await tool('pack-' + name, [
		'pack',
		author,
		'--out',
		archive,
		...dependencies.flatMap((id) => [
			'--dependency',
			path.join(archiveDirectory, id + '.golden-extension')
		])
	]);
	const digest = await sha256(archive);
	assert.equal(inspection.digest, digest);
	assert.equal(compatibility.compatible, true, name);
	assert.equal(build.typecheck, 'valid', name);
	archives[inspection.manifest.id] = { file: name + '.golden-extension', digest };
}

const publisher = path.join(output, 'inspection-rig-sdk');
const published = await tool('export-inspection-rig-sdk', [
	'publisher-sdk',
	path.join(archiveDirectory, 'inspection-rig.golden-extension'),
	publisher
]);
assert.equal(published.digest, archives['lab.rig'].digest);
assert(
	(await readFile(path.join(publisher, 'contracts.d.ts'), 'utf8')).includes(
		'lab.rig.sensor-clearance@1'
	)
);

const installed = {};
for (const test of ['generation', 'assembly', 'bindings']) {
	const script = fileURLToPath(
		new URL('../browser/native-extension-' + test + '.mjs', import.meta.url)
	);
	const evidence = path.join(output, test);
	await run('installed-' + test, process.execPath, [script, evidence, archiveDirectory], {
		...process.env,
		MAPGYVER_TEST_BINARY: host
	});
	const proof = await readJson(path.join(evidence, 'proof.json'));
	assert.equal(proof.host, hostDigest);
	for (const [id, digest] of Object.entries(proof.archives)) {
		assert.equal(archives[id].digest, digest, id);
	}
	installed[test] = proof;
}
assert.equal(await sha256(host), hostDigest);
const result = {
	pins,
	executable: { name: path.basename(host), digest: hostDigest, build: description.build },
	mediaSource: { key: media.descriptor.key, minor: media.descriptor.minor },
	sdk: fileDigests,
	authorTool,
	publisherSdk: {
		digest: published.digest,
		declarations: await sha256(path.join(publisher, 'contracts.d.ts'))
	},
	archives,
	installed
};
await writeFile(path.join(output, 'candidate.json'), JSON.stringify(result, null, 2) + '\n');
console.log(JSON.stringify(result));
