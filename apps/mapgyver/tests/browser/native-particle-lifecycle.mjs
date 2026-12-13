// Native particle lifecycle witnesses using finished output images and metadata-only GPU traces.
import assert from 'node:assert/strict';
import { particleChild } from '../particle-graph.mjs';
import { poolBytes } from './particle-qualification-analysis.mjs';
import { readdir, readFile } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';

const oneSlotBytes = poolBytes(1);
const defaultPoolBytes = poolBytes(768);
const within = async (label, observe, condition, timeout = 5000) => {
	const deadline = Date.now() + timeout;
	for (let sample = 0; ; sample++) {
		const result = await observe(`${label}-${sample}`);
		if (condition(result)) return result;
		assert(Date.now() < deadline, `${label}: ${JSON.stringify(result)}`);
		await delay(60);
	}
};

export async function traceRows(traces, exactGpuTicks = false) {
	const ticks = new Set(['begin', 'end', 'renderer_inputs_end', 'renderer_render_end']);
	const exact = (key, value, context) => {
		if (!Number.isInteger(value) || Number.isSafeInteger(value)) return value;
		// Native camera targets can differ by one above 2^62. Keep the integer
		// spelling for IDs and preserve counter precision for interval arithmetic.
		return ticks.has(key) ? BigInt(context.source) : context.source;
	};
	const files = (await readdir(traces)).filter((file) => file.endsWith('.jsonl'));
	return Promise.all(
		files.map(async (file) => {
			const text = await readFile(path.join(traces, file), 'utf8');
			// A producer may be appending its final row while the fixture checks live retirement.
			return text
				.split('\n')
				.slice(0, -1)
				.filter(Boolean)
				.map((line) => JSON.parse(line, exactGpuTicks ? exact : undefined));
		})
	);
}

function storageEvents(logs) {
	const pools = new Map();
	for (const { event } of logs.flat()) {
		const row = event?.ProcedureStorage;
		if (!row) continue;
		if (row.allocated) {
			assert(!pools.has(row.storage), 'one allocation event per physical pool');
			pools.set(row.storage, { bytes: row.bytes, released: false });
		} else {
			const pool = pools.get(row.storage);
			assert(
				pool && !pool.released && pool.bytes === row.bytes,
				'release matches a live allocation'
			);
			pool.released = true;
		}
	}
	return [...pools.values()];
}

export async function particleLifecycle({
	post,
	edit,
	owner,
	scene,
	traces,
	captureScreen,
	capturePreview,
	showPreview,
	setStage
}) {
	const graph = async () => (await post('snapshot', { scope: 'wholeGraph' })).nodes;
	const child = (nodes, parent, match) => {
		const result = nodes.find((node) => parent.children.includes(node.node_id) && match(node));
		assert(result, 'expected authored child');
		return result;
	};
	const declared = (nodes, parent, decl) => {
		const result = particleChild(nodes, parent, decl);
		assert(result, `missing ${decl}`);
		return result;
	};
	const intent = async (request) => {
		const ack = await post('intent', request);
		assert(ack.success, JSON.stringify(ack));
		return ack;
	};
	const set = (node, value) =>
		intent({ kind: 'setParam', node: node.node_id, value, behaviour: 'Append' });
	const nodes = await graph();
	const particles = declared(nodes, scene, 'particles');
	const camera = declared(nodes, scene, 'camera');
	const pause = declared(nodes, particles, 'paused');
	const reset = declared(nodes, particles, 'reset');
	const capacity = declared(nodes, particles, 'capacity');
	const size = declared(nodes, particles, 'point_size');
	const emitter = child(nodes, scene, (node) => node.node_type === 'mapgyver.particle.emitter');
	const rate = declared(nodes, emitter, 'rate');
	const populated = ({ particles }) => particles > 50;
	const transparent = ({ transparent }) => transparent === 640 * 360;
	const stableScreen = async (phase) => {
		await delay(250);
		const a = await captureScreen(`${phase}-a`);
		const b = await captureScreen(`${phase}-b`);
		assert.equal(a.rgbaHash, b.rgbaHash, `${phase}: held pixels must match exactly`);
		return b;
	};

	setStage('pause, reset and resume the original with both consumers open');
	await set(pause, { Bool: true });
	assert(populated(await stableScreen('held-original')));
	await set(reset, { Trigger: [] });
	const start = await stableScreen('reset-while-held');
	assert(populated(start));
	await set(pause, { Bool: false });
	await within(
		'resumed',
		captureScreen,
		(sample) => populated(sample) && sample.hash !== start.hash
	);
	await set(pause, { Bool: true });
	await set(reset, { Trigger: [] });
	assert.equal(
		(await stableScreen('reset-repeat')).hash,
		start.hash,
		'reset restores the same visible particle positions'
	);

	setStage('birth and expiry on a saturated one-slot pool');
	await set(declared(nodes, camera, 'background_color'), { Color: [0, 0, 0, 0] });
	await set(rate, { Float: 0 });
	await set(size, { Float: 64 });
	await set(capacity, { Int: 1 });
	await within('one-slot-empty', captureScreen, transparent);
	await set(rate, { Float: 240 });
	assert(transparent(await stableScreen('no-births-while-held')));
	await set(pause, { Bool: false });
	const birth = await within('one-slot-birth', captureScreen, populated);
	await set(rate, { Float: 0 });
	assert(populated(await captureScreen('existing-after-emission-stops')));
	await within('one-slot-expiry', captureScreen, transparent, 6000);

	setStage('a duplicated scene runs independently of the paused original');
	await set(pause, { Bool: true });
	await set(rate, { Float: 240 });
	await set(size, { Float: 10 });
	await set(capacity, { Int: 768 });
	const original = await within('original-restored', captureScreen, populated);
	const parent = nodes.find((node) => node.children?.includes(owner.node_id));
	await intent({
		kind: 'duplicateNode',
		source: owner.node_id,
		new_parent: parent.node_id,
		new_prev_sibling: owner.node_id,
		initial_params: []
	});
	const duplicated = (await edit('media', { kind: 'InspectManager' })).snapshot.media.find(
		({ id }) => id !== owner.uuid
	);
	assert(duplicated, 'duplicated scene has its own media id');
	const copiedGraph = await graph();
	const copy = copiedGraph.find((node) => node.uuid === duplicated.id);
	const copyScene = declared(copiedGraph, copy, 'particle_scene');
	const copyParticles = declared(copiedGraph, copyScene, 'particles');
	await set(declared(copiedGraph, copyParticles, 'paused'), { Bool: false });
	await showPreview(duplicated);
	const preview = capturePreview ? await capturePreview('duplicate-moving') : null;
	if (preview) {
		assert(preview.every(({ particles }) => particles > 20));
		assert(new Set(preview.map(({ hash }) => hash)).size > 1, 'duplicated preview advances');
	}
	assert.equal(
		(await stableScreen('original-while-duplicate-plays')).rgbaHash,
		original.rgbaHash,
		'the paused original keeps every color and alpha value while the copy advances'
	);

	setStage('retire both pool owners while the app remains live');
	// Both owners have the default capacity. The advancing one is the duplicate.
	const duplicate = (await traceRows(traces))
		.flat()
		.findLast(({ event }) => event?.Procedure?.step_ns > 0)?.event.Procedure.storage;
	assert(duplicate, 'duplicate advanced while the original was held');
	await intent({ kind: 'removeNode', node: copy.node_id });
	await within(
		'duplicate storage retired',
		async () =>
			(await traceRows(traces))
				.flat()
				.some(
					({ event }) =>
						event?.ProcedureStorage?.storage === duplicate && !event.ProcedureStorage.allocated
				),
		Boolean
	);
	assert.equal(
		(await stableScreen('original-after-duplicate-removed')).rgbaHash,
		original.rgbaHash,
		'removing the copy preserves the original RGBA image'
	);
	await intent({ kind: 'removeNode', node: owner.node_id });
	await within('screen-cleared-by-removal', captureScreen, transparent);
	const retired = await within(
		'completed pool retirement before app shutdown',
		async () => storageEvents(await traceRows(traces)),
		(pools) => pools.length >= 3 && pools.every(({ released }) => released),
		8000
	);
	return { birth, expiry: true, pausedResetRepeat: true, independentPreview: preview, retired };
}

export async function verifyParticleTraces(traces) {
	const logs = await traceRows(traces);
	const allocation = storageEvents(logs);
	assert(allocation.some(({ bytes }) => bytes === oneSlotBytes));
	assert(allocation.some(({ bytes }) => bytes === defaultPoolBytes));
	assert(
		allocation.every(
			({ bytes, released }) => released && [oneSlotBytes, defaultPoolBytes].includes(bytes)
		)
	);
	let fanoutTicks = 0;
	let independentTicks = 0;
	let resets = 0;
	let steps = 0;
	for (const log of logs) {
		const end = log.findLast(({ kind }) => kind === 'capture_end');
		assert(
			end && end.summary.diagnostics.dropped_full === 0,
			'capture must finish without lost rows'
		);
		const events = log.filter(({ event }) => event).map(({ event }) => event);
		const tokenKey = ({ device, serial }) => `${device.runtime}:${device.generation}:${serial}`;
		const schedule = new Map(
			events
				.filter(({ Schedule: row }) => row?.disposition === 'Submitted')
				.map(({ Schedule: row }) => [tokenKey(row.token), row])
		);
		const outputs = Map.groupBy(
			events.filter(({ Output: row }) => row?.outcome === 'Accepted').map(({ Output: row }) => row),
			({ token }) => tokenKey(token)
		);
		const procedures = Map.groupBy(
			events.filter(({ Procedure }) => Procedure).map(({ Procedure }) => Procedure),
			({ token }) => tokenKey(token)
		);
		const advanced = new Set();
		for (const [token, rows] of procedures) {
			for (const row of rows) {
				if (row.view_target === undefined) assert.equal(row.vertices_per_instance, 0);
				else {
					assert.equal(row.vertices_per_instance, 4);
					assert(!row.reset && row.step_ns === 0, 'a camera must never advance its pool');
				}
			}
			const active = rows.filter(({ reset, step_ns }) => reset || step_ns > 0);
			for (const row of active) {
				assert.equal(row.presentation_only, false);
				const tick = schedule.get(token);
				assert.equal(
					tick?.observed_monotonic_ns,
					row.monotonic_ns,
					'state work belongs to one admitted content tick'
				);
				const key = `${row.storage}:${tick.cadence}:${tick.frame_index}`;
				assert(!advanced.has(key), 'one state update per pool and content tick');
				advanced.add(key);
				if (row.reset) resets++;
				else steps++;
			}
			const consumers = outputs.get(token) ?? [];
			const previewAndScreen =
				consumers.some(({ window_present }) => window_present) &&
				consumers.some(({ spout_image }) => spout_image);
			const owners = rows.filter(({ view_target }) => view_target === undefined);
			if (owners.length === 1 && active[0]?.step_ns > 0 && previewAndScreen) {
				assert(
					rows.some((row) => row.view_target !== undefined && row.storage === owners[0].storage)
				);
				fanoutTicks++;
			}
			if (
				new Set(rows.map(({ storage }) => storage)).size >= 2 &&
				active.length === 1 &&
				previewAndScreen
			)
				independentTicks++;
		}
	}
	assert(fanoutTicks >= 5, `shared Preview and Screen tick samples: ${fanoutTicks}`);
	assert(
		independentTicks >= 5,
		`simultaneous independent held/running tick samples: ${independentTicks}`
	);
	assert(resets >= 4 && steps >= fanoutTicks, JSON.stringify({ resets, steps }));
	return { fanoutTicks, independentTicks, resets, steps, allocation };
}
