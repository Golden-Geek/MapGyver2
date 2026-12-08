import assert from 'node:assert/strict';
import { createSocket } from 'node:dgram';
import { once } from 'node:events';
import { mkdir } from 'node:fs/promises';
import { createServer } from 'node:http';
import { createServer as createTcpServer } from 'node:net';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openInitialScreenHeadless } from './initial-screen-host.mjs';
import { legacyControl } from './parameter-control.mjs';

const directory = path.resolve(process.argv[2]);
await mkdir(directory, { recursive: true });
const host = await openInitialScreenHeadless(directory);
const receivers = [];
let token;

async function receiver(name, transport = 'UDP') {
	const state = { online: true, packets: [] };
	const accept = (buffer) => {
		let offset = 0;
		const string = () => {
			const end = buffer.indexOf(0, offset);
			const value = buffer.toString('utf8', offset, end);
			offset = (end + 4) & ~3;
			return value;
		};
		const address = string();
		const tag = string();
		const value =
			tag === ',f'
				? buffer.readFloatBE(offset)
				: tag === ',i'
					? buffer.readInt32BE(offset)
					: tag === ',s'
						? string()
						: null;
		state.packets.push({ address, value });
	};
	let oscPort;
	let stopOsc;
	if (transport === 'UDP') {
		const socket = createSocket('udp4');
		socket.on('message', accept);
		socket.bind(0, '127.0.0.1');
		await once(socket, 'listening');
		oscPort = socket.address().port;
		stopOsc = () => new Promise((resolve) => socket.close(resolve));
	} else {
		const reservation = createTcpServer();
		reservation.listen(0, '127.0.0.1');
		await once(reservation, 'listening');
		oscPort = reservation.address().port;
		await new Promise((resolve) => reservation.close(resolve));
		const sockets = new Set();
		let server = null;
		state.open = async () => {
			server = createTcpServer((socket) => {
				sockets.add(socket);
				socket.on('error', () => {});
				socket.on('close', () => sockets.delete(socket));
				let remaining = Buffer.alloc(0);
				socket.on('data', (data) => {
					remaining = Buffer.concat([remaining, data]);
					while (remaining.length >= 4) {
						const size = remaining.readUInt32BE();
						if (remaining.length < size + 4) break;
						accept(remaining.subarray(4, size + 4));
						remaining = remaining.subarray(size + 4);
					}
				});
			});
			server.listen(oscPort, '127.0.0.1');
			await once(server, 'listening');
		};
		stopOsc = async () => {
			for (const socket of sockets) socket.destroy();
			if (server) await new Promise((resolve) => server.close(resolve));
		};
	}
	const leaf = (TYPE, ACCESS = 3) => ({ TYPE, ACCESS });
	const contents = {
		CONTENTS: {
			appControl: {
				CONTENTS: {
					status: { ...leaf('s'), RANGE: [{ VALS: ['idle', 'loading'] }] },
					currentState: leaf('s'),
					fullState: leaf('s'),
					previousState: leaf('s'),
					currentStateWeight: leaf('f'),
					previousStateWeight: leaf('f'),
					reloadState: leaf('I', 2)
				}
			},
			Action: { CONTENTS: { fire: leaf('I', 2), level: { ...leaf('i'), VALUE: [3] } } }
		}
	};
	const http = createServer((request, response) => {
		response.setHeader('Content-Type', 'application/json');
		if (!state.online) {
			response.writeHead(503);
			response.end('{}');
		} else {
			response.end(
				JSON.stringify(
					request.url === '/?HOST_INFO'
						? { NAME: name, OSC_PORT: oscPort, OSC_TRANSPORT: transport }
						: contents
				)
			);
		}
	});
	http.listen(0, '127.0.0.1');
	await once(http, 'listening');
	state.port = http.address().port;
	state.close = async () => {
		await new Promise((resolve) => http.close(resolve));
		await stopOsc();
	};
	receivers.push(state);
	return state;
}

async function post(route, body) {
	const response = await fetch(host.base + route, {
		method: 'POST',
		signal: AbortSignal.timeout(8000),
		headers: {
			'Content-Type': 'application/json',
			Connection: 'close',
			...(token ? { Authorization: `Bearer ${token}` } : {})
		},
		body: JSON.stringify(body)
	});
	const result = await response.json();
	assert(response.ok, JSON.stringify(result));
	return result;
}

async function intent(request) {
	const reply = await post('/api/ui/intent', request);
	assert(reply.success, JSON.stringify(reply));
	return reply.result?.value;
}

const call = (namespace, operation, payload) =>
	intent({ kind: 'invokeAppOperation', namespace, operation, payload });
const edit = (payload) => call('mapgyver.media', 'edit', payload);
const pending = (receiver, start, address) =>
	receiver.packets.slice(start).filter((packet) => packet.address === address);
async function wait(receiver, start, address, expected) {
	const deadline = Date.now() + 12000;
	for (;;) {
		const packet = pending(receiver, start, address).find(({ value }) =>
			typeof expected === 'function' ? expected(value) : expected === value
		);
		if (packet) return packet.value;
		assert(
			Date.now() < deadline,
			`Waiting for ${address} after ${start}: ${JSON.stringify(receiver.packets.slice(start))}`
		);
		await delay(20);
	}
}

async function setApp(owner, endpoint) {
	await edit({
		kind: 'Applications',
		edit: { kind: 'SetFile', application: owner, executable: 'OscQueryFixture.exe' }
	});
	const { nodes } = await post('/api/ui/snapshot', { scope: 'wholeGraph' });
	const parameterParent = (node, declaration) =>
		node.children
			.map((id) => nodes.find((candidate) => candidate.node_id === id))
			.find((candidate) => candidate?.decl_id === declaration);
	const ownerNode = nodes.find((node) => node.uuid === owner);
	const control = parameterParent(ownerNode, 'app_control');
	const section = parameterParent(parameterParent(control, 'parameters'), 'parameters/oscquery');
	for (const [field, value] of [
		['oscquery_port', { Int: endpoint.port }],
		['oscquery_mode', { Enum: 'LocalPort' }]
	]) {
		await intent({
			kind: 'setParam',
			behaviour: 'Append',
			value,
			node: parameterParent(section, `parameters/oscquery/${field}`).node_id
		});
	}
}

const addAction = async (owner, target, address, operation) =>
	legacyControl(
		intent,
		(await post('/api/ui/snapshot', { scope: 'wholeGraph' })).nodes,
		owner,
		target,
		address,
		operation.kind === 'Trigger' ? 'I' : 'i',
		operation
	);

try {
	const shared = await receiver('Outer and Inner');
	const other = await receiver('Other');
	const cellTarget = await receiver('Cell Column');
	const superseded = await receiver('Superseded');
	const tcp = await receiver('TCP', 'TCP');
	other.online = false;
	superseded.online = false;
	token = (await post('/api/ui/session', {})).token;
	const { reference } = await edit({
		kind: 'CreateMedia',
		media_kind: 'Matrix',
		label: 'OSC Headless'
	});
	const matrix = (operation) => edit({ kind: 'Matrix', media: reference.media, edit: operation });
	const group = async (label, parent = null) =>
		(await matrix({ kind: 'AddColumnGroup', label, parent })).group;
	const column = async (label, parent) => {
		const report = await matrix({ kind: 'AddColumns', count: 1, parent });
		const id = report.columns[0];
		await matrix({ kind: 'RenameColumn', column: id, label });
		await matrix({
			kind: 'ConfigureColumn',
			column: id,
			definition: { transition: { duration_ms: 1200, curve: 'Linear' } }
		});
		return id;
	};
	const outer = await group('Outer');
	const inner = await group('Inner', outer);
	const separate = await group('Separate');
	const a = await column('A', inner);
	const b = await column('B', inner);
	const c = await column('C', separate);
	const d = await column('D', null);
	const e = await column('E', null);
	await setApp(outer, shared);
	await setApp(inner, shared);
	await setApp(separate, other);
	await setApp(b, cellTarget);
	await setApp(d, superseded);
	await setApp(e, tcp);
	await addAction(a, { kind: 'Group', group: outer }, '/Action/level', {
		kind: 'Set',
		values: [7]
	});
	await addAction(c, { kind: 'Group', group: separate }, '/Action/fire', { kind: 'Trigger' });
	await addAction(d, { kind: 'Own' }, '/Action/fire', { kind: 'Trigger' });
	await addAction(e, { kind: 'Own' }, '/Action/fire', { kind: 'Trigger' });
	const play = (column, mode) => matrix({ kind: 'LaunchColumn', column, mode });
	await play(a, 'Cut');
	await wait(shared, 0, '/appControl/currentState', 'Inner.A');
	await wait(shared, 0, '/appControl/fullState', 'Outer/Inner/A');
	await wait(shared, 0, '/Action/level', 7);
	assert(!pending(shared, 0, '/appControl/currentState').some(({ value }) => value === 'A'));

	const switchAt = shared.packets.length;
	await play(b, 'Configured');
	await wait(shared, switchAt, '/appControl/currentState', 'Inner.B');
	await wait(shared, switchAt, '/appControl/fullState', 'Outer/Inner/B');
	assert.equal(
		pending(shared, switchAt, '/Action/level').length,
		0,
		'Inherited value is not re-sent'
	);
	await wait(shared, switchAt, '/appControl/previousState', 'Inner.A');
	await wait(shared, switchAt, '/appControl/status', 'loading');
	const interruptedWeight = await wait(
		shared,
		switchAt,
		'/appControl/currentStateWeight',
		(value) => value > 0.2 && value < 0.8
	);
	const interruptedAt = shared.packets.length;
	await play(c, 'Configured');
	await wait(shared, interruptedAt, '/appControl/currentState', '');
	await wait(shared, interruptedAt, '/appControl/previousState', 'Inner.B');
	const outgoingWeight = await wait(
		shared,
		interruptedAt,
		'/appControl/previousStateWeight',
		(value) => value > 0 && value < 1
	);
	assert(outgoingWeight >= interruptedWeight - 0.15);
	await wait(shared, interruptedAt, '/appControl/previousStateWeight', 0);
	await wait(shared, interruptedAt, '/Action/level', 3);
	assert.equal(other.packets.length, 0);
	const matrixTime = (await post('/api/ui/snapshot', { scope: 'wholeGraph' })).nodes.find(
		(node) => node.decl_id === 'parameters/matrix_transition_ms'
	);
	await intent({
		kind: 'setParam',
		node: matrixTime.node_id,
		value: { Float: 325 },
		behaviour: 'Append'
	});
	other.online = true;
	await wait(other, 0, '/appControl/currentState', 'C');
	await wait(other, 0, '/appControl/previousState', '');
	await wait(other, 0, '/appControl/status', 'idle');
	await wait(other, 0, '/Action/fire', null);
	await delay(450);
	assert.equal(pending(other, 0, '/Action/fire').length, 1);
	const departedAt = shared.packets.length;
	const reloadAt = other.packets.length;
	await play(c, 'Cut');
	await wait(other, reloadAt, '/appControl/reloadState', null);
	await delay(200);
	assert.equal(shared.packets.length, departedAt);

	const { snapshot } = await matrix({ kind: 'Inspect' });
	const layer = snapshot.items.find(({ id }) => id.kind === 'Layer').id.id;
	const { cell } = await matrix({ kind: 'EnsureCell', layer, column: b });
	await addAction(cell, { kind: 'Column' }, '/Action/fire', { kind: 'Trigger' });
	await addAction(b, { kind: 'Own' }, '/Action/level', { kind: 'Set', values: [1] });
	await addAction(cell, { kind: 'Column' }, '/Action/level', { kind: 'Set', values: [2] });
	const cellAt = cellTarget.packets.length;
	await matrix({ kind: 'LaunchCell', layer, column: b, mode: 'Cut' });
	await wait(cellTarget, cellAt, '/Action/fire', null);
	assert.equal(pending(cellTarget, cellAt, '/appControl/currentState').length, 0);
	await wait(cellTarget, cellAt, '/Action/level', 2);
	let cellStop = cellTarget.packets.length;
	await matrix({ kind: 'ClearPlayback' });
	await wait(cellTarget, cellStop, '/Action/level', 3);
	const navigateAt = cellTarget.packets.length;
	await matrix({ kind: 'NavigateCell', layer, direction: 'Next' });
	await wait(cellTarget, navigateAt, '/Action/fire', null);
	await wait(cellTarget, navigateAt, '/Action/level', 2);
	cellStop = cellTarget.packets.length;
	await matrix({ kind: 'ClearPlayback' });
	await wait(cellTarget, cellStop, '/Action/level', 3);
	const orderedAt = cellTarget.packets.length;
	await play(b, 'Cut');
	await wait(cellTarget, orderedAt, '/Action/level', 2);
	assert.deepEqual(
		pending(cellTarget, orderedAt, '/Action/level').map(({ value }) => value),
		[1, 2]
	);
	await matrix({ kind: 'ClearPlayback' });
	await matrix({ kind: 'ConfigureCell', layer, column: b, settings: { enabled: false } });
	const disabledAt = cellTarget.packets.length;
	await matrix({ kind: 'LaunchCell', layer, column: b, mode: 'Cut' });
	await delay(400);
	assert.equal(pending(cellTarget, disabledAt, '/Action/fire').length, 0);
	await play(d, 'Cut');
	await play(a, 'Cut');
	superseded.online = true;
	await delay(2500);
	assert.equal(pending(superseded, 0, '/Action/fire').length, 0);
	await play(e, 'Cut');
	await delay(600);
	assert.equal(tcp.packets.length, 0);
	await tcp.open();
	await wait(tcp, 0, '/appControl/currentState', 'E');
	await wait(tcp, 0, '/Action/fire', null);
	await delay(250);
	assert.equal(pending(tcp, 0, '/Action/fire').length, 1);

	const beforeA = await column('Before A', inner);
	await matrix({
		kind: 'MoveColumnItem',
		item: { kind: 'Column', id: beforeA },
		parent: inner,
		after: null
	});
	const afterB = await column('After B', inner);
	await addAction(b, { kind: 'Group', group: outer }, '/Action/level', {
		kind: 'Set',
		values: [9],
		scope: 'This Column only'
	});
	let start = shared.packets.length;
	await play(afterB, 'Cut');
	await wait(shared, start, '/Action/level', 7);
	start = shared.packets.length;
	await play(b, 'Cut');
	await wait(shared, start, '/Action/level', 9);
	start = shared.packets.length;
	await play(beforeA, 'Cut');
	await wait(shared, start, '/Action/level', 3);
	start = shared.packets.length;
	await play(b, 'Cut');
	await wait(shared, start, '/Action/level', 9);
	start = shared.packets.length;
	await play(afterB, 'Cut');
	await wait(shared, start, '/Action/level', 7);
	await matrix({ kind: 'ClearPlayback' });
	await wait(shared, start, '/appControl/fullState', '');
	console.log(
		'Headless OSCQuery group transitions, interruption, late actions and action-only Cells passed'
	);
} catch (cause) {
	throw new Error(`Headless Matrix OSCQuery fixture failed\n${host.log()}`, { cause });
} finally {
	await Promise.all(receivers.map((receiver) => receiver.close()));
	await host.close();
}
