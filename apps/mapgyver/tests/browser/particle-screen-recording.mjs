import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { once } from 'node:events';
import { readFile } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';

export async function screenRecording({
	post,
	intent,
	refresh,
	find,
	set,
	screen,
	directory,
	extent
}) {
	const invoke = async (operation, payload) =>
		(
			await intent({
				kind: 'invokeAppOperation',
				namespace: 'mapgyver.recorder',
				operation,
				payload
			})
		).result.value;
	const inspect = () => invoke('inspect', null);
	const { recorder } = await inspect();
	const edit = (kind, extra) => invoke('edit', { kind, recorder, ...extra });
	await edit('addTrack', { source: screen.id });
	await refresh();
	const node = find(recorder);
	await set(node, 'directory', { Str: path.join(directory, 'takes') });
	await set(node, 'codec', { Enum: 'H.264' });
	await set(node, 'extent', { Vec2: [extent.width, extent.height] });
	await set(node, 'fps', { Int: 60 });
	await set(node, 'realtime', { Bool: true });
	await set(node, 'reset_time', { Bool: false });
	assert((await post('project-save', { path: path.join(directory, 'recorded.mapgyver') })).ok);
	async function phase(name) {
		const deadline = Date.now() + 24000;
		for (;;) {
			const { status } = await inspect();
			if (status.phase === name) return status;
			assert(status.phase !== 'failed' && Date.now() < deadline, JSON.stringify(status));
			await delay(40);
		}
	}
	return {
		status: async () => (await inspect()).status,
		async start() {
			await edit('start');
			await phase('recording');
		},
		async stop() {
			await edit('stop');
			return phase('saved');
		}
	};
}

const deviceKey = (device) => `${device.runtime}/${device.generation}`;
const tokenKey = (token) => `${deviceKey(token.device)}/${token.serial}`;

// The compressed take supplies presentation order and time. The Recorder
// supplies the accepted source of each input in that order. Join those
// sources to the exact runtime, device and output in the renderer trace.
export function recordedSources(timeline, manifest, delivery) {
	assert.equal(timeline.incomplete, false);
	const sources = new Map();
	let ordinal = 0;
	let repeats = 0;
	let prior;
	for (const { track, firstFrame, copies, repeated, source } of timeline.spans) {
		assert.equal(track, 0, 'the fixture records a single Screen');
		assert.equal(firstFrame, ordinal, 'continuous encoder input order');
		assert(Number.isSafeInteger(copies) && copies > 0);
		assert.equal(typeof repeated, 'boolean');
		if (repeated) {
			assert.deepEqual(source, prior, 'repeated frame holds its original readback');
			repeats += copies;
		} else {
			assert.equal(copies, 1);
			const key = tokenKey(source.submission);
			assert(!sources.has(key), 'a fresh readback is encoded once');
			if (prior) {
				assert.equal(deviceKey(source.submission.device), deviceKey(prior.submission.device));
				assert(BigInt(source.submission.serial) > BigInt(prior.submission.serial));
				assert.equal(String(source.output), String(prior.output));
			}
			sources.set(key, source);
		}
		prior = source;
		ordinal += copies;
	}
	assert.equal(ordinal, manifest.frameCount);
	assert.equal(repeats, manifest.repeatedVideoFrames);
	const result = { distinctReadbacks: sources.size };
	if (!delivery) return result;
	const { logs, begin, end, physicalScreenSerials } = delivery;
	const device = deviceKey(begin.device);
	const repeatedInMeasurement = timeline.spans.reduce((count, { source, repeated, copies }) => {
		const { device: sourceDevice, serial } = source.submission;
		return repeated && deviceKey(sourceDevice) === device &&
			serial >= begin.serial && serial <= end.serial ? count + copies : count;
	}, 0);
	const output = String(prior?.output);
	const attempts = new Map();
	const advancing = new Set();
	const byFrame = new Map();
	for (const log of logs) {
		for (const { event } of log) {
			const cpu = event?.FrameCpu;
			const out = event?.Output;
			const step = event?.Procedure;
			const token = (cpu ?? out ?? step)?.token;
			if (!token || deviceKey(token.device) !== device) continue;
			const key = tokenKey(token);
			if (out || cpu) {
				if (!byFrame.has(key)) byFrame.set(key, { outputs: [] });
				const frame = byFrame.get(key);
				if (cpu) frame.plan = cpu.generation.identity;
				if (out) frame.outputs.push(out);
			}
			if (step?.step_ns > 0 && token.serial >= begin.serial && token.serial <= end.serial)
				advancing.add(key);
		}
	}
	let shared = 0;
	let encoded = 0;
	for (const [key, source] of sources) {
		const frame = byFrame.get(key);
		assert(frame, 'every recorded readback has a renderer submission');
		assert.deepEqual(frame.plan, source.plan, 'recorded readback has the exact installed plan');
		const accepted = frame.outputs.filter((out) => out.outcome === 'Accepted');
		assert(accepted.some((out) => String(out.output) === output), 'recorded readback was admitted');
		if (!advancing.has(key)) continue;
		encoded++;
		const screen = physicalScreenSerials?.has(source.submission.serial) ??
			accepted.some((out) => out.spout_image);
		if (accepted.some((out) => out.window_present && out.output === 1) && screen)
			shared++;
	}
	let acceptedWithoutEncodedFrame = 0;
	for (const key of advancing) {
		const endpoint = byFrame.get(key)?.outputs.find((out) => String(out.output) === output);
		const outcome = typeof endpoint?.outcome === 'object'
			? Object.keys(endpoint.outcome)[0]
			: endpoint?.outcome ?? 'NotSubmitted';
		attempts.set(outcome, (attempts.get(outcome) ?? 0) + 1);
		if (outcome === 'Accepted' && !sources.has(key)) acceptedWithoutEncodedFrame++;
	}
	return {
		...result,
		output,
		advancing: advancing.size,
		encoded,
		shared,
		repeatedInMeasurement,
		acceptedWithoutEncodedFrame,
		readbackAttempts: Object.fromEntries(attempts)
	};
}

export async function* pixelFrames(file, width, height, settings) {
	const bytes = width * height * 3;
	const decoder = spawn(
		process.env.MAPGYVER_RECORDER_FFMPEG ?? 'ffmpeg',
		[
			'-v',
			'error',
			'-i',
			file,
			'-filter_threads',
			'1',
			'-vf',
			`scale=${width}:${height}:flags=area,format=rgb24`,
			'-fps_mode',
			'passthrough',
			'-an',
			'-c:v',
			'rawvideo',
			'-threads',
			'1',
			'-f',
			'rawvideo',
			'pipe:1'
		],
		{ ...settings, stdio: ['ignore', 'pipe', 'pipe'] }
	);
	let errors = '';
	decoder.stderr.on('data', (chunk) => {
		errors = (errors + chunk.toString('utf8')).slice(-8192);
	});
	const closed = once(decoder, 'close');
	closed.catch(() => {});
	let tail = Buffer.alloc(0);
	try {
		for await (const chunk of decoder.stdout) {
			const block = tail.length ? Buffer.concat([tail, chunk]) : chunk;
			const end = block.length - (block.length % bytes);
			for (let offset = 0; offset < end; offset += bytes)
				yield block.subarray(offset, offset + bytes);
			tail = block.subarray(end);
		}
		const [code, signal] = await closed;
		assert.equal(code, 0, `FFmpeg decode exited with ${signal ?? code}\n${errors}`);
		assert.equal(tail.length, 0, 'FFmpeg returned a partial video frame');
	} finally {
		if (decoder.exitCode === null && decoder.signalCode === null) decoder.kill();
		await closed.catch(() => {});
	}
}

// Run after the renderer has closed so decoding cannot compete with the measured take.
export async function verifyRecording(saved, extent, { concert = false, delivery } = {}) {
	const { frameTimeline, ...manifest } = JSON.parse(
		await readFile(path.join(saved.folder, 'take.json'), 'utf8'),
		(_, value, context) =>
			Number.isInteger(value) && !Number.isSafeInteger(value) ? context.source : value
	);
	if (delivery) assert(frameTimeline, 'expected Recorder frame timeline');
	assert.equal(manifest.realtime, true);
	assert.equal(manifest.frameRate, 60);
	assert.deepEqual(manifest.resolution, [extent.width, extent.height]);
	assert.equal(manifest.frameCount, saved.frames);
	assert.equal(manifest.tracks.length, 1);
	assert.equal(manifest.tracks[0].source.kind, 'Screen');
	assert(manifest.frameCount > 300);
	const file = path.join(saved.folder, manifest.tracks[0].file);
	const settings = { windowsHide: true, timeout: 60000 + manifest.frameCount * 8 };
	const {
		streams: [stream],
		frames
	} = JSON.parse(
		execFileSync(
			'ffprobe',
			[
				'-v',
				'error',
				'-count_frames',
				'-select_streams',
				'v:0',
				'-show_frames',
				'-show_entries',
				'stream=codec_name,width,height,r_frame_rate,avg_frame_rate,nb_read_frames,time_base:frame=best_effort_timestamp',
				'-of',
				'json',
				file
			],
			{ ...settings, maxBuffer: 1024 * 1024 + manifest.frameCount * 80, encoding: 'utf8' }
		)
	);
	assert.equal(stream.codec_name, 'h264');
	assert.equal(stream.width, extent.width);
	assert.equal(stream.height, extent.height);
	assert.equal(stream.r_frame_rate, '60/1');
	assert.equal(stream.avg_frame_rate, '60/1');
	assert.equal(Number(stream.nb_read_frames), manifest.frameCount);
	assert.equal(frames.length, manifest.frameCount);
	const [unit, scale] = stream.time_base.split('/').map(BigInt);
	for (const [ordinal, frame] of frames.entries()) {
		assert.equal(BigInt(frame.best_effort_timestamp) * unit * 60n, BigInt(ordinal) * scale);
	}
	const sequences = frameTimeline && recordedSources(frameTimeline, manifest, delivery);
	if (manifest.receivedVideoFrames !== undefined) {
		const encodedSourceFrames = manifest.frameCount - manifest.repeatedVideoFrames;
		assert(Number.isSafeInteger(manifest.receivedVideoFrames));
		assert(Number.isSafeInteger(manifest.discardedQueuedVideoFrames));
		assert(encodedSourceFrames > 0);
		assert(manifest.receivedVideoFrames >= encodedSourceFrames + manifest.discardedQueuedVideoFrames);
	}
	const width = 64;
	const height = 36;
	const bytes = width * height * 3;
	let decodedFrames = 0;
	let previousFrame;
	let identicalNeighbors = 0;
	let framesWithCyan = 0;
	let framesWithLights = 0;
	let blackoutFrames = 0;
	let lastLitFrame = -1;
	const blackoutRuns = [];
	let darkRun;
	for await (const frame of pixelFrames(file, width, height, settings)) {
		const ordinal = decodedFrames++;
		assert(ordinal < manifest.frameCount, 'unexpected extra decoded frame');
		if (previousFrame && frame.equals(previousFrame)) identicalNeighbors++;
		previousFrame = frame;
		if (concert) {
			let visible = 0;
			for (let i = 0; i < bytes; i += 3)
				if (Math.max(frame[i], frame[i + 1], frame[i + 2]) > 12) visible++;
			if (visible > (width * height) / 10) {
				framesWithLights++;
				lastLitFrame = ordinal;
			}
			if (visible === 0) {
				blackoutFrames++;
				darkRun ??= { first: ordinal, length: 0, followsLight: framesWithLights > 0 };
				darkRun.length++;
			} else if (darkRun) {
				if (darkRun.followsLight)
					blackoutRuns.push({ first: darkRun.first, length: darkRun.length });
				darkRun = undefined;
			}
			continue;
		}
		let cyan = 0;
		for (let i = 0; i < bytes; i += 3)
			if (Math.min(frame[i + 1], frame[i + 2]) - frame[i] > 16) cyan++;
		if (cyan > (width * height) / 2) framesWithCyan++;
	}
	assert.equal(decodedFrames, manifest.frameCount);
	const heldBlackouts = blackoutRuns.filter(({ first, length }) => first + length <= lastLitFrame);
	if (concert) {
		assert(framesWithLights > manifest.frameCount * 0.75, 'the recording includes the lit concert');
		assert(
			heldBlackouts.some(({ length }) => length > 2),
			'a recorded blackout has lit frames on both sides'
		);
	} else {
		assert(
			framesWithCyan > manifest.frameCount * 0.9,
			'the recording must contain the particle Screen'
		);
	}
	return {
		...manifest,
		codec: stream.codec_name,
		decodedFrames: Number(stream.nb_read_frames),
		identicalNeighbors,
		...(sequences && { delivery: sequences }),
		...(concert
			? { framesWithLights, blackoutFrames, blackoutRuns: heldBlackouts }
			: { framesWithCyan })
	};
}
