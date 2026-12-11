// Real Vite hot replacement in an owned WebView2, without editing checkout files.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { createServer } from 'vite';
import { ownedWindowHandle } from './capture-alignment.mjs';
import { contentLock, persistedPanelState } from './content-lock.mjs';
import { openNativeEditor } from './native-editor.mjs';
import { windowCaptureSource } from './native-latency.mjs';

function ffmpeg(...args) {
	return execFileSync('ffmpeg', ['-v', 'error', ...args], { windowsHide: true, timeout: 10000 });
}

async function redVideoPixels(page, view, hwnd) {
	const box = await view.boundingBox();
	assert(box);
	const viewport = await page.evaluate(() => ({
		width: innerWidth,
		height: innerHeight,
		dpr: devicePixelRatio
	}));
	const { dpr } = viewport;
	const capture = windowCaptureSource({
		hwnd,
		viewport,
		dpr,
		left: Math.round((box.x + box.width / 4) * dpr),
		top: Math.round((box.y + box.height / 4) * dpr),
		width: Math.round((box.width / 2) * dpr),
		height: Math.round((box.height / 2) * dpr)
	});
	const pixels = ffmpeg(
		'-filter_complex',
		`${capture},hwdownload,format=bgra,scale=16:16`,
		'-frames:v',
		'1',
		'-pix_fmt',
		'rgb24',
		'-f',
		'rawvideo',
		'pipe:1'
	);
	assert.equal(pixels.length, 16 * 16 * 3);
	return pixels.filter(
		(value, i) => i % 3 === 0 && value > 160 && pixels[i + 1] < 60 && pixels[i + 2] < 60
	).length;
}

async function expectVisibleVideo(page, view, hwnd) {
	const deadline = Date.now() + 8000;
	for (;;) {
		const red = await redVideoPixels(page, view, hwnd);
		if (red > 200) return;
		assert(Date.now() < deadline, `Installed preview still covered: ${red}/256 red pixels`);
		await delay(50);
	}
}

const route = '/src/routes/+page.svelte';
const uiRoot = path.resolve('apps/mapgyver/ui');
let vite;
let native;
try {
	native = await openNativeEditor({
		development: true,
		async prepareFrontend(port, directory) {
			vite = await createServer({
				root: uiRoot,
				cacheDir: path.join(directory, 'vite-cache'),
				define: { 'import.meta.env.VITE_GC_UI_BACKEND_PORT': JSON.stringify(String(port)) },
				server: { host: '127.0.0.1', watch: { ignored: /./ } }
			});
			await vite.listen();
			return vite.resolvedUrls.local[0];
		}
	});
	const { page } = native;
	page.setDefaultTimeout(15000);
	const errors = [];
	page.on('pageerror', (error) => errors.push(String(error)));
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
	token = (await post('/api/ui/session', {})).token;
	async function edit(payload) {
		const result = await post('/api/ui/intent', {
			kind: 'invokeAppOperation',
			namespace: 'mapgyver.media',
			operation: 'edit',
			payload
		});
		assert(result.success, JSON.stringify(result));
		return result.result.value;
	}
	const panel = page.locator('[data-panel-id="media-preview"]');
	const preview = panel.locator('.native-preview');
	const installed = panel.locator('.native-preview[data-preview-installed="true"]');
	const retirement = page.locator('[data-native-preview-retirement-layer]');
	const tab = (id) => page.locator(`.gc-dv-tab[data-content-panel-id="${id}"]`);
	const file = path.join(native.directory, 'reload.mp4');
	ffmpeg(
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
	);
	const { reference } = await edit({
		kind: 'CreateMedia',
		media_kind: 'Video',
		label: 'Hot preview'
	});
	await edit({ kind: 'ConfigureVideoFile', reference, file });
	await edit({ kind: 'Video', media: reference.media, edit: { kind: 'Loop', looping: true } });
	await edit({ kind: 'Video', media: reference.media, edit: { kind: 'Play' } });
	await tab('media-manager').click();
	await page.getByRole('button', { name: 'Hot preview', exact: true }).click();
	await tab('media-preview').click();
	await installed.waitFor();
	await (await contentLock(panel)).click();
	await persistedPanelState(page, 'media-preview', { lockedMedia: reference.media });
	const originalSession = await preview.getAttribute('data-preview-session');
	assert(originalSession);
	const hwnd = ownedWindowHandle(native.app.pid);
	await expectVisibleVideo(page, installed, hwnd);
	await retirement.waitFor({ state: 'detached' });
	await page.evaluate(() => (window.__hotDocument = true));
	const module = await vite.moduleGraph.getModuleByUrl(route);
	assert(module?.isSelfAccepting, 'the workbench route must accept a Vite hot update');
	for (let i = 0; i < 3; i++) {
		const oldView = await preview.getAttribute('data-preview-view');
		await vite.reloadModule(module);
		await page.waitForFunction((previous) => {
			const view = document.querySelector('[data-panel-id="media-preview"] .native-preview');
			return view?.dataset.previewView && view.dataset.previewView !== previous;
		}, oldView);
		await installed.waitFor();
		assert(await page.evaluate(() => window.__hotDocument), 'hot update must not navigate');
		await expectVisibleVideo(page, installed, hwnd);
		await retirement.waitFor({ state: 'detached' });
		assert.equal(await preview.getAttribute('data-preview-session'), originalSession);
	}

	await page.reload();
	await installed.waitFor();
	assert.notEqual(await preview.getAttribute('data-preview-session'), originalSession);
	await expectVisibleVideo(page, installed, hwnd);
	await retirement.waitFor({ state: 'detached' });
	assert((await edit({ kind: 'InspectVideo', media: reference.media })).snapshot.playing);
	assert.deepEqual(errors, []);
	console.log(JSON.stringify({ hotUpdates: 3, fullReloads: 1, videoVisible: true }));
} catch (error) {
	console.error(native?.log());
	throw error;
} finally {
	try {
		await native?.close();
	} finally {
		await vite?.close();
	}
}
