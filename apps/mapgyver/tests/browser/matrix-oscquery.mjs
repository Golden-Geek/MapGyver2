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

import { createParameterControl, parameterControlType } from '../headless/parameter-control.mjs';
import { attachOscQueryFeedback } from '../headless/oscquery-feedback.mjs';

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
				Scale: { TYPE: 'f', VALUE: [0], RANGE: [{ MIN: 0.1, MAX: 10 }], ACCESS: 3 },
				RejectScale: { TYPE: 'f', VALUE: [1], RANGE: [{ MIN: 0.1, MAX: 10 }], ACCESS: 3 },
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
let streaming;
let groupServer;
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
	const remote = root.CONTENTS.AppControl?.CONTENTS[name];
	if (decoded.path.startsWith('/AppControl/') && remote?.ACCESS === 3) {
		remote.VALUE = decoded.args;
		streaming?.send(decoded.path, remote.TYPE, decoded.args);
	}
	if (decoded.path === '/Mixer/Gain') streaming?.send(decoded.path, 'f', decoded.args);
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
				? { NAME: 'Fixture OSCQuery', OSC_PORT: udp.address().port, EXTENSIONS: { LISTEN: true } }
				: request.url !== '/Mixer/Scale?VALUE' &&
					  request.url.startsWith('/Mixer/') &&
					  request.url.endsWith('?VALUE')
					? { VALUE: root.CONTENTS.Mixer?.CONTENTS[request.url.slice(7, -6)]?.VALUE }
					: root;
		response.end(JSON.stringify(content));
	});
	streaming = attachOscQueryFeedback(next);
	next.listen(port, '127.0.0.1');
	await once(next, 'listening');
	return next;
}

async function closeServer() {
	if (!server) return;
	const closing = server;
	server = null;
	streaming.close();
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
	const matrix = (operation) => edit({ kind: 'Matrix', media: reference.media, edit: operation });
	const { group } = await matrix({ kind: 'AddColumnGroup', parent: null, label: 'Scope Group' });
	await matrix({
		kind: 'MoveColumnItem',
		item: { kind: 'Column', id: column },
		parent: group,
		after: null
	});
	await edit({
		kind: 'Matrix',
		media: reference.media,
		edit: { kind: 'RenameColumn', column, label: 'OSCQuery Column' }
	});
	// Let discovery see the new controls while their App files are still empty,
	// as it would while someone is selecting a file in the Inspector.
	await delay(1500);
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
	assert.deepEqual(
		control.creatable_user_items.map(({ label }) => label),
		['Parameter Control']
	);
	const folder = child(child(control, 'parameters'), 'parameters/oscquery');
	const groupControl = child(
		nodes.find((node) => node.uuid === group),
		'app_control'
	);
	const groupOsc = child(child(groupControl, 'parameters'), 'parameters/oscquery');
	const remoteRoot = child(folder, 'parameters/oscquery/remote');
	const mode = child(folder, 'parameters/oscquery/oscquery_mode');
	const portParameter = child(folder, 'parameters/oscquery/oscquery_port');
	for (const [node, value] of [
		[portParameter, { Int: port }],
		[mode, { Enum: 'LocalPort' }]
	]) {
		await invoke({ kind: 'setParam', node: node.node_id, value, behaviour: 'Append' });
	}

	const graph = async () => (await post('/api/ui/snapshot', { scope: 'wholeGraph' })).nodes;
	const remote = (nodes, tags, path) =>
		nodes.find((node) => node.decl_id === `oscquery:${tags}:${path}`);
	async function waitFor(read) {
		const deadline = Date.now() + 12000;
		for (;;) {
			const value = await read();
			if (value) return value;
			assert(Date.now() < deadline, 'Timed out waiting for the Golden graph');
			await delay(50);
		}
	}
	const gain = await waitFor(async () => remote(await graph(), 'f', '/Mixer/Gain'));
	await edit({
		kind: 'Applications',
		edit: { kind: 'SetFile', application: group, executable: 'Group Fixture.exe' }
	});
	const projected = await graph();
	assert.equal(gain.data.kind, 'parameter');
	assert.deepEqual(gain.data.param.value, { Float: 0.5 });
	assert.equal(remote(projected, 'f', '/Mixer/Meter').data.param.read_only, true);
	assert.equal(remote(projected, '[s]', '/Mixer/Custom').data.param.read_only, true);
	assert.equal(remote(projected, 'I', '/AppControl/reloadState').data.param.read_only, true);
	const write = (node, value) =>
		invoke({ kind: 'setParam', node: node.node_id, value, behaviour: 'Append' });
	await write(gain, { Float: 0.625 });
	await waitForPacket(({ path, args }) => path === '/Mixer/Gain' && args[0] === 0.625);
	await write(gain, { Float: 0.5 });
	await waitForPacket(({ path, args }) => path === '/Mixer/Gain' && args[0] === 0.5);

	browser = await chromium.launch({ headless: true });
	const page = await browser.newPage({ viewport: { width: 1600, height: 1100 } });
	page.setDefaultTimeout(10000);
	const errors = [];
	page.on('pageerror', (error) => errors.push(String(error)));
	await page.goto(host.base);
	await page
		.getByRole('tab')
		.filter({ hasText: /^Medias$/ })
		.click();
	const manager = page.locator('section[data-panel-id="media-manager"]');
	await manager.getByRole('button', { name: 'OSCQuery Matrix', exact: true }).click();
	const matrixTab = page.getByRole('tab').filter({ hasText: /^Matrix(?::|$)/ });
	const inspector = page.locator('.inspector[data-panel-id="inspector"]');
	await matrixTab.click();
	const columnHeader = page.locator(`[data-column-id="${column}"]`);
	const groupHeader = page.locator(`[data-column-group-id="${group}"]`);
	const connected = (scope) => scope.getByRole('img', { name: 'OSCQuery connected', exact: true });
	await connected(columnHeader).waitFor();
	await groupHeader.getByRole('button', { name: 'Scope Group', exact: true }).click();
	const groupApp = inspector.locator(`.node-inspector[data-node-id="${groupControl.node_id}"]`);
	const parameterRow = (scope, node) =>
		scope.locator(`.parameter-inspector[data-node-id="${node.node_id}"]`);
	const groupParameter = (name) =>
		parameterRow(groupApp, child(groupOsc, `parameters/oscquery/${name}`));
	const groupMode = groupParameter('oscquery_mode').locator('select');
	const groupPort = groupParameter('oscquery_port').locator('input.number-field');
	const groupSelect = groupParameter('oscquery_server').locator('select');
	const checked = (scope) => scope.getByRole('checkbox');
	const groupConnected = checked(groupParameter('oscquery_connected'));
	await groupMode.waitFor();
	assert.equal(await groupMode.inputValue(), 'Auto');
	assert.equal(await groupPort.isEditable(), false);
	const selectedServerLabel = () => groupSelect.locator('option:checked').textContent();
	await waitFor(async () => (await selectedServerLabel()) === '<Group Fixture>');
	assert.equal(await groupSelect.isDisabled(), true);
	await edit({
		kind: 'Applications',
		edit: { kind: 'SetFile', application: group, executable: null }
	});
	await groupSelect.waitFor({ state: 'hidden' });
	await edit({
		kind: 'Applications',
		edit: { kind: 'SetFile', application: group, executable: 'Group Player.exe' }
	});
	await waitFor(async () => (await selectedServerLabel()) === '<Group Player>');
	assert.equal(await groupConnected.isDisabled(), true);
	assert.equal(await groupConnected.isChecked(), false);
	await groupMode.selectOption('Service');
	await groupHeader.getByRole('img', { name: 'OSCQuery not connected', exact: true }).waitFor();
	assert.equal(await groupHeader.getByRole('img', { name: 'OSCQuery unavailable' }).count(), 0);
	assert.equal(await groupPort.isEditable(), false);
	await waitFor(() => groupSelect.isEnabled());
	await waitFor(async () => (await selectedServerLabel()) === 'Choose a server');
	groupServer = createServer((request, response) => {
		response.setHeader('Content-Type', 'application/json');
		response.end(
			JSON.stringify(
				request.url === '/?HOST_INFO' ? { NAME: 'Group Fixture' } : { FULL_PATH: '/', CONTENTS: {} }
			)
		);
	});
	groupServer.listen(0, '127.0.0.1');
	await once(groupServer, 'listening');
	await groupMode.selectOption('LocalPort');
	await waitFor(() => groupPort.isEditable());
	assert.equal(await groupSelect.isDisabled(), true);
	await groupPort.fill(String(groupServer.address().port));
	await groupPort.press('Enter');
	await connected(groupHeader).waitFor();
	await connected(groupApp).waitFor();
	assert.equal(await groupConnected.isChecked(), true);
	assert.equal(await groupConnected.isDisabled(), true);

	await page.getByRole('tab').first().click();
	await manager.locator('input[placeholder]').first().fill(owner.meta.label);
	await manager
		.locator(`[data-tree-node-id="${owner.node_id}"]`)
		.getByRole('button', { name: owner.meta.label, exact: true })
		.click();
	const app = inspector.locator(`.node-inspector[data-node-id="${control.node_id}"]`);
	await connected(app).waitFor();
	const add = app
		.locator('.node-add-button-wrapper')
		.first()
		.getByRole('button', { name: 'Add child item' });
	await add.click();
	const action = await waitFor(async () =>
		(await graph()).find((node) => node.node_type === parameterControlType)
	);
	const parameter = (nodes, action, name) => {
		const group = nodes.find(
			(node) => action.children.includes(node.node_id) && node.decl_id === 'parameters'
		);
		return nodes.find(
			(node) => group.children.includes(node.node_id) && node.decl_id === `parameters/${name}`
		);
	};
	const fields = await graph();
	const appField = parameter(fields, action, 'target_app');
	const target = parameter(fields, action, 'target_parameter');
	const row = app.locator(`.node-inspector[data-node-id="${action.node_id}"]`);
	const targetPicker = row.locator(
		`.parameter-inspector[data-node-id="${target.node_id}"] .picker-trigger`
	);
	for (const title of [app.locator('.node-title').first(), row.locator('.node-title').first()]) {
		if ((await title.getAttribute('aria-checked')) === 'false') await title.press('Enter');
	}
	await targetPicker.waitFor({ state: 'hidden' });
	const appSelect = row.locator(`.parameter-inspector[data-node-id="${appField.node_id}"] select`);
	await appSelect.waitFor({ state: 'visible' });
	assert.equal(await row.getByText('Control Parameters', { exact: true }).count(), 0);
	await appSelect
		.getByRole('option', { name: 'Scope Group', exact: true })
		.waitFor({ state: 'attached' });
	assert.deepEqual(await appSelect.locator('option').allTextContents(), [
		'Choose an app',
		'OSCQuery Column',
		'Scope Group'
	]);
	await appSelect.selectOption(control.uuid);
	await waitFor(
		async () =>
			parameter(await graph(), action, 'target_parameter').data.param.constraints?.reference?.root
				?.Uuid === remoteRoot.uuid
	);
	const choices = await post('/api/ui/reference-targets', { param: target.node_id });
	assert(choices.allowed_targets?.includes(gain.node_id), JSON.stringify(choices));
	assert(!choices.allowed_targets.includes(remote(projected, 'f', '/Mixer/Meter').node_id));
	await targetPicker.press('Enter');
	const picker = page.getByRole('dialog', { name: 'Select reference target' });
	await picker.getByRole('treeitem', { name: 'Remote Parameters', exact: true }).waitFor();
	await picker.getByRole('treeitem', { name: 'Mixer', exact: true }).waitFor();
	assert.equal(await picker.getByRole('treeitem', { name: 'App control', exact: true }).count(), 0);
	await picker.getByRole('searchbox').fill('Meter');
	await picker
		.getByText('No matching nodes', { exact: false })
		.waitFor({ timeout: 2500 })
		.catch(() => {});
	assert.equal(await picker.getByRole('button', { name: 'Meter', exact: true }).count(), 0);
	await picker.getByRole('searchbox').fill('Gain');
	for (const name of ['Remote Parameters', 'Mixer']) {
		const ancestor = picker.getByRole('treeitem', { name, exact: true });
		if ((await ancestor.getAttribute('aria-expanded')) === 'false')
			await ancestor.press('ArrowRight');
	}
	await picker.getByRole('treeitem', { name: 'Gain', exact: true }).press('Enter');
	await picker.getByRole('button', { name: 'Select', exact: true }).click();
	await waitFor(
		async () =>
			(await graph()).find((node) => node.uuid === target.uuid)?.data.param.value.Reference
				?.uuid === gain.uuid
	);
	const listens = (path) =>
		streaming.commands.some((entry) => entry.command === 'LISTEN' && entry.path === path);
	await waitFor(() => listens('/Mixer/Gain') && listens('/AppControl/currentState'));
	assert.equal(listens('/Mixer/Meter'), false);
	const projectedValue = async (uuid) =>
		(await graph()).find((node) => node.uuid === uuid)?.data.param.value;
	const verifyFeedback = async (path, tags, args, uuid, matches) => {
		const outbound = packets.length;
		streaming.send(path, tags, args);
		await waitFor(async () => matches(await projectedValue(uuid)));
		assert.equal(
			packets.slice(outbound).some((packet) => packet.path === path),
			false
		);
	};
	const appState = remote(projected, 's', '/AppControl/currentState').uuid;
	await verifyFeedback(
		'/AppControl/currentState',
		's',
		['Unity'],
		appState,
		(value) => value?.Str === 'Unity'
	);
	await verifyFeedback('/Mixer/Gain', 'f', [0.375], gain.uuid, (value) => value?.Float === 0.375);
	await verifyFeedback('/Mixer/Gain', 'f', [0.5], gain.uuid, (value) => value?.Float === 0.5);
	await write(parameter(await graph(), action, 'operation'), { Enum: 'Animate' });
	const actionFields = await graph();
	await write(parameter(actionFields, action, 'float_value'), { Float: 0.75 });
	await write(parameter(actionFields, action, 'duration'), { Float: 400 });
	await write(parameter(actionFields, action, 'easing'), { Enum: 'EaseOut' });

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
	const animate = async (owner, name, tags, values, duration) => {
		const nodes = await graph();
		const point = nodes.find(
			(node) =>
				node.decl_id === `oscquery:${tags}:/Mixer/${name}` &&
				(owner === column
					? node.uuid === remote(projected, tags, '/Mixer/' + name).uuid
					: node.uuid !== remote(projected, tags, '/Mixer/' + name).uuid)
		);
		assert(point, name);
		await createParameterControl(invoke, nodes, owner);
		const updated = await graph();
		const ownerNode = updated.find((node) => node.uuid === owner);
		const app = updated.find(
			(node) => ownerNode.children.includes(node.node_id) && node.decl_id === 'app_control'
		);
		const row = updated
			.filter(
				(node) => app.children.includes(node.node_id) && node.node_type === parameterControlType
			)
			.at(-1);
		const appField = parameter(updated, row, 'target_app');
		const appUuid = owner === column ? control.uuid : cellControl.uuid;
		await waitFor(async () => {
			const ack = await post('/api/ui/intent', {
				kind: 'setParam',
				node: appField.node_id,
				value: { Enum: appUuid },
				behaviour: 'Append'
			});
			return ack.success;
		});
		await write(parameter(updated, row, 'target_parameter'), { Reference: { uuid: point.uuid } });
		await write(parameter(await graph(), row, 'operation'), { Enum: 'Animate' });
		const fields = await graph();
		await write(
			parameter(fields, row, tags === 'ff' ? 'vec2_value' : 'float_value'),
			tags === 'ff' ? { Vec2: values } : { Float: values[0] }
		);
		await write(parameter(fields, row, 'duration'), { Float: duration });
		return row;
	};
	await waitFor(
		async () =>
			(await graph()).filter((node) => node.decl_id === 'oscquery:ff:/Mixer/Point').length === 2
	);
	await animate(column, 'Point', 'ff', [1, 0], 1800);
	await animate(column, 'NoSample', 'f', [0.5], 250);
	await animate(column, 'Scale', 'f', [2], 250);
	const rejected = await animate(column, 'RejectScale', 'f', [12], 250);
	await animate(cell, 'Point', 'ff', [0, 1], 400);
	const launchAt = packets.length;
	await matrix({ kind: 'LaunchColumn', mode: 'Cut', column });
	await waitForPacket(
		({ path, args }) => path === '/AppControl/currentState' && args[0] === 'OSCQuery Column'
	);
	await waitForPacket(
		({ path, args }) => path === '/AppControl/currentStateWeight' && args[0] === 1
	);
	await waitForPacket(({ path, args }) => path === '/AppControl/status' && args[0] === 'idle');
	const first = await waitForPacket(
		({ path, args }) => path === '/Mixer/Gain' && args[0] === 0.5,
		launchAt
	);
	const last = await waitForPacket(({ path, args }) => path === '/Mixer/Gain' && args[0] === 0.75);
	await waitFor(async () => (await projectedValue(gain.uuid))?.Float === 0.75);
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
	assert.equal(packets.filter(({ path }) => path === '/Mixer/NoSample').length, 0);
	const scaleStart = await waitForPacket(({ path }) => path === '/Mixer/Scale', launchAt);
	assert.equal(scaleStart.args[0], Math.fround(0.1));
	await waitForPacket(({ path, args }) => path === '/Mixer/Scale' && args[0] === 2, launchAt);
	const endpointWarning = await waitFor(
		async () =>
			(await graph())
				.find((node) => node.uuid === rejected.uuid)
				?.meta.presentation?.warnings?.find(({ message }) => message.includes('Animation end'))
				?.message
	);
	assert.match(endpointWarning, /\/Mixer\/RejectScale.*12.*0\.1.*10/);
	assert.equal(
		packets.some(({ path }) => path === '/Mixer/RejectScale'),
		false
	);

	await matrix({ kind: 'LaunchColumn', mode: 'Cut', column });
	await waitForPacket(({ path }) => path === '/AppControl/reloadState');
	assert.equal(streaming.clientCount(), 1);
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
	await waitFor(async () => (await projectedValue(appState))?.Str === '');

	root.CONTENTS.Mixer.CONTENTS.Fresh = { TYPE: 's', ACCESS: 3, VALUE: ['new'] };
	root.CONTENTS.Mixer.CONTENTS.Gain.VALUE = [0.25];
	const refreshAt = packets.length;
	const current = await graph();
	await write(
		current.find(
			(node) =>
				folder.children.includes(node.node_id) &&
				node.decl_id === 'parameters/oscquery/oscquery_refresh'
		),
		{ Trigger: [] }
	);
	await waitFor(async () => remote(await graph(), 's', '/Mixer/Fresh'));
	assert.equal(
		(await graph()).find((node) => node.uuid === gain.uuid).data.param.value.Float,
		0.25
	);
	assert.equal(
		packets.slice(refreshAt).some(({ path, args }) => path === '/Mixer/Gain' && args[0] === 0.25),
		false
	);
	await closeServer();
	await columnHeader.getByRole('img', { name: 'OSCQuery not connected', exact: true }).waitFor();
	await app.getByRole('img', { name: 'OSCQuery not connected', exact: true }).waitFor();
	assert.equal(await columnHeader.getByRole('img', { name: 'OSCQuery unavailable' }).count(), 0);
	assert.equal(await app.getByRole('img', { name: 'OSCQuery unavailable' }).count(), 0);
	assert.equal(
		await checked(
			parameterRow(app, child(folder, 'parameters/oscquery/oscquery_connected'))
		).isChecked(),
		false
	);
	assert.equal(await connected(groupHeader).isVisible(), true);
	root = {
		CONTENTS: {
			Reconnected: { TYPE: 'i', ACCESS: 3, VALUE: [1] },
			AppControl: { CONTENTS: { currentState: { TYPE: 's', ACCESS: 3, VALUE: [''] } } }
		}
	};
	server = await startServer(port);
	await waitFor(async () => remote(await graph(), 'i', '/Reconnected'));
	await connected(columnHeader).waitFor();
	await connected(app).waitFor();
	const reconnected = await graph();
	await waitFor(() => listens('/AppControl/currentState'));
	await verifyFeedback(
		'/AppControl/currentState',
		's',
		['Unity restarted'],
		remote(reconnected, 's', '/AppControl/currentState').uuid,
		(value) => value?.Str === 'Unity restarted'
	);
	assert.equal(
		reconnected.some((node) => node.uuid === gain.uuid),
		false
	);
	assert.equal(
		reconnected.find((node) => node.uuid === target.uuid).data.param.value.Reference.uuid,
		gain.uuid
	);
	assert(requests.filter((url) => url === '/').length >= 3);
	assert.deepEqual(errors, []);
	console.log(
		'OSCQuery discovery, authoring, playback packets, bidirectional feedback and reconnect passed'
	);
} catch (cause) {
	throw new Error(`OSCQuery fixture failed\n${host.log()}`, { cause });
} finally {
	await browser?.close();
	await closeServer();
	if (groupServer) await new Promise((resolve) => groupServer.close(resolve));
	await new Promise((resolve) => udp.close(resolve));
	await host.close();
}
