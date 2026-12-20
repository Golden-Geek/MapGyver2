// Compare one saved project across the ordinary MapGyver command entry points.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { cp, mkdir, readFile, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openInitialScreenHeadless } from './initial-screen-host.mjs';
import { openNativeEditor } from '../browser/native-editor.mjs';
import { openProjectOutliner } from '../browser/project-outliner.mjs';

const [executable, verified, output] = process.argv.slice(2).map((arg) => path.resolve(arg));
assert(
	executable && verified && output,
	'Pass MapGyver, the verified extension-platform directory and a fresh output directory'
);
const hash = (bytes) => createHash('sha256').update(bytes).digest('hex');
const read = async (file) => JSON.parse(await readFile(file, 'utf8'));
const save = (file, data) => writeFile(file, JSON.stringify(data, null, 2) + '\n');
const verification = await read(path.join(verified, 'verification.json'));
assert.equal(verification.result, 'pass');
assert.equal(hash(await readFile(executable)), verification.binaries.mapgyver);
const profile = path.join(verified, 'profile-first');
const approvals = await read(path.join(profile, 'profile.json'));
for (const item of [verification.publisher, verification.consumer]) {
	assert.equal(approvals.confirmed[item.package], item.digest);
	assert.equal(
		hash(await readFile(path.join(profile, 'content', item.digest + '.golden-extension'))),
		item.digest
	);
}
await mkdir(output);
const project = path.join(output, 'start.mapgyver');
const type = 'studio.cue-controller:cue-state';
const command = 'studio.cue-controller:advance';
const namespace = 'golden.extension-command';
const scriptSource = `function advance(requestId, target) {
	if (!gc.invokeAppOperation(requestId, 'golden.extension-command', 'invoke', {
		id: 'studio.cue-controller:advance', target
	})) throw new Error('Advance Cue was not admitted');
}
function onAppOperationResult(reply) {
	gc.emit('cue-receipt', reply);
}`;

async function withHost(name, desktop, exercise) {
	const root = path.join(output, name);
	const appDataDirectory = path.join(root, 'data');
	const extensions = path.join(appDataDirectory, 'MapGyver', 'extensions');
	await mkdir(path.dirname(extensions), { recursive: true });
	await cp(profile, extensions, { recursive: true });
	const environment = {
		MAPGYVER_AUTOMATION_DISABLE_DISPLAY_OUTPUTS: '1',
		LOCALAPPDATA: path.join(root, 'local')
	};
	const host = desktop
		? await openNativeEditor({ executable, environment, appDataDirectory, watchdogMs: 90000 })
		: await openInitialScreenHeadless(root, { executable, environment });
	try {
		let token;
		async function request(route, body) {
			const response = await fetch(host.base + '/api/ui/' + route, {
				method: body === undefined ? 'GET' : 'POST',
				headers: {
					'Content-Type': 'application/json',
					...(token && { Authorization: 'Bearer ' + token })
				},
				body: JSON.stringify(body),
				signal: AbortSignal.timeout(10000)
			});
			const text = await response.text();
			assert(response.ok, route + ' ' + response.status + ' ' + text);
			return JSON.parse(text);
		}
		const session = await request('session', {});
		token = session.token;
		const snapshot = () => request('snapshot', { scope: 'wholeGraph' });
		const edit = async (intent) => {
			const ack = await request('intent', intent);
			assert(ack.success, JSON.stringify(ack));
			return ack.result?.value;
		};
		const catalog = await request('extension-commands');
		assert(catalog.some((entry) => entry.id === command && entry.targetAuthoredType === type));
		const result = await exercise({ root, host, request, snapshot, edit });
		assert.deepEqual(await read(path.join(extensions, 'profile.json')), approvals);
		return result;
	} catch (error) {
		if (host.page)
			await host.page.screenshot({ path: path.join(root, 'failure.png') }).catch(() => {});
		throw error;
	} finally {
		await host.close();
		await writeFile(path.join(root, 'host.log'), host.log());
	}
}

function field(snapshot, item, id) {
	const node = snapshot.nodes.find(
		(node) => item.children.includes(node.node_id) && node.decl_id === id
	);
	assert(node, 'Missing ' + id + ' on ' + item.meta.label);
	return node;
}

async function prepare({ root, request, snapshot, edit }) {
	const media = (payload) =>
		edit({ kind: 'invokeAppOperation', namespace: 'mapgyver.media', operation: 'edit', payload });
	const blueprint = 'blueprint::extensions::authored::' + type;
	const parent = (await snapshot()).nodes.find((node) =>
		node.creatable_user_items?.some((entry) => entry.node_type === blueprint)
	);
	for (const label of ['Live cue', 'Locked cue']) {
		await edit({ kind: 'createUserItem', parent: parent.node_id, node_type: blueprint, label });
	}
	const { script } = await media({ kind: 'CreateScript', label: 'Decision driver' });
	const driver = (await snapshot()).nodes.find((node) => node.uuid === script);
	assert(
		(
			await request('script-config', {
				node: driver.node_id,
				config: { source: { kind: 'inline', text: scriptSource } },
				force_reload: true
			})
		).ok
	);
	const { reference } = await media({
		kind: 'CreateMedia',
		media_kind: 'Matrix',
		label: 'Reference target'
	});
	const { command: unload } = await media({
		kind: 'CreateCommand',
		command_kind: 'UnloadMatrix',
		label: 'Linked command'
	});
	const graph = await snapshot();
	const link = graph.nodes.find((node) => node.uuid === unload);
	const fields = await request('snapshot', {
		scope: { subtree: { root: link.node_id, max_depth: 2 } }
	});
	const param = fields.nodes.find((node) => node.decl_id === 'parameters/media');
	await edit({
		kind: 'setParam',
		node: param.node_id,
		value: { Reference: { uuid: reference.media } },
		behaviour: 'Append'
	});
	const original = path.join(root, 'authored.mapgyver');
	assert((await request('project-save', { path: original })).ok);
	const file = await read(original);
	// Inject the negative case in the saved test input. The public editor cannot
	// change a package-owned parameter to read-only during a session.
	const locked = file.root.children.find((item) => item.meta?.label === 'Locked cue');
	const witness = locked.children.find((item) => item.meta.decl_id === 'witness');
	witness.data.read_only = true;
	await save(project, file);
	return {
		driver: script,
		reference: reference.media,
		command: unload,
		live: graph.nodes.find((node) => node.meta.label === 'Live cue').uuid,
		locked: locked.uuid
	};
}

const seed = await withHost('seed', false, prepare);
await save(path.join(output, 'seed.json'), seed);

const input = await read(project);
const projectDigest = hash(await readFile(project));
const saved = new Set();
function indexSaved(node) {
	assert(!saved.has(node.uuid));
	saved.add(node.uuid);
	for (const child of node.children ?? []) indexSaved(child);
}
indexSaved(input.root);
const nodeByUuid = (snapshot, uuid) => {
	const node = snapshot.nodes.find((node) => node.uuid === uuid);
	assert(node, 'Missing ' + uuid);
	return node;
};

// Preserve every persisted UUID. Generated children get a unique structural
// address based on parent, declaration and occurrence in visual order.
function normalize(snapshot, root) {
	const runtime = new Map(snapshot.nodes.map((node) => [node.node_id, node]));
	const identities = new Map();
	const addresses = new Set();
	const ordered = [];
	function visit(node, address) {
		const key = saved.has(node.uuid) ? node.uuid : address;
		assert(!identities.has(node.uuid) && !addresses.has(key), 'Non-bijective node mapping');
		identities.set(node.uuid, key);
		addresses.add(key);
		ordered.push(node);
		const counts = new Map();
		for (const id of node.children ?? []) {
			const child = runtime.get(id);
			const index = counts.get(child.decl_id) ?? 0;
			counts.set(child.decl_id, index + 1);
			visit(child, key + '/' + encodeURIComponent(child.decl_id) + '#' + index);
		}
	}
	visit(nodeByUuid(snapshot, input.root.uuid), 'root');
	assert.equal(identities.size, snapshot.nodes.length);
	assert.equal(runtime.size, snapshot.nodes.length);
	for (const id of saved) assert.equal(identities.get(id), id);
	const graph = ordered.map((node) => {
		const { uuid, node_type, authored_type, decl_id, user_role, meta, data } = node;
		const value = structuredClone(data.param?.value);
		// This local preference is the absolute directory of the isolated host.
		// Validate the full path before representing each profile by the same name.
		if (identities.get(uuid).endsWith('/preferences#0/save_and_load#0/data_folder#0')) {
			assert.equal(value.File, path.join(root, 'data', 'MapGyver'));
			value.File = '<profile>';
		}
		const ref = value?.Reference;
		if (ref && ref.uuid !== '00000000-0000-0000-0000-000000000000') {
			assert(identities.has(ref.uuid), 'Unresolved reference ' + ref.uuid);
			ref.uuid = identities.get(ref.uuid);
		}
		return {
			key: identities.get(uuid),
			node_type,
			authored_type,
			decl_id,
			user_role,
			label: meta.label,
			enabled: meta.enabled,
			readOnly: data.param?.read_only ?? false,
			value,
			children: (node.children ?? []).map((id) => identities.get(runtime.get(id).uuid))
		};
	});
	const mapping = ordered.map(({ node_id, uuid }) => ({
		node_id,
		uuid,
		key: identities.get(uuid)
	}));
	return { graph, mapping };
}

async function eventsSince(request, before) {
	const replay = await request('replay', {
		scope: 'wholeGraph',
		from: { project_generation: before.project_generation, at: before.at }
	});
	return replay.batch.events;
}

async function scriptCall({ request, edit }, before, target, requestId) {
	const driver = nodeByUuid(before, seed.driver);
	await edit({
		kind: 'sendNodeEvent',
		node: driver.node_id,
		topic: 'advance',
		payload: { callback: 'advance', args: [requestId, target] }
	});
	const deadline = Date.now() + 6000;
	while (Date.now() < deadline) {
		const event = (await eventsSince(request, before)).find(
			(candidate) =>
				candidate.topic === 'cue-receipt' &&
				candidate.origin === driver.node_id &&
				candidate.payload.request_id === requestId
		);
		if (!event) {
			await delay(15);
			continue;
		}
		const reply = event.payload;
		if (reply.status === 'applied') return { success: true, result: { value: reply.value }, reply };
		assert.equal(reply.status, 'rejected');
		// Golden scripts receive Diagnostic's Display form in the rejection envelope.
		const match = /^([A-Z][a-zA-Z]+): (.*)$/s.exec(reply.message);
		assert(match, reply.message);
		return {
			success: false,
			error_code: match[1].replace(/([a-z])([A-Z])/g, '$1_$2').toLowerCase(),
			error_message: match[2],
			reply
		};
	}
	assert.fail('Missing script receipt ' + requestId);
}

async function exercise(client, surface) {
	const { request, snapshot, root, host } = client;
	if (host.page) {
		await host.page
			.getByRole('tab')
			.filter({ hasText: /^Medias$/ })
			.waitFor();
		const webview = await host.page.evaluate(() => ({
			origin: location.origin,
			title: document.title,
			visible: document.visibilityState
		}));
		assert.equal(webview.origin, host.base);
		assert.equal(webview.visible, 'visible');
		await save(path.join(root, 'webview.json'), webview);
	}
	assert.equal(hash(await readFile(project)), projectDigest);
	assert.equal((await request('project-load', { path: project })).path, project);
	const first = await snapshot();
	const identity = normalize(first, root);
	await save(path.join(root, 'mapping.json'), identity.mapping);
	await save(path.join(root, 'graph.json'), identity.graph);
	const live = nodeByUuid(first, seed.live);
	const locked = nodeByUuid(first, seed.locked);
	assert.equal(live.authored_type, type);
	assert.equal(locked.authored_type, type);
	assert.equal(field(first, locked, 'witness').data.param.read_only, true);
	assert.equal(first.history.undo_len, 0);
	const mediaLink = first.nodes.find(
		(node) =>
			node.decl_id === 'parameters/media' && node.data.param.value.Reference.uuid === seed.reference
	);
	assert(
		mediaLink &&
			nodeByUuid(first, seed.command).children.some((id) =>
				first.nodes.find((node) => node.node_id === id).children?.includes(mediaLink.node_id)
			)
	);
	const value = field(first, live, 'value');
	const witness = field(first, live, 'witness');
	assert.deepEqual(
		[value.data.param.value, witness.data.param.value],
		[{ Float: 3 }, { Float: 0 }]
	);
	const steps = [];
	const receipts = [];
	const changes = (events) =>
		events
			.filter((event) => event.kind === 'paramChanged')
			.map((event) => ({
				param: identity.mapping.find((entry) => entry.node_id === event.param).key,
				from: event.old_value,
				to: event.new_value
			}));
	const invoke = surface === 'toolbar' ? await toolbarDriver(host.page) : null;
	let previous = first;
	for (const [action, target] of [
		['read-only', locked],
		['advance', live],
		['last-field', live],
		['undo'],
		['redo'],
		['undo'],
		['redo']
	]) {
		const before = previous;
		const intent = target
			? {
					kind: 'invokeAppOperation',
					namespace,
					operation: 'invoke',
					payload: { id: command, target: target.uuid }
				}
			: { kind: action };
		const ack = invoke
			? await invoke(intent, target)
			: target && surface === 'script'
				? await scriptCall(client, before, target.uuid, action)
				: await request('intent', intent);
		receipts.push({ action, intent, ack });
		await save(path.join(root, 'receipts.json'), receipts);
		const after = await snapshot();
		assert.equal(after.project_generation, first.project_generation);
		const events = await eventsSince(request, before);
		await save(path.join(root, steps.length + '-' + action + '.json'), events);
		assert.equal(
			events.filter((event) => event.topic === 'cue-receipt').length,
			Number(Boolean(target) && surface === 'script')
		);
		assert(!events.some((event) => event.kind === 'graphTransaction'));
		const changed = changes(events);
		const rejected = action === 'read-only' || action === 'last-field';
		const advanced = ['advance', 'last-field', 'redo'].includes(action);
		assert.equal(ack.success, !rejected, JSON.stringify(ack));
		if (rejected) {
			assert.equal(ack.error_code, 'rejected');
			assert.match(
				ack.error_message,
				action === 'read-only' ? /parameter is read-only/ : /value 12 is higher than max 10/
			);
			assert.deepEqual(after.history, before.history);
		}
		if (action === 'advance') {
			assert.deepEqual(ack.result.value, {
				implementation: 'studio.cue-controller:advance-provider',
				requested: null,
				status: 'default',
				output: { value: { Float: 7 }, witness: { Float: 1 } }
			});
		}
		if (ack.history) assert.deepEqual(ack.history, after.history);
		assert.equal(after.history.undo_len, Number(advanced));
		assert.equal(after.history.redo_len, Number(action === 'undo'));
		assert.equal(changed.length, rejected ? 0 : 2);
		const expectedGraph = structuredClone(identity.graph);
		for (const [param, finalValue] of [
			[value, 7],
			[witness, 1]
		]) {
			const row = expectedGraph.find((item) => item.key === param.uuid);
			const initial = row.value;
			const final = { Float: finalValue };
			if (advanced) row.value = final;
			if (!rejected)
				assert.deepEqual(
					changed.find((event) => event.param === param.uuid),
					{
						param: param.uuid,
						from: advanced ? initial : final,
						to: advanced ? final : initial
					}
				);
		}
		const current = normalize(after, root);
		assert.deepEqual(current.mapping, identity.mapping);
		assert.deepEqual(current.graph, expectedGraph);
		steps.push({
			action,
			success: ack.success,
			code: ack.error_code,
			result: ack.result?.value,
			undoDelta: after.history.undo_len - before.history.undo_len,
			redoDelta: after.history.redo_len - before.history.redo_len,
			eventCount: changed.length,
			changed,
			graph: hash(JSON.stringify(current.graph))
		});
		previous = after;
	}
	const wholeRun = changes(await eventsSince(request, first));
	assert.deepEqual(
		wholeRun,
		steps.flatMap((step) => step.changed)
	);
	await save(path.join(root, 'trace.json'), steps);
	return { graph: identity.graph, steps };
}

// Listen on the already connected WebView socket. Only the workbench sends
// these intents, including the two deliberately rejected button clicks.
async function toolbarDriver(page) {
	const inspector = await page.context().newCDPSession(page);
	const pending = new Map();
	const receipts = [];
	inspector.on('Network.webSocketFrameSent', ({ requestId, response }) => {
		if (response.opcode !== 1) return;
		const frame = JSON.parse(response.payloadData);
		if (
			frame.kind === 'intent' &&
			(frame.intent.namespace === namespace || ['undo', 'redo'].includes(frame.intent.kind))
		) {
			pending.set(requestId + ':' + frame.request_id, frame.intent);
		}
	});
	inspector.on('Network.webSocketFrameReceived', ({ requestId, response }) => {
		if (response.opcode !== 1) return;
		const { kind, update } = JSON.parse(response.payloadData);
		if (kind !== 'control' || !update.acknowledgement) return;
		const key = requestId + ':' + update.request_id;
		if (pending.has(key)) {
			receipts.push({ intent: pending.get(key), ack: update.acknowledgement });
			pending.delete(key);
		}
	});
	await inspector.send('Network.enable');
	const select = await openProjectOutliner(page);
	const button = page
		.getByRole('group', { name: 'Extension commands' })
		.getByRole('button', { name: 'Advance Cue' });
	return async (intent, target) => {
		if (target) {
			await (await select(target.meta.label)).click();
			await button.click();
		} else {
			const title = intent.kind === 'undo' ? 'Ctrl/Cmd+Z' : 'Ctrl/Cmd+Shift+Z or Ctrl+Y';
			await page.getByTitle(title, { exact: true }).click();
		}
		const deadline = Date.now() + 6000;
		while (!receipts.length && Date.now() < deadline) await delay(15);
		assert.equal(
			receipts.length,
			1,
			'Expected one native command receipt for ' + JSON.stringify(intent)
		);
		const actual = receipts.shift();
		assert.deepEqual(actual.intent, intent);
		return actual.ack;
	};
}

const cases = [
	['headless-automation', false, 'http'],
	['headless-script', false, 'script'],
	['desktop-toolbar', true, 'toolbar'],
	['desktop-script', true, 'script']
];
let baseline;
for (const [name, desktop, surface] of cases) {
	console.log('Running ' + name);
	const result = await withHost(name, desktop, (client) => exercise(client, surface));
	baseline ??= result;
	assert.deepEqual(result, baseline, name);
}
const result = {
	result: 'pass',
	binary: verification.binaries.mapgyver,
	project: projectDigest,
	approvals: hash(await readFile(path.join(profile, 'profile.json'))),
	lanes: cases.map(([name]) => name),
	nodes: baseline.graph.length,
	savedIdentities: saved.size,
	resolvedReferences: baseline.graph.filter(
		(entry) => entry.value?.Reference?.relative_path_from_root
	).length,
	trace: baseline.steps
};
await save(path.join(output, 'verification.json'), result);
console.log(JSON.stringify(result));
