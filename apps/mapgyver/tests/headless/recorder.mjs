// Ordinary startup, renderer, audio engine, typed Inspector state and four real encoders.
// MAPGYVER_TEST_BINARY must point to a built app. FFmpeg and ffprobe must be on PATH.
// Use --ui for Chromium authoring or --desktop for the Windows desktop file actions.
// Use --packaged to keep the fixture's FFmpeg tools off the headless app's PATH.
import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { mkdir, mkdtemp, readFile, readdir, rename, writeFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { promisify } from 'node:util';
import { verifyRecorderOutliner } from '../browser/recorder-outliner.mjs';
import { openInitialScreenHeadless } from './initial-screen-host.mjs';

const directory = await mkdtemp(path.join(tmpdir(), 'mapgyver-recorder-'));
const withUi = process.argv.includes('--ui');
const desktop = process.argv.includes('--desktop');
const packaged = process.argv.includes('--packaged');
assert(!(desktop && packaged), 'Run the packaged Recorder check in headless mode');
const appEnvironment = packaged
	? {
			PATH: process.platform === 'win32' ? path.join(process.env.SystemRoot, 'System32') : directory,
			MAPGYVER_RECORDER_FFMPEG: undefined
		}
	: undefined;
const host = desktop
	? await (await import('../browser/native-editor.mjs')).openNativeEditor()
	: await openInitialScreenHeadless(directory, { frontend: withUi, environment: appEnvironment });
const execute = promisify(execFile);
const ffmpeg = process.env.MAPGYVER_TEST_FFMPEG ?? process.env.MAPGYVER_RECORDER_FFMPEG ?? 'ffmpeg';
const exec = (command, args, encoding = 'utf8') =>
	execute(command, args, { timeout: 18000, windowsHide: true, encoding });
let browser, toolbar, fileActions, token, result;
const receipts = [];

async function post(route, body) {
	const response = await fetch(host.base + '/api/ui/' + route, {
		method: 'POST',
		headers: {
			'Content-Type': 'application/json',
			...(token && { Authorization: `Bearer ${token}` })
		},
		body: JSON.stringify(body),
		signal: AbortSignal.timeout(6000)
	});
	const result = await response.json();
	assert(response.ok, JSON.stringify(result));
	return result;
}
async function apply(value) {
	const ack = await post('intent', value);
	assert(ack.success, JSON.stringify(ack));
	return ack;
}
const request = (namespace, operation, payload) => ({
	kind: 'invokeAppOperation', namespace: `mapgyver.${namespace}`, operation, payload
});
const op = async (...args) => (await apply(request(...args))).result.value;
const media = (payload) => op('media', 'edit', payload);
const screen = (payload) => op('screens', 'edit', payload);
const recorder = (payload) => op('recorder', 'edit', payload);
const inspect = () => op('recorder', 'inspect', null);
const graph = async () => (await post('snapshot', { scope: 'wholeGraph' })).nodes;
const recorderLogs = async () =>
	((await post('snapshot', { scope: 'wholeGraph' })).logger.records ?? []).filter(
		(record) => record.tag === 'mapgyver.recorder'
	);
async function waitForRecorderLogs(done) {
	const deadline = Date.now() + 5000;
	for (;;) {
		const logs = await recorderLogs();
		if (done(logs)) return logs;
		assert(Date.now() < deadline, JSON.stringify(logs));
		await delay(40);
	}
}
const child = (nodes, parent, declId) => {
	for (const id of parent.children ?? []) {
		const node = nodes.find((node) => node.node_id === id);
		if (!node) continue;
		if (node.decl_id.split('/').at(-1) === declId) return node;
	}
	for (const id of parent.children ?? []) {
		const node = nodes.find((node) => node.node_id === id);
		const result = node && child(nodes, node, declId);
		if (result) return result;
	}
};
async function set(uuid, name, value) {
	const nodes = await graph();
	const node = child(nodes, nodes.find((node) => node.uuid === uuid), name);
	assert(node, name);
	await apply({ kind: 'setParam', node: node.node_id, value, behaviour: 'Append' });
}
const create = async (media_kind, label) =>
	(await media({ kind: 'CreateMedia', media_kind, label })).reference;
const rgba = (reference, rgba) =>
	media({ kind: 'ConfigureChannel', reference, source: { kind: 'SolidColor', rgba } });

async function phase(wanted, timeout = 24000) {
	const deadline = Date.now() + timeout;
	for (;;) {
		const state = (await inspect()).status;
		if (state.phase === wanted) return state;
		assert(state.phase !== 'failed' && Date.now() < deadline, JSON.stringify(state));
		await delay(40);
	}
}
async function probe(file) {
	return JSON.parse((await exec('ffprobe', [
		'-v', 'error', '-count_frames', '-show_streams', '-of', 'json', file
	])).stdout).streams;
}
async function pixels(file) {
	return (await exec(ffmpeg, [
		'-v', 'error', '-i', file, '-filter_threads', '1', '-vf', 'scale=1:1:flags=area,format=rgb24',
		'-an', '-c:v', 'rawvideo', '-threads', '1', '-f', 'rawvideo', 'pipe:1'
	], 'buffer')).stdout;
}
function assertColor(bytes, channel) {
	assert(bytes.length >= 3);
	assert(bytes[channel] > 170 && bytes[(channel + 1) % 3] < 70 && bytes[(channel + 2) % 3] < 70, [...bytes.subarray(0, 3)].join(','));
}

try {
	token = (await post('session', {})).token;
	const project = path.join(directory, 'recorder.mapgyver');
	const node = (await inspect()).recorder;
	assert.equal((await inspect()).supported, true);
	assert.equal((await inspect()).hasLastVideo, false);
	const settings = (key, value) => set(node, key, value);
	const take = (kind, fields) => recorder({ kind, recorder: node, ...fields });
	const settingValue = async (name) => {
		const nodes = await graph();
		return child(nodes, nodes.find((entry) => entry.uuid === node), name).data.param.value;
	};
	assert.deepEqual(await settingValue('folder_layout'), { Enum: 'Per recording' });
	assert.deepEqual(await settingValue('video_collision'), { Enum: 'Add suffix' });
	const rejected = await post('intent', request('recorder', 'edit', { kind: 'start', recorder: node }));
	assert.equal(rejected.success, false);
	await waitForRecorderLogs((logs) =>
		logs.some(
			({ level, message }) => level === 'error' && message.includes('Could not start recording')
		)
	);
	const red = await create('SolidColor', 'Direct Red');
	const green = await create('SolidColor', 'Screen Green');
	await rgba(red, [1, 0, 0, 1]);
	await rgba(green, [0, 1, 0, 1]);
	const entry = (await screen({ kind: 'InspectManager' })).snapshot.screens[0];
	const surface = entry.surfaces[0];
	await screen({
		kind: 'ConfigureSurface', reference: surface.reference,
		definition: { ...surface.definition, source: green }
	});
	await recorder({ kind: 'addTrack', recorder: node, source: red.media });
	await recorder({ kind: 'addTrack', recorder: node, source: entry.id });
	const tracks = (await inspect()).tracks;
	assert.equal(tracks.length, 2);
	await apply({ kind: 'undo' });
	assert.equal((await inspect()).tracks.length, 1);
	await apply({ kind: 'redo' });
	assert.deepEqual((await inspect()).tracks, tracks);
	await settings('extent', { Vec2: [160, 96] });
	await settings('fps', { Int: 24 });
	await settings('reset_time', { Bool: true });

	const sequenceMedia = await create('Sequence', 'Recording sequence');
	const matrixMedia = await create('Matrix', 'Recording matrix');
	const matrix = (edit) => media({ kind: 'Matrix', media: matrixMedia.media, edit });
	const column = (await matrix({ kind: 'AddColumns', count: 1 })).columns[0];
	const nodes = await graph();
	const sequence = nodes.find((node) => node.node_type === 'golden.timeline.sequence');
	assert(sequence && sequenceMedia);
	await settings('sequence', { Reference: { uuid: sequence.uuid } });
	await settings('matrix_column', { Reference: { uuid: column } });
	await settings('folder_layout', { Enum: 'By hour' });
	await settings('video_collision', { Enum: 'Overwrite' });
	await apply({ kind: 'undo' });
	assert.deepEqual(await settingValue('video_collision'), { Enum: 'Add suffix' });
	await apply({ kind: 'redo' });
	assert.equal((await post('project-save', { path: project })).ok, true);
	assert.equal((await post('project-new', {})).ok, true);
	assert.equal((await inspect()).tracks.length, 0);
	await post('project-load', { path: project });
	assert.equal((await inspect()).recorder, node);
	assert.deepEqual((await inspect()).tracks, tracks);
	assert.deepEqual(await settingValue('folder_layout'), { Enum: 'By hour' });
	assert.deepEqual(await settingValue('video_collision'), { Enum: 'Overwrite' });
	await settings('folder_layout', { Enum: 'Per recording' });
	await settings('video_collision', { Enum: 'Add suffix' });

	if (desktop) {
		toolbar = host.page.getByRole('group', { name: 'Recorder controls' });
		await toolbar.getByRole('button', { name: 'Open Recorder and settings' }).click();
		fileActions = host.page.getByRole('group', { name: 'Last recorded video' });
		for (const label of ['Show last recorded video in folder', 'Open last recorded video']) {
			await fileActions
				.getByRole('button', { name: label })
				.and(host.page.locator(':disabled'))
				.waitFor();
		}
	} else if (withUi) {
		const { chromium } = createRequire(import.meta.url)('playwright-core');
		browser = await chromium.launch({ headless: true });
		const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
		page.on('pageerror', (error) => console.error(`Recorder workbench: ${error}`));
		await page.goto(host.base);
		toolbar = await verifyRecorderOutliner({ page, tracks, inspect });
	}

	const tone = path.join(directory, 'tone.mp4');
	await exec(ffmpeg, [
		'-hide_banner', '-loglevel', 'error', '-n', '-f', 'lavfi', '-i', 'color=black:s=160x96:r=24:d=20',
		'-f', 'lavfi', '-i', 'sine=frequency=440:sample_rate=48000:duration=20',
		'-c:v', 'libx264', '-pix_fmt', 'yuv420p', '-c:a', 'aac', tone
	]);
	const audioMedia = await create('Video', 'Recorder routed tone');
	await media({ kind: 'ConfigureVideoFile', reference: audioMedia, file: tone });
	const transport = (edit) => media({ kind: 'Video', media: audioMedia.media, edit });
	await transport({ kind: 'Play' });

	for (const [label, expected] of [['H.264', 'h264'], ['H.265', 'hevc'], ['ProRes', 'prores'], ['HAP', 'hap']]) {
		const withAudio = expected === 'h264' || expected === 'hap';
		const moving = expected === 'hap';
		if (moving) {
			await settings('sequence_action', { Enum: 'Stop' });
			await screen({
				kind: 'ConfigureSurface', reference: surface.reference,
				definition: { ...surface.definition, source: red }
			});
		}
		await settings('codec', { Enum: label });
		await settings('audio_left', { Int: withAudio ? 1 : 0 });
		if (expected === 'h264') await settings('record', { Trigger: [] });
		else if (expected === 'hevc' && toolbar) await toolbar.getByRole('button', { name: 'Record', exact: true }).click();
		else await take('start');
		const running = await phase('recording');
		assert.equal((await matrix({ kind: 'InspectPlayback' })).snapshot.desired_column, column);
		if (expected === 'h264' || moving) {
			const fresh = await graph();
			assert.deepEqual(child(fresh, fresh.find((node) => node.uuid === sequence.uuid), 'playing').data.param.value, { Bool: !moving });
		}
		await delay(expected === 'h264' ? 1400 : 500);
		if (moving) {
			await rgba(red, [0, 0, 1, 1]);
			await delay(500);
		}
		if (expected === 'h264') await settings('stop', { Trigger: [] });
		else if (expected === 'hevc' && toolbar) await toolbar.getByRole('button', { name: 'Stop recording', exact: true }).click();
		else await take('stop');
		const saved = await phase('saved');
		assert(!saved.folder.endsWith('.partial') && running.folder.endsWith('.partial'));
		assert.match(path.basename(saved.folder), /^\d{4}-\d{2}-\d{2}_\d{2}-\d{2}-\d{2}\.\d{3}(-\d+)?$/);
		const manifest = JSON.parse(await readFile(path.join(saved.folder, 'take.json'), 'utf8'));
		assert.equal((await inspect()).hasLastVideo, true);
		const logs = (await waitForRecorderLogs((records) =>
			records.some(({ level, message }) => level === 'success' && message.includes(manifest.id))
		)).filter(({ message }) => message.includes(manifest.id));
		assert.deepEqual(logs.map(({ level }) => level), ['info', 'info', 'info', 'success']);
		assert(logs[0].message.includes('Preparing take'));
		assert(logs[1].message.includes('Recording started'));
		assert(logs[2].message.includes('Recording stopped'));
		assert(logs[3].message.includes(saved.folder));
		assert(saved.frames >= 7);
		assert.equal(manifest.frameCount, saved.frames);
		assert.equal(manifest.tracks.length, 2);
		const changes = [];
		for (const [index, track] of manifest.tracks.entries()) {
			const file = path.join(saved.folder, track.file);
			const [stream, mixedAudio] = await probe(file);
			assert.equal(stream.codec_name, expected);
			assert.equal(stream.r_frame_rate, '24/1');
			assert.equal(stream.width, 160);
			assert.equal(stream.height, 96);
			assert.equal(Number(stream.nb_read_frames), manifest.frameCount);
			assert.equal(mixedAudio?.codec_name, withAudio ? (moving ? 'pcm_s16le' : 'aac') : undefined);
			const color = await pixels(file);
			assertColor(color, moving ? 0 : index);
			if (moving) {
				assertColor(color.subarray(-3), 2);
				const idx = color.findIndex((value, i) => i % 3 === 2 && value > 170);
				assert(idx > 2);
				changes.push((idx - 2) / 3);
			}
		}
		if (moving) assert.equal(changes[0], changes[1], 'A live source change lands on the same frame in Media and Screen files');
		if (manifest.audio) {
			const wav = await readFile(path.join(saved.folder, manifest.audio.file));
			assert.equal(wav.toString('ascii', 0, 4), 'RIFF');
			assert.equal(wav.readUInt16LE(22), 1);
			const samples = wav.readUInt32LE(40) / 2;
			assert(Math.abs(samples - wav.readUInt32LE(24) * manifest.frameCount / 24) <= 1);
			let peak = 0;
			for (let i = 44; i < wav.length; i += 2)
				peak = Math.max(peak, Math.abs(wav.readInt16LE(i)));
			assert(peak > 100, `The routed tone was silent (peak ${peak})`);
			assert(manifest.audio.capturedSamplesPerChannel > samples * 0.75);
		} else assert.equal(withAudio, false);
		receipts.push({ codec: expected, frames: saved.frames, repeats: manifest.repeatedVideoFrames, changes, audio: manifest.audio });
	}
	await settings('codec', { Enum: 'H.264' });
	await settings('reset_time', { Bool: false });
	await settings('sequence', { Reference: { uuid: '00000000-0000-0000-0000-000000000000' } });
	await settings('matrix_column', { Reference: { uuid: '00000000-0000-0000-0000-000000000000' } });
	await set(tracks[0].id, 'source', { Reference: { uuid: audioMedia.channel } });
	await take('start');
	await phase('recording');
	await delay(500);
	await take('stop');
	const video = await phase('saved');
	const mixed = JSON.parse(await readFile(path.join(video.folder, 'take.json'), 'utf8'));
	assert.equal(mixed.tracks[0].source.reference.channel, audioMedia.channel);
	const [recordedVideo, recordedAudio] = await probe(path.join(video.folder, mixed.tracks[0].file));
	assert.equal(recordedVideo.codec_name, 'h264');
	assert.equal(recordedAudio.codec_name, 'aac');
	assert.equal(Number(recordedVideo.nb_read_frames), video.frames);
	const blockedFolder = path.join(directory, 'not-a-folder');
	await writeFile(blockedFolder, 'existing file');
	await settings('directory', { Str: blockedFolder });
	const failedTake = await take('start');
	const failed = await phase('failed');
	assert.match(failed.message, /Could not create/);
	assert.equal((await inspect()).hasLastVideo, true);
	await waitForRecorderLogs((logs) =>
		logs.some(
			({ level, message }) =>
				level === 'error' && message.includes(failedTake) && message.includes(failed.message)
		)
	);
	await settings('directory', { Str: 'Recordings' });
	for (const node of (await graph()).filter((node) => tracks.some((track) => track.id === node.uuid))) {
		await apply({ kind: 'removeNode', node: node.node_id });
	}
	await settings('audio_left', { Int: 0 });
	const recordButton = toolbar?.getByRole('button', { name: 'Record', exact: true });
	if (recordButton) await recordButton.and(recordButton.page().locator(':disabled')).waitFor();
	await settings('audio_left', { Int: 1 });
	await settings('audio_right', { Int: 2 });
	if (recordButton) {
		await recordButton.click();
		await recordButton.waitFor({ state: 'hidden', timeout: 6000 });
	} else await take('start');
	await phase('recording');
	await delay(500);
	await take('stop');
	const audioOnly = await phase('saved');
	assert.equal((await inspect()).hasLastVideo, true);
	if (fileActions) {
		// Temporarily move the first track to check the resolved path through real desktop IPC.
		const missing = path.join(video.folder, mixed.tracks[0].file);
		await rename(missing, `${missing}.moved`);
		try {
			const open = fileActions.getByRole('button', { name: 'Open last recorded video' });
			const reveal = fileActions.getByRole('button', { name: 'Show last recorded video in folder' });
			await open.click();
			const error = `The last recorded video could not be found at ${missing}`;
			await host.page.getByText(error, { exact: true }).waitFor();
			await reveal.click();
			const deadline = Date.now() + 5000;
			for (;;) {
				const attempts = (await recorderLogs())
					.filter(({ message }) => message === error)
					.reduce((count, record) => count + (record.repeat_count ?? 1), 0);
				if (attempts === 2) break;
				assert(Date.now() < deadline, 'Both file actions must resolve to the first saved track');
				await delay(40);
			}
		} finally {
			await rename(`${missing}.moved`, missing);
		}
	}
	const stereo = await readFile(path.join(audioOnly.folder, 'Audio.wav'));
	assert.equal(stereo.readUInt16LE(22), 2);
	assert.deepEqual((await readdir(audioOnly.folder)).sort(), ['Audio.wav', 'take.json']);
	receipts.push({ codec: 'h264-file-source', frames: video.frames }, { codec: 'wav-stereo', frames: audioOnly.frames });
	await settings('audio_left', { Int: 0 });
	await settings('audio_right', { Int: 0 });
	await settings('realtime', { Bool: false });
	await settings('fps', { Int: 5 });
	const resized = [192, 112];
	await settings('extent', { Vec2: resized });
	await take('addTrack', { source: red.media });
	await take('addTrack', { source: entry.id });
	await take('start');
	await phase('recording');
	for (const deadline = Date.now() + 10000; (await inspect()).status.frames < 10; ) {
		assert(Date.now() < deadline, JSON.stringify((await inspect()).status));
		await delay(40);
	}
	await take('stop');
	const fixed = await phase('saved');
	const fixedManifest = JSON.parse(await readFile(path.join(fixed.folder, 'take.json'), 'utf8'));
	assert.equal(fixedManifest.realtime, false);
	assert.equal(fixedManifest.frameRate, 5);
	assert.equal(fixedManifest.frameCount, fixed.frames);
	assert.equal(fixedManifest.repeatedVideoFrames, 0);
	assert.deepEqual(fixedManifest.resolution, resized);
	for (const track of fixedManifest.tracks) {
		const [stream] = await probe(path.join(fixed.folder, track.file));
		assert.equal(Number(stream.nb_read_frames), fixed.frames);
		assert.equal(stream.avg_frame_rate, '5/1');
		assert.deepEqual([stream.width, stream.height], resized);
	}
	receipts.push({ codec: 'h264-frame-perfect', frames: fixed.frames, repeats: fixed.repeatedFrames });
	assert(!(await readdir(path.join(directory, 'Recordings'))).some((name) => name.endsWith('.partial')));

	const sharedFolder = path.join(directory, 'Shared recordings');
	await settings('directory', { Str: 'Shared recordings' });
	const saveShared = async (layout) => {
		await settings('folder_layout', { Enum: layout });
		const id = await take('start');
		await phase('recording');
		for (const deadline = Date.now() + 10000; (await inspect()).status.frames < 3; ) {
			assert(Date.now() < deadline, JSON.stringify((await inspect()).status));
			await delay(40);
		}
		await take('stop');
		const saved = await phase('saved');
		const names = await readdir(saved.folder);
		const filename = names.find((name) => name.startsWith('take-') && name.endsWith(`-${id}.json`));
		assert(filename, `Missing manifest for ${id}`);
		assert(!names.some((name) => name.endsWith('.partial')));
		return {
			folder: saved.folder,
			manifest: JSON.parse(await readFile(path.join(saved.folder, filename), 'utf8'))
		};
	};
	for (const [layout, pattern] of [
		['By hour', /^\d{4}-\d{2}-\d{2}_\d{2}$/],
		['By day', /^\d{4}-\d{2}-\d{2}$/]
	]) {
		const { folder, manifest } = await saveShared(layout);
		assert.equal(path.dirname(folder), sharedFolder);
		assert.match(path.basename(folder), pattern);
		assert.deepEqual(manifest.tracks.map(({ file }) => file), fixedManifest.tracks.map(({ file }) => file));
	}

	const preferredVideos = fixedManifest.tracks.map(({ file }) => file);
	const suffix = (file, number) => file.replace(/\.mp4$/, `-${number}.mp4`);
	const existing = 'existing video contents';
	await mkdir(path.join(sharedFolder, suffix(preferredVideos[0], 2)));
	await Promise.all(preferredVideos.map((file) => writeFile(path.join(sharedFolder, file), existing)));
	const direct = await saveShared('Directly in output folder');
	assert.equal(direct.folder, sharedFolder);
	assert.deepEqual(direct.manifest.tracks.map(({ file }) => file), [
		suffix(preferredVideos[0], 3),
		suffix(preferredVideos[1], 2)
	]);
	const suffixed = path.join(sharedFolder, direct.manifest.tracks[0].file);
	const savedVideo = await readFile(suffixed);
	assert.equal((await probe(suffixed))[0].codec_name, 'h264');
	for (const file of preferredVideos) assert.equal(await readFile(path.join(sharedFolder, file), 'utf8'), existing);

	await settings('video_collision', { Enum: 'Overwrite' });
	const replaced = await saveShared('Directly in output folder');
	assert.deepEqual(replaced.manifest.tracks.map(({ file }) => file), preferredVideos);
	assert.equal((await probe(path.join(sharedFolder, preferredVideos[0])))[0].codec_name, 'h264');
	assert.deepEqual(await readFile(suffixed), savedVideo);
	assert.equal((await readdir(sharedFolder)).filter((name) => name.endsWith('.json')).length, 2);
	receipts.push({ folderLayouts: ['Per recording', 'By hour', 'By day', 'Directly in output folder'], videoCollisions: ['Add suffix', 'Overwrite'] });
	result = { result: 'pass', ordinaryStartup: true, packaged, outputFolder: directory, takes: receipts };
	console.log(JSON.stringify(result));
} finally {
	await browser?.close();
	await writeFile(path.join(directory, 'app.log'), host.log());
	if (result) await writeFile(path.join(directory, 'result.json'), JSON.stringify(result, null, 2));
	else console.error(`Recorder fixture files and log: ${directory}`);
	await host.close();
}
