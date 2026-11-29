import assert from 'node:assert/strict';

const periodMs = 1000 / 60;
const clockRoundingMs = 1;

function statistics(values) {
	if (!values.length) return { count: 0, median: null, p95: null, p99: null, max: null };
	const sorted = values.toSorted((a, b) => a - b);
	const rank = (p) => sorted[Math.ceil(sorted.length * p) - 1];
	return {
		count: sorted.length,
		median: rank(0.5),
		p95: rank(0.95),
		p99: rank(0.99),
		max: sorted.at(-1)
	};
}

function clockBounds(probes, toMs) {
	assert(probes.length >= 2);
	for (const { before, qpc, after } of probes) {
		assert(
			Number.isSafeInteger(qpc) &&
				Number.isFinite(before) &&
				Number.isFinite(after) &&
				after >= before
		);
	}
	const low = Math.max(...probes.map(({ qpc, after }) => toMs(qpc) - after)) - clockRoundingMs;
	const high = Math.min(...probes.map(({ qpc, before }) => toMs(qpc) - before)) + clockRoundingMs;
	assert(low <= high, 'page and QPC clocks are inconsistent');
	return { low, high };
}

export function analyzeWebCadence(source, rows) {
	const first = rows.find((row) => row.kind === 'consumer_config');
	const final = rows.find((row) => row.kind === 'consumer_final');
	const frequency = first.qpc_frequency;
	assert(Number.isSafeInteger(frequency) && frequency > 0);
	const toMs = (qpc) => (qpc * 1000) / frequency;
	const opening = clockBounds(source.openingClock, toMs);
	const closing = clockBounds(source.closingClock, toMs);
	assert(
		opening.low <= closing.high && closing.low <= opening.high,
		'page clock offset must stay consistent'
	);
	const offset = {
		low: Math.min(opening.low, closing.low),
		high: Math.max(opening.high, closing.high)
	};
	assert(offset.high - offset.low <= periodMs, 'clock uncertainty exceeds one output period');
	const sampleQpc = {
		frequency,
		begin: Math.ceil(((source.begin + offset.high) * frequency) / 1000),
		end: Math.floor(((source.end + offset.low) * frequency) / 1000)
	};
	assert(
		first.consumer.descriptor.extent.width === 1920 &&
			first.consumer.descriptor.extent.height === 1080
	);
	assert(
		toMs(final.final_readback_begin_qpc) >= source.end + offset.high,
		'receiver stopped during measurement'
	);

	const frames = rows.filter(({ kind }) => kind === 'consumer_frame').map(({ frame }) => frame);
	assert.equal(frames.length, final.consumer.logged_frames);
	assert.equal(frames.length, final.consumer.receive_copies);
	for (const key of ['failed_receives', 'mismatch', 'overflow'])
		assert.equal(final.consumer[key], 0, key);
	assert(frames.length > 0, 'no output from the independent Screen receiver');
	assert(
		toMs(frames[0].receive_begin_qpc) < source.begin + offset.low,
		'receiver missed the beginning of the sample'
	);
	const handle = frames[0].spout_image?.shared_handle;
	assert(handle, 'missing exact Spout image identity');
	assert(source.frames.length > 0, 'page produced no frames');
	const produced = new Map();
	const sourceIntervals = [];
	for (const frame of source.frames) {
		assert(Number.isSafeInteger(frame.frame) && frame.frame > 0 && frame.frame < 2 ** 20);
		assert(frame.beforeDraw >= source.begin && frame.beforeDraw < source.end);
		const prior = source.frames[produced.size - 1];
		if (prior) {
			assert(frame.frame === prior.frame + 1 && frame.beforeDraw >= prior.beforeDraw);
			sourceIntervals.push(frame.beforeDraw - prior.beforeDraw);
		}
		produced.set(frame.frame, frame.beforeDraw);
	}

	const firstCompletion = new Map();
	const receiveIntervals = [];
	let decodeFailures = 0;
	let repeatedSourceFrames = 0;
	let reversedSourceFrames = 0;
	let skippedReceiverVersions = 0;
	let priorVersion;
	let priorReceive;
	let latestSourceFrame = 0;
	for (const observation of frames) {
		const receive = toMs(observation.receive_begin_qpc);
		const complete = toMs(observation.completion_observed_qpc);
		const version = observation.spout_image?.frame;
		assert(observation.spout_image?.shared_handle === handle && Number.isSafeInteger(version));
		assert(
			Number.isSafeInteger(observation.receive_begin_qpc) &&
				Number.isSafeInteger(observation.completion_observed_qpc)
		);
		assert(complete >= receive && (priorVersion === undefined || version > priorVersion));
		const code = observation.binary_frame_code.Ok;
		if (receive >= source.begin + offset.high && receive < source.end + offset.low) {
			if (priorReceive !== undefined) {
				receiveIntervals.push(receive - priorReceive);
				skippedReceiverVersions += version - priorVersion - 1;
			}
			priorReceive = receive;
			if (code === undefined) decodeFailures++;
			else if (code === latestSourceFrame) repeatedSourceFrames++;
			else if (code < latestSourceFrame) reversedSourceFrames++;
			else latestSourceFrame = code;
		}
		priorVersion = version;
		if (produced.has(code) && !firstCompletion.has(code)) firstCompletion.set(code, complete);
	}

	const ages = [];
	for (const [frame, beforeDraw] of produced) {
		const complete = firstCompletion.get(frame);
		if (complete === undefined) continue;
		const upper = complete - (beforeDraw + offset.low);
		assert(upper >= 0, `receiver observed source frame ${frame} before the page drew it`);
		ages.push(upper);
	}
	const expectedFrames = Math.round((source.end - source.begin) / periodMs);
	const missingSourceFrames = produced.size - ages.length;
	const distinctFrameShortfall = Math.max(0, expectedFrames - ages.length) / expectedFrames;
	const deliveryMissRate = Math.max(distinctFrameShortfall, missingSourceFrames / produced.size);
	const rank = Math.ceil(produced.size * 0.95);
	const sourceToSpoutP95UpperMs =
		ages.length >= rank ? ages.toSorted((a, b) => a - b)[rank - 1] : null;
	return {
		endpoint: 'Independent same-adapter Spout readback',
		sampleQpc,
		expectedFrames,
		producedFrames: produced.size,
		observedUniqueSourceFrames: ages.length,
		missingSourceFrames,
		deliveryMissRate,
		decodeFailures,
		repeatedSourceFrames,
		reversedSourceFrames,
		skippedReceiverVersions,
		clockUncertaintyMs: offset.high - offset.low,
		sourceIntervalsMs: statistics(sourceIntervals),
		receiveIntervalsMs: statistics(receiveIntervals),
		observedSourceToReceiverUpperMs: statistics(ages),
		sourceToSpoutP95UpperMs,
		meetsBudgets:
			decodeFailures === 0 &&
			reversedSourceFrames === 0 &&
			skippedReceiverVersions === 0 &&
			deliveryMissRate <= 0.001 &&
			sourceToSpoutP95UpperMs !== null &&
			sourceToSpoutP95UpperMs <= 3 * periodMs
	};
}
