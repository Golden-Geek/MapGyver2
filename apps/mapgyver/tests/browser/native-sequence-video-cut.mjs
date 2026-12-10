import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { once } from 'node:events';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { ownedWindowHandle } from './capture-alignment.mjs';
import { openNativeEditor } from './native-editor.mjs';
import { windowCaptureSource } from './native-latency.mjs';

const ready = new Set();
let logBuffer = '';
const native = await openNativeEditor({
	environment: { MAPGYVER_NATIVE_DIAGNOSTICS: '1' },
	onLogData: (data, stream) => {
		if (stream !== 'stderr') return;
		const lines = (logBuffer + data).split('\n');
		logBuffer = lines.pop();
		for (const line of lines) {
			const match = line.match(/^\[mapgyver-video-cpu\] (.*)$/);
			if (match) ready.add(path.basename(JSON.parse(match[1]).file));
		}
	}
});
const { page } = native;
let token, capture;
async function post(route, payload = {}) {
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
}
const graph = async () => (await post('snapshot', { scope: 'wholeGraph' })).nodes;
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
const wait = async (read, message) => {
	const deadline = performance.now() + 7000;
	while (!(await read())) {
		assert(performance.now() < deadline, message);
		await delay(15);
	}
};

try {
	token = (await post('session')).token;
	const { reference: sequence } = await edit({
		kind: 'CreateMedia',
		media_kind: 'Sequence',
		label: 'Cold cuts'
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
	const play = child(timeline, 'play');
	const position = child(timeline, 'position_ms');
	await set(child(timeline, 'duration_ms'), { Float: 3600 });
	await post('intent', {
		kind: 'createUserItem',
		parent: timeline.node_id,
		node_type: 'mapgyver.sequence.media_layer',
		initial_params: []
	});
	nodes = await graph();
	const layer = nodes.find((n) => n.node_type === 'mapgyver.sequence.media_layer');
	for (const [color, start, length] of [
		['red', 400, 900],
		['blue', 2000, 1300]
	]) {
		const file = path.join(native.directory, `sequence-${color}.mp4`);
		execFileSync(
			'ffmpeg',
			[
				'-v',
				'error',
				'-f',
				'lavfi',
				'-i',
				`color=${color}:s=1920x1080:r=24:d=2`,
				'-c:v',
				'libx264',
				'-threads',
				'2',
				'-preset',
				'ultrafast',
				'-pix_fmt',
				'yuv420p',
				file
			],
			{ windowsHide: true, timeout: 15000 }
		);
		const { reference } = await edit({ kind: 'CreateMedia', media_kind: 'Video', label: color });
		await edit({ kind: 'ConfigureVideoFile', reference, file });
		await edit({
			kind: 'DropSequenceSource',
			layer: layer.uuid,
			source: reference.channel,
			start_ms: start,
			copy: false
		});
		nodes = await graph();
		const owner = nodes.find(
			(n) => n.node_type === 'mapgyver.sequence.media_block' && n.meta.label === color
		);
		const timing = child(child(owner, 'parameters'), 'parameters/timing');
		await set(child(timing, 'length_ms'), { Float: length });
	}

	await page
		.getByRole('tab')
		.filter({ hasText: /^Medias$/ })
		.click();
	await page
		.getByRole('region', { name: 'Medias', exact: true })
		.getByRole('button', { name: 'Cold cuts', exact: true })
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
	let bytes = Buffer.alloc(0),
		pixels,
		captured = 0,
		errors = '';
	capture.stderr.on('data', (data) => (errors += data));
	capture.stdout.on('data', (data) => {
		bytes = Buffer.concat([bytes, data]);
		while (bytes.length >= 192) {
			const [r, g, b] = bytes;
			pixels = r > 190 && g < 50 && b < 50 ? 'red' : b > 190 && r < 50 && g < 50 ? 'blue' : 'gap';
			captured++;
			bytes = bytes.subarray(192);
		}
	});
	await wait(() => captured > 2, 'Native preview did not produce pixels');
	assert.equal(pixels, 'gap');
	await wait(
		() => ready.has('sequence-red.mp4'),
		'The first clip did not prepare before the playhead reached it'
	);
	await view.evaluate((element) => {
		window.sequencePreviewWaits = [];
		const observe = () => {
			const message = element.querySelector('[role=alert]')?.textContent;
			if (message?.includes('No active input can render yet'))
				window.sequencePreviewWaits.push(message);
		};
		new MutationObserver(observe).observe(element, {
			subtree: true,
			childList: true,
			characterData: true
		});
		observe();
	});
	await set(play, { Trigger: [] });
	await wait(() => pixels === 'red', 'The first clip did not render');
	await wait(() => pixels === 'gap', 'The intentional gap did not render after the first clip');
	await wait(() => ready.has('sequence-blue.mp4'), 'The next file did not prepare');
	const observedPosition = (await graph()).find((n) => n.node_id === position.node_id).data.param
		.value.Float;
	assert(
		observedPosition < 2000,
		`The second decoder was still cold at the cut (${observedPosition} ms)`
	);
	assert.equal(pixels, 'gap', 'The next clip must not render before its authored start');
	await wait(() => pixels === 'blue', 'The second clip did not render');
	assert.deepEqual(await page.evaluate(() => window.sequencePreviewWaits), []);
	assert.equal(errors, '');
	console.log(
		`Sequence warmed both 1080p files without drawing early or waiting at the cut (${observedPosition} ms)`
	);
} finally {
	if (capture?.exitCode === null) {
		const done = once(capture, 'exit');
		capture.kill();
		await done;
	}
	await native.close();
}
