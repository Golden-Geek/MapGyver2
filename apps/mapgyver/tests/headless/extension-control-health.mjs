import assert from 'node:assert/strict';
import { once } from 'node:events';
import { access, rename, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';

const [base, directory] = process.argv.slice(2);
assert(base && directory, 'Pass the local test host and the evidence directory.');
let token;
let socket;
let sequence = 0;
const pending = new Map();
const events = [];
const stats = [];
const issues = [];

async function post(route, payload) {
	const response = await fetch(`${base}/api/ui/${route}`, {
		method: 'POST',
		headers: { 'content-type': 'application/json', ...(token && { authorization: `Bearer ${token}` }) },
		body: JSON.stringify(payload),
		signal: AbortSignal.timeout(6000)
	});
	if (!response.ok) assert.fail(`${route} ${response.status} ${await response.text()}`);
	return response.json();
}

async function edit(intent) {
	const reply = await post('intent', intent);
	assert(reply.success, JSON.stringify(reply));
	return reply;
}

const media = async (payload) => (await edit({
	kind: 'invokeAppOperation', namespace: 'mapgyver.media', operation: 'edit', payload
})).result.value;
const graph = () => post('snapshot', { scope: 'wholeGraph' });
const node = (graph, uuid) => graph.nodes.find((entry) => entry.uuid === uuid);
const field = (graph, owner, id) => {
	const value = graph.nodes.find((entry) => owner.children.includes(entry.node_id) && entry.decl_id === id);
	assert(value, `Missing ${id} under ${owner.meta.label}`);
	return value;
};
const set = (field, value) => ({ kind: 'setParam', node: field.node_id, value, behaviour: 'Append' });

async function save(name, value) {
	const destination = path.join(directory, name + '.json');
	const temporary = destination + '.tmp';
	await writeFile(temporary, JSON.stringify(value, null, 2) + '\n');
	await rename(temporary, destination);
}

async function until(observe, description, timeout = 6000) {
	const deadline = performance.now() + timeout;
	do {
		const value = await observe();
		if (value) return value;
		await delay(4);
	} while (performance.now() < deadline);
	assert.fail(description);
}

function move(intent) {
	const request_id = `gesture-${++sequence}`;
	const started = performance.now();
	return new Promise((resolve, reject) => {
		const timeout = setTimeout(() => {
			pending.delete(request_id);
			reject(new Error(`No acknowledgement for ${request_id}`));
		}, 2500);
		pending.set(request_id, (acknowledgement) => {
			clearTimeout(timeout);
			resolve({ acknowledgement, ms: performance.now() - started, request_id });
		});
		socket.send(JSON.stringify({ kind: 'intent', request_id, intent, include_self_events: true }));
	});
}

async function gesture(intent) {
	const result = await move(intent);
	assert(result.acknowledgement.success, JSON.stringify(result.acknowledgement));
	return result;
}

function onMessage(message) {
	const frame = JSON.parse(message.data);
	if (frame.kind === 'control') {
		const { request_id, acknowledgement } = frame.update;
		if (acknowledgement && pending.has(request_id)) {
			pending.get(request_id)(acknowledgement);
			pending.delete(request_id);
		}
	}
	if (frame.kind === 'resyncRequired' || frame.kind === 'error') issues.push(frame);
	if (frame.kind !== 'delta') return;
	for (const { batch } of frame.deltas) {
		if (batch.runtime) stats.push(batch.runtime);
		events.push(...batch.events.filter(({ kind }) => kind === 'paramChanged'));
		if (batch.events.some(({ topic }) => topic === '__transport.resync_required')) issues.push(frame);
	}
}

async function prepare() {
	const blueprint = 'blueprint::extensions::authored::studio.cue-bank:cue-mark';
	const items = await graph();
	const parent = items.nodes.find((entry) => entry.creatable_user_items?.some((item) => item.node_type === blueprint));
	assert(parent, 'Cue Mark must be in the authored item catalog.');
	for (const label of ['Unrelated command', 'Gesture target']) {
		await edit({ kind: 'createUserItem', parent: parent.node_id, node_type: blueprint, label });
	}
	const source = (await media({ kind: 'CreateMedia', media_kind: 'SolidColor', label: 'Playback source' })).reference;
	const playing = (await media({ kind: 'CreateMedia', media_kind: 'Sequence', label: 'Playback sequence' })).reference;
	const scene = await graph();
	const cue = scene.nodes.find((entry) => entry.meta.label === 'Unrelated command');
	const target = scene.nodes.find((entry) => entry.meta.label === 'Gesture target');
	const timeline = field(scene, node(scene, playing.media), 'timeline');
	const position = field(scene, timeline, 'position_ms');
	await edit(set(field(scene, timeline, 'duration_ms'), { Float: 60000 }));
	await edit({ kind: 'createUserItem', parent: timeline.node_id, node_type: 'mapgyver.sequence.media_layer' });
	const layer = (await graph()).nodes.find((entry) => entry.node_type === 'mapgyver.sequence.media_layer');
	await media({ kind: 'DropSequenceSource', layer: layer.uuid, source: source.channel, start_ms: 0, copy: false });
	const block = (await graph()).nodes.find((entry) => entry.node_type === 'mapgyver.sequence.media_block');
	await media({
		kind: 'SetSequenceBlockTiming', block: block.uuid,
		start_ms: null, length_ms: 60000, offset_ms: null, fade_in_ms: null, fade_out_ms: null
	});
	await post('project-save', { path: path.join(directory, 'control-health.mapgyver') });
	return {
		cue, value: field(scene, target, 'value'), position, play: field(scene, timeline, 'play'),
		preview: { kind: 'Channel', reference: playing }
	};
}

const summary = (values) => {
	const sorted = [...values].sort((a, b) => a - b);
	const rank = (p) => sorted[Math.ceil(sorted.length * p) - 1];
	return { p50: rank(0.5), p95: rank(0.95), max: sorted.at(-1) };
};

async function measure(lane, index, { cue, value, position, preview }, previousPosition) {
	const before = await graph();
	const at = (data) => node(data, position.uuid).data.param.value.Float;
	assert(at(before) >= previousPosition, `Sequence restarted before ${lane}`);
	await save(`${lane}-ready`, { positionMs: at(before), preview });
	const go = path.join(directory, `${lane}-go.json`);
	await until(() => access(go).then(() => true, () => false), `${lane} did not start`);
	const start = performance.now();
	const command = await edit({
		kind: 'invokeAppOperation', namespace: 'golden.extension-command', operation: 'invoke',
		payload: { id: 'studio.cue-bank:mark', target: cue.uuid }
	});
	assert.equal(command.result.value.output.value.Float, 2 + 3 * (index + 1));
	const commandMs = performance.now() - start;
	const cursor = events.length;
	const samples = [];
	await gesture({ kind: 'beginEdit', client_edit_id: lane, label: 'Control health gesture' });
	for (let step = 1; step <= 18; step++) {
		const expected = index * 6 + step / 4;
		const result = await gesture(set(value, { Float: expected }));
		// Wait for the value-plane receipt before sending the next sample.
		// Normal latest-value coalescing therefore cannot hide a missing receipt.
		await until(() => events.slice(cursor).some((entry) =>
			entry.param === value.node_id && entry.new_value.Float === expected),
		`Missing gesture sample ${step}`, 250);
		samples.push({ expected, request: result.request_id, ms: result.ms });
	}
	await gesture({ kind: 'endEdit', client_edit_id: lane });
	const after = await graph();
	assert.equal(node(after, value.uuid).data.param.value.Float, samples.at(-1).expected);
	assert(at(after) > at(before), `Sequence playback stalled during ${lane}`);
	const delivered = events.slice(cursor).filter((entry) => entry.param === value.node_id);
	assert.deepEqual(delivered.map(({ new_value }) => new_value.Float), samples.map(({ expected }) => expected));
	const positionSamples = events.slice(cursor).filter((entry) => entry.param === position.node_id)
		.map(({ new_value }) => new_value.Float);
	assert(positionSamples.length >= 3 && positionSamples.every((value, i) => i === 0 || value > positionSamples[i - 1]),
		`Missing forward playback samples during ${lane}`);
	assert.deepEqual(issues, []);
	await save(`${lane}-done`, {
		commandMs, command: command.result.value, gestureMs: summary(samples.map(({ ms }) => ms)),
		gestureSamples: samples, events: delivered, expected: samples.length, delivered: delivered.length,
		dropped: 0, playhead: [at(before), at(after)], positionSamples,
		clientElapsedMs: performance.now() - start
	});
	return at(after);
}

try {
	token = (await post('session', {})).token;
	const scene = await prepare();
	socket = new WebSocket(base.replace('http:', 'ws:') + '/api/ui/ws', ['golden-ui', `gc-session.${token}`]);
	socket.addEventListener('message', onMessage);
	await once(socket, 'open');
	socket.send(JSON.stringify({
		kind: 'subscribe', subscription_id: 'control-health', interest: {
			view_id: 'control-health', scope: 'wholeGraph', planes: ['value', 'observation']
		}, from: null
	}));
	await edit(set(scene.play, { Trigger: [] }));
	await until(() => stats.length > 0, 'No runtime statistics arrived on the workbench transport.');
	let previous = 0;
	for (const [index, lane] of ['baseline', 'native', 'guest'].entries()) previous = await measure(lane, index, scene, previous);
	await save('transport', { result: 'pass', runtimeStats: stats, resyncs: issues });
} finally {
	socket?.close();
}
