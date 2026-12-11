// Short, independent measurement of delivered Screen pixels, not a physical scanout test.
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { once } from 'node:events';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { createInterface } from 'node:readline';
import { setTimeout as delay } from 'node:timers/promises';
import { observeNativeAdapter } from './native-adapter.mjs';
import { openNativeEditor } from './native-editor.mjs';

const directory = path.resolve(process.argv[2] ?? `target/video-cadence-${Date.now()}`);
const rate = Number(process.argv[3] ?? 60);
assert([60, 120].includes(rate), 'use 60 or 120 fps');
const width = 1920;
const height = 1080;
const duration = 8;
const ffmpeg = process.env.MAPGYVER_TEST_FFMPEG ?? 'ffmpeg';
const qualification = path.resolve(
	process.env.MAPGYVER_QUALIFICATION_BINARY ?? 'target/debug/native_qualification.exe'
);
await mkdir(directory, { recursive: true });
const file = path.join(directory, 'numbered.mp4');
const marker = { bits: 12, origin: [24, 24], step: 24, sentinel: [4, 24], threshold: 128 };
const white = (x, w) => `drawbox=x=${x}:y=16:w=${w}:h=16:color=white:t=fill`;
const boxes = [
	'drawbox=x=0:y=0:w=320:h=48:color=black:t=fill',
	white(0, 8),
	...Array.from(
		{ length: marker.bits },
		(_, bit) => `${white(16 + bit * marker.step, 16)}:enable='bitand(n,${1 << bit})'`
	)
];
execFileSync(
	ffmpeg,
	[
		'-v',
		'error',
		'-y',
		'-f',
		'lavfi',
		'-i',
		`testsrc2=size=${width}x${height}:rate=${rate}`,
		'-vf',
		boxes.join(','),
		'-t',
		String(duration),
		'-c:v',
		'libx264',
		'-profile:v',
		'high',
		'-preset',
		'veryfast',
		'-pix_fmt',
		'yuv420p',
		'-threads',
		'4',
		'-g',
		String(rate),
		'-bf',
		'2',
		'-color_range',
		'tv',
		'-colorspace',
		'bt709',
		'-color_primaries',
		'bt709',
		'-color_trc',
		'bt709',
		file
	],
	{ timeout: 90000, windowsHide: true }
);

const native = await openNativeEditor({
	environment: { MAPGYVER_NATIVE_DIAGNOSTICS: path.join(directory, 'native') }
});
let token;
async function post(route, body) {
	const response = await fetch(`${native.base}/api/ui/${route}`, {
		method: 'POST',
		headers: {
			'Content-Type': 'application/json',
			...(token && { Authorization: `Bearer ${token}` })
		},
		body: JSON.stringify(body),
		signal: AbortSignal.timeout(6000)
	});
	assert(response.ok, `${route}: ${response.status}`);
	return response.json();
}
async function edit(payload, kind = 'media') {
	const ack = await post('intent', {
		kind: 'invokeAppOperation',
		namespace: `mapgyver.${kind}`,
		operation: 'edit',
		payload
	});
	assert(ack.success, JSON.stringify(ack));
	return ack.result.value;
}
try {
	token = (await post('session', {})).token;
	await native.page.waitForURL(`${native.base}/**`);
	await native.page
		.getByRole('tab')
		.filter({ hasText: /^Medias$/ })
		.waitFor();
	const { reference } = await edit({
		kind: 'CreateMedia',
		media_kind: 'Video',
		label: 'Numbered motion'
	});
	await edit({ kind: 'ConfigureVideoFile', reference, file });
	const { screen, surface } = await edit(
		{ kind: 'CreateScreen', label: 'Cadence fixture' },
		'screens'
	);
	const { snapshot } = await edit({ kind: 'InspectSurface', reference: surface }, 'screens');
	await edit(
		{
			kind: 'ConfigureSurface',
			reference: surface,
			definition: { ...snapshot.definition, source: reference }
		},
		'screens'
	);
	const sender = `MapGyver-Cadence-${randomUUID()}`;
	await edit(
		{
			kind: 'ConfigureScreen',
			screen,
			definition: {
				enabled: true,
				anti_aliasing: 'Raw',
				frame_rate: { kind: 'Explicit', fps: rate },
				target: { kind: 'Spout', sender, extent: { width, height } }
			}
		},
		'screens'
	);
	const hardware = JSON.parse(
		execFileSync(qualification, ['--role', 'hardware'], { encoding: 'utf8', windowsHide: true })
	);
	const adapter = await observeNativeAdapter(native.page, hardware);
	const deadline = Date.now() + 12000;
	while (!(await edit({ kind: 'InspectVideo', media: reference.media })).snapshot.ready) {
		assert(Date.now() < deadline, native.log());
		await delay(40);
	}
	const child = spawn(
		qualification,
		[
			'--role',
			'consumer',
			'--adapter',
			String(adapter.index),
			'--name',
			sender,
			'--width',
			String(width),
			'--height',
			String(height),
			'--instance',
			randomUUID(),
			'--directory',
			directory,
			'--max-seconds',
			'25',
			'--max-frames',
			'2048',
			'--binary-frame-code',
			JSON.stringify(marker)
		],
		{ windowsHide: true, stdio: ['pipe', 'pipe', 'inherit'], timeout: 30000 }
	);
	const closed = once(child, 'close');
	const stdout = createInterface({ input: child.stdout });
	try {
		const [ready] = await Promise.race([once(stdout, 'line'), closed]);
		assert.equal(JSON.parse(ready).kind, 'ready');
		await edit({ kind: 'Video', media: reference.media, edit: { kind: 'Play' } });
		await delay((duration + 0.4) * 1000);
	} finally {
		child.stdin.end('stop\n');
		const [code] = await closed;
		stdout.close();
		assert.equal(code, 0);
	}

	const rows = (await readFile(path.join(directory, 'consumer.jsonl'), 'utf8'))
		.trim()
		.split('\n')
		.map(JSON.parse);
	const frequency = rows.find((row) => row.kind === 'consumer_config').qpc_frequency;
	const frames = rows.filter((row) => row.kind === 'consumer_frame').map(({ frame }) => frame);
	const good = frames.filter((frame) => Number.isInteger(frame.binary_frame_code?.Ok));
	// Trim startup and terminal hold. Keep all entries between those timestamps to expose invalid pixels.
	const start = good.find((frame) => frame.binary_frame_code.Ok >= rate);
	const end = good.find((frame) => frame.binary_frame_code.Ok >= (duration - 1) * rate);
	assert(start && end, 'numbered output did not advance through the clip');
	const sample = frames.filter(
		(frame) =>
			frame.receive_begin_qpc >= start.receive_begin_qpc &&
			frame.receive_begin_qpc < end.receive_begin_qpc
	);
	const codes = sample.map((frame) => frame.binary_frame_code?.Ok);
	assert(codes.every(Number.isInteger), 'invalid marker during the steady window');
	const step = codes.slice(1).map((code, index) => code - codes[index]);
	const gaps = sample
		.slice(1)
		.map(
			(frame, index) =>
				((frame.receive_begin_qpc - sample[index].receive_begin_qpc) * 1000) / frequency
		)
		.sort((a, b) => a - b);
	const report = {
		rate,
		width,
		height,
		adapter: adapter.key,
		sampleCount: codes.length,
		firstCode: codes[0],
		lastCode: codes.at(-1),
		repeats: step.filter((n) => n === 0).length,
		skipped: step.reduce((count, n) => count + Math.max(0, n - 1), 0),
		backwards: step.filter((n) => n < 0).length,
		p99ReceiveIntervalMs: gaps[Math.floor(gaps.length * 0.99)],
		maxReceiveIntervalMs: gaps.at(-1),
		scope:
			'Independent Spout receiver. Counts include delivery and receiver sampling, not monitor scanout.'
	};
	await writeFile(path.join(directory, 'cadence.json'), JSON.stringify(report, null, 2));
	console.log(JSON.stringify(report));
	assert.equal(report.backwards, 0, 'monotonic numbered source pixels');
	assert(codes.length > rate * 4, 'steady delivery must be observed across the whole run');
} finally {
	await native.close();
}
