import { test } from 'node:test';
import assert from 'node:assert/strict';
import { mkdtemp, rmdir, unlink, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { intervals, pausedShadowRuns } from './particle-pass-analysis.mjs';
import { recordedSources } from './particle-screen-recording.mjs';
import { analyzePassCapture, latestFullPool } from './particle-trace-stream.mjs';

const token = { device: { runtime: 'a', generation: 4 }, serial: 55 };
const origin = 1n << 62n;
test('live trace markers skip partially written rows and finished captures require a footer', async () => {
	const directory = await mkdtemp(path.join(tmpdir(), 'mapgyver-pass-tail-'));
	const file = path.join(directory, 'native-fixture.jsonl');
	try {
		const header = JSON.stringify({ kind: 'capture', qpc_frequency: 10000000 });
		const step = JSON.stringify({
			kind: 'diagnostic',
			event: { Procedure: { token, step_ns: 150, elements: 1_000_009 } }
		});
		const snapshot = JSON.stringify({ kind: 'snapshot', detail: '界'.repeat(24000) });
		await writeFile(file, [header, step, snapshot, '{"kind":"diagnostic"'].join('\n'));
		assert.deepEqual(await latestFullPool(directory), token);
		const details = { begin: token, end: { ...token, serial: token.serial + 1 } };
		await assert.rejects(analyzePassCapture(directory, details), /unfinished JSON row/);
		await writeFile(file, [header, step, snapshot, ''].join('\n'));
		await assert.rejects(analyzePassCapture(directory, details), /capture_end/);
	} finally {
		await unlink(file);
		await rmdir(directory);
	}
});

test('recorded ordinals join the exact plan and readback with Preview and Spout', () => {
	const plan = { project: { runtime: 'a', generation: 1 }, revision: 11 };
	const output = '4611686018427387905';
	const submission = (serial) => ({ ...token, serial });
	const source = (serial) => ({ output, plan, submission: submission(serial) });
	const spans = [
		{ track: 0, firstFrame: 0, copies: 1, repeated: false, source: source(55) },
		{ track: 0, firstFrame: 1, copies: 2, repeated: true, source: source(55) },
		{ track: 0, firstFrame: 3, copies: 1, repeated: false, source: source(57) }
	];
	const logs = [55, 56, 57].flatMap((serial) => {
		const token = submission(serial);
		return [
			{ event: { Procedure: { token, step_ns: 150 } } },
			{ event: { FrameCpu: { token, generation: { identity: plan } } } },
			{ event: { Output: { token, output, outcome: serial === 56 ? 'Busy' : 'Accepted' } } },
			{ event: { Output: { token, output: 1, outcome: 'Accepted', window_present: {} } } },
			{ event: { Output: { token, output: 2, outcome: 'Accepted', spout_image: {} } } }
		];
	});
	const manifest = { frameCount: 4, repeatedVideoFrames: 2 };
	const timing = { logs: [logs], begin: submission(55), end: submission(57) };
	const check = () => recordedSources({ spans, incomplete: false }, manifest, timing);
	assert.deepEqual(check(), {
		distinctReadbacks: 2,
		output,
		advancing: 3,
		encoded: 2,
		shared: 2,
		repeatedInMeasurement: 2,
		acceptedWithoutEncodedFrame: 0,
		readbackAttempts: { Accepted: 2, Busy: 1 }
	});
	assert.equal(recordedSources({ spans, incomplete: false }, manifest, {
		...timing,
		begin: submission(56)
	}).repeatedInMeasurement, 0, 'Repeats before the measured interval are reported separately');
	const physicalScreenSerials = new Set();
	const recorded = () => recordedSources({ spans, incomplete: false }, manifest, {
		...timing,
		physicalScreenSerials
	});
	assert.equal(recorded().shared, 0, 'Spout cannot satisfy the physical Screen check');
	physicalScreenSerials.add(55);
	physicalScreenSerials.add(56);
	assert.equal(recorded().shared, 1, 'Only the owned physical Screen is admitted');
	spans[1].source = source(56);
	assert.throws(check, /holds its original readback/);
	spans[1].source = source(55);
	spans[2].source = { ...source(57), plan: { ...plan, revision: 12 } };
	assert.throws(check, /exact installed plan/);
	spans[2].source = source(57);
	logs[12].event.Output.output = '4611686018427387906';
	assert.throws(check, /readback was admitted/);
});

test('shadow edits preserve the paused simulation and draw each requested state', () => {
	const logs = [];
	for (let serial = 55; serial <= 59; serial++) {
		const id = { ...token, serial };
		logs.push({
			event: {
				Procedure: {
					token: id,
					vertices_per_instance: 0,
					reset: false,
					step_ns: serial === 55 ? 10 : 0,
					elapsed_ns: 50,
					storage: 'pool'
				}
			}
		});
		for (const Raster of serial === 58 ? ['Geometry'] : ['Shadows', 'Geometry']) {
			logs.push({
				event: { GpuPass: { token: id, work: { Render: { stage: { Raster }, target: 50 } } } }
			});
		}
	}
	const check = () => pausedShadowRuns([logs], token, 1);
	assert.deepEqual(check().runs, [
		{ enabled: true, frames: 2 },
		{ enabled: false, frames: 1 },
		{ enabled: true, frames: 1 }
	]);
	assert.throws(() => pausedShadowRuns([logs], token, 2));
	const owner = logs.at(-3).event.Procedure;
	for (const edit of [{ storage: 'new' }, { reset: true }, { elapsed_ns: 60 }, { step_ns: 10 }]) {
		logs.at(-3).event.Procedure = { ...owner, ...edit };
		assert.throws(check);
	}
});

const frame = {
	token,
	context: 'Renderer',
	status: 'Valid',
	frequency: 1000,
	begin: origin,
	renderer_inputs_end: origin + 1n,
	renderer_render_end: origin + 12n,
	end: origin + 16n,
	passes: { requested: 5, recorded: 5, status: 'Valid' }
};
const output = [{ output: 70, conversion_reused: false }];
const pass = (ordinal, a, b, work) => ({
	token,
	ordinal,
	begin: origin + BigInt(a),
	end: origin + BigInt(b),
	work
});
const passes = [
	pass(0, 1, 2, { Render: { stage: 'Procedure', target: 5 } }),
	pass(1, 2, 6, { Render: { stage: { Raster: 'Shadows' }, target: 6 } }),
	pass(2, 7, 10, {
		Render: { stage: { Raster: { Integration: (origin + 1n).toString() } }, target: 7 }
	}),
	pass(3, 12, 13, { Convert: [70, 7] }),
	pass(4, 13, 16, { Deliver: [70, 7] })
];
test('GPU ticks preserve sub-millisecond deltas at large counter values and charge volume work to its camera', () => {
	assert.deepEqual(intervals({ ...frame, frequency: 10000 }, passes, output), {
		input: 0.1,
		simulation: 0.1,
		shadows: 0.4,
		editorIntegration: 0.3,
		conversion: 0.1,
		delivery: 0.3,
		unattributed: 1.6 - (0.1 + 0.1 + 0.4 + 0.3 + 0.1 + 0.3),
		render: 1.1,
		total: 1.6
	});
});
test('incomplete or corrupt captures never produce valid timing samples', () => {
	assert.throws(() => intervals({ ...frame, status: 'Disjoint' }, passes, output));
	assert.throws(() =>
		intervals({ ...frame, passes: { ...frame.passes, requested: 6 } }, passes, output)
	);
	assert.throws(() => intervals(frame, passes.slice(0, 4), output));
	assert.throws(() => intervals(frame, passes, []));
	assert.throws(() => intervals(frame, passes, [{ ...output[0], conversion_reused: true }]));
	for (const change of [
		{ ordinal: 0 },
		{ begin: origin + 5n },
		{ end: origin + 13n },
		{ token: { ...token, serial: 56 } }
	]) {
		assert.throws(() => intervals(frame, passes.with(2, { ...passes[2], ...change }), output));
	}
});
