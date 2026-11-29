import assert from 'node:assert/strict';
import test from 'node:test';
import { analyzeWebCadence } from '../web-cadence-result.mjs';

function evaluate({ missing = [], skipVersion = false, clockDiscontinuity = false } = {}) {
	const encode = (ms) => Math.round(ms * 1000);
	const clock = (at, offset = 2000) =>
		[0, 1].map((n) => ({ before: at + n, qpc: encode(at + n + offset + 0.5), after: at + n + 1 }));
	const source = {
		begin: 1000,
		end: 2000,
		openingClock: clock(900),
		closingClock: clock(2100, clockDiscontinuity ? 2100 : 2000),
		frames: Array.from({ length: 60 }, (_, i) => ({
			frame: i + 2,
			beforeDraw: 1000 + (i * 1000) / 60
		}))
	};
	const observed = [{ frame: 1, beforeDraw: 950 }, ...source.frames].map(
		({ frame, beforeDraw }, index) => ({
			kind: 'consumer_frame',
			frame: {
				spout_image: {
					shared_handle: 'test',
					frame: index + 1 + Number(skipVersion && index >= 4)
				},
				receive_begin_qpc: encode(2010 + beforeDraw),
				completion_observed_qpc: encode(2012 + beforeDraw),
				binary_frame_code: { Ok: missing.includes(frame) ? frame - 1 : frame }
			}
		})
	);
	const rows = [
		{
			kind: 'consumer_config',
			qpc_frequency: 1000000,
			consumer: { descriptor: { extent: { width: 1920, height: 1080 } } }
		},
		...observed,
		{
			kind: 'consumer_final',
			final_readback_begin_qpc: encode(4200),
			consumer: {
				logged_frames: observed.length,
				receive_copies: observed.length,
				failed_receives: 0,
				mismatch: 0,
				overflow: 0
			}
		}
	];
	return analyzeWebCadence(source, rows);
}

test('continuous numbered source and Spout frames qualify with the whole-cohort age bound', () => {
	const metrics = evaluate();
	assert.deepEqual(metrics.sampleQpc, { frequency: 1000000, begin: 3001500, end: 3998500 });
	assert.equal(metrics.observedUniqueSourceFrames, 60);
	assert.equal(metrics.deliveryMissRate, 0);
	assert(metrics.sourceToSpoutP95UpperMs < 15);
	assert(metrics.meetsBudgets);
});

test('repeated source IDs remain misses even when all shared-image versions were copied', () => {
	const metrics = evaluate({ missing: [3, 5, 7, 9] });
	assert.equal(metrics.missingSourceFrames, 4);
	assert.equal(metrics.repeatedSourceFrames, 4);
	assert.equal(metrics.skippedReceiverVersions, 0);
	assert.equal(metrics.sourceToSpoutP95UpperMs, null);
	assert(metrics.observedSourceToReceiverUpperMs.p95 < 15);
	assert.equal(metrics.meetsBudgets, false);
});

test('an unobserved shared-image version prevents a pass even when all source IDs were seen', () => {
	const metrics = evaluate({ skipVersion: true });
	assert.equal(metrics.missingSourceFrames, 0);
	assert.equal(metrics.skippedReceiverVersions, 1);
	assert.equal(metrics.meetsBudgets, false);
});

test('clock discontinuities invalidate frame ages', () => {
	assert.throws(() => evaluate({ clockDiscontinuity: true }), /clock offset must stay consistent/);
});
