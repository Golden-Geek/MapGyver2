import assert from 'node:assert/strict';
import { copyFile, mkdtemp } from 'node:fs/promises';
import { resolve } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openInitialScreenHeadless } from './initial-screen-host.mjs';
import { videoFile } from '../browser/video-file-fixture.mjs';

const directory = await mkdtemp(resolve('target/sequence-video-length-'));
const [initial, shorter, longer] = await Promise.all([
	videoFile(directory, 'original.mp4', 'red', 'blue'),
	videoFile(directory, 'shorter.mp4', 'purple', 'yellow', [0.5, 1]),
	videoFile(directory, 'longer.mp4', 'orange', 'cyan', [2, 4])
]);
const host = await openInitialScreenHeadless(directory);
try {
	let token;
	async function post(route, payload) {
		const response = await fetch(host.base + '/api/ui/' + route, {
			method: 'POST',
			headers: {
				'content-type': 'application/json',
				...(token && { authorization: 'Bearer ' + token })
			},
			body: JSON.stringify(payload)
		});
		const result = await response.json();
		assert.ok(response.ok, JSON.stringify(result));
		return result;
	}
	token = (await post('session', {})).token;
	const graph = async () => (await post('snapshot', { scope: 'wholeGraph' })).nodes;
	const intent = async (payload) => {
		const ack = await post('intent', payload);
		assert.ok(ack.success, JSON.stringify(ack));
		return ack.result?.value;
	};
	const edit = (payload) =>
		intent({ kind: 'invokeAppOperation', namespace: 'mapgyver.media', operation: 'edit', payload });
	const fields = (nodes, owner) => owner.children.map((id) => nodes.find((n) => n.node_id === id));
	const field = (nodes, owner, key) => fields(nodes, owner).find((n) => n.decl_id === key);
	const set = (node, value) =>
		intent({ kind: 'setParam', node: node.node_id, value, behaviour: 'Append' });
	const { reference } = await edit({
		kind: 'CreateMedia',
		media_kind: 'Sequence',
		label: 'Clip lengths'
	});
	let nodes = await graph();
	const timeline = field(
		nodes,
		nodes.find((n) => n.uuid === reference.media),
		'timeline'
	);
	const sequenceDuration = async () =>
		field(await graph(), timeline, 'duration_ms').data.param.value.Float;
	await set(field(nodes, timeline, 'duration_ms'), { Float: 5000 });
	await intent({
		kind: 'createUserItem',
		parent: timeline.node_id,
		node_type: 'mapgyver.sequence.media_layer',
		initial_params: []
	});
	nodes = await graph();
	const layer = fields(
		nodes,
		nodes.find((n) => n.uuid === timeline.uuid)
	).find((n) => n.node_type === 'mapgyver.sequence.media_layer');
	const load = async (block) => {
		const nodes = await graph();
		const entry = nodes.find((n) => n.uuid === block);
		const timing = field(nodes, field(nodes, entry, 'parameters'), 'parameters/timing');
		return {
			length: field(nodes, timing, 'length_ms'),
			offset: field(nodes, timing, 'offset_ms')
		};
	};
	async function expectTiming(block, duration, length, offset = 0) {
		const deadline = Date.now() + 7000;
		for (;;) {
			const metadata = await edit({ kind: 'InspectSequenceBlock', block });
			const actual = await load(block);
			const actualLength = actual.length.data.param.value.Float;
			const actualOffset = actual.offset.data.param.value.Float;
			if (
				metadata.duration_ms === duration &&
				Math.abs(actualLength - length) < 1e-6 &&
				Math.abs(actualOffset - offset) < 1e-6
			)
				return actual;
			assert.ok(
				Date.now() < deadline,
				JSON.stringify({ duration, length, offset, metadata, actualLength, actualOffset })
			);
			await delay(40);
		}
	}
	const { block } = await edit({
		kind: 'DropSequenceFile',
		layer: layer.uuid,
		path: initial,
		start_ms: 1010
	});
	const timing = await expectTiming(block, 4500, 4500);
	assert.equal(await sequenceDuration(), 5500 + 1000 / 60);
	const source = (await edit({ kind: 'InspectSequenceBlock', block })).video;

	// Dropping a Video already in the project uses its known duration as well.
	await edit({
		kind: 'DropSequenceSource',
		layer: layer.uuid,
		source: source.channel,
		start_ms: 5000,
		copy: false
	});
	nodes = await graph();
	const linked = fields(
		nodes,
		nodes.find((n) => n.uuid === layer.uuid)
	).find((n) => n.node_type === 'mapgyver.sequence.media_block' && n.uuid !== block);
	await expectTiming(linked.uuid, 4500, 4500);
	assert.equal(await sequenceDuration(), 9500);
	await intent({ kind: 'undo' });
	assert.equal(await sequenceDuration(), 5500 + 1000 / 60);
	assert.ok(!(await graph()).some((n) => n.uuid === linked.uuid));
	await intent({ kind: 'redo' });
	await expectTiming(linked.uuid, 4500, 4500);
	assert.equal(await sequenceDuration(), 9500);
	await set(timing.offset, { Float: 250 });
	await set(timing.length, { Float: 3500 });
	const replace = (file) => edit({ kind: 'ConfigureVideoFile', reference: source, file });
	await replace(longer);
	await expectTiming(block, 6000, 3500, 250);
	await expectTiming(linked.uuid, 6000, 4500);
	await replace(shorter);
	await expectTiming(block, 1500, 1250, 250);
	await expectTiming(linked.uuid, 1500, 1500);
	await replace(longer);
	await expectTiming(block, 6000, 1250, 250);
	await delay(250);
	await expectTiming(linked.uuid, 6000, 1500);
	await expectTiming(block, 6000, 1250, 250);
	await set(timing.offset, { Float: 3000 });
	await replace(shorter);
	await expectTiming(block, 1500, 1000 / 60, 1500 - 1000 / 60);
	const late = resolve(directory, 'available-later.mp4');
	const { block: pending } = await edit({
		kind: 'DropSequenceFile',
		layer: layer.uuid,
		path: late,
		start_ms: 9000
	});
	await set((await load(pending)).length, { Float: 1250 });
	await copyFile(initial, late);
	await expectTiming(pending, 4500, 1250);
	await delay(250);
	await expectTiming(pending, 4500, 1250);
	assert.equal(await sequenceDuration(), 9500);
	const unprobed = resolve(directory, 'full-length-later.mp4');
	const { block: pendingFull } = await edit({
		kind: 'DropSequenceFile',
		layer: layer.uuid,
		path: unprobed,
		start_ms: 8000
	});
	const lateSource = (await edit({ kind: 'InspectSequenceBlock', block: pendingFull })).video;
	const existing = new Set((await graph()).map((n) => n.uuid));
	await edit({
		kind: 'DropSequenceSource',
		layer: layer.uuid,
		source: lateSource.channel,
		start_ms: 9000,
		copy: false
	});
	const pendingLinked = (await graph()).find(
		(n) => n.node_type === 'mapgyver.sequence.media_block' && !existing.has(n.uuid)
	);
	assert.equal(await sequenceDuration(), 9500);
	await copyFile(initial, unprobed);
	await expectTiming(pendingFull, 4500, 4500);
	await expectTiming(pendingLinked.uuid, 4500, 4500);
	assert.equal(await sequenceDuration(), 13500);
	const { block: inBounds } = await edit({
		kind: 'DropSequenceFile',
		layer: layer.uuid,
		path: initial,
		start_ms: 0
	});
	await expectTiming(inBounds, 4500, 4500);
	assert.equal(await sequenceDuration(), 13500);
	console.log(
		'Headless Video import extends the Sequence only when a new full-length clip needs it. File replacement and manual trims keep the Sequence duration.'
	);
} finally {
	await host.close();
}
