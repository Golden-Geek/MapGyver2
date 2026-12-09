// Pixel regression through the ordinary Windows workbench and native Media Preview.
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { once } from 'node:events';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { ownedWindowHandle } from './capture-alignment.mjs';
import { openNativeEditor } from './native-editor.mjs';
import { windowCaptureSource } from './native-latency.mjs';

const native = await openNativeEditor();
let token,
	capture,
	captureError = '',
	captureExited;
const frames = [];
const post = async (route, payload = {}) => {
	const response = await fetch(native.base + '/api/ui/' + route, {
		method: 'POST',
		headers: {
			'content-type': 'application/json',
			...(token && { authorization: 'Bearer ' + token })
		},
		body: JSON.stringify(payload),
		signal: AbortSignal.timeout(6000)
	});
	const result = await response.json();
	assert(response.ok && result.success !== false, JSON.stringify(result));
	return result;
};
const edit = async (payload) =>
	(
		await post('intent', {
			kind: 'invokeAppOperation',
			namespace: 'mapgyver.media',
			operation: 'edit',
			payload
		})
	).result.value;
const set = (node, value) =>
	post('intent', { kind: 'setParam', node: node.node_id, value, behaviour: 'Append' });
const graph = async () => (await post('snapshot', { scope: 'wholeGraph' })).nodes;
const waitFor = async (read, message) => {
	const deadline = performance.now() + 7000;
	while (!(await read())) {
		assert(!captureExited && performance.now() < deadline, `${message}: ${captureError}`);
		await delay(5);
	}
};

function movie(name, colors) {
	const output = path.join(native.directory, name + '.mp4');
	execFileSync(
		'ffmpeg',
		[
			'-v',
			'error',
			...colors.flatMap((color) => ['-f', 'lavfi', '-i', `color=${color}:s=1920x1080:r=24:d=1`]),
			...(colors.length > 1
				? ['-filter_complex_threads', '2', '-filter_complex', `concat=n=${colors.length}:v=1:a=0`]
				: []),
			'-c:v',
			'libx264',
			'-threads',
			'2',
			'-preset',
			'ultrafast',
			'-pix_fmt',
			'yuv420p',
			'-g',
			'96',
			output
		],
		{ windowsHide: true, timeout: 20000 }
	);
	return output;
}

try {
	token = (await post('session')).token;
	const { reference: sequence } = await edit({
		kind: 'CreateMedia',
		media_kind: 'Sequence',
		label: 'Seek witness'
	});
	await edit({
		kind: 'ConfigureMediaResolution',
		media: sequence.media,
		size: { kind: 'Fixed', extent: { width: 320, height: 180 } }
	});
	let nodes = await graph();
	const child = (owner, key) =>
		nodes.find((n) => owner.children.includes(n.node_id) && n.decl_id === key);
	const timeline = child(
		nodes.find((n) => n.uuid === sequence.media),
		'timeline'
	);
	const position = child(timeline, 'position_ms');
	const play = child(timeline, 'play');
	const pause = child(timeline, 'pause');
	const nextCue = child(timeline, 'next_cue');
	await set(child(timeline, 'duration_ms'), { Float: 8500 });
	await post('intent', {
		kind: 'createUserItem',
		parent: child(timeline, 'cues').node_id,
		node_type: 'golden.timeline.cue',
		label: 'Jump into yellow',
		initial_params: [{ decl_id: 'time_ms', value: { Float: 5550 } }]
	});
	await post('intent', {
		kind: 'createUserItem',
		parent: timeline.node_id,
		node_type: 'mapgyver.sequence.media_layer',
		initial_params: []
	});
	nodes = await graph();
	const layer = nodes.find((n) => n.node_type === 'mapgyver.sequence.media_layer');
	for (const [label, start, colors] of [
		['First', 0, ['red']],
		['Destination', 2500, ['blue', 'cyan', 'magenta', 'yellow']]
	]) {
		const file = movie(label, colors);
		const { reference } = await edit({ kind: 'CreateMedia', media_kind: 'Video', label });
		await edit({ kind: 'ConfigureVideoFile', reference, file });
		await edit({
			kind: 'DropSequenceSource',
			layer: layer.uuid,
			source: reference.channel,
			start_ms: start,
			copy: false
		});
		nodes = await graph();
		const block = nodes.find(
			(n) => n.node_type === 'mapgyver.sequence.media_block' && n.meta.label === label
		);
		const timing = child(child(block, 'parameters'), 'parameters/timing');
		await set(child(timing, 'length_ms'), { Float: colors.length * 1000 });
	}

	const { page } = native;
	await page
		.getByRole('tab')
		.filter({ hasText: /^Medias$/ })
		.click();
	await page
		.getByRole('region', { name: 'Medias', exact: true })
		.getByRole('button', { name: 'Seek witness', exact: true })
		.click();
	await page
		.getByRole('tab')
		.filter({ hasText: /^Media Preview/ })
		.click();
	const view = page.locator(
		'[data-panel-id="media-preview"] .native-preview[data-preview-installed="true"]'
	);
	await view.waitFor();
	const box = await view.boundingBox();
	const viewport = await page.evaluate(() => ({
		width: innerWidth,
		height: innerHeight,
		dpr: devicePixelRatio
	}));
	const { dpr } = viewport;
	const source = windowCaptureSource({
		hwnd: ownedWindowHandle(native.app.pid),
		viewport,
		dpr,
		left: Math.round((box.x + box.width * 0.45) * dpr),
		top: Math.round((box.y + box.height * 0.45) * dpr),
		width: Math.round(box.width * 0.1 * dpr),
		height: Math.round(box.height * 0.1 * dpr)
	});
	capture = spawn(
		'ffmpeg',
		[
			'-v',
			'error',
			'-filter_complex',
			`${source},hwdownload,format=bgra,scale=8:8`,
			'-pix_fmt',
			'rgb24',
			'-f',
			'rawvideo',
			'pipe:1'
		],
		{ windowsHide: true, stdio: ['ignore', 'pipe', 'pipe'] }
	);
	capture.once('exit', () => {
		captureExited = true;
	});
	capture.stderr.on('data', (data) => {
		captureError += data;
	});
	let bytes = Buffer.alloc(0);
	capture.stdout.on('data', (data) => {
		bytes = Buffer.concat([bytes, data]);
		while (bytes.length >= 192) {
			const index = bytes[0] > 170 ? 4 : 0;
			const rgb = index + (bytes[1] > 170 ? 2 : 0) + (bytes[2] > 170 ? 1 : 0);
			frames.push({
				color: ['gap', 'blue', 'green', 'cyan', 'red', 'magenta', 'yellow', 'white'][rgb],
				at: performance.now()
			});
			bytes = bytes.subarray(192);
		}
	});

	const latencies = [];
	const jump = async (ms, from, to, intent = () => set(position, { Float: ms })) => {
		const start = frames.length;
		const at = performance.now();
		await intent();
		await waitFor(
			() => frames.slice(start).some((frame) => frame.color === to),
			`Missing ${to} after ${ms} ms jump`
		);
		const first = frames.findIndex((frame, i) => i >= start && frame.color === to);
		assert(
			frames.slice(start, first).every((frame) => frame.color === from),
			`Unexpected frames before ${from} → ${to}: ${frames.slice(start, first).map((frame) => frame.color)}`
		);
		latencies.push(Math.round(frames[first].at - at));
	};
	await waitFor(() => frames.at(-1)?.color === 'red', 'The initial video did not render');
	await jump(4950, 'red', 'magenta'); // Cold, well past the in-point.
	await jump(3750, 'magenta', 'cyan'); // Same block, backwards.
	await jump(300, 'cyan', 'red'); // Cold backwards cut into a different block.
	await set(play, { Trigger: [] });
	// A cue while playing must not restart at the destination clip's in-point or park the clock.
	await jump(5550, 'red', 'yellow', () => set(nextCue, { Trigger: [] }));
	const live = async () =>
		(await graph()).find((n) => n.node_id === position.node_id).data.param.value.Float;
	const firstPosition = await live();
	assert(
		firstPosition >= 5550 && firstPosition < 6500,
		`Playback clock did not follow jump: ${firstPosition}`
	);
	await delay(80);
	assert((await live()) > firstPosition, 'Playback paused while handing off to the destination');
	await set(pause, { Trigger: [] });
	await jump(7500, 'yellow', 'gap'); // Intentional space must still render as empty.
	assert.equal(captureError, '');
	console.log(JSON.stringify({ result: 'pass', intentToCapturedPixelsMs: latencies }));
} finally {
	if (capture?.exitCode === null) {
		const done = once(capture, 'exit');
		capture.kill();
		await done;
	}
	await native.close();
}
