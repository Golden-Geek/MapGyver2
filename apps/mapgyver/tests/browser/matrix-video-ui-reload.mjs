// Real WebView reload on an owned desktop host with an active Rectangle output.
import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { mkdir } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { promisify } from 'node:util';
import { contentLock, persistedPanelState } from './content-lock.mjs';
import { openNativeEditor } from './native-editor.mjs';
import { windowCaptureSource } from './native-latency.mjs';

const directory = path.resolve(process.argv[2] ?? `target/matrix-video-ui-reload-${Date.now()}`);
await mkdir(directory, { recursive: true });
const execute = promisify(execFile);
const run = async (file, args) =>
	(await execute(file, args, { windowsHide: true, timeout: 15000 })).stdout;
const extent = { width: 480, height: 270 };
const clip = path.join(directory, 'pattern.mp4');
await run('ffmpeg', [
	'-v',
	'error',
	'-y',
	'-f',
	'lavfi',
	'-i',
	'testsrc2=s=1920x1080:r=30:d=3',
	'-c:v',
	'libx264',
	'-threads',
	'2',
	'-pix_fmt',
	'yuv420p',
	clip
]);
const native = await openNativeEditor({ allowPhysicalOutputs: true });
const { page } = native;
let thumbnailRequests = 0;
page.on('request', (request) => {
	if (
		request.url().endsWith('/api/ui/browser-preview') &&
		request.postDataJSON()?.source?.startsWith('matrix-thumbnail:')
	)
		thumbnailRequests++;
});
let token;
async function post(route, body) {
	const response = await fetch(native.base + route, {
		method: 'POST',
		headers: {
			'Content-Type': 'application/json',
			...(token ? { Authorization: `Bearer ${token}` } : {})
		},
		body: JSON.stringify(body),
		signal: AbortSignal.timeout(6000)
	});
	const result = await response.json();
	assert(response.ok, JSON.stringify(result));
	return result;
}
async function edit(payload, namespace = 'media') {
	const ack = await post('/api/ui/intent', {
		kind: 'invokeAppOperation',
		namespace: `mapgyver.${namespace}`,
		operation: 'edit',
		payload
	});
	assert(ack.success, JSON.stringify(ack));
	return ack.result.value;
}
async function wait(read, accept, detail) {
	const deadline = Date.now() + 8000;
	for (;;) {
		const value = await read();
		if (accept(value)) return value;
		assert(Date.now() < deadline, `${detail}: ${JSON.stringify(value)}`);
		await delay(40);
	}
}
const tab = (name) => page.getByRole('tab').filter({ hasText: new RegExp(`^${name}(?::|$)`) });
const windows = async (...flags) =>
	JSON.parse(
		await run('python', [
			'apps/mapgyver/tests/native_output/window_state.py',
			String(native.app.pid),
			...flags
		])
	);
const output = async () => (await windows())[0];
const pixelWidth = 32;
const pixelHeight = 18;
const frameBytes = pixelWidth * pixelHeight * 3;
const redPixels = (pixels) => pixels.filter((value, i) => i % 3 === 0 && value > 80).length;
async function capturePixels(capture, frames = 1) {
	const { stdout } = await execute(
		'ffmpeg',
		[
			'-v',
			'error',
			'-filter_complex',
			`${capture},hwdownload,format=bgra,scale=${pixelWidth}:${pixelHeight}`,
			'-r',
			'30',
			'-frames:v',
			String(frames),
			'-pix_fmt',
			'rgb24',
			'-f',
			'rawvideo',
			'pipe:1'
		],
		{ encoding: 'buffer', windowsHide: true, timeout: 10000 }
	);
	assert.equal(stdout.length, frameBytes * frames);
	return stdout;
}

async function previewPixels(preview, hwnd) {
	const box = await preview.boundingBox();
	assert(box);
	const viewport = await page.evaluate(() => ({
		width: innerWidth,
		height: innerHeight,
		dpr: devicePixelRatio
	}));
	const { dpr } = viewport;
	// Crop to the interior to avoid counting the editor's canvas border or handles as Video.
	const capture = windowCaptureSource({
		hwnd,
		viewport,
		dpr,
		left: Math.round((box.x + box.width / 4) * dpr),
		top: Math.round((box.y + box.height / 4) * dpr),
		width: Math.round((box.width / 2) * dpr),
		height: Math.round((box.height / 2) * dpr)
	});
	return redPixels(await capturePixels(capture));
}

function cadence(pixels) {
	let previous;
	let hold = 0;
	let longestHold = 0;
	let holdStart = 0;
	let dark = 0;
	for (let i = 0; i < pixels.length; i += frameBytes) {
		const frame = pixels.subarray(i, i + frameBytes);
		dark += Number(redPixels(frame) <= 32);
		hold = previous?.equals(frame) ? hold + 1 : 1;
		if (hold > longestHold) {
			longestHold = hold;
			holdStart = i / frameBytes - hold + 1;
		}
		previous = frame;
	}
	return { sampledFrames: pixels.length / frameBytes, blankFrames: dark, longestHold, holdStart };
}
try {
	token = (await post('/api/ui/session', {})).token;
	await page.waitForURL(`${native.base}/**`);
	const { reference: owner } = await edit({
		kind: 'CreateMedia',
		media_kind: 'Matrix',
		label: 'Reload Matrix'
	});
	const matrix = (operation) => edit({ kind: 'Matrix', media: owner.media, edit: operation });
	await edit({
		kind: 'ConfigureMediaResolution',
		media: owner.media,
		size: { kind: 'Fixed', extent }
	});
	const {
		items: [row],
		columns: [column]
	} = (await matrix({ kind: 'Inspect' })).snapshot;
	const layer = row.id.id;
	const { media } = await matrix({
		kind: 'DropFile',
		target: { kind: 'Cell', layer, column: column.id },
		path: clip
	});
	const video = async () => (await edit({ kind: 'InspectVideo', media })).snapshot;
	await wait(video, ({ length_ms }) => length_ms === 3000, 'decode the owned clip');
	await edit({ kind: 'Video', media, edit: { kind: 'Loop', looping: true } });
	await matrix({
		kind: 'ConfigureLayer',
		layer,
		settings: { size: extent, position: [0, 0], duration_ms: 0 }
	});
	await matrix({
		kind: 'ConfigureCell',
		layer,
		column: column.id,
		settings: { size: extent, position: [0, 0], fit_mode: 'Stretch', opacity: 1, enabled: true }
	});
	const screens = (operation) => edit(operation, 'screens');
	const { screen, surface } = await screens({ kind: 'CreateScreen', label: 'Reload output' });
	const { snapshot } = await screens({ kind: 'InspectSurface', reference: surface });
	await screens({
		kind: 'ConfigureSurface',
		reference: surface,
		definition: { ...snapshot.definition, source: owner }
	});
	await screens({
		kind: 'ConfigureScreen',
		screen,
		definition: {
			enabled: true,
			target: { kind: 'Rectangle', bounds: { left: 16, top: 16, extent } }
		}
	});
	// Reload with the Matrix visible, so the grid requests the Cell thumbnail again.
	await tab('Medias').click();
	await page
		.getByRole('region', { name: 'Medias', exact: true })
		.getByRole('button', { name: 'Reload Matrix', exact: true })
		.click();
	await tab('Matrix').click();
	const thumbnail = page.locator('.cell-previews .thumbnail img:visible');
	await thumbnail.waitFor({ timeout: 10000 });
	await (await contentLock(page.locator('.workbench-editor[data-panel-id="matrix"]'))).click();
	await persistedPanelState(page, 'matrix', { locked: true });
	await tab('Screens').click();
	await page
		.getByRole('region', { name: 'Screens', exact: true })
		.getByRole('button', { name: 'Reload output', exact: true })
		.click();
	await tab('Screen Warping').click();
	await (await contentLock(page.locator('.workbench-editor[data-panel-id="screen-warp"]'))).click();
	await persistedPanelState(page, 'screen-warp', { locked: true });
	const preview = page.locator(
		'[data-panel-id="screen-warp"] .native-preview[data-preview-installed="true"]'
	);
	const lit = (window) => window?.center_rgb?.some((pixel) => Math.max(...pixel) > 40);
	await matrix({ kind: 'LaunchColumn', column: column.id, mode: 'Cut' });
	const playback = async () => (await matrix({ kind: 'InspectPlayback' })).snapshot;
	const launched = await wait(playback, ({ launch_id }) => !!launch_id, 'launch');
	await preview.waitFor();
	const original = await wait(output, lit, 'Rectangle renders before reload');
	const [{ hwnd }] = await windows('--main');
	await wait(
		() => previewPixels(preview, hwnd),
		(red) => red > 32,
		'Screen Warping renders before reload'
	);
	const captureRectangle = () =>
		capturePixels(`gfxcapture=hwnd=${original.hwnd}:capture_cursor=0`, 150);
	const steady = cadence(await captureRectangle());
	assert(
		steady.blankFrames <= 2 && steady.longestHold < 30,
		`steady playback: ${JSON.stringify(steady)}`
	);
	const reloads = [];
	for (let i = 0; i < 3; i++) {
		// Expire the workbench transport's 2.4 s lease so reload has to decode a fresh still.
		await delay(2500);
		const oldSession = await preview.getAttribute('data-preview-session');
		const previousRequests = thumbnailRequests;
		const capture = captureRectangle();
		const reload = (async () => {
			// Start sampling the independent output before navigating the WebView.
			await delay(400);
			await page.reload();
			await tab('Matrix').click();
			await wait(
				() => thumbnailRequests,
				(count) => count > previousRequests,
				'request a thumbnail after reload'
			);
			await thumbnail.waitFor({ timeout: 10000 });
			await tab('Screen Warping').click();
			await preview.waitFor({ timeout: 10000 });
			assert.notEqual(await preview.getAttribute('data-preview-session'), oldSession);
		})();
		const [pixels] = await Promise.all([capture, reload]);
		const observed = cadence(pixels);
		assert(
			observed.blankFrames <= 2 &&
				observed.longestHold < 30 &&
				observed.longestHold <= steady.longestHold + 9,
			`Rectangle output during reload: ${JSON.stringify({ steady, observed })}`
		);
		reloads.push(observed);
		await wait(
			() => previewPixels(preview, hwnd),
			(red) => red > 32,
			'Screen Warping renders after reload'
		);
		const window = await wait(output, lit, 'Rectangle renders after reload');
		assert.equal(window.hwnd, original.hwnd);
		assert.equal((await playback()).launch_id, launched.launch_id);
		assert((await video()).playing);
	}
	console.log(
		JSON.stringify({ screenWarping: 'rendered', matrixLaunch: 'retained', steady, reloads })
	);
} catch (error) {
	console.error(native.log());
	throw error;
} finally {
	await native.close();
}
