import assert from 'node:assert/strict';
import { createReadStream } from 'node:fs';
import { open, readdir, stat } from 'node:fs/promises';
import path from 'node:path';
import { checkPassCaptureEnd, createPassSummary } from './particle-pass-analysis.mjs';

const blockFrames = 1024;
const measuredEvents = new Set(['Procedure', 'Gpu', 'GpuPass', 'FrameCpu', 'Output', 'Schedule']);
const gpuTicks = new Set(['begin', 'end', 'renderer_inputs_end', 'renderer_render_end']);
const exactInteger = (key, value, context) =>
	Number.isInteger(value) && !Number.isSafeInteger(value)
		? gpuTicks.has(key)
			? BigInt(context.source)
			: context.source
		: value;
const matchesDevice = ({ device }, expected) =>
	device.runtime === expected.runtime && device.generation === expected.generation;

async function files(directory) {
	return (await readdir(directory))
		.filter((name) => name.startsWith('native-') && name.endsWith('.jsonl'))
		.map((name) => path.join(directory, name));
}

// The trace writer appends a newline after each complete JSON record. Keep byte
// coordinates so a second pass can read all rows for a submission block even
// when GPU results arrived after later CPU submissions.
async function* traceLines(file, start = 0, end) {
	let carry = Buffer.alloc(0);
	let position = start;
	for await (const chunk of createReadStream(file, { start, end })) {
		const data = carry.length ? Buffer.concat([carry, chunk]) : chunk;
		let first = 0;
		for (let newline; (newline = data.indexOf(10, first)) !== -1; ) {
			const next = position + newline - first + 1;
			yield { text: data.toString('utf8', first, newline), start: position, end: next - 1 };
			position = next;
			first = newline + 1;
		}
		carry = data.subarray(first);
	}
	assert.equal(carry.length, 0, 'capture has an unfinished JSON row');
}

// The active renderer is still writing when the window markers are sampled.
// Read backwards to the newest complete advancing row without parsing the
// accumulated capture or returning a torn record.
async function latestTraceRecord(directory, marker, select) {
	const traces = await Promise.all(
		(await files(directory)).map(async (file) => ({ file, time: (await stat(file)).mtimeMs }))
	);
	for (const { file } of traces.toSorted((a, b) => b.time - a.time)) {
		const input = await open(file, 'r');
		try {
			let end = (await input.stat()).size;
			let prefix = Buffer.alloc(0);
			while (end > 0) {
				const start = Math.max(0, end - 64 * 1024);
				const bytes = Buffer.allocUnsafe(end - start);
				const { bytesRead } = await input.read(bytes, 0, bytes.length, start);
				assert.equal(bytesRead, bytes.length, 'capture shrank while reading its tail');
				const data = prefix.length ? Buffer.concat([bytes, prefix]) : bytes;
				const last = data.lastIndexOf(10) + 1;
				const first = start ? data.indexOf(10) + 1 : 0;
				if (last > first) {
					const lines = data.toString('utf8', first, last).split('\n');
					for (const line of lines.reverse()) {
						if (!line.includes(marker)) continue;
						const match = select(JSON.parse(line));
						if (match !== undefined) return match;
					}
				}
				prefix = data.subarray(0, first || data.length);
				end = start;
			}
		} finally {
			await input.close();
		}
	}
}

export async function latestFullPool(directory) {
	const token = await latestTraceRecord(directory, '"Procedure":', ({ event }) => {
		const step = event?.Procedure;
		if (step?.step_ns > 0 && step.elements === 1_000_009) return step.token;
	});
	assert(token, 'no advancing full-capacity procedure');
	return token;
}

export async function latestNativeAdapter(directory) {
	return latestTraceRecord(directory, '"kind":"snapshot"', ({ kind, native }) => {
		if (kind === 'snapshot' && native?.initialized && native.adapter) return native.adapter;
	});
}

export async function latestSubmittedSchedule(directory) {
	return latestTraceRecord(directory, '"Schedule":', ({ event }) => {
		const schedule = event?.Schedule;
		if (schedule?.disposition === 'Submitted' && schedule.rate_numerator === 60 &&
			schedule.rate_denominator === 1) return schedule;
	});
}

function deliveryRow(type, row) {
	if (type === 'FrameCpu') {
		return { event: { FrameCpu: { token: row.token, generation: { identity: row.generation.identity } } } };
	}
	if (type === 'Output') {
		return {
			event: { Output: {
				token: row.token,
				output: row.output,
				outcome: row.outcome,
				spout_image: Boolean(row.spout_image),
				window_present: Boolean(row.window_present)
			} }
		};
	}
	return { event: { Procedure: { token: row.token, step_ns: row.step_ns } } };
}

export async function analyzePassCapture(directory, details, { recording = false } = {}) {
	const { begin, end, solid } = details;
	const keepDelivery = [];
	const advancingSeen = new Set();
	const after = [];
	const windows = new Map();
	const traces = await files(directory);
	assert(traces.length > 0, 'native diagnostics are missing');
	let frequency;
	for (const file of traces) {
		let header, tail;
		let events = 0;
		for await (const line of traceLines(file)) {
			const { kind, event, ...metadata } = JSON.parse(line.text);
			if (!header) {
				assert.equal(kind, 'capture');
				header = metadata;
				continue;
			}
			assert(!tail, 'unexpected rows after the capture footer');
			if (kind === 'capture_end') {
				tail = { kind, ...metadata };
				continue;
			}
			if (!event) continue;
			events++;
			const [type, row] = Object.entries(event)[0];
			const token = row.token;
			if (!measuredEvents.has(type) || !token || !matchesDevice(token, begin.device)) continue;
			if (recording && (type === 'Output' || type === 'FrameCpu')) {
				const exact = type === 'Output' && !Number.isSafeInteger(row.output)
					? JSON.parse(line.text, exactInteger).event.Output
					: row;
				keepDelivery.push(deliveryRow(type, exact));
			}
			if (
				recording && type === 'Procedure' && row.step_ns > 0 &&
				token.serial >= begin.serial && token.serial <= end.serial &&
				!advancingSeen.has(token.serial)
			) {
				advancingSeen.add(token.serial);
				keepDelivery.push(deliveryRow(type, row));
			}
			if (token.serial >= end.serial && solid)
				after.push(JSON.parse(line.text, exactInteger));
			if (token.serial < begin.serial || token.serial > end.serial) continue;
			frequency ??= header.qpc_frequency;
			assert.equal(frequency, header.qpc_frequency);
			const block = Math.floor((token.serial - begin.serial) / blockFrames);
			if (!windows.has(block)) windows.set(block, new Map());
			const ranges = windows.get(block);
			const range = ranges.get(file);
			if (range) range.end = line.end;
			else ranges.set(file, { start: line.start, end: line.end });
		}
		checkPassCaptureEnd(tail);
		assert.equal(events, tail.summary.events, 'capture event count must match the footer');
	}
	const summary = createPassSummary(details);
	for (const [block, ranges] of [...windows].sort(([a], [b]) => a - b)) {
		const frames = new Map();
		const low = begin.serial + block * blockFrames;
		const high = Math.min(end.serial, low + blockFrames - 1);
		for (const [file, range] of ranges) {
			for await (const { text } of traceLines(file, range.start, range.end)) {
				const { event } = JSON.parse(text, exactInteger);
				if (!event) continue;
				const [type, row] = Object.entries(event)[0];
				const token = row.token;
				if (
					!measuredEvents.has(type) ||
					!token ||
					token.serial < low ||
					token.serial > high ||
					!matchesDevice(token, begin.device)
				)
					continue;
				if (!frames.has(token.serial)) frames.set(token.serial, {});
				const frame = frames.get(token.serial);
				(frame[type] ??= []).push(row);
			}
		}
		for (const [, frame] of [...frames].sort(([a], [b]) => a - b))
			summary.add(frame, frequency);
	}
	return { timing: summary.finish(), deliveryLogs: [keepDelivery], after: [after] };
}
