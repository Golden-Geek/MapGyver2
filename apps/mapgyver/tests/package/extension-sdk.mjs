import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { cp, mkdir, readFile, rm, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { runColorHost } from '../headless/extension-color-host.mjs';
import { openInitialScreenHeadless } from '../headless/initial-screen-host.mjs';

const [launcher, bundle, output, installed = launcher] = process.argv
	.slice(2)
	.map((arg) => path.resolve(arg));
assert(
	launcher && bundle && output,
	'Pass the installed app, portable author tool, and fresh evidence directory'
);
await mkdir(output);
const windows = process.platform === 'win32';
const sdk = path.join(output, 'sdk');
const host = path.join(sdk, 'sdk.json');
const cli = path.join(bundle, 'node_modules', '@golden', 'extension-tool', 'cli.mjs');
const toolchain = JSON.parse(await readFile(path.join(bundle, 'toolchain.json'), 'utf8'));
assert.equal(toolchain.platform, process.platform);
assert.equal(toolchain.arch, process.arch);
assert.equal(toolchain.node, process.versions.node);
const node = toolchain.bundledNode
	? path.join(bundle, 'bin', windows ? 'node.exe' : 'node')
	: process.execPath;
const hash = async (file) =>
	createHash('sha256')
		.update(await readFile(file))
		.digest('hex');

async function run(label, executable, args, environment = process.env) {
	const result = spawnSync(executable, args, {
		cwd: output,
		env: environment,
		encoding: 'utf8',
		windowsHide: true,
		timeout: 180000
	});
	const log = (result.stdout ?? '') + (result.stderr ?? '');
	await writeFile(path.join(output, `${label}.log`), log);
	assert.ifError(result.error);
	assert.equal(result.status, 0, `${label}\n${log}`);
	return result.stdout;
}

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
]) {
	delete authorEnv[name];
}
const tool = async (label, args) =>
	JSON.parse(await run(label, node, [cli, ...args, '--host', host, '--json'], authorEnv));

await run('export-sdk', launcher, ['--export-extension-sdk', sdk]);
await run('export-repeat', launcher, ['--export-extension-sdk', path.join(output, 'sdk-repeat')]);
const sdkFiles = ['REFERENCE.md', 'contracts.d.ts', 'examples.json', 'sdk.json'];
for (const file of sdkFiles) {
	assert.deepEqual(
		await readFile(path.join(sdk, file)),
		await readFile(path.join(output, 'sdk-repeat', file)),
		file
	);
}
const descriptor = JSON.parse(await readFile(host, 'utf8'));
const examples = JSON.parse(await readFile(path.join(sdk, 'examples.json'), 'utf8'));
assert.deepEqual(examples.features['mapgyver.media.prepared-color@1'].input, [0, 0, 0, 0]);

const greetingId = 'studio.installed-sdk';
const greeting = path.join(output, 'greeting');
const greetingArchive = path.join(output, 'greeting.golden-extension');
await tool('create-greeting', ['create', greeting, '--id', greetingId]);
const { authorTest: greetingTest } = await tool('test-greeting', ['test', greeting]);
assert.deepEqual(greetingTest.tests[0].actual, { message: 'Hello, reader' });
const greetingPack = await tool('pack-greeting', ['pack', greeting, '--out', greetingArchive]);
const greetingDigest = await hash(greetingArchive);
assert.equal(greetingPack.inspection.digest, greetingDigest);

const updateArchive = path.join(output, 'greeting-update.golden-extension');
const repeatedArchive = path.join(output, 'greeting-update-repeat.golden-extension');
const requested = [
	{ kind: 'projectRead', scope: 'read-greeting', required: true },
	{ kind: 'projectObserve', scope: 'observe-greeting', required: false }
];
const entry = path.join(greeting, 'extension.ts');
const cases = path.join(greeting, 'tests', 'cases.json');
const updatedSource = (await readFile(entry, 'utf8'))
	.replace('version: "1.0.0"', 'version: "2.0.0"')
	.replace('permissions: [],', `permissions: ${JSON.stringify(requested)},`)
	.replace('message: "Hello, " + name', 'message: "Welcome, " + name');
const updatedCase = JSON.parse(await readFile(cases, 'utf8'));
updatedCase[0].expect = { message: 'Welcome, reader' };
await writeFile(entry, updatedSource);
await writeFile(cases, JSON.stringify(updatedCase, null, 2) + '\n');
const { authorTest: updateTest } = await tool('test-greeting-update', ['test', greeting]);
assert.deepEqual(updateTest.tests[0].actual, updatedCase[0].expect);
const updatePack = await tool('pack-greeting-update', ['pack', greeting, '--out', updateArchive]);
await tool('pack-greeting-update-repeat', ['pack', greeting, '--out', repeatedArchive]);
const updateDigest = await hash(updateArchive);
assert.equal(updatePack.inspection.digest, updateDigest);
assert.deepEqual(await readFile(updateArchive), await readFile(repeatedArchive));

const profile = path.join(output, 'greeting-host');
await mkdir(profile);
async function registry(label, args) {
	const report = path.join(output, `${label}.json`);
	const live = await openInitialScreenHeadless(profile, {
		executable: launcher,
		environment: { MAPGYVER_AUTOMATION_DISABLE_DISPLAY_OUTPUTS: '1' },
		launchArgs: [...args, '--export-extension-registry', report]
	});
	try {
		return JSON.parse(await readFile(report, 'utf8'));
	} finally {
		await live.close();
		await rm(path.join(profile, 'host.stop'), { force: true });
		await writeFile(path.join(output, `${label}.log`), live.log());
	}
}
const active = await registry('greeting-installed', ['--install-extension', greetingArchive]);
assert.deepEqual(active.status.active[greetingId].selection, {
	package: greetingId,
	digest: greetingDigest
});
assert(
	active.plan.contributions.some(({ package: selection }) => selection.package === greetingId)
);
assert.deepEqual(active.plan.active[greetingId].grants, []);
const updated = await registry('greeting-updated', ['--install-extension', updateArchive]);
assert.deepEqual(updated.status.active[greetingId].selection, {
	package: greetingId,
	digest: updateDigest
});
assert.deepEqual(updated.plan.active[greetingId].grants, requested);
const reopened = await registry('greeting-reopened', []);
assert.deepEqual(
	reopened.status.active[greetingId].selection,
	updated.status.active[greetingId].selection
);
assert.deepEqual(reopened.plan.active[greetingId].grants, requested);
const disabled = await registry('greeting-disabled', ['--disable-extension', greetingId]);
assert.equal(disabled.status.active[greetingId], undefined);
assert.deepEqual(
	disabled.status.installed[greetingId].sort(),
	[greetingDigest, updateDigest].sort()
);
assert(
	!disabled.plan?.contributions.some(({ package: selection }) => selection.package === greetingId)
);
const removed = await registry('greeting-removed', ['--remove-extension', greetingId]);
assert.equal(removed.status.active[greetingId], undefined);
assert.equal(removed.status.installed[greetingId], undefined);
assert(
	!removed.plan?.contributions.some(({ package: selection }) => selection.package === greetingId)
);

const fixtures = fileURLToPath(new URL('../fixtures/extensions/', import.meta.url));
const color = path.join(output, 'two-color');
const colorArchive = path.join(output, 'two-color.golden-extension');
await cp(path.join(fixtures, 'two-color'), color, { recursive: true });
const { authorTest: colorTest } = await tool('test-two-color', ['test', color]);
assert.deepEqual(
	colorTest.tests.map(({ actual }) => actual),
	[
		[1, 0, 0, 1],
		[0.5, 0, 0.5, 0.75],
		[0, 0, 1, 0.5]
	]
);
await tool('pack-two-color', ['pack', color, '--out', colorArchive]);
await run(
	'run-two-color',
	process.execPath,
	[
		fileURLToPath(new URL('../headless/two-color.mjs', import.meta.url)),
		colorArchive,
		path.join(output, 'color-host')
	],
	{ ...process.env, MAPGYVER_TEST_BINARY: launcher }
);

let trailField = null;
const compute = descriptor.contracts.find(
	({ descriptor }) => descriptor.key === 'golden.video.compute@1'
);
if (compute?.availability.kind === 'available' && compute.descriptor.minor >= 2) {
	const source = path.join(output, 'trail-field');
	const archive = path.join(output, 'trail-field.golden-extension');
	await cp(path.join(fixtures, 'trail-field'), source, { recursive: true });
	await tool('pack-trail-field', ['pack', source, '--out', archive]);
	const { compatibility } = await tool('validate-trail-field', ['validate', archive]);
	assert.equal(compatibility.compatible, true);
	const digest = await hash(archive);
	await runColorHost(
		output,
		'trail-field-host',
		['--install-extension', archive],
		async ({ report, post, edit, frame }) => {
			assert.equal(report.status.active['studio.trail-field'].selection.digest, digest);
			const snapshot = () => post('snapshot', { scope: 'wholeGraph' });
			const { nodes: initial } = await snapshot();
			const manager = initial.find(({ node_type }) => node_type === 'mapgyver.media.manager');
			const added = await edit({
				kind: 'createUserItem',
				parent: manager.node_id,
				node_type: 'blueprint::extensions::studio.trail-field:brush_source'
			});
			const { nodes } = await snapshot();
			const child = (parent, key) =>
				nodes.find(({ node_id, decl_id }) => parent.children.includes(node_id) && decl_id === key);
			const media = nodes.find(({ node_id }) => node_id === added.created_node.node_id);
			const settings = child(child(media, 'parameters'), 'extension_settings');
			const channel = nodes.find(({ node_id }) =>
				child(media, 'channels').children.includes(node_id)
			);
			const reference = { media: media.uuid, channel: channel.uuid };
			const set = (key, value) =>
				edit({
					kind: 'setParam',
					node: child(settings, key).node_id,
					value,
					behaviour: 'Append'
				});
			await set('decay', { Float: 0.99999 });
			await set('tint', { Color: [1, 0, 0, 1] });
			await frame('Trail Field emitter before edit', reference, [255, 0, 0], [0.5, 21 / 72]);
			await set('gain', { Float: 0 });
			await set('tint', { Color: [0, 0, 1, 1] });
			await frame(
				'Retained Trail Field emitter after edit',
				reference,
				[0, 0, 255],
				[0.5, 21 / 72]
			);
		},
		{ executable: launcher }
	);
	trailField = { archive: digest, compatible: true, installedHost: 'pass' };
}

const result = {
	result: 'pass',
	installed: {
		name: path.basename(installed),
		sha256: await hash(installed),
		platform: descriptor.platform,
		build: descriptor.build
	},
	authorTool: { ...toolchain, inventory: await hash(path.join(bundle, 'SHA256SUMS')) },
	sdk: Object.fromEntries(
		await Promise.all(sdkFiles.map(async (file) => [file, await hash(path.join(sdk, file))]))
	),
	classes: descriptor.classes,
	greeting: {
		archive: greetingDigest,
		result: greetingTest.tests[0].actual,
		update: {
			archive: updateDigest,
			result: updateTest.tests[0].actual,
			grants: requested,
			repeatable: true
		},
		installedUpdatedDisabledAndRemoved: true
	},
	twoColor: {
		archive: await hash(colorArchive),
		isolatedCases: colorTest.tests.length,
		installedHost: 'pass'
	},
	trailField
};
await writeFile(path.join(output, 'result.json'), JSON.stringify(result, null, 2) + '\n');
console.log(JSON.stringify(result));
