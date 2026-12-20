import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { copyFile, mkdir, readFile, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { openInitialScreenHeadless } from './initial-screen-host.mjs';

const [mapgyver, fixture, bundle, output] = process.argv.slice(2).map((arg) => path.resolve(arg));
assert(
	mapgyver && fixture && bundle && output,
	'Pass the MapGyver build, external workflow test binary, portable author tool, and fresh evidence directory'
);
const checkout = path.resolve(import.meta.dirname, '../../../..');
const relative = path.relative(checkout, output);
assert(
	relative.startsWith('..' + path.sep) || path.isAbsolute(relative),
	'author outside the checkouts'
);
await mkdir(output);
const windows = process.platform === 'win32';
const node = path.join(bundle, 'bin', windows ? 'node.exe' : 'node');
const cli = path.join(bundle, 'node_modules', '@golden', 'extension-tool', 'cli.mjs');
const env = { ...process.env };
for (const name of Object.keys(env)) {
	if (
		/^(path|node_options|node_path|golden_extension_archive|golden_extension_test|golden_extension_sdk_archive)$/i.test(
			name
		)
	)
		delete env[name];
}
env.PATH = windows ? path.join(process.env.SystemRoot, 'System32') : '/usr/bin:/bin';
env.GOLDEN_EXTERNAL_WORKFLOW = output;

function run(bin, args) {
	const result = spawnSync(bin, args, {
		cwd: output,
		env,
		windowsHide: true,
		encoding: 'utf8',
		timeout: 30000
	});
	assert.ifError(result.error);
	assert.equal(result.status, 0, `${args.join(' ')}\n${result.stdout}${result.stderr}`);
	return result.stdout;
}

const tool = (args) => JSON.parse(run(node, [cli, ...args, '--json']));
const sdk = path.join(output, 'level-sdk', 'sdk.json');
const fixtureBefore = await readFile(fixture);
await writeFile(
	path.join(output, 'level-sdk.log'),
	run(fixture, ['--ignored', '--exact', 'export_level_sdk'])
);

async function author(leaf, name, test, dependencies = []) {
	const project = path.join(output, leaf);
	await mkdir(path.join(project, 'tests'), { recursive: true });
	await copyFile(
		new URL(`../fixtures/extensions/${name}/extension.ts`, import.meta.url),
		path.join(project, 'extension.ts')
	);
	await writeFile(path.join(project, 'tests', 'cases.json'), JSON.stringify([test]));
	const release = name === 'cue-bank' ? 'set-041' : 'set-117';
	const archive = path.join(
		output,
		release + (leaf.startsWith('repeat/') ? '-repeat' : '') + '.golden-extension'
	);
	const options = [
		'--host',
		sdk,
		...dependencies.flatMap((dependency) => ['--dependency', dependency])
	];
	const { inspection } = tool(['pack', project, ...options, '--out', archive]);
	const { authorTest } = tool(['test', project, ...options]);
	assert.deepEqual(authorTest.tests[0].actual, test.expect);
	return {
		archive,
		package: inspection.manifest.id,
		digest: inspection.digest,
		tests: authorTest.tests
	};
}

const bankCase = {
	id: 'plain-cue',
	contribution: 'straight',
	input: { level: 3 },
	expect: { level: 3 }
};
const controllerCase = {
	id: 'emphasis',
	contribution: 'emphasis',
	input: { level: 3 },
	expect: { level: 6 }
};
const publisher = await author('publisher-workspace', 'cue-bank', bankCase);
const publisherSdk = path.join(output, 'publisher-sdk');
assert.equal(tool(['publisher-sdk', publisher.archive, publisherSdk]).digest, publisher.digest);
const consumer = await author('separate/consumer-workspace', 'cue-controller', controllerCase, [
	publisher.archive
]);
const repeatedPublisher = await author('repeat/publisher', 'cue-bank', bankCase);
const repeatedConsumer = await author('repeat/consumer', 'cue-controller', controllerCase, [
	repeatedPublisher.archive
]);
for (const [original, repeated] of [
	[publisher, repeatedPublisher],
	[consumer, repeatedConsumer]
]) {
	assert.equal(repeated.digest, original.digest);
	assert.deepEqual(await readFile(repeated.archive), await readFile(original.archive));
}

await writeFile(
	path.join(output, 'workflow.log'),
	run(fixture, ['--ignored', '--exact', 'independently_packed_workflow'])
);
assert.deepEqual(
	await readFile(fixture),
	fixtureBefore,
	'The fixture build stayed byte-identical across authoring and execution'
);
const traces = JSON.parse(await readFile(path.join(output, 'workflow.json'), 'utf8'));
assert.equal(traces.length, 2);
assert.deepEqual(traces[0], traces[1]);

const map = path.join(output, 'mapgyver');
await mkdir(map);
const registryPath = path.join(map, 'registry.json');
const install = ({ archive, package: id, digest }) => [
	'--install-extension',
	archive,
	'--enable-extension',
	id,
	digest
];
const live = await openInitialScreenHeadless(map, {
	executable: mapgyver,
	environment: { MAPGYVER_AUTOMATION_DISABLE_DISPLAY_OUTPUTS: '1' },
	launchArgs: [
		...install(consumer),
		...install(publisher),
		'--export-extension-registry',
		registryPath
	]
});
try {
	const registry = JSON.parse(await readFile(registryPath, 'utf8'));
	for (const { package: id, digest } of [publisher, consumer])
		assert.equal(registry.status.active[id].selection.digest, digest);
	const active = registry.plan.active[consumer.package];
	const level = active.bindings.find(
		({ requirement }) =>
			requirement.kind === 'feature' && requirement.key === 'fixture.level.transform@1'
	);
	assert(level);
	assert.equal(level.required, false);
	assert.equal(level.target ?? null, null);
	assert.deepEqual(active.deniedContributions, ['cue-level']);
	assert.deepEqual(
		registry.plan.contributions
			.filter(({ package: selection }) => selection.package === consumer.package)
			.map(({ key }) => key.implementation),
		[`${consumer.package}:emphasis`]
	);
	assert(
		registry.plan.features.some(({ descriptor }) => descriptor.key === 'studio.cue-bank.accent@1')
	);
} finally {
	await live.close();
	await writeFile(path.join(map, 'host.log'), live.log());
}

const sha = (bytes) => createHash('sha256').update(bytes).digest('hex');
const verification = {
	result: 'pass',
	publisher,
	consumer,
	binaries: { mapgyver: sha(await readFile(mapgyver)), level: sha(fixtureBefore) },
	identicalArchiveRebuilds: 2,
	identicalTraces: traces.length,
	mapgyverOptionalLevel: 'absent'
};
await writeFile(
	path.join(output, 'verification.json'),
	JSON.stringify(verification, null, 2) + '\n'
);
console.log(JSON.stringify(verification));
