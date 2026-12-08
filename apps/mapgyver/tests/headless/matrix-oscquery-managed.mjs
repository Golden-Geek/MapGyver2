import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { once } from 'node:events';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { createServer } from 'node:net';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openInitialScreenHeadless } from './initial-screen-host.mjs';
import { legacyControl } from './parameter-control.mjs';

const directory = path.resolve(process.argv[2]);
await mkdir(directory, { recursive: true });
const fixture = path.resolve(
	process.env.MAPGYVER_OSCQUERY_PROCESS_FIXTURE ?? 'target/debug/application_process_fixture.exe'
);
const journal = path.join(directory, 'managed receiver.jsonl');
const portReservation = createServer();
portReservation.listen(0, '127.0.0.1');
await once(portReservation, 'listening');
const port = portReservation.address().port;
await new Promise((resolve) => portReservation.close(resolve));

const host = await openInitialScreenHeadless(directory);
let token;
async function post(route, payload) {
	const response = await fetch(host.base + route, {
		method: 'POST',
		signal: AbortSignal.timeout(8000),
		headers: {
			'Content-Type': 'application/json',
			Connection: 'close',
			...(token ? { Authorization: `Bearer ${token}` } : {})
		},
		body: JSON.stringify(payload)
	});
	const result = await response.json();
	assert(response.ok, JSON.stringify(result));
	return result;
}
async function intent(request) {
	const ack = await post('/api/ui/intent', request);
	assert(ack.success, JSON.stringify(ack));
	return ack.result?.value;
}
const invoke = (namespace, operation, payload) =>
	intent({ kind: 'invokeAppOperation', namespace, operation, payload });
const edit = (payload) => invoke('mapgyver.media', 'edit', payload);
const applications = (editValue) => edit({ kind: 'Applications', edit: editValue });
async function events() {
	try {
		const lines = await readFile(journal, 'utf8');
		return lines
			.split('\n')
			.slice(0, -1)
			.map((line) => JSON.parse(line));
	} catch (cause) {
		if (cause.code === 'ENOENT') return [];
		throw cause;
	}
}
async function wait(read, ready, label) {
	const deadline = Date.now() + 12000;
	for (;;) {
		const result = await read();
		if (ready(result)) return result;
		assert(Date.now() < deadline, `${label}: ${JSON.stringify(result)}`);
		await delay(40);
	}
}
const alive = (pid) => {
	try {
		process.kill(pid, 0);
		return true;
	} catch (cause) {
		if (cause.code !== 'ESRCH') throw cause;
		return false;
	}
};

try {
	token = (await post('/api/ui/session', {})).token;
	const { reference } = await edit({
		kind: 'CreateMedia',
		media_kind: 'Matrix',
		label: 'Managed OSCQuery Matrix'
	});
	const matrix = (operation) => edit({ kind: 'Matrix', media: reference.media, edit: operation });
	const {
		columns: [column]
	} = await matrix({ kind: 'AddColumns', count: 1 });
	await matrix({ kind: 'RenameColumn', column, label: 'Managed Column' });
	await applications({
		kind: 'Configure',
		application: column,
		definition: {
			executable: fixture,
			arguments: ['--oscquery-fixture', String(port), journal],
			window: 'Hidden'
		}
	});
	const { nodes } = await post('/api/ui/snapshot', { scope: 'wholeGraph' });
	const child = (parent, declaration, graph = nodes) =>
		parent.children
			.map((id) => graph.find((node) => node.node_id === id))
			.find((node) => node?.decl_id === declaration);
	const owner = nodes.find((node) => node.uuid === column);
	const control = child(owner, 'app_control');
	const section = child(child(control, 'parameters'), 'parameters/oscquery');
	for (const [name, value] of [
		['oscquery_port', { Int: port }],
		['oscquery_mode', { Enum: 'LocalPort' }]
	]) {
		await intent({
			kind: 'setParam',
			node: child(section, `parameters/oscquery/${name}`).node_id,
			value,
			behaviour: 'Append'
		});
	}
	await legacyControl(intent, nodes, column, { kind: 'Own' }, '/fire', 'I', { kind: 'Trigger' });
	assert.equal((await events()).length, 0);
	const play = () => matrix({ kind: 'LaunchColumn', column, mode: 'Cut' });
	const state = async () =>
		(await applications({ kind: 'InspectRuntime' })).snapshot.applications.find(({ consumers }) =>
			consumers.some(({ application }) => application === column)
		);
	await play();
	const running = await wait(
		state,
		(status) => status?.phase === 'Ready' && status.process_id,
		'Owned app never started'
	);
	const pid = running.process_id;
	const received = (address, value) => (records) =>
		records.some(
			(record) => record.address === address && (value === undefined || record.value === value)
		);
	await wait(
		events,
		received('/AppControl/currentState', 'Managed Column'),
		'Late app did not receive the active Column'
	);
	await wait(events, received('/fire'), 'Late app did not receive the trigger');
	assert.equal((await events())[0].pid, pid);

	await play();
	await wait(events, received('/AppControl/reloadState'), 'Managed app did not receive the reload');
	await wait(
		events,
		(records) => records.filter(({ address }) => address === '/fire').length === 2,
		'Reload did not run the action'
	);
	assert.equal((await state()).process_id, pid);
	await matrix({ kind: 'ClearPlayback' });
	await wait(
		events,
		received('/AppControl/currentState', ''),
		'The owned app retired before its terminal OSC update'
	);
	await wait(
		async () => alive(pid),
		(running) => !running,
		'The owned app survived Stop All'
	);
	assert.equal(
		(await events()).filter(({ address }) => address === '/AppControl/reloadState').length,
		1
	);
	await play();
	const restarted = await wait(state, (entry) => entry?.phase === 'Ready', 'App did not re-enter');
	await intent({
		kind: 'setParam',
		node: child(child(control, 'parameters'), 'parameters/kill_app').node_id,
		value: { Trigger: [] },
		behaviour: 'Append'
	});
	await wait(
		async () => alive(restarted.process_id),
		(running) => !running,
		'Kill App left the process alive'
	);
	await delay(500);
	assert.equal((await state())?.process_id ?? null, null, 'Kill App restarted on existing demand');
	await matrix({ kind: 'ClearPlayback' });
	await delay(350);
	await play();
	const reentered = await wait(
		state,
		(entry) => entry?.phase === 'Ready',
		'App did not start after releasing killed demand'
	);
	// Choose a projected OSC parameter through the same typed Parameters as the Inspector,
	// then reopen with no Unity endpoint until the managed process has launched.
	const graph = async () => (await post('/api/ui/snapshot', { scope: 'wholeGraph' })).nodes;
	const selected = await wait(
		graph,
		(rows) => rows.some((node) => node.decl_id === 'oscquery:I:/fire'),
		'The live trigger was never projected'
	);
	const action = selected.find((node) => node.node_type === 'mapgyver.app_control.osc_action');
	const actionFields = child(action, 'parameters', selected);
	const remote = selected.find((node) => node.decl_id === 'oscquery:I:/fire');
	for (const [field, value] of [
		['target_app', { Enum: control.uuid }],
		['target_parameter', { Reference: { uuid: remote.uuid } }]
	]) {
		await intent({
			kind: 'setParam',
			node: child(actionFields, `parameters/${field}`, selected).node_id,
			value,
			behaviour: 'Append'
		});
	}
	const saved = path.join(directory, 'saved-remote-parameter.mapgyver');
	await post('/api/ui/project-save', { path: saved });
	// A saved show can contain entries that the new player no longer advertises.
	// Updating a cached remote catalog must not cancel the retained action.
	const stored = JSON.parse(await readFile(saved, 'utf8'));
	function record(node, uuid) {
		if (node.uuid === uuid) return node;
		for (const child of node.children ?? []) {
			const match = record(child, uuid);
			if (match) return match;
		}
	}
	const obsolete = randomUUID();
	const savedLeaf = record(stored.root, remote.uuid);
	const savedRemote = record(stored.root, child(section, 'parameters/oscquery/remote').uuid);
	savedRemote.children.push({
		...savedLeaf,
		uuid: obsolete,
		meta: {
			...savedLeaf.meta,
			decl_id: 'oscquery:I:/obsolete',
			label: 'obsolete',
			short_name: 'obsolete'
		}
	});
	await writeFile(saved, JSON.stringify(stored));
	await matrix({ kind: 'ClearPlayback' });
	await wait(
		async () => alive(reentered.process_id),
		(running) => !running,
		'App did not retire'
	);
	await post('/api/ui/project-load', { path: saved });
	assert((await graph()).some((node) => node.uuid === obsolete));
	await play();
	await wait(
		events,
		(records) =>
			records.some(
				(entry) =>
					entry.address === '/fire' &&
					![pid, restarted.process_id, reentered.process_id].includes(entry.pid)
			),
		'The saved Target Parameter did not fire after late discovery'
	);
	console.log(
		'Managed OSCQuery process startup, Kill App, retirement and saved Target Parameter late discovery passed'
	);
} catch (cause) {
	throw new Error(`Managed OSCQuery acceptance failed\n${host.log()}`, { cause });
} finally {
	await host.close();
}
