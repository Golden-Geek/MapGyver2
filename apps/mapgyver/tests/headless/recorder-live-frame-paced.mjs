import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { mkdir, readFile } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { promisify } from 'node:util';
import { openInitialScreenHeadless } from './initial-screen-host.mjs';

assert(process.argv[2], 'Pass a temporary project directory.');
const directory = path.resolve(process.argv[2]);
await mkdir(directory, { recursive: true });
const host = await openInitialScreenHeadless(directory, {
	environment: { MAPGYVER_AUTOMATION_DISABLE_DISPLAY_OUTPUTS: '1' }
});
const exec = promisify(execFile);
const ffmpeg = process.env.MAPGYVER_TEST_FFMPEG ?? 'ffmpeg';
const cameraName = process.env.MAPGYVER_TEST_WEBCAM;
const fps = Number(process.env.MAPGYVER_RECORDER_LIVE_FPS ?? 12);
const extent = { width: 160, height: 96 };
let token;

function request(route, body) {
	return fetch(host.base + '/api/ui/' + route, {
		method: 'POST',
		headers: {
			'content-type': 'application/json',
			...(token && { authorization: 'Bearer ' + token })
		},
		body: JSON.stringify(body),
		signal: AbortSignal.timeout(6000)
	});
}
async function post(route, body) {
	const response = await request(route, body);
	const result = await response.json();
	assert(response.ok, JSON.stringify(result));
	return result;
}
async function send(intent) {
	const ack = await post('intent', intent);
	assert(ack.success, JSON.stringify(ack));
	return ack.result?.value;
}
const op = (namespace, operation, payload) =>
	send({ kind: 'invokeAppOperation', namespace: 'mapgyver.' + namespace, operation, payload });
const media = (payload) => op('media', 'edit', payload);
const inspect = () => op('recorder', 'inspect', null);
async function wait(read, accept, timeout = 20000) {
	const deadline = Date.now() + timeout;
	for (;;) {
		const result = await read();
		if (accept(result)) return result;
		assert(Date.now() < deadline && result.phase !== 'failed', JSON.stringify(result));
		await delay(30);
	}
}
const status = async () => (await inspect()).status;
async function verifyTake(saved, expectedFrames = saved.frames) {
	const manifest = JSON.parse(await readFile(path.join(saved.folder, 'take.json'), 'utf8'));
	assert.equal(manifest.realtime, false);
	assert.equal(manifest.repeatedVideoFrames, 0);
	assert.equal(manifest.frameCount, expectedFrames);
	for (const { file } of manifest.tracks) {
		const { stdout } = await exec(
			'ffprobe',
			[
				'-v',
				'error',
				'-select_streams',
				'v:0',
				'-show_entries',
				'frame=best_effort_timestamp_time',
				'-of',
				'json',
				path.join(saved.folder, file)
			],
			{ windowsHide: true }
		);
		const { frames } = JSON.parse(stdout);
		assert.equal(frames.length, manifest.frameCount);
		for (const [index, frame] of frames.entries()) {
			assert(Math.abs(Number(frame.best_effort_timestamp_time) - index / fps) < 0.000002);
		}
	}
	return manifest;
}
const color = (reference, rgba) =>
	media({ kind: 'ConfigureChannel', reference, source: { kind: 'SolidColor', rgba } });
async function create(media_kind, label) {
	const { reference } = await media({ kind: 'CreateMedia', media_kind, label });
	await media({
		kind: 'ConfigureMediaResolution',
		media: reference.media,
		size: { kind: 'Fixed', extent }
	});
	return reference;
}
async function readPixels(file) {
	const { stdout } = await exec(
		ffmpeg,
		[
			'-v',
			'error',
			'-threads',
			'1',
			'-i',
			file,
			'-vf',
			'scale=1:1:flags=area,format=rgb24',
			'-an',
			'-c:v',
			'rawvideo',
			'-threads',
			'1',
			'-f',
			'rawvideo',
			'pipe:1'
		],
		{ encoding: 'buffer', windowsHide: true }
	);
	const colors = [];
	for (let i = 0; i < stdout.length; i += 3) colors.push([...stdout.subarray(i, i + 3)]);
	return colors;
}

try {
	token = (await post('session', {})).token;
	const { recorder } = await inspect();
	const edit = (kind, fields) => op('recorder', 'edit', { kind, recorder, ...fields });
	const matrixMedia = await create('Matrix', 'Live Matrix');
	async function matrixPreview() {
		const frame = await request('browser-preview', {
			source: JSON.stringify({ kind: 'Channel', reference: matrixMedia }),
			quality: 'high',
			refresh: false
		});
		if (frame.status === 204) return false;
		assert.equal(frame.status, 200, await frame.clone().text());
		assert.equal(frame.headers.get('content-type'), 'image/jpeg');
		await frame.arrayBuffer();
		return true;
	}
	const red = await create('SolidColor', 'Red');
	const blue = await create('SolidColor', 'Blue');
	await color(red, [1, 0, 0, 1]);
	await color(blue, [0, 0, 1, 1]);
	const matrix = (payload) => media({ kind: 'Matrix', media: matrixMedia.media, edit: payload });
	const { columns } = await matrix({ kind: 'AddColumns', count: 2 });
	const {
		items: [layer]
	} = await matrix({ kind: 'AddLayers', parent: null, count: 1 });
	await matrix({
		kind: 'ConfigureLayer',
		layer: layer.id,
		settings: { position: [0, 0], size: extent, duration_ms: 650 }
	});
	await matrix({
		kind: 'SetCells',
		assignments: [
			{ layer: layer.id, column: columns[0], source: red },
			{ layer: layer.id, column: columns[1], source: blue }
		]
	});
	const { snapshot } = await matrix({ kind: 'Inspect' });
	for (const [index, duration_ms] of [0, 650].entries()) {
		const column = columns[index];
		const { definition } = snapshot.columns.find(({ id }) => id === column);
		await matrix({
			kind: 'ConfigureColumn',
			column,
			definition: { ...definition, transition: { duration_ms, curve: 'Linear' } }
		});
	}
	await matrix({ kind: 'LaunchColumn', column: columns[1], mode: 'Cut' });

	const timed = await create('Shader', 'Exact frame clock');
	await media({
		kind: 'ConfigureChannel',
		reference: timed,
		source: {
			kind: 'Shader',
			format: 'ISF',
			input: {
				kind: 'Embedded',
				code: `/*{"ISFVSN":"2"}*/ void main() { gl_FragColor = vec4(mod(floor(TIME * ${fps.toFixed(1)} + 0.25), 2.0), 0.0, 0.0, 1.0); }`
			}
		}
	});
	const webcam = cameraName ? await create('Webcam', 'Test camera') : null;
	const catalog = async (refresh) =>
		(await media({ kind: 'InspectWebcam', reference: webcam, refresh })).catalog;
	if (webcam) {
		await catalog(true);
		const devices = (
			await wait(
				() => catalog(false),
				({ loading }) => !loading
			)
		).devices;
		const camera = devices.find(({ name }) => name === cameraName);
		assert(camera, `Requested camera is unavailable: ${cameraName}`);
		await media({
			kind: 'ConfigureChannel',
			reference: webcam,
			source: {
				kind: 'Webcam',
				settings: { device: camera.id, mode: null, flip: false, controls: {} }
			}
		});
	}
	await edit('addTrack', { source: matrixMedia.media });
	await edit('addTrack', { source: timed.media });
	if (webcam) await edit('addTrack', { source: webcam.media });
	const nodes = (await post('snapshot', { scope: 'wholeGraph' })).nodes;
	const byId = new Map(nodes.map((node) => [node.node_id, node]));
	function param(owner, key) {
		for (const id of owner.children ?? []) {
			const node = byId.get(id);
			if (node.decl_id.split('/').at(-1) === key) return node;
			if (node.node_type === 'folder') {
				const nested = param(node, key);
				if (nested) return nested;
			}
		}
	}
	const settings = nodes.find(({ uuid }) => uuid === recorder);
	const set = (key, value) =>
		send({ kind: 'setParam', node: param(settings, key).node_id, value, behaviour: 'Append' });
	await set('extent', { Vec2: [extent.width, extent.height] });
	await set('fps', { Int: fps });
	await set('realtime', { Bool: false });
	await set('matrix_column', { Reference: { uuid: columns[0] } });
	await post('project-save', { path: path.join(directory, 'live-frame-paced.mapgyver') });
	const churn = process.argv.includes('--churn');
	if (churn) await wait(matrixPreview, Boolean);
	await edit('start');
	await wait(status, (state) => state.phase === 'recording');
	const start = performance.now();
	await wait(status, (state) => state.frames >= 6);
	assert.equal((await matrix({ kind: 'InspectPlayback' })).snapshot.desired_column, columns[0]);
	const cameraMode = webcam
		? (
				await wait(
					() => catalog(false),
					({ active_mode }) => active_mode != null
				)
			).active_mode
		: null;
	if (churn) {
		for (let i = 0; i < 32; i++) {
			await matrix({ kind: 'LaunchColumn', column: columns[i % 2], mode: 'Cut' });
			await delay(9);
		}
		await matrix({ kind: 'LaunchColumn', column: columns[0], mode: 'Cut' });
		const afterEdits = (await status()).frames + 2;
		await wait(status, (state) => state.frames >= afterEdits);
		await wait(matrixPreview, Boolean);
	}
	const target = (await status()).frames + 14;
	await matrix({ kind: 'LaunchColumn', column: columns[1], mode: 'Configured' });
	await wait(status, (state) => state.frames >= target);
	const wallMs = performance.now() - start;
	assert(
		wallMs >= (19 * 1000) / fps - 70,
		'live sources use real capture time between output frames'
	);
	await edit('stop');
	const saved = await wait(status, (state) => state.phase === 'saved');
	const manifest = await verifyTake(saved);
	assert.equal(manifest.tracks.length, webcam ? 3 : 2);
	const mixed = await readPixels(path.join(saved.folder, manifest.tracks[0].file));
	assert(
		mixed.slice(0, 5).every(([r, , b]) => r > 165 && b < 45),
		JSON.stringify(mixed)
	);
	assert(
		mixed.some(([r, , b]) => r > 45 && b > 45),
		'Matrix fade includes intermediate frames'
	);
	assert(
		mixed.slice(-3).every(([r, , b]) => b > 165 && r < 45),
		JSON.stringify(mixed)
	);
	const samples = await readPixels(path.join(saved.folder, manifest.tracks[1].file));
	assert(
		samples.every(([r], frame) => (frame % 2 ? r > 165 : r < 45)),
		JSON.stringify(samples)
	);
	const exports = {};
	if (process.argv.includes('--export')) {
		const { media: alias } = await media({
			kind: 'CreateReference',
			target: matrixMedia.media,
			label: 'Matrix reference'
		});
		const beginExport = async (source, seconds) => {
			const settings = await op('recorder', 'inspect-export', source);
			assert.equal(settings.durationSeconds, null);
			await edit('export', {
				request: {
					source,
					range: { mode: 'manual', seconds },
					fps,
					extent: [extent.width, extent.height]
				}
			});
		};
		const composed = await create('Composition', 'Live Matrix composition');
		await media({
			kind: 'Composition',
			reference: composed,
			edit: { kind: 'AddInstances', sources: [matrixMedia] }
		});
		await matrix({ kind: 'LaunchColumn', column: columns[0], mode: 'Cut' });
		assert.equal((await op('recorder', 'inspect-export', alias)).durationSeconds, null);
		await beginExport(composed.channel, 2);
		await wait(status, (state) => state.frames >= 3);
		await matrix({ kind: 'LaunchColumn', column: columns[1], mode: 'Configured' });
		const matrixExport = await wait(status, (state) => state.phase === 'saved');
		const exported = await verifyTake(matrixExport, 2 * fps);
		assert.equal(exported.exportDurationNs, 2_000_000_000);
		const pixels = await readPixels(path.join(matrixExport.folder, exported.tracks[0].file));
		assert(
			pixels.slice(0, 3).every(([r, , b]) => r > 165 && b < 45),
			JSON.stringify(pixels)
		);
		assert(
			pixels.some(([r, , b]) => r > 45 && b > 45),
			JSON.stringify(pixels)
		);
		assert(pixels.at(-1)[2] > 165, JSON.stringify(pixels));
		exports.matrixComposition = { frames: exported.frameCount, pixels };
		await beginExport(timed.channel, 1);
		const shaderExport = await wait(status, (state) => state.phase === 'saved');
		const shaderManifest = await verifyTake(shaderExport, fps);
		const shaderPixels = await readPixels(
			path.join(shaderExport.folder, shaderManifest.tracks[0].file)
		);
		assert(
			shaderPixels.every(([r], frame) => (frame % 2 ? r > 165 : r < 45)),
			JSON.stringify(shaderPixels)
		);
		exports.shader = { frames: shaderManifest.frameCount };
		if (webcam) {
			await beginExport(webcam.channel, 1);
			await wait(status, (state) => state.phase === 'recording');
			const started = performance.now();
			const cameraExport = await wait(status, (state) => state.phase === 'saved');
			assert(performance.now() - started >= ((fps - 1) / fps) * 1000 - 80);
			const exported = await verifyTake(cameraExport, fps);
			exports.webcam = { frames: exported.frameCount };
		}
	}
	console.log(
		JSON.stringify(
			{
				matrix: mixed,
				frameClock: samples.map(([r]) => (r > 165 ? 1 : 0)),
				camera: cameraName,
				cameraMode,
				exports,
				frames: manifest.frameCount,
				wallMs
			},
			null,
			2
		)
	);
} catch (error) {
	throw new Error(host.log(), { cause: error });
} finally {
	await host.close();
}
