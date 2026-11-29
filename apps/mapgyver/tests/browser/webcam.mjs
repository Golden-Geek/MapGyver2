import assert from 'node:assert/strict';
import { mkdtemp } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { chromium } from 'playwright-core';
import { openInitialScreenHeadless } from '../headless/initial-screen-host.mjs';

const directory = await mkdtemp(path.join(tmpdir(), 'mapgyver-webcam-'));
const camera = process.env.MAPGYVER_TEST_WEBCAM;
const host = await openInitialScreenHeadless(directory, {
	frontend: true,
	environment: { MAPGYVER_AUTOMATION_DISABLE_DISPLAY_OUTPUTS: '1' }
});
let browser, token;

async function post(route, body) {
	const response = await fetch(host.base + route, {
		method: 'POST',
		headers: {
			'Content-Type': 'application/json',
			...(token ? { Authorization: `Bearer ${token}` } : {})
		},
		body: JSON.stringify(body),
		signal: AbortSignal.timeout(5000)
	});
	const result = await response.json();
	assert(response.ok, JSON.stringify(result));
	return result;
}

async function intent(body) {
	const ack = await post('/api/ui/intent', body);
	assert(ack.success, JSON.stringify(ack));
	return ack.result?.value;
}

const media = (payload) =>
	intent({ kind: 'invokeAppOperation', namespace: 'mapgyver.media', operation: 'edit', payload });

async function wait(fn, accept) {
	const deadline = Date.now() + 15000;
	for (;;) {
		const result = await fn();
		if (accept(result)) return result;
		assert(Date.now() < deadline, JSON.stringify(result));
		await delay(250);
	}
}

try {
	token = (await post('/api/ui/session', {})).token;
	browser = await chromium.launch({ headless: true });
	const page = await browser.newPage({ viewport: { width: 1600, height: 1100 } });
	const pageErrors = [];
	page.on('pageerror', (error) => pageErrors.push(error.message));
	page.setDefaultTimeout(15000);
	await page.goto(host.base);
	await page
		.getByRole('tab')
		.filter({ hasText: /^Medias$/ })
		.click();
	const manager = page.getByRole('region', { name: 'Medias', exact: true });
	await manager.getByRole('button', { name: 'Add child item', exact: true }).first().click();
	await page.getByRole('menuitem', { name: 'Webcam', exact: true }).click();
	await manager.getByRole('button', { name: 'Webcam', exact: true }).click();
	const { snapshot } = await media({ kind: 'InspectManager' });
	const { reference } = snapshot.media.find((item) => item.media_kind === 'Webcam').channels[0];
	const settings = async () =>
		(await media({ kind: 'InspectChannel', reference })).snapshot.definition.source.settings;
	const catalog = async () =>
		(await media({ kind: 'InspectWebcam', reference, refresh: false })).catalog;
	const initial = { device: null, mode: null, controls: {} };
	assert.deepEqual(await settings(), initial);
	const discovered = await wait(catalog, (value) => !value.loading);
	let configured;

	if (camera) {
		assert(discovered.supported, JSON.stringify(discovered));
		const device = discovered.devices.find((device) => device.name === camera);
		assert(device, `Camera ${camera} was not found`);
		await page.getByRole('combobox', { name: 'Camera', exact: true }).selectOption(device.id);
		await page
			.getByRole('tab')
			.filter({ hasText: /^Media Preview(?::|$)/ })
			.click();
		const view = page.locator('[data-panel-id="media-preview"]');
		const canvas = view.locator('canvas[data-preview-state="available"]');
		await page.getByRole('combobox', { name: 'Browser Preview Quality' }).selectOption('high');
		const first = await wait(catalog, (value) => value.active_mode != null);
		await canvas.waitFor();
		const mode =
			first.modes.find(
				(mode) => mode.width !== first.active_mode.width || mode.height !== first.active_mode.height
			) ?? first.active_mode;
		const id = [
			mode.width,
			mode.height,
			mode.fps_numerator,
			mode.fps_denominator,
			mode.format
		].join(':');
		const resolution = page.getByRole('combobox', { name: 'Capture Resolution', exact: false });
		await resolution.selectOption(id);
		await wait(
			catalog,
			(value) =>
				value.active_mode?.width === mode.width && value.active_mode?.height === mode.height
		);
		await canvas.waitFor();
		const outputSize = { kind: 'Fixed', extent: { width: 640, height: 480 } };
		await media({
			kind: 'ConfigureMediaResolution',
			media: reference.media,
			size: outputSize
		});
		assert.deepEqual(
			(await media({ kind: 'InspectChannel', reference })).snapshot.definition.size,
			outputSize
		);
		await page.waitForFunction(() => {
			const surface = document.querySelector(
				'[data-panel-id="media-preview"] section[aria-label="Channel preview"] .surface'
			);
			if (!surface) return false;
			const [width, height] = surface.style.aspectRatio.split('/').map(Number);
			return width / height === 640 / 480;
		});
		await canvas.waitFor();
		const row = first.controls.find((info) => info.supports_manual && info.maximum > info.minimum);
		if (row) {
			const control = page.getByRole('combobox', { name: new RegExp(`^${row.label}\\b`) });
			await control.selectOption('Manual');
			const input = page.getByRole('spinbutton', { name: `${row.label} value`, exact: true });
			const expectedValue =
				row.value === row.minimum ? row.minimum + row.step : row.value - row.step;
			await input.fill(String(expectedValue));
			await input.press('Tab');
			await wait(settings, (value) => value.controls[row.control]?.value === expectedValue);
			await page.getByRole('button', { name: 'Refresh cameras', exact: true }).click();
			const authored = await settings();
			await wait(catalog, (value) =>
				value.controls.some(
					(info) =>
						info.control === row.control && info.value === authored.controls[row.control].value
				)
			);
			assert.equal((await catalog()).message, null);
			console.log(`Camera reported the authored ${row.label} value.`);
		}
		configured = await settings();
		assert.deepEqual(configured.mode, mode);
		assert.notEqual(configured.device, null);
		console.log(
			`Live preview accepted ${mode.width}×${mode.height} capture and a 640×480 media resolution.`
		);
	} else {
		// Offline authoring preserves a disconnected device and its previously chosen mode.
		configured = {
			device: 'unplugged-webcam',
			mode: { width: 1280, height: 720, fps_numerator: 30, fps_denominator: 1, format: 'MJPG' },
			controls: { Focus: { kind: 'Auto' }, Brightness: { kind: 'Manual', value: 12 } }
		};
		await media({
			kind: 'ConfigureChannel',
			reference,
			source: { kind: 'Webcam', settings: configured }
		});
		await intent({ kind: 'undo' });
		assert.deepEqual(await settings(), initial);
		await intent({ kind: 'redo' });
	}
	assert.deepEqual(await settings(), configured);
	await assert.rejects(
		media({
			kind: 'ConfigureChannel',
			reference,
			source: {
				kind: 'Webcam',
				settings: { ...configured, mode: { ...configured.mode, fps_denominator: 0 } }
			}
		}),
		/Invalid Webcam capture mode/
	);
	assert.deepEqual(await settings(), configured);
	const project = path.join(directory, 'webcam.mapgyver');
	assert((await post('/api/ui/project-save', { path: project })).ok);
	assert((await post('/api/ui/project-new', {})).ok);
	await post('/api/ui/project-load', { path: project });
	assert.deepEqual(await settings(), configured);
	assert.deepEqual(pageErrors, []);
	console.log('Webcam creation, validation and project reload passed.');
} catch (error) {
	console.error(host.log().slice(-4000));
	throw error;
} finally {
	await browser?.close();
	await host.close();
}
