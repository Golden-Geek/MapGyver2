import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash, randomUUID } from 'node:crypto';
import { once } from 'node:events';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { adapterKey, observeNativeAdapter } from './native-adapter.mjs';
import { openNativeEditor } from './native-editor.mjs';
import { openInitialScreenDesktop } from '../headless/initial-screen-host.mjs';
import { windowCaptureSource } from './native-latency.mjs';
import { screenRecording } from './particle-screen-recording.mjs';
import { latestNativeAdapter, latestSubmittedSchedule } from './particle-trace-stream.mjs';
import { analyzeMediaCapture, inspectMediaPixels } from './extension-media-sustained-analysis.mjs';
import { analyzePhysicalScreen, beginPhysicalScreenTrace, physicalScreenPixels, selectPhysicalScreen } from './particle-physical-screen.mjs';

const [kind, scenario, archive, output, ...options] = process.argv.slice(2);
assert(['canvas', 'feedback'].includes(kind) && ['screen', 'shared', 'edit'].includes(scenario));
assert(archive && output && options.every((option) => ['--smoke', '--physical', '--release-desktop'].includes(option)),
	'Pass canvas|feedback, screen|shared|edit, archive, a fresh output directory, and optional --smoke, --physical or --release-desktop');
const smoke = options.includes('--smoke');
const physical = options.includes('--physical');
const releaseDesktop = options.includes('--release-desktop');
assert(!releaseDesktop || kind === 'canvas', 'The feedback pen fixture requires debug WebView input');
const executable = path.resolve(process.env.MAPGYVER_TEST_BINARY);
const helper = path.resolve(process.env.MAPGYVER_NATIVE_QUALIFICATION_BINARY);
const directory = path.resolve(output);
await mkdir(directory);
const trace = path.join(directory, 'traces');
await mkdir(trace);
const extent = { width: 1920, height: 1080 };
const warmupMs = smoke ? 800 : 30000;
const captureMs = smoke ? 1600 : 60000;
const sha = (bytes) => createHash('sha256').update(bytes).digest('hex');
const receipt = {
	kind, scenario, extent, warmupMs, captureMs, releaseDesktop, mode: smoke ? 'smoke' : 'qualification',
	hostHash: sha(await readFile(executable)), archiveHash: sha(await readFile(archive)),
	probeHash: sha(await readFile(helper))
};
const write = (name, value) =>
	writeFile(path.join(directory, name + '.json'), JSON.stringify(value, null, 2) + '\n');
const command = (file, args, timeout = 15000) => execFileSync(file, args, {
	encoding: 'utf8', windowsHide: true, timeout
});
const ffmpeg = process.env.MAPGYVER_RECORDER_FFMPEG ?? 'ffmpeg';
const hardware = JSON.parse(command(helper, ['--role', 'hardware']));
await write('hardware', hardware);
if (physical) receipt.physicalDisplay = selectPhysicalScreen(hardware, extent);
const sender = 'MapGyver-Video-Extension-' + randomUUID();
const canvas = kind === 'canvas';
const shared = scenario !== 'screen';
const live = scenario === 'edit';
const [id, label, contribution] = canvas ?
	['studio.pressure-marks', 'Pressure Marks', 'source'] :
	['studio.trail-field', 'Trail Field', 'brush_source'];
const launchArgs = ['--install-extension', path.resolve(archive)];
const environment = {
	MAPGYVER_NATIVE_DIAGNOSTICS: trace,
	MAPGYVER_NATIVE_DIAGNOSTICS_SUSTAINED: '1',
	MAPGYVER_GPU_PASSES: '1',
	MAPGYVER_WEB_PROFILE_ROOT: path.join(directory, 'web-profiles')
};
const native = releaseDesktop
	? await openInitialScreenDesktop(directory, {
		executable, launchArgs, watchdogMs: 10 * 60 * 1000,
		environment: { ...environment, MAPGYVER_AUTOMATION_DISABLE_DISPLAY_OUTPUTS: physical ? '0' : '1' }
	})
	: await openNativeEditor({ executable, environment, allowPhysicalOutputs: physical, launchArguments: launchArgs });
const { page, app } = native;
const workbenchControls = (controls, ...flags) => command('powershell', [
	'-NoProfile', '-File', 'apps/mapgyver/tests/native/workbench-controls.ps1',
	'-ProcessId', String(app.pid), '-Controls', controls, ...flags
], 50_000);
const workbenchWindow = () => {
	const windows = JSON.parse(command('python', [
		'-B', 'apps/mapgyver/tests/native_output/window_state.py', String(app.pid), '--main'
	]));
	assert.equal(windows.length, 1, 'observe exactly one owned workbench');
	return windows[0];
};
const showWorkbench = (hwnd, action) =>
	command('python', ['-B', '-c', `import ctypes as c, sys
from ctypes import wintypes as w
pid, hwnd, state = map(int, sys.argv[1:])
user = c.WinDLL("user32", use_last_error=True)
user.GetWindowThreadProcessId.argtypes = [w.HWND, c.POINTER(w.DWORD)]
owner = w.DWORD()
assert user.GetWindowThreadProcessId(hwnd, c.byref(owner)) and owner.value == pid
user.ShowWindowAsync.argtypes = [w.HWND, c.c_int]
assert user.ShowWindowAsync(hwnd, state), c.get_last_error()`, String(app.pid), String(hwnd), String(action)]);
receipt.pid = app.pid;
if (native.browser) receipt.webview = native.browser.version();
const exited = once(app, 'exit');
const errors = [];
let stopPhysicalTrace;
let physicalIntervalComplete = false;
page?.on('pageerror', (error) => errors.push(String(error)));
async function wait(ms) {
	assert.equal(app.exitCode, null, 'the measurement host exited');
	assert.equal(await Promise.race([delay(ms, null, { ref: false }), exited]), null,
		'the measurement host exited before the interval finished');
}
let token;
async function post(route, payload) {
	const response = await fetch(`${native.base}/api/ui/${route}`, {
		method: 'POST',
		headers: { 'Content-Type': 'application/json', ...(token && { Authorization: 'Bearer ' + token }) },
		body: JSON.stringify(payload),
		signal: AbortSignal.timeout(6000)
	});
	if (!response.ok) assert.fail(`${route} ${response.status} ${await response.text()}`);
	return response.json();
}
async function intent(value) {
	const ack = await post('intent', value);
	assert(ack.success, JSON.stringify(ack));
	return ack;
}
const edit = async (domain, payload) => (await intent({
	kind: 'invokeAppOperation', namespace: 'mapgyver.' + domain, operation: 'edit', payload
})).result.value;
let nodes;
const refresh = async () => { nodes = (await post('snapshot', { scope: 'wholeGraph' })).nodes; };
const find = (uuid) => nodes.find((node) => node.uuid === uuid);
const children = (parent) => parent.children.map((id) => nodes.find(({ node_id }) => node_id === id));
const child = (parent, decl) => children(parent).find(({ decl_id }) => decl_id === decl);
const set = (node, value) => intent({ kind: 'setParam', node: node.node_id, value, behaviour: 'Append' });
const get = (parent, decl) => child(parent, decl).data.param.value;
const tab = (name) => page.getByRole('tab').filter({ hasText: new RegExp(`^${name}$`) });
const viewport = page?.locator('[data-extension-viewport-canvas]:visible');
const preview = page?.locator('[data-panel-id="media-preview"] .native-preview[data-preview-installed="true"]').first();
const swatches = { red: [1, 0, 0, 1], blue: [0, 0, 1, 1], green: [0, 1, 0, 1] };
const configure = (screen, definition) => edit('screens', { kind: 'ConfigureScreen', screen: screen.id, definition });
let stage = 'connect to the isolated workbench';
try {
	token = (await post('session', {})).token;
	stage = 'author the fresh reference project';
	const { reference } = await edit('media', {
		kind: 'CreateMediaByType', media_type: `blueprint::extensions::${id}:${contribution}`, label
	});
	await edit('media', { kind: 'ConfigureMediaResolution', media: reference.media, size: { kind: 'Fixed', extent } });
	await refresh();
	const owner = find(reference.media);
	const settings = () => child(child(find(owner.uuid), 'parameters'), 'extension_settings');
	const row = page?.getByRole('region', { name: 'Medias', exact: true })
		.locator(`[data-tree-node-id="${owner.node_id}"]`);
	const editor = page?.locator(`[data-panel-type="extension-view"][data-content-panel-id$=":${settings().uuid}"]`);
	async function openEditor() {
		if (releaseDesktop) {
			workbenchControls(`Medias|Open ${label}`);
			return;
		}
		await tab('Medias').click();
		await row.getByRole('button', { name: `Open ${label}`, exact: true }).click();
		await viewport.waitFor();
	}
	async function closeEditor() {
		await editor.getByRole('button', { name: 'Close panel' }).focus();
		await page.keyboard.press('Enter');
		await editor.waitFor({ state: 'detached' });
	}
	let liveParam;
	let canvasRows;
	if (canvas) {
		const strokes = child(settings(), 'strokes');
		const addStroke = (color) => intent({
			kind: 'createUserItem', parent: strokes.node_id, node_type: 'golden.extension.row',
			initial_params: [
				{ decl_id: 'color', value: { Color: color } },
				{ decl_id: 'radius', value: { Float: 0.125 } },
				{ decl_id: 'hardness', value: { Float: 1 } }
			]
		});
		const positions = [[0.5, 0.5], [0.25, 0.75]];
		for (const [index, color] of [swatches.red, swatches.green].entries()) {
			await addStroke(color);
			await refresh();
			const stroke = children(child(settings(), 'strokes')).at(-1);
			const sample = children(child(stroke, 'samples'))[0];
			await set(child(sample, 'position'), { Vec2: positions[index] });
			await set(child(sample, 'pressure'), { Float: 0.75 });
		}
		await refresh();
		canvasRows = () => children(child(settings(), 'strokes')).map((stroke) => [
			get(stroke, 'radius').Float, get(stroke, 'hardness').Float, get(stroke, 'color').Color,
			children(child(stroke, 'samples')).map((sample) =>
				[get(sample, 'position').Vec2, get(sample, 'pressure').Float])
		]);
		receipt.authoredBefore = canvasRows();
		assert.deepEqual(receipt.authoredBefore, positions.map((position, index) =>
			[0.125, 1, index ? swatches.green : swatches.red, [[position, 0.75]]]));
		liveParam = child(children(child(settings(), 'strokes'))[0], 'color');
	} else {
		await set(child(settings(), 'gain'), { Float: 1 });
		await set(child(settings(), 'decay'), { Float: 0.99999 });
		await set(child(settings(), 'tint'), { Color: swatches.red });
		liveParam = child(settings(), 'tint');
	}
	const [screen] = (await edit('screens', { kind: 'InspectManager' })).snapshot.screens;
	const [surface] = screen.surfaces;
	await edit('screens', {
		kind: 'ConfigureSurface', reference: surface.reference,
		definition: {
			...surface.definition, source: reference,
			quad: { corners: [{ x: 0, y: 0 }, { x: 1, y: 0 }, { x: 1, y: 1 }, { x: 0, y: 1 }] }
		}
	});
	await configure(screen, {
		...screen.definition, enabled: true,
		target: physical
			? { kind: 'Fullscreen', display: receipt.physicalDisplay.id }
			: { kind: 'Spout', sender, extent },
		frame_rate: { kind: 'Explicit', fps: 60 }, anti_aliasing: 'Raw'
	});
	if (releaseDesktop) {
		const deadline = Date.now() + 8000;
		do {
			const adapter = await latestNativeAdapter(trace);
			if (adapter) {
				const key = adapterKey(adapter);
				const index = hardware.adapters.findIndex((entry) => adapterKey(entry.id) === key);
				assert(index >= 0 && !hardware.adapters[index].software);
				receipt.adapter = { key, index, description: hardware.adapters[index].description };
				break;
			}
			await delay(100);
		} while (Date.now() < deadline);
		assert(receipt.adapter, 'Expected the release renderer adapter in the native trace');
	} else {
		receipt.adapter = await observeNativeAdapter(page, hardware);
	}

	if (!canvas) {
		stage = 'paint a state-retention witness outside the automatic emitter';
		await openEditor();
		await page.getByRole('status', { name: 'Extension viewport status' })
			.filter({ hasText: 'Brush Mode and Brush Size' }).waitFor();
		const box = await viewport.boundingBox();
		assert(box && box.width > 40);
		const cdp = await page.context().newCDPSession(page);
		const pen = (type, force, buttons) => cdp.send('Input.dispatchMouseEvent', {
			type, x: box.x + box.width * 0.5, y: box.y + box.height * 0.8125,
			button: 'left', buttons, clickCount: 1, pointerType: 'pen', force
		});
		await pen('mousePressed', 1, 1);
		await viewport.locator('.overlay').waitFor();
		await wait(250);
		await pen('mouseReleased', 0, 0);
		await viewport.locator('.overlay').waitFor({ state: 'hidden' });
		await cdp.detach();
		await closeEditor();
	}

	stage = 'attach the requested output consumers';
	let recording;
	if (shared) {
		if (releaseDesktop) {
			workbenchControls(`Medias|${label}|Media Preview`);
		} else {
			await tab('Medias').click();
			await row.getByRole('button', { name: label, exact: true }).click();
			await tab('Media Preview').click();
			await preview.waitFor({ timeout: 15000 });
		}
		recording = await screenRecording({
			post, intent, screen, directory, extent, refresh, find,
			set: (node, decl, value) => set(child(node, decl), value)
		});
	}
	if (live) {
		await openEditor();
		await preview?.waitFor({ timeout: 15000 });
	}
	if (viewport) assert.equal(await viewport.count(), Number(live));
	assert((await post('project-save', { path: path.join(directory, 'before.mapgyver') })).ok);
	if (!shared) {
		// Hide only the fixture HWND. A minimized taskbar window can be restored by desktop focus.
		const { hwnd } = workbenchWindow();
		showWorkbench(hwnd, 0); // SW_HIDE
		const deadline = performance.now() + 5000;
		do {
			receipt.hiddenWorkbench = workbenchWindow();
			assert.equal(receipt.hiddenWorkbench.hwnd, hwnd);
			if (!receipt.hiddenWorkbench.visible) break;
			await delay(60);
		} while (performance.now() < deadline);
		assert.equal(receipt.hiddenWorkbench.visible, false);
	}

	const probe = async (phase, color) => {
		const folder = path.join(directory, phase);
		if (physical) {
			receipt.physicalWindow = physicalScreenPixels(folder, app.pid, receipt.physicalDisplay, receipt.physicalWindow);
			return inspectMediaPixels(path.join(folder, 'pixels.png'), kind, color);
		}
		const observed = JSON.parse(command(helper, [
			'--role', 'video-pixels', '--adapter', String(receipt.adapter.index),
			'--name', sender, '--directory', folder
		]));
		assert.deepEqual(observed, { ...extent, retired: true });
		return inspectMediaPixels(path.join(folder, 'pixels.png'), kind, color);
	};
	const previewGeometry = async (window) => {
		if (releaseDesktop) {
			const region = JSON.parse(workbenchControls('Channel preview', '-PreviewBounds'));
			const width = Math.min(region.width, region.height * extent.width / extent.height);
			const height = width * extent.height / extent.width;
			const x = region.left - window.bounds.left + (region.width - width) / 2;
			const y = region.top - window.bounds.top + (region.height - height) / 2;
			return { box: { x, y, width, height }, viewport: { ...window.bounds.extent, dpr: 1 } };
		}
		await preview.waitFor({ timeout: 15000 });
		const box = await preview.boundingBox();
		const viewport = await page.evaluate(() => ({ width: innerWidth, height: innerHeight, dpr: devicePixelRatio }));
		return { box, viewport };
	};
	const probePreview = async (phase, color) => {
		const name = phase + '-preview';
		const observed = workbenchWindow();
		if (!observed.visible || observed.minimized) {
			// Pixel probes are outside the timed cohort. Restore only this fixture HWND.
			// The trace still counts every missed Present within the original cohort.
			receipt[`${phase}PreviewRestored`] = observed;
			showWorkbench(observed.hwnd, 4); // SW_SHOWNOACTIVATE
		}
		const window = workbenchWindow();
		assert(window.visible && !window.minimized);
		const { box, viewport } = await previewGeometry(window);
		assert(box && box.width > 40 && box.height > 40);
		const { dpr } = viewport;
		const width = Math.round(box.width * dpr);
		const height = Math.round(box.height * dpr);
		const source = windowCaptureSource({
			hwnd: window.hwnd, left: Math.round(box.x * dpr), top: Math.round(box.y * dpr),
			width, height, viewport, dpr
		});
		const primary = hardware.displays.find(({ primary }) => primary);
		const adapter = hardware.adapters.findIndex(({ outputs }) =>
			outputs.Observed?.some(({ name }) => name.endsWith('DISPLAY' + primary.index)));
		assert(adapter >= 0);
		const filename = path.join(directory, name + '.png');
		await write(name, { window, pid: app.pid, box, viewport, adapter, source });
		try {
			command(ffmpeg, ['-hide_banner', '-v', 'error', '-init_hw_device', `d3d11va=preview:${adapter}`,
				'-filter_hw_device', 'preview', '-filter_complex', source + ',hwdownload,format=bgra,format=rgba',
				'-frames:v', '1', '-threads:v', '1', '-update', '1', filename]);
		} catch (error) {
			// Some FFmpeg builds fault during Windows Graphics Capture teardown.
			// The complete one-image file and geometry checks still have to pass.
			if (error.status !== 0xc0000005) throw error;
			await readFile(filename);
		}
		assert.deepEqual(workbenchWindow(), window);
		assert.deepEqual(await previewGeometry(window), { box, viewport });
		return inspectMediaPixels(filename, kind, color);
	};
	stage = 'check the independent Screen before timing';
	receipt.beforePixels = await probe('before', 'red');
	if (shared) receipt.beforePreview = await probePreview('before', 'red');
	await recording?.start();
	stage = 'warm the full output topology';
	await wait(warmupMs + 500);
	if (physical) {
		stage = 'start the independent Screen presentation trace';
		stopPhysicalTrace = await beginPhysicalScreenTrace(directory, app.pid, Math.ceil(captureMs / 1000) + 4);
		await wait(1000);
	}
	const first = await latestSubmittedSchedule(trace);
	assert(first, 'the running host must expose a submitted cadence slot');
	receipt.window = {
		cadence: first.cadence, device: first.device,
		firstSlot: first.frame_index + 1, slots: captureMs * 60 / 1000
	};
	await write('running', receipt);
	const started = performance.now();
	if (live) {
		stage = 'edit the live typed color without changing resource layout';
		await wait(captureMs / 2);
		const before = await latestSubmittedSchedule(trace);
		await set(liveParam, { Color: swatches.blue });
		const after = await latestSubmittedSchedule(trace);
		receipt.edit = { before: before.frame_index, after: after.frame_index, value: swatches.blue };
	}
	stage = 'complete the measured interval';
	await wait(Math.max(0, captureMs + 500 - (performance.now() - started)));
	const last = await latestSubmittedSchedule(trace);
	assert.equal(last.cadence, receipt.window.cadence);
	assert(last.frame_index >= receipt.window.firstSlot + receipt.window.slots);
	physicalIntervalComplete = true;
	if (!shared) {
		const current = workbenchWindow();
		assert.equal(current.hwnd, receipt.hiddenWorkbench.hwnd);
		assert.equal(current.visible, false);
	}
	stage = 'verify the measured output colors';
	try {
		if (shared) receipt.afterPreview = await probePreview('after', live ? 'blue' : 'red');
		receipt.afterPixels = await probe('after', live ? 'blue' : 'red');
	} finally {
		if (recording) receipt.recording = await recording.stop();
	}
	await refresh();
	receipt.finalColor = find(liveParam.uuid).data.param.value.Color;
	assert.deepEqual(receipt.finalColor, live ? swatches.blue : swatches.red);
	if (canvas) {
		receipt.authoredAfter = canvasRows();
		const expected = structuredClone(receipt.authoredBefore);
		expected[0][2] = receipt.finalColor;
		assert.deepEqual(receipt.authoredAfter, expected);
	}
	assert((await post('project-save', { path: path.join(directory, 'after.mapgyver') })).ok);
	assert.deepEqual(errors, []);
} catch (error) {
	try {
		receipt.failureWorkbench = workbenchWindow();
		receipt.failureVisibility = await page?.evaluate(() => document.visibilityState);
	} catch {
		// The initial failure remains authoritative if the owned app has exited.
	}
	await write('failure', { stage, error: String(error), receipt, errors });
	if (page) {
		await page.screenshot({ path: path.join(directory, 'failure.png') }).catch(() => undefined);
		await writeFile(path.join(directory, 'page.txt'), await page.locator('body').ariaSnapshot()).catch(() => undefined);
	}
	throw error;
} finally {
	try {
		await stopPhysicalTrace?.(physicalIntervalComplete);
	} finally {
		await native.close();
		await writeFile(path.join(directory, 'host.log'), native.log());
	}
}
await write('capture', receipt);
const presentation = physical ? analyzePhysicalScreen(directory, trace, 'extension') : undefined;
const result = await analyzeMediaCapture(trace, receipt, presentation);
if (presentation && (!presentation.displayed || presentation.unmatchedAccepted ||
	presentation.displayTimeUnavailable || !presentation.presentMonLoss.no_loss_reported)) {
	result.failures.push('The independent physical Screen trace did not identify displayed frames for accepted Present calls');
}
await write('result', result);
console.log(JSON.stringify(result));
assert.deepEqual(result.failures, []);
