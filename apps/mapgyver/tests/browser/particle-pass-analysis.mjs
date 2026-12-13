import assert from 'node:assert/strict';
import { isEditorDraw } from './particle-qualification-analysis.mjs';
import { populationFrame, populationSummary } from './particle-population.mjs';

const key = ({ device, serial }) => [device.runtime, device.generation, serial].join('/');
const ms = (a, b, f) => (Number(BigInt(b) - BigInt(a)) * 1000) / f;
function distribution(values) {
	const sorted = values.toSorted((a, b) => a - b);
	assert(sorted.length > 0);
	const p = (q) => Number(sorted[Math.ceil(sorted.length * q) - 1].toFixed(4));
	return { samples: values.length, median: p(0.5), p95: p(0.95), p99: p(0.99), max: p(1) };
}
function identify(work) {
	if (work.Convert) return 'conversion';
	if (work.Deliver) return 'delivery';
	const { stage, target } = work.Render;
	if (stage === 'Procedure') return 'simulation';
	if (stage.Counters !== undefined)
		return isEditorDraw({ view_target: target }) ? 'countEditor' : 'countMain';
	if (['Regions', 'Composite', 'Sample', 'Clear', 'Shader'].includes(stage)) return 'composition';
	const role = stage.Raster ?? stage;
	if (role === 'Shadows') return 'shadows';
	const [phase, view] = typeof role === 'string' ? [role, target] : Object.entries(role)[0];
	return (isEditorDraw({ view_target: view }) ? 'editor' : 'main') + phase;
}

// Reject incomplete or overlapping samples before calculating per-frame totals.
// IDs and GPU counters come from traceRows(..., true), including high-bit camera IDs.
export function intervals(frame, passes, outputs) {
	const { passes: coverage, frequency } = frame;
	assert.equal(frame.context, 'Renderer');
	assert.equal(frame.status, 'Valid');
	assert.equal(coverage.status, 'Valid');
	assert.equal(coverage.requested, coverage.recorded);
	assert.equal(coverage.recorded, passes.length);
	assert(frequency > 0);
	const { begin, end, renderer_inputs_end: inputs, renderer_render_end: render } = frame;
	assert([begin, inputs, render, end].every((x) => x != null));
	assert(begin <= inputs && inputs <= render && render <= end);
	const result = { input: ms(begin, inputs, frequency) };
	let previous = begin;
	for (const [index, row] of passes.entries()) {
		assert.deepEqual(row.token, frame.token);
		assert.equal(row.ordinal, index);
		const { work, begin: a, end: b } = row;
		const [first, last] = work.Render ? [inputs, render] : [render, end];
		assert(a >= first && a >= previous && a <= b && b <= last);
		previous = b;
		if (!work.Render) {
			const [id] = work.Convert ?? work.Deliver;
			const matches = outputs.filter((out) => out.output === id);
			assert.equal(matches.length, 1);
			if (work.Convert) assert.equal(matches[0].conversion_reused, false);
		}
		const label = identify(work);
		result[label] = (result[label] ?? 0) + ms(a, b, frequency);
	}
	const total = ms(begin, end, frequency);
	const residual = total - Object.values(result).reduce((a, b) => a + b, 0);
	assert(residual >= -1e-8);
	return {
		...result,
		unattributed: Math.max(residual, 0),
		render: ms(inputs, render, frequency),
		total
	};
}

// A paused image comparison is meaningful only if the last simulation step,
// its buffer and its elapsed time survive every shadow plan replacement.
export function pausedShadowRuns(logs, end, cycles) {
	const owners = [];
	const shadows = new Set();
	const cameras = new Set();
	for (const log of logs) {
		for (const { event } of log) {
			const row = event?.Procedure ?? event?.GpuPass;
			if (!row || row.token.serial < end.serial) continue;
			const { device, serial } = row.token;
			if (device.runtime !== end.device.runtime || device.generation !== end.device.generation)
				continue;
			if (row.vertices_per_instance === 0) owners.push(row);
			const render = row.work?.Render;
			if (render?.stage?.Raster === 'Shadows') shadows.add(serial);
			if (render?.stage?.Raster === 'Geometry' && !isEditorDraw({ view_target: render.target }))
				cameras.add(serial);
		}
	}
	owners.sort((a, b) => a.token.serial - b.token.serial);
	const last = owners.findLastIndex((row) => row.step_ns > 0);
	assert(last >= 0, 'missing final simulation step');
	const { storage, elapsed_ns } = owners[last];
	const runs = [];
	for (const owner of owners.slice(last + 1)) {
		const { serial } = owner.token;
		assert.equal(owner.reset, false);
		assert.equal(owner.storage, storage);
		assert.equal(owner.elapsed_ns, elapsed_ns);
		assert(cameras.has(serial), 'missing paused main camera draw');
		const enabled = shadows.has(serial);
		if (enabled !== runs.at(-1)?.enabled) runs.push({ enabled, frames: 0 });
		runs.at(-1).frames++;
	}
	assert.equal(runs.length, 2 * cycles + 1, 'unexpected paused shadow transitions');
	assert.equal(runs[0].enabled, true);
	return { lastStep: owners[last].token.serial, elapsed_ns, runs };
}

export function checkPassCaptureEnd(tail) {
	assert.equal(tail?.kind, 'capture_end');
	assert.equal(tail.summary.diagnostics.dropped_full, 0);
	assert.equal(tail.summary.diagnostics.queued, 0);
	assert.equal(tail.summary.diagnostics.clock_failures, 0);
	assert.equal(tail.summary.duration_limit, false);
}

export function summarize(logs, details) {
	const { begin, end } = details;
	assert.deepEqual(begin.device, end.device);
	assert(begin.serial < end.serial);
	const frames = new Map();
	let frequency;
	for (const log of logs) {
		checkPassCaptureEnd(log.at(-1));
		for (const { event } of log) {
			if (!event) continue;
			const [type, row] = Object.entries(event)[0];
			const t = row.token;
			if (
				!t ||
				t.serial < begin.serial ||
				t.serial > end.serial ||
				key({ ...t, serial: begin.serial }) !== key(begin)
			)
				continue;
			frequency ??= log[0].qpc_frequency;
			assert.equal(frequency, log[0].qpc_frequency);
			if (!frames.has(t.serial)) frames.set(t.serial, {});
			const frame = frames.get(t.serial);
			(frame[type] ??= []).push(row);
		}
	}
	const summary = createPassSummary(details);
	for (let serial = begin.serial; serial <= end.serial; serial++) {
		summary.add(frames.get(serial) ?? {}, frequency);
	}
	return summary.finish();
}

export function createPassSummary({ name, begin, end, adapter, pools, solid, cloud, physicalScreenSerials }) {
	assert.deepEqual(begin.device, end.device);
	assert(begin.serial < end.serial);
	const samples = [],
		populations = [],
		previous = new Map(),
		submissions = [],
		editorSlots = [],
		publications = [],
		windowPresent = [],
		showPublish = [],
		slotIndices = [],
		statuses = {},
		extents = new Set(),
		ticks = new Set(),
		projects = new Set(),
		stores = new Set();
	let passCount = 0,
		fanout = 0,
		editor = 0;
	let frequency;

	function add(rows, captureFrequency) {
		const {
			Procedure = [],
			FrameCpu = [],
			Gpu = [],
			GpuPass = [],
			Output = [],
			Schedule = []
		} = rows;
		const steps = Procedure.filter((p) => p.step_ns > 0);
		if (!steps.length) return;
		frequency ??= captureFrequency;
		assert.equal(frequency, captureFrequency);
		assert.equal(steps.length, pools);
		assert.equal(new Set(steps.map((p) => p.storage)).size, pools);
		assert.equal(new Set(steps.map((p) => p.monotonic_ns)).size, 1);
		for (const step of steps) {
			assert.equal(step.elements, 1_000_009);
			assert.equal(step.vertices_per_instance, 0);
			assert(!step.reset && !step.presentation_only);
			stores.add(step.storage);
		}
		assert.equal(Schedule.length, 1);
		const tick = Schedule[0];
		assert.equal(tick.disposition, 'Submitted');
		assert.equal(tick.rate_numerator / tick.rate_denominator, 60);
		slotIndices.push(tick.frame_index);
		const identity = tick.cadence + '/' + tick.frame_index;
		assert(!ticks.has(identity));
		ticks.add(identity);
		assert.equal(FrameCpu.length, 1);
		const cpu = FrameCpu[0];
		assert.deepEqual(cpu.generation.device, begin.device);
		projects.add(JSON.stringify(cpu.generation.identity.project));
		const delivered = Output.filter((out) => out.outcome === 'Accepted');
		submissions.push(cpu.wall.begin);
		for (const out of delivered) {
			const wall = out.consumer_api;
			if (out.spout_image) publications.push(out.spout_image);
			if (wall && out.window_present && out.output === 1)
				windowPresent.push(ms(wall.begin, wall.end, frequency));
			if (wall && out.spout_image) showPublish.push(ms(wall.begin, wall.end, frequency));
		}
		const screen = physicalScreenSerials?.has(cpu.token.serial) ?? delivered.some((out) => out.spout_image);
		if (delivered.some((out) => out.window_present && out.output === 1) && screen)
			fanout++;
		assert(Gpu.length <= 1);
		const frame = Gpu[0];
		let status = frame?.status ?? 'Missing';
		if (status === 'Valid') {
			status = frame.passes?.status ?? 'MissingDetails';
			if (
				status === 'Valid' &&
				(frame.passes.requested !== frame.passes.recorded ||
					frame.passes.recorded !== GpuPass.length)
			)
				status = 'Incomplete';
		}
		const label = typeof status === 'string' ? status : Object.keys(status)[0];
		statuses[label] = (statuses[label] ?? 0) + 1;
		if (status !== 'Valid') {
			previous.clear();
			return;
		}
		const times = intervals(frame, GpuPass, Output);
		populations.push(populationFrame(GpuPass, steps, previous));
		for (const prefix of ['main', 'editor']) {
			const phases = Object.keys(times).filter((phase) => phase.startsWith(prefix));
			if (phases.length) times[prefix + 'View'] = phases.reduce((sum, key) => sum + times[key], 0);
		}
		passCount += GpuPass.length;
		const renders = GpuPass.flatMap((p) => p.work.Render ?? []);
		const cameras = renders.filter((p) => p.stage.Raster === (solid ? 'Geometry' : 'Sprites'));
		assert.equal(
			cameras.filter(
				(p) => !isEditorDraw({ view_target: p.target }) && p.width === 1920 && p.height === 1080
			).length,
			1
		);
		const editorCameras = cameras.filter((p) => isEditorDraw({ view_target: p.target }));
		assert(editorCameras.length <= 1);
		const hasEditor = editorCameras.length === 1;
		if (hasEditor) {
			editor++;
			editorSlots.push(tick.frame_index);
		} else {
			assert(!Procedure.some(isEditorDraw), 'editor intermediate draw without camera');
			assert.equal(times.editorView, undefined, 'editor phase without camera');
		}
		for (const camera of cameras) {
			const id = camera.target;
			const view = Procedure.filter((p) => p.view_target === id && p.vertices_per_instance === 4);
			assert.deepEqual(new Set(view.map((p) => p.storage)), new Set(steps.map((p) => p.storage)));
			extents.add(
				(isEditorDraw({ view_target: id }) ? 'editor' : 'main') +
					' ' +
					camera.width +
					'x' +
					camera.height
			);
			if (solid) {
				for (const phase of ['Scattering', 'Integration', ...(cloud ? ['Density'] : [])])
					assert.equal(renders.filter((p) => p.stage.Raster?.[phase] === id).length, 1);
				assert.equal(renders.filter((p) => p.stage === 'Lighting' && p.target === id).length, 1);
				assert.equal(
					renders.filter((p) => p.stage === 'Transparency' && p.target === id).length,
					cloud ? 1 : 0
				);
			}
		}
		const shadows = renders.filter((p) => p.stage.Raster === 'Shadows');
		assert.equal(shadows.length, solid ? 1 : 0);
		if (solid) {
			assert.equal(shadows[0].width * shadows[0].height, 2 * 1024 * 1024);
			assert.equal(Procedure.filter((p) => p.view_target === shadows[0].target).length, 2);
		}
		const owners = renders.filter((p) => p.stage === 'Procedure');
		assert.deepEqual(new Set(owners.map((p) => p.pass)), new Set(steps.map((p) => p.pass)));
		assert.equal(owners.length, pools);
		samples.push({ ...times, cpuSubmissionWall: ms(cpu.wall.begin, cpu.wall.end, frequency) });
	}

	function finish() {
		assert.equal(projects.size, 1);
		assert.equal(stores.size, pools);
		assert(
			samples.length >= 50 && editor > 0,
			JSON.stringify({ samples: samples.length, editor, fanout, statuses })
		);
		const metrics = [...new Set(samples.flatMap((s) => Object.keys(s)))];
		const timings = Object.fromEntries(
			metrics.map((m) => [m, distribution(samples.flatMap((s) => s[m] ?? []))])
		);
		if (windowPresent.length) timings.cpuWindowPresent = distribution(windowPresent);
		if (showPublish.length) timings.cpuScreenPublish = distribution(showPublish);
		const elapsed = ms(submissions[0], submissions.at(-1), frequency);
		for (const [name, frames] of [
			['drawingEditor', samples.filter((s) => s.editorView !== undefined)],
			['holdingEditor', samples.filter((s) => s.editorView === undefined)]
		]) {
			if (frames.length) timings[name] = distribution(frames.map((s) => s.total));
		}
		const editorGaps = {};
		for (let i = 1; i < editorSlots.length; i++) {
			const delta = editorSlots[i] - editorSlots[i - 1];
			editorGaps[delta] = (editorGaps[delta] ?? 0) + 1;
		}
		const senderDiscontinuities = publications
			.slice(1)
			.filter(
				(image, i) =>
					publications[i].shared_handle !== image.shared_handle ||
					image.frame !== publications[i].frame + 1
			).length;
		return {
			name,
			adapter,
			firstSerial: begin.serial,
			lastSerial: end.serial,
			advancing: ticks.size,
			observedMs: Number(elapsed.toFixed(3)),
			advancingHz: Number((((ticks.size - 1) * 1000) / elapsed).toFixed(3)),
			gapsBetweenAdvancingSlots: slotIndices.at(-1) - slotIndices[0] + 1 - ticks.size,
			overFrameBudget: samples.filter((s) => s.total >= 1000 / 60).length,
			senderDiscontinuities,
			editorGaps,
			editorGpuMsPerTick: Number(
				(samples.reduce((sum, s) => sum + (s.editorView ?? 0), 0) / samples.length).toFixed(4)
			),
			meanFrameGpuMs: Number(
				(samples.reduce((sum, s) => sum + s.total, 0) / samples.length).toFixed(4)
			),
			fanout,
			editor,
			stores: stores.size,
			extents: [...extents],
			statuses,
			passCount,
			population: populationSummary(populations),
			timings
		};
	}

	return { add, finish };
}
