import assert from 'node:assert/strict';
import { createSocket } from 'node:dgram';
import { once } from 'node:events';
import { mkdir } from 'node:fs/promises';
import { createServer } from 'node:http';
import { createRequire } from 'node:module';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import {
	openInitialScreenDesktop,
	openInitialScreenHeadless
} from '../headless/initial-screen-host.mjs';

const { chromium } = createRequire(import.meta.url)('playwright-core');
const directory = path.resolve(process.argv[2]);
await mkdir(directory, { recursive: true });
const host =
	process.env.MAPGYVER_OSCQUERY_DESKTOP === '1'
		? await openInitialScreenDesktop(directory)
		: await openInitialScreenHeadless(directory, { frontend: true });
let root = {
	FULL_PATH: '/',
	CONTENTS: {
		Mixer: {
			CONTENTS: {
				Gain: { TYPE: 'f', VALUE: [0.5], RANGE: [{ MIN: 0, MAX: 1 }], ACCESS: 3 },
				Meter: { TYPE: 'f', VALUE: [0.25], ACCESS: 1 },
				Custom: { TYPE: '[s]', ACCESS: 2 },
				NoSample: { TYPE: 'f', ACCESS: 2 },
				Point: { TYPE: 'ff', ACCESS: 3, VALUE: [0, 1] }
			}
		},
		AppControl: {
			CONTENTS: {
				status: { TYPE: 's', RANGE: [{ VALS: ['idle', 'loading'] }], ACCESS: 3 },
				currentState: { TYPE: 's', ACCESS: 3 },
				previousState: { TYPE: 's', ACCESS: 3 },
				currentStateWeight: { TYPE: 'f', ACCESS: 3 },
				previousStateWeight: { TYPE: 'f', ACCESS: 3 },
				reloadState: { TYPE: 'I', ACCESS: 2 }
			}
		}
	}
};
let server = null;
let browser;
let token;
const requests = [];
const packets = [];
const udp = createSocket('udp4');
udp.on('message', (packet) => {
	const decoded = decode(packet);
	packets.push(decoded);
	const name = decoded.path.split('/').at(-1);
	if (decoded.path.startsWith('/Mixer/') && root.CONTENTS.Mixer?.CONTENTS[name]?.VALUE) {
		root.CONTENTS.Mixer.CONTENTS[name].VALUE = decoded.args;
	}
});
udp.bind(0, '127.0.0.1');
await once(udp, 'listening');

function decode(packet) {
	let offset = 0;
	function string() {
		const end = packet.indexOf(0, offset);
		const result = packet.toString('utf8', offset, end);
		offset = (end + 4) & ~3;
		return result;
	}
	const path = string();
	const tags = string().slice(1);
	const args = Array.from(tags, (tag) => {
		if (tag === 's') return string();
		if (tag === 'I') return null;
		if (tag === 'f' || tag === 'i') {
			const value = tag === 'f' ? packet.readFloatBE(offset) : packet.readInt32BE(offset);
			offset += 4;
			return value;
		}
		throw new Error(`Unexpected OSC type ${tag}`);
	});
	return { path, args, time: performance.now() };
}

async function waitForPacket(predicate, start = 0) {
	const end = Date.now() + 10000;
	for (;;) {
		const packet = packets.slice(start).find(predicate);
		if (packet) return packet;
		assert(Date.now() < end, JSON.stringify(packets.slice(start)));
		await delay(20);
	}
}

async function startServer(port = 0) {
	const next = createServer((request, response) => {
		requests.push(request.url);
		response.setHeader('Content-Type', 'application/json');
		const content =
			request.url === '/?HOST_INFO'
				? { NAME: 'Fixture OSCQuery', OSC_PORT: udp.address().port }
				: request.url.startsWith('/Mixer/') && request.url.endsWith('?VALUE')
					? { VALUE: root.CONTENTS.Mixer?.CONTENTS[request.url.slice(7, -6)]?.VALUE }
					: root;
		response.end(JSON.stringify(content));
	});
	next.listen(port, '127.0.0.1');
	await once(next, 'listening');
	return next;
}

async function closeServer() {
	if (!server) return;
	const closing = server;
	server = null;
	await new Promise((resolve, reject) =>
		closing.close((error) => (error ? reject(error) : resolve()))
	);
}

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
	}).catch((cause) => {
		throw new Error(
			`MapGyver request failed for ${route}: ${JSON.stringify(payload)}\n${host.log()}`,
			{ cause }
		);
	});
	const value = await response.json();
	assert(response.ok, JSON.stringify(value));
	return value;
}

async function invoke(intent) {
	const ack = await post('/api/ui/intent', intent);
	assert(ack.success, JSON.stringify(ack));
	return ack.result?.value;
}

const edit = (payload) =>
	invoke({ kind: 'invokeAppOperation', namespace: 'mapgyver.media', operation: 'edit', payload });

try {
	server = await startServer();
	const port = server.address().port;
	token = (await post('/api/ui/session', {})).token;
	const { reference } = await edit({
		kind: 'CreateMedia',
		media_kind: 'Matrix',
		label: 'OSCQuery Matrix'
	});
	const { columns } = await edit({
		kind: 'Matrix',
		media: reference.media,
		edit: { kind: 'AddColumns', count: 1 }
	});
	const column = columns[0];
	await edit({
		kind: 'Matrix',
		media: reference.media,
		edit: { kind: 'RenameColumn', column, label: 'OSCQuery Column' }
	});
	await edit({
		kind: 'Applications',
		edit: { kind: 'SetFile', application: column, executable: 'Fixture OSCQuery.exe' }
	});
	const { nodes } = await post('/api/ui/snapshot', { scope: 'wholeGraph' });
	const owner = nodes.find((node) => node.uuid === column);
	const child = (node, declaration) =>
		node.children
			.map((id) => nodes.find((candidate) => candidate.node_id === id))
			.find((candidate) => candidate?.decl_id === declaration);
	const control = child(owner, 'app_control');
	const folder = child(child(control, 'parameters'), 'parameters/oscquery');
	const mode = child(folder, 'parameters/oscquery/oscquery_mode');
	const portParameter = child(folder, 'parameters/oscquery/oscquery_port');
	for (const [node, value] of [
		[portParameter, { Int: port }],
		[mode, { Enum: 'LocalPort' }]
	]) {
		await invoke({ kind: 'setParam', node: node.node_id, value, behaviour: 'Append' });
	}

	const inspected = () =>
		invoke({
			kind: 'invokeAppOperation',
			namespace: 'mapgyver.oscquery',
			operation: 'inspect',
			payload: { control: control.uuid }
		});
	let catalog;
	const deadline = Date.now() + 10000;
	do {
		catalog = await inspected();
		if (catalog.status === 'Connected') break;
		assert(Date.now() < deadline, JSON.stringify(catalog));
		await delay(100);
	} while (true);
	assert.deepEqual(
		catalog.parameters.map((parameter) => parameter.path),
		[
			'/AppControl/currentState',
			'/AppControl/currentStateWeight',
			'/AppControl/previousState',
			'/AppControl/previousStateWeight',
			'/AppControl/reloadState',
			'/AppControl/status',
			'/Mixer/Custom',
			'/Mixer/Gain',
			'/Mixer/Meter',
			'/Mixer/NoSample',
			'/Mixer/Point'
		]
	);
	const gain = catalog.parameters.find((parameter) => parameter.path === '/Mixer/Gain');
	assert.equal(gain.numeric, true);
	assert.deepEqual(gain.ranges, [{ min: 0, max: 1, values: [] }]);
	assert.equal(catalog.parameters.find((parameter) => parameter.trigger).automatic, true);

	browser = await chromium.launch({ headless: true });
	const page = await browser.newPage({ viewport: { width: 1600, height: 1100 } });
	page.setDefaultTimeout(10000);
	const errors = [];
	page.on('pageerror', (error) => errors.push(String(error)));
	await page.goto(host.base);
	await page.getByRole('tab').first().click();
	const manager = page.locator('section[data-panel-id="media-manager"]');
	await manager.locator('input[placeholder]').first().fill(owner.meta.label);
	await manager
		.locator(`[data-tree-node-id="${owner.node_id}"]`)
		.getByRole('button', { name: owner.meta.label, exact: true })
		.click();
	const inspector = page.locator('.inspector[data-panel-id="inspector"]');
	const settings = inspector.locator(`.node-inspector[data-node-id="${folder.node_id}"]`);
	const refresh = settings.getByRole('button', { name: 'Refresh OSCQuery catalog' });
	if (!(await refresh.isVisible())) await settings.locator('.node-title').click();
	await settings.getByText('Fixture OSCQuery', { exact: true }).waitFor();
	await settings.getByText('Meter', { exact: true }).waitFor();
	await settings.getByText('f · Read only', { exact: true }).waitFor();
	await settings.getByText('[s] · Unsupported', { exact: true }).waitFor();
	await settings.getByText('reloadState', { exact: true }).waitFor();

	const actionList = inspector.getByRole('region', { name: 'OSC Actions' });
	await actionList.getByRole('button', { name: 'Add Action' }).click();
	await actionList.getByRole('combobox', { name: 'Parameter' }).selectOption('/Mixer/Gain');
	await actionList.getByRole('combobox', { name: 'Action', exact: true }).selectOption('Animate');
	await actionList.getByRole('spinbutton', { name: 'Value', exact: true }).fill('0.75');
	await actionList.getByRole('spinbutton', { name: 'Duration (ms)' }).fill('400');
	await actionList.getByRole('combobox', { name: 'Transition' }).selectOption('EaseOut');
	await actionList.getByRole('button', { name: 'Add', exact: true }).click();
	await actionList.getByText('/Mixer/Gain', { exact: true }).waitFor();
	const authored = await invoke({
		kind: 'invokeAppOperation',
		namespace: 'mapgyver.oscquery',
		operation: 'actions',
		payload: { owner: column }
	});
	assert.deepEqual(authored.actions[0].definition, {
		target: { kind: 'Own' },
		path: '/Mixer/Gain',
		type_tag: 'f',
		operation: { kind: 'Animate', values: [0.75], duration_ms: 400, easing: 'EaseOut' }
	});

	const matrix = (operation) => edit({ kind: 'Matrix', media: reference.media, edit: operation });
	const { snapshot } = await matrix({ kind: 'Inspect' });
	const layer = snapshot.items.find(({ id }) => id.kind === 'Layer').id.id;
	const {
		columns: [cellColumn]
	} = await matrix({ kind: 'AddColumns', count: 1 });
	await edit({
		kind: 'Applications',
		edit: { kind: 'SetFile', application: cellColumn, executable: 'Fixture OSCQuery.exe' }
	});
	const { nodes: updatedNodes } = await post('/api/ui/snapshot', { scope: 'wholeGraph' });
	const declared = (parent, name) =>
		parent.children
			.map((id) => updatedNodes.find((node) => node.node_id === id))
			.find((node) => node?.decl_id === name);
	const cellControl = declared(
		updatedNodes.find((node) => node.uuid === cellColumn),
		'app_control'
	);
	const cellConnection = declared(declared(cellControl, 'parameters'), 'parameters/oscquery');
	for (const [name, value] of [
		['oscquery_port', { Int: port }],
		['oscquery_mode', { Enum: 'LocalPort' }]
	]) {
		await invoke({
			kind: 'setParam',
			node: declared(cellConnection, 'parameters/oscquery/' + name).node_id,
			value,
			behaviour: 'Append'
		});
	}
	const { cell } = await matrix({ kind: 'EnsureCell', layer, column: cellColumn });
	const animate = (owner, target, name, type_tag, values, duration_ms) =>
		invoke({
			kind: 'invokeAppOperation',
			namespace: 'mapgyver.oscquery',
			operation: 'edit-actions',
			payload: {
				owner,
				edit: {
					kind: 'Add',
					definition: {
						target,
						path: '/Mixer/' + name,
						type_tag,
						operation: { kind: 'Animate', values, duration_ms, easing: 'Linear' }
					}
				}
			}
		});
	await animate(column, { kind: 'Own' }, 'Point', 'ff', [1, 0], 1800);
	await animate(column, { kind: 'Own' }, 'NoSample', 'f', [0.5], 250);
	await animate(cell, { kind: 'Column' }, 'Point', 'ff', [0, 1], 400);
	await matrix({ kind: 'LaunchColumn', mode: 'Cut', column });
	await waitForPacket(
		({ path, args }) => path === '/AppControl/currentState' && args[0] === 'OSCQuery Column'
	);
	await waitForPacket(
		({ path, args }) => path === '/AppControl/currentStateWeight' && args[0] === 1
	);
	await waitForPacket(({ path, args }) => path === '/AppControl/status' && args[0] === 'idle');
	const first = await waitForPacket(({ path, args }) => path === '/Mixer/Gain' && args[0] === 0.5);
	const last = await waitForPacket(({ path, args }) => path === '/Mixer/Gain' && args[0] === 0.75);
	assert(last.time - first.time >= 325);
	assert(
		packets.some(({ path, args }) => path === '/Mixer/Gain' && args[0] > 0.5 && args[0] < 0.75)
	);
	assert.equal(packets.filter(({ path }) => path === '/AppControl/reloadState').length, 0);

	const sampled = await waitForPacket(
		({ path, args }) => path === '/Mixer/Point' && args[0] > 0.4 && args[0] < 0.85
	);
	const takeoverAt = packets.length;
	await matrix({ kind: 'LaunchCell', mode: 'Cut', column: cellColumn, layer });
	const resumed = await waitForPacket(
		({ path, args }) => path === '/Mixer/Point' && args[0] < sampled.args[0] && args[0] > 0.15,
		takeoverAt
	);
	assert(Math.abs(resumed.args[0] + resumed.args[1] - 1) < 0.001);
	await waitForPacket(
		({ path, args }) => path === '/Mixer/Point' && args[0] === 0 && args[1] === 1,
		takeoverAt
	);
	assert.equal(requests.filter((url) => url === '/Mixer/Point?VALUE').length, 1);
	await actionList.getByText('Cannot read the animation start value', { exact: false }).waitFor();
	assert.equal(packets.filter(({ path }) => path === '/Mixer/NoSample').length, 0);

	await matrix({ kind: 'LaunchColumn', mode: 'Cut', column });
	await waitForPacket(({ path }) => path === '/AppControl/reloadState');
	assert.equal(packets.filter(({ path }) => path === '/AppControl/reloadState').length, 1);
	const stoppedAt = packets.length;
	await matrix({ kind: 'ClearPlayback' });
	await waitForPacket(
		({ path, args }) => path === '/AppControl/currentState' && args[0] === '',
		stoppedAt
	);
	await waitForPacket(
		({ path, args }) => path === '/AppControl/previousState' && args[0] === 'OSCQuery Column',
		stoppedAt
	);

	root.CONTENTS.Mixer.CONTENTS.Fresh = { TYPE: 's', ACCESS: 3, VALUE: ['new'] };
	await refresh.click();
	await settings.getByText('Fresh', { exact: true }).waitFor();
	await closeServer();
	await settings
		.getByRole('status')
		.filter({ hasText: /connection|error|refused/i })
		.waitFor();
	root = { CONTENTS: { Reconnected: { TYPE: 'i', ACCESS: 3, VALUE: [1] } } };
	server = await startServer(port);
	await settings.getByText('Reconnected', { exact: true }).waitFor();
	await actionList.getByText('/Mixer/Gain', { exact: true }).waitFor();
	assert(requests.filter((url) => url === '/').length >= 3);
	assert.deepEqual(errors, []);
	console.log('OSCQuery discovery, authoring, playback packets and reconnect passed');
} catch (cause) {
	throw new Error(`OSCQuery fixture failed\n${host.log()}`, { cause });
} finally {
	await browser?.close();
	await closeServer();
	await new Promise((resolve) => udp.close(resolve));
	await host.close();
}
