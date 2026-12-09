// The native video is below WebView2, so DOM screenshots cannot detect a black flash.
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { once } from 'node:events';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { ownedWindowHandle } from './capture-alignment.mjs';
import { openNativeEditor } from './native-editor.mjs';
import { windowCaptureSource } from './native-latency.mjs';

const installedScreenFrames = [];
const native = await openNativeEditor({
	onLogData: (data) => {
		if (/\[mapgyver-preview\] native layout \d+ installed; channels=1\b/.test(data))
			installedScreenFrames.push(performance.now());
	}
});
const { page } = native;
const tab = (id) => page.locator(`.gc-dv-tab[data-content-panel-id="${id}"]`);
const mediaButton = (label) =>
	page
		.getByRole('region', { name: 'Medias', exact: true })
		.getByRole('button', { name: label, exact: true });
const preview = page.locator('[data-panel-id="screen-warp"] .native-preview');
const errors = [];
page.on('pageerror', (error) => errors.push(String(error)));
let capture;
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
async function edit(namespace, payload) {
	const result = await post('/api/ui/intent', {
		kind: 'invokeAppOperation',
		namespace: `mapgyver.${namespace}`,
		operation: 'edit',
		payload
	});
	assert(result.success, JSON.stringify(result));
	return result.result.value;
}
const screens = (payload) => edit('screens', payload);
const media = (payload) => edit('media', payload);
async function wait(read, message) {
	const deadline = performance.now() + 5000;
	while (!read()) {
		assert(performance.now() < deadline, message);
		await delay(5);
	}
}

try {
	token = (await post('/api/ui/session', {})).token;
	const extent = { width: 320, height: 180 };
	const file = path.join(native.directory, 'preview.mp4');
	execFileSync(
		'ffmpeg',
		[
			'-v',
			'error',
			'-f',
			'lavfi',
			'-i',
			'color=red:s=320x180:r=30:d=3',
			'-c:v',
			'libx264',
			'-threads',
			'2',
			'-pix_fmt',
			'yuv420p',
			file
		],
		{ windowsHide: true, timeout: 15000 }
	);
	const { reference } = await media({
		kind: 'CreateMedia',
		media_kind: 'Video',
		label: 'Handoff red'
	});
	await media({ kind: 'ConfigureVideoFile', reference, file });
	await media({ kind: 'Video', media: reference.media, edit: { kind: 'Loop', looping: true } });
	await media({ kind: 'Video', media: reference.media, edit: { kind: 'Play' } });
	const { reference: blue } = await media({
		kind: 'CreateMedia',
		media_kind: 'SolidColor',
		label: 'Handoff blue'
	});
	await media({
		kind: 'ConfigureMediaResolution',
		media: blue.media,
		size: { kind: 'Fixed', extent }
	});
	await media({
		kind: 'ConfigureChannel',
		reference: blue,
		source: { kind: 'SolidColor', rgba: [0, 0, 1, 1] }
	});
	async function makeMatrix(label, source) {
		const { reference } = await media({ kind: 'CreateMedia', media_kind: 'Matrix', label });
		await media({
			kind: 'ConfigureMediaResolution',
			media: reference.media,
			size: { kind: 'Fixed', extent }
		});
		const matrix = (edit) => media({ kind: 'Matrix', media: reference.media, edit });
		const {
			items: [row],
			columns: [column]
		} = (await matrix({ kind: 'Inspect' })).snapshot;
		const layer = row.id.id;
		await matrix({
			kind: 'ConfigureLayer',
			layer,
			settings: { size: extent, position: [0, 0], duration_ms: 0 }
		});
		await matrix({
			kind: 'DropSource',
			layer,
			column: column.id,
			source: source.media,
			copy: false
		});
		await matrix({ kind: 'LaunchColumn', column: column.id, mode: 'Cut' });
		return { label, reference };
	}
	const matrices = [
		await makeMatrix('Handoff red Matrix', reference),
		await makeMatrix('Handoff blue Matrix', blue)
	];
	const { surface } = await screens({ kind: 'CreateScreen', label: 'Tab handoff Screen' });
	const { snapshot } = await screens({ kind: 'InspectSurface', reference: surface });
	await screens({
		kind: 'ConfigureSurface',
		reference: surface,
		definition: { ...snapshot.definition, source: reference }
	});
	await tab('screen-manager').click();
	await page.getByRole('button', { name: 'Tab handoff Screen', exact: true }).click();
	await tab('screen-warp').click();
	await preview.locator('xpath=self::*[@data-preview-installed="true"]').waitFor();
	const box = await preview.boundingBox();
	assert(box);
	const viewport = await page.evaluate(() => ({
		width: innerWidth,
		height: innerHeight,
		dpr: devicePixelRatio
	}));
	const { dpr } = viewport;
	const crop = windowCaptureSource({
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
			`${crop},hwdownload,format=bgra,scale=8:8`,
			'-pix_fmt',
			'rgb24',
			'-f',
			'rawvideo',
			'pipe:1'
		],
		{ windowsHide: true, stdio: ['ignore', 'pipe', 'pipe'] }
	);
	let stderr = '';
	capture.stderr.on('data', (data) => (stderr += data));
	let buffer = Buffer.alloc(0);
	const samples = [];
	capture.stdout.on('data', (chunk) => {
		buffer = Buffer.concat([buffer, chunk]);
		while (buffer.length >= 192) {
			const [r, g, b] = buffer;
			const color =
				r > 190 && g < 50 && b < 50 ? 'red' : b > 190 && r < 50 && g < 50 ? 'blue' : null;
			samples.push({ time: performance.now(), color, rgb: [r, g, b] });
			buffer = buffer.subarray(192);
		}
	});
	await wait(() => samples.at(-1)?.color === 'red', 'Screen Warping must present red Video pixels');
	const warpTab = await tab('screen-warp').boundingBox();
	assert(warpTab);
	const showScreen = () =>
		page.mouse.click(warpTab.x + warpTab.width / 2, warpTab.y + warpTab.height / 2);
	const times = [];
	const installationTimes = [];
	for (let i = 0; i < 6; i++) {
		await tab('composition').click();
		await wait(() => samples.at(-1)?.color === null, 'hidden Screen must not leak its pixels');
		await delay(180);
		const start = performance.now();
		await showScreen();
		await wait(
			() => samples.at(-1)?.color === 'red',
			'return to Screen Warping must restore Video pixels'
		);
		times.push(Math.round(samples.at(-1).time - start));
		const installed = installedScreenFrames.find((time) => time >= start);
		installationTimes.push(installed === undefined ? null : Math.round(installed - start));
		await delay(180);
	}
	console.log(
		JSON.stringify({
			screenTabToPixelsMs: times,
			screenTabToNativeAcceptanceMs: installationTimes,
			sampleCount: samples.length,
			stderr
		})
	);
	const ordered = [...times].sort((a, b) => a - b);
	const median = (ordered[2] + ordered[3]) / 2;
	assert(median < 140, `Screen Warping returned too slowly (median ${median} ms)`);

	await tab('media-manager').click();
	async function verifySelections(panelId, selections) {
		const panel = page.locator(`[data-panel-id="${panelId}"]`);
		const view = panel.locator('.native-preview');
		await mediaButton(selections[0].label).click();
		await page.waitForFunction(
			({ panelId, media }) => {
				const view = document.querySelector(`[data-panel-id="${panelId}"] .native-preview`);
				return (
					view?.dataset.previewInstalled === 'true' &&
					JSON.parse(view.dataset.previewSource)?.reference?.media === media &&
					!view.querySelector('.unavailable')
				);
			},
			{ panelId, media: selections[0].reference.media }
		);
		const settledAt = samples.length;
		// Red is also used in the previous tab. Wait for fresh captures from this view.
		await wait(
			() =>
				samples.length >= settledAt + 3 && samples.slice(-3).every(({ color }) => color === 'red'),
			'selection must show red on its native viewport'
		);
		const id = await view.getAttribute('data-preview-view');
		assert(id);
		if (process.env.MAPGYVER_HANDOFF_TRACE) {
			await panel.evaluate((element) => {
				window.handoffTrace = [];
				window.handoffObserver?.disconnect();
				let previous;
				const record = () => {
					const view = element.querySelector('.native-preview');
					const next = JSON.stringify([
						view?.dataset.previewSource,
						view?.dataset.previewInstalled,
						view?.querySelector('[role=status]')?.textContent,
						!!view?.querySelector('.unavailable')
					]);
					if (next !== previous) window.handoffTrace.push(next);
					previous = next;
				};
				window.handoffObserver = new MutationObserver(record);
				window.handoffObserver.observe(element, {
					subtree: true,
					childList: true,
					attributes: true,
					characterData: true
				});
			});
		}
		const transfers = [];
		for (let i = 0; i < 6; i++) {
			const next = (i + 1) % 2;
			const start = samples.length;
			await mediaButton(selections[next].label).click();
			await wait(
				() => samples.at(-1)?.color === (next ? 'blue' : 'red'),
				'replacement pixels missing'
			);
			assert.equal(
				await view.getAttribute('data-preview-view'),
				id,
				'selection must keep the native aperture'
			);
			const blanks = samples.slice(start).filter(({ color }) => color === null);
			transfers.push({
				target: selections[next].label,
				blankFrames: blanks.length,
				...(blanks.length ? { firstBlankRgb: blanks[0].rgb } : {})
			});
			// Also return from a cold Video after the idle grace has expired.
			await delay(i === 0 ? 1250 : 80);
		}
		if (process.env.MAPGYVER_HANDOFF_TRACE)
			console.log(JSON.stringify(await page.evaluate(() => window.handoffTrace)));
		assert.ok(
			transfers.every(({ blankFrames }) => blankFrames === 0),
			`selection must not expose a blank frame: ${JSON.stringify(transfers)}`
		);
		return { selections: transfers.length, blankFrames: 0 };
	}
	await tab('composition').click();
	const matrix = await verifySelections('composition', matrices);
	await mediaButton('Handoff red').click();
	await tab('media-preview').click();
	const mediaPreview = await verifySelections('media-preview', [
		{ label: 'Handoff red', reference },
		{ label: 'Handoff blue', reference: blue }
	]);
	assert.deepEqual(errors, []);
	console.log(JSON.stringify({ matrixLayers: matrix, mediaPreview }));
} catch (error) {
	console.error(native.log());
	throw error;
} finally {
	if (capture?.exitCode === null) {
		const closed = once(capture, 'close');
		capture.kill();
		await closed;
	}
	await native.close();
}
