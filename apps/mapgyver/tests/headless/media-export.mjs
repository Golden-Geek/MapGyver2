// MAPGYVER_TEST_BINARY must point to a built app. FFmpeg and ffprobe must be on PATH.
// Pass --ui for Edge context-menu coverage or --previs for the installed Hinged panel starter.
import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { copyFile, mkdtemp, readFile, readdir } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { promisify } from 'node:util';
import { openInitialScreenHeadless } from './initial-screen-host.mjs';

const withUi = process.argv.includes('--ui');
const withPrevis = process.argv.includes('--previs');
const previsArchive = process.env.MAPGYVER_TEST_PREVIS_ARCHIVE;
assert(!withPrevis || previsArchive, 'Set MAPGYVER_TEST_PREVIS_ARCHIVE when using --previs');
const directory = await mkdtemp(path.join(tmpdir(), 'mapgyver-media-export-'));
const host = await openInitialScreenHeadless(directory, {
	frontend: withUi,
	launchArgs: withPrevis ? ['--install-extension', path.resolve(previsArchive)] : []
});
const execute = promisify(execFile);
const exec = (command, args, encoding = 'utf8') =>
	execute(command, args, { timeout: 18000, windowsHide: true, encoding });
const ffmpeg = process.env.MAPGYVER_RECORDER_FFMPEG ?? 'ffmpeg';
let token, browser;

async function post(route, payload) {
	const response = await fetch(host.base + '/api/ui/' + route, {
		method: 'POST',
		headers: {
			'content-type': 'application/json',
			...(token && { authorization: 'Bearer ' + token })
		},
		body: JSON.stringify(payload),
		signal: AbortSignal.timeout(6000)
	});
	if (!response.ok) assert.fail(await response.text());
	return response.json();
}

async function intent(payload) {
	const reply = await post('intent', payload);
	assert(reply.success, JSON.stringify(reply));
	return reply.result?.value;
}

const op = (domain, operation, payload) =>
	intent({
		kind: 'invokeAppOperation',
		namespace: `mapgyver.${domain}`,
		operation,
		payload
	});
const media = (payload) => op('media', 'edit', payload);
const inspect = () => op('recorder', 'inspect', null);
const graph = async () => (await post('snapshot', { scope: 'wholeGraph' })).nodes;
const create = async (media_kind, label) =>
	(await media({ kind: 'CreateMedia', media_kind, label })).reference;
const set = (node, value) =>
	intent({ kind: 'setParam', node: node.node_id, value, behaviour: 'Append' });
const child = (nodes, owner, name) =>
	nodes.find((node) => owner.children.includes(node.node_id) && node.decl_id === name);

async function waitForStatus(phase) {
	const deadline = performance.now() + 30000;
	while (performance.now() < deadline) {
		const { status } = await inspect();
		if (status.phase === phase) return status;
		assert.notEqual(status.phase, 'failed', JSON.stringify(status));
		await delay(30);
	}
	assert.fail(JSON.stringify(await inspect()));
}

async function verifyFile(status, expectedFrames, fps, [sampleWidth, sampleHeight] = [1, 1]) {
	assert.equal(status.frames, expectedFrames);
	assert.equal(status.targetFrames, expectedFrames);
	const manifest = JSON.parse(await readFile(path.join(status.folder, 'take.json'), 'utf8'));
	assert.equal(manifest.realtime, false);
	assert.equal(manifest.frameCount, expectedFrames);
	assert.equal(manifest.repeatedVideoFrames, 0);
	assert.equal(manifest.tracks.length, 1);
	const file = path.join(status.folder, manifest.tracks[0].file);
	const { stdout } = await exec('ffprobe', [
		'-v',
		'error',
		'-count_frames',
		'-show_streams',
		'-of',
		'json',
		file
	]);
	const [stream] = JSON.parse(stdout).streams;
	assert.equal(Number(stream.nb_read_frames), expectedFrames);
	assert.equal(stream.avg_frame_rate, `${fps}/1`);
	const pixels = (
		await exec(
			ffmpeg,
			[
				'-v',
				'error',
				'-i',
				file,
				'-filter_threads',
				'1',
				'-vf',
				`scale=${sampleWidth}:${sampleHeight}:flags=area,format=rgb24`,
				'-an',
				'-c:v',
				'rawvideo',
				'-threads',
				'1',
				'-f',
				'rawvideo',
				'pipe:1'
			],
			'buffer'
		)
	).stdout;
	const sampleBytes = 3 * sampleWidth * sampleHeight;
	assert.equal(pixels.length, sampleBytes * expectedFrames);
	return {
		file,
		extent: [stream.width, stream.height],
		manifest,
		frames: Array.from({ length: expectedFrames }, (_, n) => [
			...pixels.subarray(sampleBytes * n, sampleBytes * (n + 1))
		])
	};
}

function assertColors(frames, expected) {
	assert.deepEqual(
		frames.map((rgb) => {
			const axis = rgb.findIndex((value) => value > 170);
			assert(
				rgb.every((value, i) => i === axis || value < 70),
				rgb.join(',')
			);
			return axis;
		}),
		expected
	);
}

try {
	token = (await post('session', {})).token;
	const { recorder } = await inspect();
	await post('project-save', { path: path.join(directory, 'export.mapgyver') });
	const exportMedia = (source, range, fps = 12, extent = null) =>
		op('recorder', 'edit', {
			kind: 'export',
			recorder,
			request: { source, range, fps, extent, directory: 'Exports', codec: 'H264' }
		});
	const automatic = { mode: 'automatic' };
	const sequence = await create('Sequence', 'Export timeline');
	const red = await create('SolidColor', 'Opening red');
	const blue = await create('SolidColor', 'Closing blue');
	for (const [reference, rgba] of [
		[red, [1, 0, 0, 1]],
		[blue, [0, 0, 1, 1]]
	]) {
		await media({ kind: 'ConfigureChannel', reference, source: { kind: 'SolidColor', rgba } });
	}
	const nodes = await graph();
	const node = (uuid) => nodes.find((entry) => entry.uuid === uuid);
	const setResolution = async (reference, size) => {
		const resolution = child(
			nodes,
			child(nodes, node(reference.media), 'parameters'),
			'parameters/resolution'
		);
		await intent({ kind: 'patchMeta', node: resolution.node_id, patch: { enabled: true } });
		await set(resolution, { Vec2: size });
	};
	const inspectExport = (source) => op('recorder', 'inspect-export', source);
	await setResolution(sequence, [160, 96]);
	await setResolution(red, [8192, 4608]);
	const oversized = await inspectExport(red.channel);
	assert.deepEqual(oversized.sourceExtent, [8192, 4608]);
	assert.deepEqual(oversized.extent, [4096, 2304]);
	await setResolution(red, [320, 180]);
	const timeline = child(nodes, node(sequence.media), 'timeline');
	const position = child(nodes, timeline, 'position_ms');
	await set(child(nodes, timeline, 'duration_ms'), { Float: 4000 });
	await set(position, { Float: 3000 });
	await intent({
		kind: 'createUserItem',
		parent: timeline.node_id,
		node_type: 'mapgyver.sequence.media_layer'
	});
	const layer = (await graph()).find((node) => node.node_type === 'mapgyver.sequence.media_layer');
	for (const [reference, start_ms] of [
		[red, 0],
		[blue, 2000]
	]) {
		await media({
			kind: 'DropSequenceSource',
			layer: layer.uuid,
			source: reference.channel,
			start_ms,
			copy: false
		});
		const updated = await graph();
		const blocks = updated.filter(
			(node) =>
				node.node_type === 'mapgyver.sequence.media_block' &&
				updated.find((entry) => entry.uuid === layer.uuid).children.includes(node.node_id)
		);
		const block = blocks.at(-1).uuid;
		await media({
			kind: 'SetSequenceBlockTiming',
			block,
			start_ms: null,
			length_ms: 2000,
			offset_ms: null,
			fade_in_ms: null,
			fade_out_ms: null
		});
	}
	const playhead = async () =>
		(await graph()).find((node) => node.uuid === position.uuid).data.param.value;
	const before = await playhead();
	const settings = await inspectExport(sequence.media);
	assert.equal(settings.durationSeconds, 4);
	assert.deepEqual(settings.extent, [160, 96]);
	const start = performance.now();
	await exportMedia(sequence.media, automatic);
	const auto = await waitForStatus('saved');
	const wallMs = performance.now() - start;
	const full = await verifyFile(auto, 48, 12);
	assert.deepEqual(full.extent, [160, 96]);
	assert.equal(full.manifest.exportDurationNs, 4000000000);
	assertColors(full.frames, [...Array(24).fill(0), ...Array(24).fill(2)]);
	assert.deepEqual(await playhead(), before);
	assert.deepEqual((await inspect()).tracks, []);

	await exportMedia(sequence.channel, { mode: 'manual', seconds: 2.03 }, 5);
	const manual = await verifyFile(await waitForStatus('saved'), 11, 5);
	assert.equal(manual.manifest.exportDurationNs, 2030000000);
	assert.equal(manual.manifest.durationNs, 2200000000);
	assertColors(manual.frames, [...Array(10).fill(0), 2]);
	assert.deepEqual(await playhead(), before);

	const video = await create('Video', 'Exported source file');
	await media({ kind: 'ConfigureVideoFile', reference: video, file: full.file });
	for (const deadline = performance.now() + 10000; ;) {
		const { durationSeconds, sourceExtent, extent } = await inspectExport(video.media);
		if (durationSeconds !== null && sourceExtent !== null) {
			assert.equal(durationSeconds, 4);
			assert.deepEqual(sourceExtent, [160, 96]);
			assert.deepEqual(extent, [160, 96]);
			break;
		}
		assert(performance.now() < deadline, 'The file duration or dimensions were not discovered');
		await delay(30);
	}
	await exportMedia(video.media, automatic);
	const decoded = await verifyFile(await waitForStatus('saved'), 48, 12);
	assert.deepEqual(decoded.extent, [160, 96]);
	assertColors(decoded.frames, [...Array(24).fill(0), ...Array(24).fill(2)]);

	await exportMedia(red.media, { mode: 'manual', seconds: 120 }, 12, [160, 96]);
	await waitForStatus('recording');
	await op('recorder', 'edit', { kind: 'stop', recorder });
	const cancelled = await waitForStatus('idle');
	assert.match(cancelled.message, /export cancelled/i);
	assert.equal((await readdir(path.join(directory, 'Exports'))).length, 3);

	if (withUi) {
		const { chromium } = createRequire(import.meta.url)('playwright-core');
		browser = await chromium.launch({ channel: 'msedge' });
		const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
		page.setDefaultTimeout(8000);
		page.on('pageerror', (error) => console.error(`Export workbench: ${error}`));
		let inspected = false;
		page.on('websocket', (socket) =>
			socket.on('framesent', ({ payload }) => {
				inspected ||= String(payload).includes('inspect-export');
			})
		);
		await page.goto(host.base);
		const medias = page.getByRole('region', { name: 'Medias', exact: true });
		await page
			.getByRole('tab')
			.filter({ hasText: /^Medias$/ })
			.click();
		await page.getByRole('group', { name: 'Recorder controls' }).waitFor();
		await medias
			.getByRole('button', { name: 'Opening red', exact: true })
			.click({ button: 'right' });
		await page.getByRole('menuitem', { name: 'Export Media…', exact: true }).click();
		const dialog = page.getByRole('dialog', { name: 'Export Media · Opening red' });
		await dialog.waitFor().catch(async (error) => {
			throw new Error(
				JSON.stringify({
					inspected,
					dialogs: await page.getByRole('dialog').allTextContents(),
					items: await page.getByRole('menuitem').allTextContents()
				}),
				{ cause: error }
			);
		});
		const duration = dialog.getByRole('combobox').first();
		await duration.waitFor().catch(async (error) => {
			throw new Error(await dialog.ariaSnapshot(), { cause: error });
		});
		assert.equal(await duration.inputValue(), 'manual');
		await dialog.getByLabel('Duration (seconds)').fill('0.2');
		const width = dialog.getByLabel('Width', { exact: true });
		const height = dialog.getByLabel('Height', { exact: true });
		const anamorphic = dialog.getByRole('checkbox', { name: 'Allow anamorphic stretching' });
		assert.equal(await width.inputValue(), '320');
		assert.equal(await height.inputValue(), '180');
		assert.equal(await anamorphic.isChecked(), false);
		await width.fill('160');
		assert.equal(await height.inputValue(), '90');
		await height.fill('54');
		assert.equal(await width.inputValue(), '96');
		const format = dialog.getByLabel('Video format');
		await format.selectOption('Hap');
		assert.equal(await height.inputValue(), '56');
		assert.equal(await width.inputValue(), '100');
		await format.selectOption('H264');
		await anamorphic.check();
		await height.fill('96');
		assert.equal(await width.inputValue(), '100');
		await anamorphic.uncheck();
		assert.equal(await width.inputValue(), '170');
		await anamorphic.check();
		await width.fill('160');
		await dialog.getByLabel('Frames per second').fill('10');
		await dialog.getByLabel('Output folder').fill('Exports');
		await dialog.getByRole('button', { name: 'Export', exact: true }).click();
		await dialog.getByText('Saved 2 frames', { exact: true }).waitFor();
		const stretched = await verifyFile(await inspect().then((value) => value.status), 2, 10);
		assert.deepEqual(stretched.extent, [160, 96]);
		assertColors(stretched.frames, [0, 0]);
		await dialog.getByRole('button', { name: 'Close', exact: true }).click();
		await medias.getByRole('button', { name: 'Export timeline', exact: true }).click();
		await page.locator('.gc-dv-tab[data-panel-type="recorder"]').click();
		await page.getByRole('button', { name: 'Export selected media', exact: true }).click();
		const sequenceDialog = page.getByRole('dialog', { name: 'Export Media · Export timeline' });
		const range = sequenceDialog.getByRole('combobox', { name: 'Duration', exact: true });
		await range.waitFor();
		assert.equal(await range.inputValue(), 'automatic');
		assert.equal(await sequenceDialog.getByLabel('Width', { exact: true }).inputValue(), '160');
		assert.equal(await sequenceDialog.getByLabel('Height', { exact: true }).inputValue(), '96');
		await sequenceDialog.getByRole('button', { name: 'Cancel', exact: true }).click();
	}
	const results = {
		automaticFrames: 48,
		manualFrames: 11,
		videoFrames: 48,
		wallMs,
		contextMenu: withUi
	};
	if (withPrevis) {
		const project = path.join(directory, 'Hinged panel.mapgyver');
		await copyFile('extensions/previs/examples/Hinged panel.mapgyver', project);
		assert.equal((await post('project-load', { path: project })).path, project);
		const nodes = await graph();
		const timeline = nodes.find((node) => node.node_type === 'golden.timeline.sequence');
		assert(timeline, 'The Hinged panel starter did not open');
		const panel = nodes.find(
			(node) => node.node_type === 'mapgyver.media' && node.children.includes(timeline.node_id)
		);
		const color = child(nodes, child(nodes, panel, 'channels'), 'view/color');
		const source = { media: panel.uuid, channel: color.uuid };
		assert.equal((await op('recorder', 'inspect-export', color.uuid)).durationSeconds, 18);
		const started = performance.now();
		await op('recorder', 'edit', {
			kind: 'export',
			recorder: (await inspect()).recorder,
			request: {
				source: color.uuid,
				range: automatic,
				extent: [512, 192],
				fps: 12,
				directory: 'Exports'
			}
		});
		const saved = await waitForStatus('saved');
		const wallMs = performance.now() - started;
		const { frames, manifest } = await verifyFile(saved, 216, 12, [64, 24]);
		assert.deepEqual(manifest.tracks[0].source, { kind: 'Channel', reference: source });
		assert(
			frames[0].some((value) => value > 20),
			'The opening frame is black'
		);
		const changedComponents = frames[180].filter((value, i) => Math.abs(value - frames[0][i]) > 10).length;
		assert(changedComponents > 30, `Expected visible rotation, found ${changedComponents} changed color components`);
		results.hingedPanel = { frames: 216, changedComponents, wallMs, folder: saved.folder };
	}
	console.log(JSON.stringify(results));
} finally {
	await browser?.close();
	await host.close();
}
