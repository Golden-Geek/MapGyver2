import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { copyFile, cp, mkdir, readFile, writeFile } from 'node:fs/promises';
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
async function connectUi(host) {
	let token;
	async function request(route, body) {
		const response = await fetch(`${host.base}/api/ui/${route}`, {
			method: body === undefined ? 'GET' : 'POST',
			headers: {
				...(body === undefined ? {} : { 'Content-Type': 'application/json' }),
				...(token ? { Authorization: `Bearer ${token}` } : {})
			},
			body: body === undefined ? undefined : JSON.stringify(body),
			signal: AbortSignal.timeout(6000)
		});
		const reply = await response.text();
		assert(response.ok, `${route} ${response.status} ${reply}`);
		return JSON.parse(reply);
	}
	token = (await request('session', {})).token;
	return request;
}
const commandId = `${consumer.package}:advance`;
const markId = `${publisher.package}:mark`;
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
			.map(({ key }) => key.implementation)
			.sort(),
		[`${consumer.package}:advance-provider`, `${consumer.package}:emphasis`]
	);
	assert(
		registry.plan.features.some(({ descriptor }) => descriptor.key === 'studio.cue-bank.accent@1')
	);
	const request = await connectUi(live);
	const catalog = await request('extension-commands');
	assert(!catalog.some(({ id }) => id === commandId || id === markId));
} finally {
	await live.close();
	await writeFile(path.join(map, 'host.log'), live.log());
}

// Restore the isolated profile whose approvals were issued by the Level host's ordinary manager.
// The product uses the same archived bytes and grant records without a special startup mode.
const approved = path.join(output, 'mapgyver-approved');
const data = path.join(approved, 'data', 'MapGyver');
await mkdir(data, { recursive: true });
await cp(path.join(output, 'profile-first'), path.join(data, 'extensions'), { recursive: true });
const product = await openInitialScreenHeadless(approved, {
	executable: mapgyver,
	environment: { MAPGYVER_AUTOMATION_DISABLE_DISPLAY_OUTPUTS: '1' }
});
let mapgyverCommand;
let mapgyverMark;
try {
	const request = await connectUi(product);
	const catalog = await request('extension-commands');
	const command = catalog.find((command) => command.id === commandId);
	assert(command, 'approved package command is listed by the ordinary catalog');
	const snapshot = () => request('snapshot', { scope: 'wholeGraph' });
	const project = await snapshot();
	const type = `${consumer.package}:cue-state`;
	const blueprint = `blueprint::extensions::authored::${type}`;
	const root = project.nodes.find((node) =>
		node.creatable_user_items?.some((entry) => entry.node_type === blueprint)
	);
	assert(root, 'project container for the package-owned item');
	assert.equal(command.targetAuthoredType, type);
	const created = await request('intent', {
		kind: 'createUserItem',
		parent: root.node_id,
		node_type: blueprint
	});
	assert.equal(created.success, true, JSON.stringify(created));
	const initial = await snapshot();
	const item = initial.nodes.find((node) => node.authored_type === type);
	assert(item, 'package-owned Cue State');
	const invoke = (id = command.id, target = item.uuid) =>
		request('intent', {
			kind: 'invokeAppOperation',
			namespace: 'golden.extension-command',
			operation: 'invoke',
			payload: { id, target }
		});
	const value = (snapshot, field, target = item.uuid) => {
		const current = snapshot.nodes.find((node) => node.uuid === target);
		assert(current, 'saved item retains its persistent identity');
		return snapshot.nodes.find((node) => current.children.includes(node.node_id) && node.decl_id === field)
			.data.param.value.Float;
	};
	const changed = await invoke();
	assert.equal(changed.success, true, JSON.stringify(changed));
	assert.equal(changed.history.undo_len, initial.history.undo_len + 1);
	const committed = await snapshot();
	const fixtureCommand = traces[0].find((entry) => entry.packageCommand === commandId);
	assert.deepEqual(changed.result.value, fixtureCommand.decision);
	assert.deepEqual([value(committed, 'value'), value(committed, 'witness')], [7, 1]);
	const rejected = await invoke();
	assert.equal(rejected.success, false, JSON.stringify(rejected));
	assert.equal(rejected.error_code, fixtureCommand.invalidWrite);
	assert.equal(rejected.history.undo_len, committed.history.undo_len);
	const unchanged = await snapshot();
	assert.deepEqual([value(unchanged, 'value'), value(unchanged, 'witness')], [7, 1]);
	const undo = await request('intent', { kind: 'undo' });
	assert.equal(undo.success, true, JSON.stringify(undo));
	const restored = await snapshot();
	assert.deepEqual([value(restored, 'value'), value(restored, 'witness')], [3, 0]);
	const saved = path.join(approved, 'cue.mapgyver');
	assert.equal((await request('project-save', { path: saved })).ok, true);
	assert.equal((await request('project-load', { path: saved })).path, saved);
	const reopened = await snapshot();
	assert.deepEqual([value(reopened, 'value'), value(reopened, 'witness')], [3, 0]);
	const reapplied = await invoke();
	assert.equal(reapplied.success, true, JSON.stringify(reapplied));
	assert.deepEqual(reapplied.result.value, fixtureCommand.decision);
	mapgyverCommand = {
		output: changed.result.value,
		historyDelta: changed.history.undo_len - initial.history.undo_len,
		rejection: rejected.error_code,
		restored: [value(restored, 'value'), value(restored, 'witness')],
		reopened: reapplied.result.value
	};
	await writeFile(path.join(approved, 'command.json'), JSON.stringify(mapgyverCommand, null, 2));

	// Compare the ordinary product action with the other package's guest call in Level.
	const guest = traces[0].find((entry) => entry.guestCommand === markId);
	assert.equal(guest.singleCommit.origin, consumer.package);
	const mark = catalog.find(({ id }) => id === markId);
	assert.equal(mark.targetAuthoredType, `${publisher.package}:cue-mark`);
	const markBlueprint = `blueprint::extensions::authored::${mark.targetAuthoredType}`;
	const parent = reopened.nodes.find((node) =>
		node.creatable_user_items?.some((entry) => entry.node_type === markBlueprint)
	);
	const added = await request('intent', {
		kind: 'createUserItem',
		parent: parent.node_id,
		node_type: markBlueprint
	});
	assert(added.success, JSON.stringify(added));
	const before = await snapshot();
	const target = before.nodes.find((node) => node.authored_type === mark.targetAuthoredType).uuid;
	assert.equal(value(before, 'value', target), 2);
	const applied = await invoke(mark.id, target);
	assert(applied.success, JSON.stringify(applied));
	assert.equal(applied.result.value.implementation, guest.singleCommit.implementation);
	assert.deepEqual(applied.result.value.output, { value: { Float: guest.singleCommit.level } });
	const history = [];
	for (const kind of [null, 'undo', 'redo', 'undo', 'redo']) {
		if (kind) assert((await request('intent', { kind })).success);
		const current = await snapshot();
		assert.equal(current.history.undo_len, before.history.undo_len + (kind === 'undo' ? 0 : 1));
		history.push({ Float: value(current, 'value', target) });
	}
	assert.deepEqual(history, guest.history);
	mapgyverMark = { id: mark.id, decision: applied.result.value, history };
} finally {
	await product.close();
	await writeFile(path.join(approved, 'host.log'), product.log());
}

const sha = (bytes) => createHash('sha256').update(bytes).digest('hex');
const verification = {
	result: 'pass',
	publisher,
	consumer,
	binaries: { mapgyver: sha(await readFile(mapgyver)), level: sha(fixtureBefore) },
	identicalArchiveRebuilds: 2,
	identicalTraces: traces.length,
	mapgyverOptionalLevel: 'absent',
	mapgyverCommand,
	mapgyverMark
};
await writeFile(
	path.join(output, 'verification.json'),
	JSON.stringify(verification, null, 2) + '\n'
);
console.log(JSON.stringify(verification));
