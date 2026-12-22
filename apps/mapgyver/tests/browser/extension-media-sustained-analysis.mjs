import assert from 'node:assert/strict';
import { createReadStream } from 'node:fs';
import { readdir, readFile } from 'node:fs/promises';
import path from 'node:path';
import { createInterface } from 'node:readline';
import { pixelFrames, recordedSources } from './particle-screen-recording.mjs';

const decodeSize = { width: 192, height: 108 };
const decodeSettings = { windowsHide: true };
export const tokenKey = ({ device, serial }) => `${device.runtime}/${device.generation}/${serial}`;
const cpuMs = (interval, frequency) => (interval.end - interval.begin) * 1000 / frequency;
const exactInteger = (_, value, context) =>
	Number.isInteger(value) && !Number.isSafeInteger(value) ? context.source : value;

export function distribution(values) {
	if (!values.length) return null;
	const sorted = values.toSorted((a, b) => a - b);
	const quantile = (q) => sorted[Math.ceil(sorted.length * q) - 1];
	return { count: values.length, p50: quantile(0.5), p95: quantile(0.95),
		p99: quantile(0.99), max: sorted.at(-1) };
}

function selectPixels(frame, kind) {
	const { width, height } = decodeSize;
	const coordinates = kind === 'canvas' ?
		[[0.5, 0.5], [0.25, 0.75], [0.875, 0.875]] : [[0.5, 0.8125], [0.875, 0.875]];
	return coordinates.map(([x, y]) => {
		const offset = 3 * (Math.floor(y * height) * width + Math.floor(x * width));
		return Array.from(frame.subarray(offset, offset + 3));
	});
}

function pixelMatches(pixels, kind, expected) {
	const pixel = (name, [r, g, b]) => {
		const [primary, ...other] = name === 'red' ? [r, g, b] :
			name === 'blue' ? [b, r, g] : [g, r, b];
		return primary >= 215 && Math.max(...other) <= 16;
	};
	return pixel(expected, pixels[0]) &&
		(kind === 'feedback' || pixel('green', pixels[1])) &&
		Math.max(...pixels.at(-1)) <= 16;
}

export async function inspectMediaPixels(file, kind, expected) {
	let pixels;
	for await (const frame of pixelFrames(file, decodeSize.width, decodeSize.height, decodeSettings)) {
		assert.equal(pixels, undefined, 'the independent witness represents one frame');
		pixels = selectPixels(frame, kind);
	}
	assert(pixels && pixelMatches(pixels, kind, expected),
		`${expected} ${kind} Screen pixels: ${JSON.stringify(pixels)}`);
	return pixels;
}

export async function loadTrace(directory, receipt) {
	const [name, ...extra] = (await readdir(directory)).filter((name) => name.endsWith('.jsonl'));
	assert(name && extra.length === 0);
	const rows = createInterface({ input: createReadStream(path.join(directory, name)), crlfDelay: Infinity });
	const { firstSlot, slots, cadence, device } = receipt.window;
	const frames = new Map();
	const schedule = new Map();
	let header, footer, profile;
	let events = 0, snapshots = 0;
	let peakOwnedTexels = 0, peakPrivateBytes = 0, minLocalBudget;
	const readbackRows = [];
	for await (const line of rows) {
		const row = JSON.parse(line, exactInteger);
		assert(!footer, 'the trace footer is terminal');
		if (!header) {
			header = row;
			assert.equal(row.kind, 'capture');
			assert.equal(row.process_id, receipt.pid);
			assert(row.qpc_frequency > 0);
			continue;
		}
		if (row.kind === 'snapshot') {
			profile = row;
			snapshots++;
			peakOwnedTexels = Math.max(peakOwnedTexels, row.allocations.owned_texel_bytes);
			peakPrivateBytes = Math.max(peakPrivateBytes, row.process.memory?.private_bytes ?? 0);
			const budget = row.adapter_memory?.local?.budget_bytes;
			if (budget > 0) minLocalBudget = Math.min(minLocalBudget ?? budget, budget);
			continue;
		}
		if (row.kind === 'capture_end') {
			footer = row.summary;
			continue;
		}
		assert.equal(row.kind, 'diagnostic');
		events++;
		const entry = row.event.Schedule;
		if (entry?.cadence === cadence && entry.disposition !== 'Fence' &&
			entry.frame_index >= firstSlot && entry.frame_index < firstSlot + slots) {
			assert.deepEqual(entry.device, device);
			assert.equal(entry.rate_numerator, 60);
			assert.equal(entry.rate_denominator, 1);
			assert(!schedule.has(entry.frame_index), 'a slot appears once');
			schedule.set(entry.frame_index, entry);
		}
		for (const type of ['FrameCpu', 'Gpu', 'GpuPass', 'Output', 'SourceUse']) {
			const event = row.event[type];
			if (!event?.token || event.token.device.runtime !== device.runtime ||
				event.token.device.generation !== device.generation) continue;
			if (type === 'Gpu' && event.context !== 'Renderer') continue;
			const key = tokenKey(event.token);
			if (!frames.has(key)) frames.set(key, { GpuPass: [], Output: [], SourceUse: [] });
			const batch = frames.get(key);
			if (type === 'GpuPass' || type === 'Output' || type === 'SourceUse') batch[type].push(event);
			else {
				assert.equal(batch[type], undefined, `one ${type} for ${key}`);
				batch[type] = event;
			}
			if (receipt.recording && (type === 'Output' || type === 'FrameCpu')) readbackRows.push(row);
		}
	}
	assert(footer && profile, 'a completed capture with allocation observations is required');
	assert.equal(footer.events, events);
	assert.equal(footer.snapshots, snapshots);
	assert.equal(footer.duration_limit, false);
	for (const member of ['queued', 'dropped_full', 'clock_failures']) assert.equal(footer.diagnostics[member], 0);
	assert.equal(footer.diagnostics.drained, events);
	assert.equal(profile.native.initialized, false);
	assert.equal(profile.allocations.owned_texel_bytes, 0);
	assert.equal(profile.allocations.plan.live, 0);
	return { frames, schedule, readbackRows, frequency: header.qpc_frequency,
		trace: name, events, snapshots, peakOwnedTexels, peakPrivateBytes, minLocalBudget };
}

async function analyzeTake(receipt, measured, rows, previewSlots, screenSlots) {
	const { folder } = receipt.recording;
	const { frameTimeline, ...manifest } = JSON.parse(await readFile(path.join(folder, 'take.json'), 'utf8'), exactInteger);
	const sourceCount = recordedSources(frameTimeline, manifest).distinctReadbacks;
	assert.equal(manifest.realtime, true);
	assert.equal(manifest.frameRate, 60);
	assert.deepEqual(manifest.resolution, [receipt.extent.width, receipt.extent.height]);
	assert.equal(manifest.frameCount, receipt.recording.frames);
	assert.equal(manifest.tracks[0].source.kind, 'Screen');
	const byToken = new Map();
	for (const { event } of rows) {
		const row = event.FrameCpu ?? event.Output;
		const key = tokenKey(row.token);
		if (!byToken.has(key)) byToken.set(key, { outputs: [] });
		const frame = byToken.get(key);
		if (event.FrameCpu) frame.plan = row.generation.identity;
		else frame.outputs.push(row);
	}
	const take = frameTimeline.spans.flatMap((span) => {
		const key = tokenKey(span.source.submission);
		const frame = byToken.get(key);
		assert(frame, 'accepted take image must join to a submission');
		assert.deepEqual(span.source.plan, frame.plan);
		assert(frame.outputs.some((row) => row.output === span.source.output && row.outcome === 'Accepted'));
		return Array.from({ length: span.copies }, () => ({
			slot: measured.get(key), repeated: span.repeated
		}));
	});
	let decoded = 0, red = 0, blue = 0, checked = 0, repeats = 0, unrecognized = 0, settling = 0;
	let firstBlueSlot;
	const unique = new Set();
	let shared = 0;
	for await (const frame of pixelFrames(path.join(folder, manifest.tracks[0].file),
		decodeSize.width, decodeSize.height, decodeSettings)) {
		const { slot, repeated } = take[decoded++];
		if (slot === undefined) continue;
		if (repeated) repeats++;
		else {
			unique.add(slot);
			if (previewSlots.has(slot) && screenSlots.has(slot)) shared++;
		}
		const edit = receipt.edit;
		const settleSlots = receipt.mode === 'smoke' ? 9 : 60;
		checked++;
		const pixels = selectPixels(frame, receipt.kind);
		const isBlue = pixelMatches(pixels, receipt.kind, 'blue');
		if (isBlue) firstBlueSlot ??= slot;
		// The paint must remain present while the edit moves through plan preparation.
		if (edit && slot >= edit.before && slot <= edit.after + settleSlots) {
			settling++;
			if (!isBlue && !pixelMatches(pixels, receipt.kind, 'red')) unrecognized++;
			continue;
		}
		const expected = edit && slot > edit.after ? 'blue' : 'red';
		if (pixelMatches(pixels, receipt.kind, expected)) {
			if (expected === 'red') red++;
			else blue++;
		} else unrecognized++;
	}
	assert.equal(decoded, manifest.frameCount);
	return { decoded, distinctReadbacks: sourceCount, measuredFresh: unique.size, measuredRepeats: repeats, shared,
		checked, red, blue, settling, firstBlueSlot, unexpectedPixels: unrecognized };
}

export async function analyzeMediaCapture(directory, receipt, physicalPresentation) {
	const { frames, schedule, readbackRows, frequency, ...trace } = await loadTrace(directory, receipt);
	const measured = new Map();
	const previewSlots = new Set(), screenSlots = new Set(physicalPresentation?.acceptedSlots);
	const rendererWall = [], rendererCpu = [], rendererGpu = [];
	let busy = 0, noDemand = 0, lateScreen = physicalPresentation?.late ?? 0;
	let missingScreen = 0, acceptedScreen = 0, latePreview = 0;
	let fullPassQueries = 0, badAdvance = 0;
	let computePasses = 0, renderedPasses = 0, reusedPasses = 0;
	let minSerial = Infinity, maxSerial = 0;
	const failures = [];
	for (const [slot, entry] of schedule) {
		if (entry.disposition !== 'Submitted') {
			if (entry.disposition === 'Busy') busy++;
			else noDemand++;
			continue;
		}
		const key = tokenKey(entry.token);
		assert(!measured.has(key), 'one distinct submission per scheduled frame');
		measured.set(key, slot);
		minSerial = Math.min(minSerial, entry.token.serial);
		maxSerial = Math.max(maxSerial, entry.token.serial);
		const { FrameCpu: cpu, Gpu: gpu, GpuPass: passes, Output: outputs } = frames.get(key);
		if (cpu.wall) rendererWall.push(cpuMs(cpu.wall, frequency));
		if (cpu.thread_cpu) rendererCpu.push((cpu.thread_cpu.kernel_100ns + cpu.thread_cpu.user_100ns) / 10000);
		renderedPasses += cpu.rendered_passes;
		reusedPasses += cpu.reused_passes;
		if (gpu?.status === 'Valid') {
			rendererGpu.push(Number(BigInt(gpu.end) - BigInt(gpu.begin)) * 1000 / gpu.frequency);
			if (gpu.passes?.status === 'Valid' && gpu.passes.requested === gpu.passes.recorded &&
				passes.length === gpu.passes.recorded &&
				passes.every((pass, index) => pass.ordinal === index)) {
				fullPassQueries++;
				const computes = passes.filter(({ work }) => work.Render?.stage === 'Compute');
				computePasses += computes.length;
				if (receipt.kind === 'feedback' ?
					computes.length !== 1 || computes[0].work.Render.width !== receipt.extent.width ||
					computes[0].work.Render.height !== receipt.extent.height : computes.length !== 0) badAdvance++;
			}
		}
		const published = outputs.filter(({ spout_image, outcome }) => spout_image && outcome === 'Accepted');
		assert(published.length <= 1, 'one mapped Screen in the fixture');
		const preview = outputs.find(({ output, window_present, outcome }) =>
			output === 1 && window_present && outcome === 'Accepted');
		assert(entry.clock.Qpc, 'publication deadlines require the exact QPC mapping');
		if (preview) {
			previewSlots.add(slot);
			if (preview.consumer_api.end >= entry.clock.Qpc.slot_end_qpc) latePreview++;
		}
		if (physicalPresentation ? screenSlots.has(slot) : published.length) {
			screenSlots.add(slot);
			acceptedScreen++;
			if (!physicalPresentation && published[0].consumer_api.end >= entry.clock.Qpc.slot_end_qpc) lateScreen++;
		} else missingScreen++;
	}
	const unscheduledComputes = [...frames].filter(([key, batch]) =>
		!measured.has(key) && batch.FrameCpu &&
		batch.FrameCpu.token.serial >= minSerial && batch.FrameCpu.token.serial <= maxSerial &&
		batch.GpuPass.some(({ work }) => work.Render?.stage === 'Compute')).length;
	const skipped = receipt.window.slots - schedule.size;
	assert(skipped >= 0);
	const missed = skipped + busy + noDemand + lateScreen + missingScreen;
	const timings = {
		cpuWallMs: distribution(rendererWall), cpuThreadMs: distribution(rendererCpu),
		gpuMs: distribution(rendererGpu)
	};
	const take = receipt.recording && await analyzeTake(receipt, measured, readbackRows, previewSlots, screenSlots);
	const previewMisses = receipt.scenario === 'screen' ? null :
		receipt.window.slots - previewSlots.size + latePreview;
	const recorderGaps = take ? receipt.window.slots - take.measuredFresh : null;
	if (measured.size !== fullPassQueries) failures.push('Incomplete GPU pass-query coverage');
	if (badAdvance || unscheduledComputes) failures.push('Compute work count or extent differed from the source tick contract');
	if (receipt.scenario === 'screen' && previewSlots.size) failures.push('Preview was active in Screen-only capture');
	if (receipt.scenario !== 'screen' && !take?.shared) failures.push('Shared Preview and Recorder work was not observed');
	if (!acceptedScreen) failures.push('Mapped Screen delivery was absent');
	if (take && (!take.red || (receipt.edit && !take.blue) || take.unexpectedPixels))
		failures.push('The encoded take disagreed with the stable pixel reference');
	if (receipt.mode === 'qualification') {
		if (missed / receipt.window.slots > 0.001) failures.push('Mapped Screen missed the 0.1% deadline limit');
		if (previewMisses !== null && previewMisses / receipt.window.slots > 0.001)
			failures.push('Native Preview missed the 0.1% submission deadline limit');
		if (recorderGaps !== null && recorderGaps / receipt.window.slots > 0.001)
			failures.push('Recorder readback gaps exceeded 0.1% of scheduled slots');
		if (!timings.gpuMs || timings.gpuMs.p95 > 12 || timings.gpuMs.p99 > 16.667) failures.push('GPU timing budget exceeded');
		// Inclusive single-thread wall time bounds active CPU work despite the
		// coarse OS CPU accounting tick. Keep both distributions in the receipt.
		if (!timings.cpuWallMs || timings.cpuWallMs.p95 > 4 || timings.cpuWallMs.p99 > 8)
			failures.push('CPU submission work budget exceeded');
		if (trace.peakOwnedTexels > 512 * 1024 ** 2 || !trace.minLocalBudget ||
			trace.peakOwnedTexels > trace.minLocalBudget / 2) failures.push('Owned texel or adapter budget failed');
		if (trace.peakPrivateBytes > 1024 ** 3) failures.push('App private memory budget exceeded');
	}
	return {
		...receipt, ...trace, skipped, busy, noDemand, lateScreen, missingScreen,
		acceptedScreen, acceptedPreview: previewSlots.size, latePreview, previewMisses,
		recorderGaps, submitted: measured.size, missed,
		computePasses, badAdvance, unscheduledComputes, renderedPasses, reusedPasses, fullPassQueries, timings, take, failures,
		physicalDisplayFrames: physicalPresentation ?? null
	};
}
