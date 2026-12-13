import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { openInitialScreenHeadless } from './initial-screen-host.mjs';

const directory = path.resolve(process.argv[2]);
assert(process.env.MAPGYVER_TEST_BINARY, 'Set MAPGYVER_TEST_BINARY to the MapGyver executable.');
await mkdir(path.dirname(directory), { recursive: true });
await mkdir(directory);
const host = await openInitialScreenHeadless(directory);
let token;

async function post(route, body, status = 200) {
	const response = await fetch(`${host.base}/api/ui/${route}`, {
		method: 'POST',
		signal: AbortSignal.timeout(6000),
		headers: {
			'Content-Type': 'application/json',
			...(token ? { Authorization: `Bearer ${token}` } : {})
		},
		body: JSON.stringify(body)
	});
	const result = await response.json();
	assert.equal(response.status, status, JSON.stringify(result));
	return result;
}

async function media(payload) {
	const ack = await post('intent', {
		kind: 'invokeAppOperation',
		namespace: 'mapgyver.media',
		operation: 'edit',
		payload
	});
	assert(ack.success, JSON.stringify(ack));
	return ack.result.value;
}

function find(node, match) {
	if (match(node)) return node;
	for (const child of node.children ?? []) {
		const result = find(child, match);
		if (result) return result;
	}
}

async function fixture(name, project) {
	const file = path.join(directory, `${name}.mapgyver`);
	await writeFile(file, JSON.stringify(project));
	return file;
}

const snapshot = () => post('snapshot', { scope: 'wholeGraph' });

try {
	token = (await post('session', {})).token;
	const { reference } = await media({ kind: 'CreateMedia', media_kind: 'Matrix', label: 'Matrix' });
	const { command } = await media({
		kind: 'CreateCommand',
		command_kind: 'LaunchMatrixColumn',
		label: 'Launch Matrix Column'
	});
	const source = path.join(directory, 'current.mapgyver');
	assert((await post('project-save', { path: source })).ok);
	const current = JSON.parse(await readFile(source, 'utf8'));

	const matrix = find(current.root, (record) => record.uuid === reference.media);
	const matrixParameters = matrix.children.find((record) => record.meta?.decl_id === 'parameters');
	const collection = {
		type: 'mapgyver.matrix.presets',
		uuid: randomUUID(),
		meta: { decl_id: 'parameters/matrix_presets' }
	};
	matrixParameters.children.push(collection);
	const empty = await fixture('legacy-empty-collection', current);
	await post('project-load', { path: empty });
	const before = await snapshot();
	assert(before.nodes.some((node) => node.uuid === reference.media));
	assert(before.nodes.some((node) => node.uuid === command));
	assert(!before.nodes.some((node) => node.uuid === collection.uuid));

	collection.children = [{ type: 'mapgyver.matrix.preset', uuid: randomUUID() }];
	const authored = await fixture('legacy-configuration', current);
	delete collection.children;
	const legacyCommand = find(current.root, (record) => record.uuid === command);
	const commandKind = find(
		legacyCommand,
		(record) => record.meta?.decl_id === 'parameters/command_kind'
	);
	commandKind.data = { value: { Enum: 'CaptureMatrixPreset' } };
	const retiredCommand = await fixture('legacy-command', current);

	for (const recover of [false, true]) {
		for (const [file, message] of [
			[authored, 'retired Matrix Configurations'],
			[retiredCommand, 'retired Matrix Configuration command']
		]) {
			const rejected = await post('project-load', { path: file, recover }, 400);
			assert(rejected.error.includes(message), JSON.stringify(rejected));
			assert.equal(rejected.recoverable, false);
			const after = await snapshot();
			assert.equal(after.project_generation, before.project_generation);
			assert.deepEqual(after.history, before.history);
		}
	}
	console.log(
		'Empty Matrix collections open and authored configurations and commands fail before project replacement.'
	);
} finally {
	await host.close();
}
