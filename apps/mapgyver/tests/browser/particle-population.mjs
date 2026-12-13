import assert from 'node:assert/strict';
import { isEditorDraw } from './particle-qualification-analysis.mjs';

const header = 9;
const editor = (target) => isEditorDraw({ view_target: target });

// Two seconds of prewarm. Distinct capacities identify the final reset for each
// control without relying on machine speed, wall clocks or capture-file order.
export const controls = [
	{ label: 'empty', capacity: 65, rate: 0, live: 0, inView: 0 },
	{ label: 'partial', capacity: 113, rate: 13, live: 26, inView: 26 },
	{ label: 'outside', capacity: 127, rate: 100, x: 100, live: 127, inView: 0 },
	{ label: 'transparent', capacity: 131, rate: 100, alpha: 0, live: 131, inView: 0 },
	{ label: 'uneven', capacity: 1_000_001, rate: 160.5, live: 321, inView: 321 }
];

export function populationControls(logs, begin, pixels) {
	const bySerial = new Map();
	for (const log of logs) {
		for (const { event } of log) {
			const row = event?.Procedure ?? event?.GpuPass ?? event?.Gpu;
			if (!row) continue;
			const { device, serial } = row.token;
			if (
				serial >= begin.serial ||
				device.runtime !== begin.device.runtime ||
				device.generation !== begin.device.generation
			)
				continue;
			if (!bySerial.has(serial)) bySerial.set(serial, { resets: [], passes: [] });
			const frame = bySerial.get(serial);
			if (event.Procedure?.reset) frame.resets.push(row);
			if (event.GpuPass) frame.passes.push(row);
			if (event.Gpu?.context === 'Renderer') frame.gpu = row;
		}
	}
	return controls.map(({ label, capacity, live, inView }) => {
		const frames = [...bySerial].filter(
			([, frame]) => frame.resets.reduce((n, r) => n + r.elements - header, 0) === capacity
		);
		assert(frames.length > 0, 'missing paused reset for ' + label);
		const [serial, { resets, passes, gpu }] = frames.sort(([a], [b]) => b - a)[0];
		assert.equal(gpu?.status, 'Valid');
		assert.equal(gpu.passes.status, 'Valid');
		assert.equal(gpu.passes.requested, passes.length);
		assert.equal(gpu.passes.recorded, passes.length);
		const measured = populationFrame(passes, resets);
		assert.equal(resets.length, Math.ceil(capacity / 1_000_000));
		if (label === 'uneven') {
			// Prewarm uses interleaved scene indices. The extra slot and the odd
			// particle must both land in the first pool.
			const counts = resets.map(({ elements, pass }) => {
				const source = passes.find(
					({ work: { Render: r } }) => r?.pass === pass && r.stage === 'Procedure'
				).work.Render.target;
				const row = passes.find(
					({ work: { Render: r } }) => r?.stage.Counters === source && !editor(r.target)
				);
				return [elements - header, ...row.counters];
			});
			assert.deepEqual(
				counts.toSorted(([a], [b]) => b - a),
				[
					[500001, 161, 161, 0, 0],
					[500000, 160, 160, 0, 0]
				]
			);
		}
		assert.equal(measured.submitted, capacity);
		assert.equal(measured.live, live);
		assert.equal(measured.inView, inView);
		assert.equal(measured.births, 0);
		assert.equal(measured.expired, 0);
		assert(Number.isInteger(pixels[label]));
		assert.equal(pixels[label] > 0, inView > 0, 'unexpected Screen pixels for ' + label);
		return { label, serial, ...measured, cyanPixels: pixels[label] };
	});
}

// Join by owner and camera IDs within one completed renderer submission. Population
// changes belong to the simulation update, even on ticks that draw both cameras.
export function populationFrame(passes, steps, previous = new Map()) {
	const renders = passes.flatMap((p) => p.work.Render ?? []);
	const cameras = renders.filter((r) => ['Sprites', 'Geometry'].includes(r.stage.Raster));
	const main = cameras.filter((c) => !editor(c.target));
	assert.equal(main.length, 1, 'expected a single output camera');
	assert(cameras.length <= 2, 'at most one editor camera');
	const owners = renders.filter((r) => r.stage === 'Procedure');
	const rows = passes.filter((p) => p.work.Render?.stage.Counters !== undefined);
	assert.equal(owners.length, steps.length);
	assert.equal(rows.length, cameras.length * steps.length, 'missing or repeated counter passes');
	assert.equal(new Set(owners.map((o) => o.target)).size, steps.length);
	assert.equal(new Set(owners.map((o) => o.pass)).size, steps.length);
	assert.equal(new Set(steps.map((s) => s.storage)).size, steps.length);
	const frame = { submitted: 0, live: 0, inView: 0, births: 0, expired: 0 };
	if (cameras.length === 2) frame.editorInView = 0;
	for (const { pass, target: source } of owners) {
		const matches = steps.filter((s) => s.pass === pass);
		assert.equal(matches.length, 1);
		const { elements, storage } = matches[0];
		const slots = elements - header;
		assert(slots > 0 && slots <= 1_000_000);
		const values = (camera) => {
			const counted = rows.filter(
				({ work: { Render: r } }) =>
					r.stage.Counters === source && r.target === camera.target && r.pass === camera.pass
			);
			assert.equal(counted.length, 1, 'one counter result per camera and pool');
			const {
				counters,
				work: { Render: render }
			} = counted[0];
			assert.equal(camera.width, render.width);
			assert.equal(camera.height, render.height);
			assert(Array.isArray(counters) && counters.length === 4);
			assert(counters.every((n) => Number.isSafeInteger(n) && n >= 0 && n <= slots));
			const [live, visible, born] = counters;
			assert(visible <= live && born <= live);
			return counters;
		};
		const [live, visible, born, expired] = values(main[0]);
		if (previous.has(storage)) {
			const before = previous.get(storage);
			assert(expired <= before);
			assert.equal(before - expired + born, live, 'unaccounted population change');
		}
		previous.set(storage, live);
		frame.submitted += slots;
		frame.live += live;
		frame.inView += visible;
		frame.births += born;
		frame.expired += expired;
		if (cameras.length === 2) {
			const [eLive, eVisible, eBorn, eExpired] = values(cameras.find((c) => editor(c.target)));
			assert.deepEqual([eLive, eBorn, eExpired], [live, born, expired]);
			frame.editorInView += eVisible;
		}
	}
	return frame;
}

export function populationSummary(frames) {
	const range = (key) => {
		const samples = frames.flatMap((f) => f[key] ?? []);
		assert(samples.length > 0);
		const min = samples.reduce((a, b) => Math.min(a, b));
		const max = samples.reduce((a, b) => Math.max(a, b));
		return { samples: samples.length, min, max };
	};
	const activity = (key) => ({ ...range(key), total: frames.reduce((n, f) => n + f[key], 0) });
	return {
		submitted: range('submitted'),
		live: range('live'),
		inView: range('inView'),
		editorInView: range('editorInView'),
		births: activity('births'),
		expired: activity('expired')
	};
}
