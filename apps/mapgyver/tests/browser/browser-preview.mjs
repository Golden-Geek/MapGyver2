import assert from 'node:assert/strict';
import { mkdir, writeFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { openInitialScreenHeadless } from '../headless/initial-screen-host.mjs';
import { clearMatrixScene } from './matrix-scene.mjs';

const { chromium } = createRequire(import.meta.url)('playwright-core');
const directory = path.resolve(process.argv[2]);
const screenEditorsOnly = process.argv.includes('--screen-editors-only');
assert(process.env.MAPGYVER_TEST_BINARY, 'Use a compiled MapGyver binary');
await mkdir(directory);
const browserHostname = 'mapgyver.test';
const host = await openInitialScreenHeadless(directory, { frontend: true, browserHostname });
let browser;
let page;
let token;
const errors = [];
const checks = [];
const responses = new Map();
let requests = 0;

async function waitFor(check, label, timeout = 10000) {
	const deadline = performance.now() + timeout;
	while (!(await check())) {
		assert(performance.now() < deadline, label);
		await delay(50);
	}
}

const retirements = () =>
	host.log().split('[mapgyver-browser-preview] renderer retired').length - 1;

async function post(route, payload) {
	const response = await fetch(host.base + route, {
		method: 'POST',
		headers: {
			'content-type': 'application/json',
			...(token ? { authorization: `Bearer ${token}` } : {})
		},
		body: JSON.stringify(payload),
		signal: AbortSignal.timeout(5000)
	});
	const result = await response.json();
	assert(response.ok, JSON.stringify(result));
	return result;
}

async function edit(payload, domain = 'media') {
	const ack = await post('/api/ui/intent', {
		kind: 'invokeAppOperation',
		namespace: `mapgyver.${domain}`,
		operation: 'edit',
		payload
	});
	assert(ack.success, JSON.stringify(ack));
	return ack.result.value;
}

const tab = (name) => page.getByRole('tab').filter({ hasText: new RegExp(`^${name}(?::|$)`) });
const canvasIn = (view) => view.locator('canvas[data-preview-state="available"]');
const pixel = (canvas, x, y) =>
	canvas.evaluate(
		(image, [u, v]) => {
			const context = image.getContext('2d');
			return Array.from(
				context.getImageData(Math.floor(image.width * u), Math.floor(image.height * v), 1, 1).data
			).slice(0, 3);
		},
		[x, y]
	);
const rgbNear = (pixel, expected) =>
	pixel.every((value, index) => Math.abs(value - expected[index]) < 18);
const color = (pixel) => (pixel[0] > 240 ? 'red' : pixel[2] > 240 ? 'blue' : null);

async function verifyScreenEditors(reference) {
	const updateScreen = (payload) => edit(payload, 'screens');
	const {
		snapshot: {
			screens: [screen]
		}
	} = await updateScreen({ kind: 'InspectManager' });
	const [surface] = screen.surfaces;
	const quad = [
		{ x: 0.2, y: 0.2 },
		{ x: 0.8, y: 0.2 },
		{ x: 0.8, y: 0.8 },
		{ x: 0.2, y: 0.8 }
	];
	const crop = { x: 0.25, y: 0.2, width: 0.5, height: 0.6 };
	await updateScreen({
		kind: 'ConfigureScreen',
		screen: screen.id,
		definition: {
			...screen.definition,
			enabled: true,
			target: {
				kind: 'Spout',
				sender: 'Browser Fixture Screen',
				extent: { width: 800, height: 500 }
			}
		}
	});
	const configure = (calibration) =>
		updateScreen({
			kind: 'ConfigureSurface',
			reference: surface.reference,
			definition: {
				...surface.definition,
				source: reference,
				crop,
				quad: { corners: quad },
				calibration
			}
		});
	await configure('Off');
	await tab('Screens').click();
	await page
		.getByRole('region', { name: 'Screens', exact: true })
		.getByRole('button', { name: surface.label, exact: true })
		.click();
	await tab('Screen Warping').click();
	const warp = page.getByRole('application', { name: 'Screen view', exact: true });
	const output = canvasIn(warp);
	const mappings = warp.getByRole('group', { name: 'Surface mapping controls', exact: true });
	await output.waitFor();
	const seen = new Set();
	await waitFor(async () => {
		const sample = color(await pixel(output, 0.5, 0.5));
		if (sample) seen.add(sample);
		return seen.size === 2;
	}, 'Screen Warping did not display both moving colors');
	await waitFor(
		async () => color(await pixel(output, 0.27, 0.28)) !== null,
		'warp witness must start inside the image'
	);
	assert(rgbNear(await pixel(output, 0.06, 0.06), [0, 0, 0]));
	const handle = warp.getByRole('button', { name: 'Warp corner 1', exact: true });
	const hit = await handle.boundingBox();
	const controls = await mappings.boundingBox();
	const image = await output.boundingBox();
	assert(hit && controls && image);
	assert(Math.abs(image.width / image.height - 8 / 5) < 0.01);
	for (const dimension of ['x', 'y', 'width', 'height'])
		assert(Math.abs(controls[dimension] - image[dimension]) < 1);
	await page.mouse.move(hit.x + hit.width / 2, hit.y + hit.height / 2);
	await page.mouse.down();
	try {
		await page.mouse.move(controls.x + controls.width * 0.45, controls.y + controls.height * 0.47, {
			steps: 8
		});
		await waitFor(
			async () => rgbNear(await pixel(output, 0.27, 0.28), [0, 0, 0]),
			'held warp drag did not update the rendered image'
		);
		assert(color(await pixel(output, 0.6, 0.62)));
	} finally {
		await page.mouse.up();
	}
	checks.push('Screen Warping showed moving content and updated while a DOM corner was held');

	await tab('Surface Source').click();
	const sourceView = page.getByRole('application', { name: 'Surface source view', exact: true });
	const source = canvasIn(sourceView);
	const cropControls = sourceView.getByRole('group', { name: 'Source crop controls', exact: true });
	await source.waitFor();
	await waitFor(
		async () => color(await pixel(source, 0.06, 0.06)) !== null,
		'Surface Source must show the full source outside the crop'
	);
	assert.equal(await cropControls.locator('rect').getAttribute('x'), '0.25');
	const sourceRect = await source.boundingBox();
	const cropRect = await cropControls.boundingBox();
	assert(sourceRect && cropRect);
	assert(Math.abs(sourceRect.width / sourceRect.height - 4 / 3) < 0.01);
	for (const dimension of ['x', 'y', 'width', 'height'])
		assert(Math.abs(cropRect[dimension] - sourceRect[dimension]) < 1);
	checks.push('Surface Source showed the full 4:3 source with aligned crop controls');

	await configure('ColorBars');
	await waitFor(
		async () =>
			(await source.isVisible()) && rgbNear(await pixel(source, 0.06, 0.5), [255, 255, 255]),
		'Surface Source did not render the full calibration pattern'
	);
	await tab('Screen Warping').click();
	await waitFor(
		async () =>
			(await output.isVisible()) && rgbNear(await pixel(output, 0.24, 0.5), [0, 255, 255]),
		'Screen Warping did not render the cropped calibration pattern'
	);
	checks.push(
		'Surface Source showed full calibration bars and Screen Warping showed the authored crop'
	);

	const { reference: unassigned } = await updateScreen({
		kind: 'AddSurface',
		screen: screen.id,
		label: 'Unassigned grid witness'
	});
	await updateScreen({
		kind: 'ConfigureSurface',
		reference: unassigned,
		definition: {
			...surface.definition,
			source: null,
			calibration: 'Off',
			quad: {
				corners: [
					{ x: 0.82, y: 0.2 },
					{ x: 0.98, y: 0.2 },
					{ x: 0.98, y: 0.8 },
					{ x: 0.82, y: 0.8 }
				]
			}
		}
	});
	await tab('Surface Source').click();
	const sourcePanel = page.locator('[data-panel-id="surface-source"]');
	const related = sourcePanel.getByRole('button', { name: 'Show related Surfaces', exact: true });
	await related.click();
	const peerCrop = sourceView.locator(`[data-related-surface="${unassigned.surface}"]`);
	await peerCrop.waitFor();
	await waitFor(
		async () => rgbNear(await pixel(source, 0.06, 0.5), [255, 255, 255]),
		'The unassigned Surface crop should use the current calibration preview'
	);
	await tab('Screen Warping').click();
	const grid = warp.getByRole('button', { name: 'Grid test pattern', exact: true });
	assert.equal(await grid.getAttribute('aria-pressed'), 'false');
	const modes = async () => {
		const { snapshot } = await updateScreen({ kind: 'InspectManager' });
		return snapshot.screens
			.find(({ id }) => id === screen.id)
			.surfaces.map(({ definition }) => definition.calibration);
	};
	const gridSample = ([red, green, blue]) =>
		green > 40 && Math.max(red, green, blue) - Math.min(red, green, blue) < 18;
	await grid.click();
	await waitFor(
		async () => (await grid.getAttribute('aria-pressed')) === 'true',
		'Grid not pressed'
	);
	assert.deepEqual(await modes(), ['Grid', 'Grid']);
	await waitFor(
		async () =>
			gridSample(await pixel(output, 0.6, 0.62)) && gridSample(await pixel(output, 0.91, 0.36)),
		'Screen Warping did not show Grid on both the sourced and unassigned Surfaces'
	);
	await grid.click();
	await waitFor(
		async () => (await grid.getAttribute('aria-pressed')) === 'false',
		'Grid stayed pressed'
	);
	assert.deepEqual(await modes(), ['Off', 'Off']);
	await waitFor(
		async () =>
			color(await pixel(output, 0.6, 0.62)) && rgbNear(await pixel(output, 0.91, 0.36), [0, 0, 0]),
		'Screen Warping did not restore the moving source and blank unassigned Surface'
	);
	checks.push(
		'Screen Warping grid button switched both Surfaces to Grid and restored source routing'
	);
	await tab('Surface Source').click();
	await peerCrop.waitFor({ state: 'detached' });
	assert.equal(await related.getAttribute('aria-pressed'), 'true');
	await related.click();
	checks.push(
		'Surface Source showed the unassigned crop in calibration mode and filtered it in media mode'
	);
	await tab('Screen Warping').click();
}

async function selectMedia(label) {
	await tab('Medias').click();
	await page
		.getByRole('region', { name: 'Medias', exact: true })
		.getByRole('button', { name: label, exact: true })
		.click();
}

async function addVideo() {
	const label = 'Browser Video';
	const { reference } = await edit({ kind: 'CreateMedia', media_kind: 'Video', label });
	const file = fileURLToPath(
		new URL(
			'../../../../golden/crates/golden_video/src/decode/tests/fixtures/h264.mp4',
			import.meta.url
		)
	);
	await edit({ kind: 'ConfigureVideoFile', reference, file });
	await edit({
		kind: 'ConfigureMediaResolution',
		media: reference.media,
		size: { kind: 'Fixed', extent: { width: 320, height: 240 } }
	});
	await edit({
		kind: 'Video',
		media: reference.media,
		edit: { kind: 'Speed', speed: 0.1 }
	});
	return { label, reference };
}

async function verifyVideo({ label, reference }, preview, waitForQuality, restoreNetwork) {
	await selectMedia(label);
	await tab('Media Preview').click();
	await waitForQuality('low', 240);
	const trigger = (name) =>
		page
			.locator('.parameter-inspector')
			.filter({ has: page.getByText(name, { exact: true }) })
			.getByRole('button', { name: 'Trigger', exact: true });
	const sample = () => pixel(preview, 0.5, 0.5);
	const firstFrame = async () => (await sample()).every((component) => component < 60);
	try {
		await waitFor(firstFrame, 'paused H.264 preview did not show the first frame');
		await trigger('Play').click();
		await waitFor(
			async () => (await sample()).every((component) => component > 100),
			'Play did not advance H.264 pixels while the connection was throttled'
		);
		await waitFor(async () => {
			const { snapshot } = await edit({ kind: 'InspectVideo', media: reference.media });
			return !snapshot.playing;
		}, 'H.264 fixture did not reach the end of playback');
		await restoreNetwork();
		await trigger('Stop').click();
		await waitFor(firstFrame, 'Stop did not return to the first H.264 frame after recovery');
	} catch (error) {
		const { snapshot } = await edit({ kind: 'InspectVideo', media: reference.media });
		const { frame } = await edit({ kind: 'InspectVideoFrame', reference });
		throw new Error(JSON.stringify({ transport: snapshot, frame, pixel: await sample() }), {
			cause: error
		});
	}
	checks.push(
		'Play advanced H.264 preview pixels in Auto Low at 8 KiB/s and Stop rewound after recovery'
	);
}

async function verifyComposition(source) {
	const label = 'Browser Composition';
	const { reference } = await edit({ kind: 'CreateMedia', media_kind: 'Composition', label });
	const composition = (value) => edit({ kind: 'Composition', reference, edit: value });
	await composition({ kind: 'AddInstances', sources: [source] });
	const { snapshot } = await composition({ kind: 'Inspect' });
	const item = snapshot.instances[0];
	const instance = item.reference.instance;
	await selectMedia(label);
	const parent = page
		.getByRole('region', { name: 'Medias', exact: true })
		.getByRole('treeitem', { name: label, exact: true });
	if ((await parent.getAttribute('aria-expanded')) === 'false') {
		await parent.focus();
		await parent.press('ArrowRight');
	}
	await page
		.getByRole('region', { name: 'Medias', exact: true })
		.getByRole('button', { name: item.label, exact: true })
		.click();
	await page.locator('.gc-dv-tab[data-content-panel-id="composition"]').click();
	const view = page.getByRole('application', { name: 'Composition view', exact: true });
	await view.waitFor();
	const canvas = canvasIn(view);
	await canvas.waitFor();
	await waitFor(async () => color(await pixel(canvas, 0.5, 0.5)), 'Composition image stayed blank');
	const outline = view.locator(`polygon[data-instance-drop-target="${instance}"]`);
	await outline.waitFor();
	const width = await outline.evaluate((element) => element.getBBox().width);
	assert(
		Math.abs(width - 320) < 1,
		`Composition outline should use the 320px source width, got ${width}`
	);
	const pivot = view.locator('[data-instance-handle="Translate"]');
	await pivot.waitFor();
	assert.equal(await view.locator('[data-instance-handle="Resize"]').count(), 8);
	const bounds = await canvas.boundingBox();
	const start = await pivot.boundingBox();
	assert(bounds && start);
	const x = start.x + start.width / 2;
	const y = start.y + start.height / 2;
	const destination = x + bounds.width * 0.23;
	const sample = (destination - bounds.x) / bounds.width;
	await page.mouse.move(x, y);
	await page.mouse.down();
	try {
		await page.mouse.move(destination, y, { steps: 8 });
		await waitFor(async () => {
			const original = await pixel(canvas, 0.5, 0.5);
			return rgbNear(original, [0, 0, 0]) && color(await pixel(canvas, sample, 0.5));
		}, 'Composition did not move its rendered image while the pointer was held');
	} finally {
		await page.mouse.up();
	}
	checks.push('Composition used exact source geometry and moved the image during a held drag');
}

async function verifyMatrix(source) {
	const label = 'Browser Matrix';
	const { reference } = await edit({ kind: 'CreateMedia', media_kind: 'Matrix', label });
	const { reference: green } = await edit({
		kind: 'CreateMedia',
		media_kind: 'SolidColor',
		label: 'Offscreen Matrix source'
	});
	await edit({
		kind: 'ConfigureChannel',
		reference: green,
		source: { kind: 'SolidColor', rgba: [0, 1, 0, 1] }
	});
	const thumbnailPrefix = 'matrix-thumbnail:';
	const pulls = new Map();
	page.on('request', (request) => {
		if (!request.url().endsWith('/api/ui/browser-preview')) return;
		const key = request.postDataJSON().source;
		if (!key.startsWith(thumbnailPrefix)) return;
		const { reference } = JSON.parse(key.slice(key.indexOf(':', thumbnailPrefix.length) + 1));
		pulls.set(reference.channel, (pulls.get(reference.channel) ?? 0) + 1);
	});
	await clearMatrixScene(edit, reference.media);
	const matrix = (value) => edit({ kind: 'Matrix', media: reference.media, edit: value });
	const { items } = await matrix({ kind: 'AddLayers', parent: null, count: 1 });
	const layer = items[0].id;
	const { columns } = await matrix({ kind: 'AddColumns', count: 32 });
	await matrix({
		kind: 'ConfigureLayer',
		layer,
		settings: { position: [0, 0], size: { width: 320, height: 240 } }
	});
	await matrix({
		kind: 'SetCells',
		assignments: [
			{ layer, column: columns[0], source },
			{ layer, column: columns[1], source },
			{ layer, column: columns.at(-1), source: green }
		]
	});
	const { snapshot } = await matrix({ kind: 'Inspect' });
	await selectMedia(label);
	await tab('Matrix').click();
	const matrixPanel = page.locator('[data-panel-id="matrix"]');
	const grid = page.getByRole('grid', { name: 'Scrollable Matrix grid', exact: true });
	const gallery = matrixPanel.locator('[data-matrix-preview-source-count]');
	const tiles = gallery.locator('img');
	const painted = () =>
		tiles.evaluateAll((images) => images.filter((image) => image.naturalWidth > 0).length);
	await waitFor(
		async () => (await painted()) === 2,
		'Matrix did not paint the two visible thumbnails'
	);
	assert.equal(await gallery.getAttribute('data-matrix-preview-source-count'), '1');
	const initialUrls = await tiles.evaluateAll((images) => images.map((image) => image.src));
	assert.equal(initialUrls[0], initialUrls[1], 'repeated sources share the same still image');
	const paintedColor = () =>
		tiles.first().evaluate((image) => {
			const canvas = document.createElement('canvas');
			canvas.width = canvas.height = 1;
			const context = canvas.getContext('2d');
			context.drawImage(image, 0, 0, 1, 1);
			const [red, green, blue] = context.getImageData(0, 0, 1, 1).data;
			if (red > 240) return 'red';
			if (green > 240) return 'green';
			if (blue > 240) return 'blue';
			return null;
		});
	assert(['red', 'blue'].includes(await paintedColor()));
	const initialPulls = pulls.get(source.channel);
	assert(initialPulls > 0);
	await delay(750);
	assert.equal(pulls.get(source.channel), initialPulls, 'stop requesting after the snapshot');
	assert(!pulls.has(green.channel), 'the offscreen Cell should not request a browser frame');
	async function scrollTo(end) {
		await grid.evaluate((element, atEnd) => {
			element.scrollLeft = atEnd ? element.scrollWidth : 0;
		}, end);
		await waitFor(
			async () => (await painted()) === (end ? 1 : 2),
			'Matrix did not replace thumbnails with the visible cells after scrolling'
		);
	}
	await scrollTo(true);
	assert(pulls.has(green.channel));
	assert.equal(await paintedColor(), 'green');
	await scrollTo(false);
	assert.deepEqual(
		await tiles.evaluateAll((images) => images.map((image) => image.src)),
		initialUrls
	);
	assert.equal(pulls.get(source.channel), initialPulls);
	checks.push(
		'Matrix shared still thumbnails, reused them on scroll and stopped pulling after capture'
	);
	await scrollTo(true);
	await edit({
		kind: 'ConfigureChannel',
		reference: green,
		source: { kind: 'SolidColor', rgba: [0, 0, 1, 1] }
	});
	await waitFor(
		async () => (await painted()) === 1 && (await paintedColor()) === 'blue',
		'Matrix did not refresh its snapshot after an authored color change'
	);
	await scrollTo(false);
	checks.push('A committed source edit refreshed the Matrix snapshot');
	const row = snapshot.items.find((item) => item.id.id === layer);
	const column = snapshot.columns.find((item) => item.id === columns[0]);
	const item = snapshot.cells.find((cell) => cell.definition.column === column.id);
	const gridCell = grid.getByTitle(`${row.label} / ${column.label}`, { exact: true });
	await gridCell.locator('.source-label').click();
	await waitFor(
		async () => (await gridCell.getAttribute('aria-selected')) === 'true',
		'Matrix Cell selection did not settle'
	);
	await page.locator('.gc-dv-tab[data-content-panel-id="composition"]').click();
	const panel = page.locator('.workbench-editor[data-panel-id="composition"]');
	await panel.getByRole('button', { name: 'Edit Layer Cells', exact: true }).click();
	const cell = canvasIn(
		panel.getByRole('application', { name: 'Matrix Cell content view', exact: true })
	);
	await cell.waitFor();
	assert.equal(await panel.getAttribute('data-spatial-selected'), item.id);
	await waitFor(
		async () => color(await pixel(cell, 0.5, 0.5)),
		'Cell content preview stayed blank'
	);
	checks.push('Matrix Cell layout displayed the selected inactive Cell content');
}

async function runBrowserChecks() {
	token = (await post('/api/ui/session', {})).token;
	const { reference } = await edit({
		kind: 'CreateMedia',
		media_kind: 'Shader',
		label: 'Moving shader'
	});
	await edit({
		kind: 'ConfigureChannel',
		reference,
		source: {
			kind: 'Shader',
			format: 'GLSL',
			input: {
				kind: 'Embedded',
				code: `void main() {
					bool red = fract(iTime * 2.0) < 0.5;
					fragColor = red ? vec4(1.0, 0.0, 0.0, 1.0) : vec4(0.0, 0.0, 1.0, 1.0);
				}`
			},
			textures: [null, null, null, null]
		}
	});
	await edit({
		kind: 'ConfigureMediaResolution',
		media: reference.media,
		size: { kind: 'Fixed', extent: { width: 320, height: 240 } }
	});
	const response = await fetch(`${host.base}/api/ui/browser-preview`, {
		method: 'POST',
		body: JSON.stringify({
			source: JSON.stringify({ kind: 'Channel', reference }),
			quality: 'high',
			after: null
		})
	});
	assert.equal(response.status, 401);
	checks.push('unauthenticated request refused');

	const video = screenEditorsOnly ? null : await addVideo();
	browser = await chromium.launch({
		headless: true,
		args: ['--no-proxy-server', `--host-resolver-rules=MAP ${browserHostname} 127.0.0.1`]
	});
	page = await browser.newPage({ viewport: { width: 1440, height: 1000 } });
	page.setDefaultTimeout(10000);
	page.on('pageerror', (error) => errors.push(String(error)));
	page.on('request', (request) => {
		if (request.url().endsWith('/api/ui/browser-preview')) requests++;
	});
	page.on('response', (response) => {
		if (!response.url().includes('/api/ui/browser-preview')) return;
		const status = response.status();
		responses.set(status, (responses.get(status) ?? 0) + 1);
	});
	await page.goto(host.browserBase);
	assert.equal(await page.evaluate(() => isSecureContext), false);
	checks.push('loaded the workbench on a trusted plain HTTP hostname');
	if (screenEditorsOnly) {
		await verifyScreenEditors(reference);
		return;
	}
	const mode = page.getByRole('combobox', { name: 'Browser Preview Quality' });
	assert.equal(await mode.inputValue(), 'auto');
	assert.deepEqual(await mode.getByRole('option').allTextContents(), [
		'Disabled',
		'Auto',
		'Forced Low Quality',
		'Forced High Quality'
	]);
	await tab('Medias').click();
	await page
		.getByRole('region', { name: 'Medias', exact: true })
		.getByRole('button', { name: 'Moving shader', exact: true })
		.click();
	await tab('Media Preview').click();
	const preview = page.locator(
		'[data-panel-id="media-preview"] canvas[data-preview-state="available"]'
	);
	await preview.waitFor({ timeout: 15000 });
	const waitForQuality = (expected, width) =>
		waitFor(async () => {
			return (
				(await mode.getAttribute('data-effective-quality')) === expected &&
				(await preview.count()) === 1 &&
				(await preview.getAttribute('width')) === String(width)
			);
		}, `expected ${expected} preview at width ${width}`);
	await waitForQuality('high', 480);
	const seen = new Set();
	const deadline = performance.now() + 6000;
	while (seen.size < 2 && performance.now() < deadline) {
		const frame = await preview.evaluate((canvas) => {
			const context = canvas.getContext('2d');
			return {
				width: canvas.width,
				height: canvas.height,
				pixel: Array.from(context.getImageData(canvas.width / 2, canvas.height / 2, 1, 1).data)
			};
		});
		assert.equal(frame.width * 3, frame.height * 4, 'preserve the source aspect');
		const [red, green, blue, alpha] = frame.pixel;
		assert(green < 10 && alpha === 255);
		if (red > 240 && blue < 10) seen.add('red');
		if (blue > 240 && red < 10) seen.add('blue');
		await delay(35);
	}
	assert.deepEqual([...seen].sort(), ['blue', 'red']);
	checks.push('standalone browser displayed moving 4:3 GPU images');

	await mode.selectOption('low');
	await waitForQuality('low', 240);
	await mode.selectOption('high');
	await waitForQuality('high', 480);
	checks.push('forced low and high delivered distinct frame resolutions');

	await mode.selectOption('auto');
	await waitForQuality('high', 480);
	const cdp = await page.context().newCDPSession(page);
	const { ruleIds } = await cdp.send('Network.emulateNetworkConditionsByRule', {
		matchedNetworkConditions: [
			{ urlPattern: '', latency: 0, downloadThroughput: 8192, uploadThroughput: 8192 }
		]
	});
	assert.equal(ruleIds.length, 1);
	await waitForQuality('low', 240);
	assert.equal(await mode.inputValue(), 'auto');
	await verifyVideo(video, preview, waitForQuality, () =>
		cdp.send('Network.emulateNetworkConditionsByRule', { matchedNetworkConditions: [] })
	);
	await selectMedia('Moving shader');
	await tab('Media Preview').click();
	await waitForQuality('high', 480);
	await cdp.detach();
	checks.push('Auto switched to low at 8 KiB/s and recovered high after bandwidth returned');

	await mode.selectOption('disabled');
	const disabled = page.locator(
		'[data-panel-id="media-preview"] canvas[data-preview-state="disabled"]'
	);
	await disabled.waitFor();
	const disabledRequests = requests;
	await waitFor(() => retirements() === 1, 'preview renderer should retire on Disabled');
	assert.equal(requests, disabledRequests, 'Disabled should stop frame pulls');
	checks.push('Disabled aborted frame pulls and retired the renderer');

	await mode.selectOption('auto');
	await waitForQuality('high', 480);
	await verifyScreenEditors(reference);
	const beforeHide = retirements();
	await tab('Composition').click();
	await waitFor(
		() => retirements() === beforeHide + 1,
		'preview renderer should retire after the panel is hidden'
	);
	checks.push('hidden preview stopped demand and the native renderer retired');
	await verifyComposition(reference);
	await verifyMatrix(reference);
	const beforeClosing = retirements();
	await page.close();
	await waitFor(
		() => retirements() === beforeClosing + 1,
		'closing the tab should retire the renderer'
	);
	checks.push('closing the browser tab retired the Matrix preview renderer');
}

try {
	await runBrowserChecks();
	assert.deepEqual(errors, []);
	assert(!host.log().includes('[mapgyver-output] window id='));
	await writeFile(
		path.join(directory, 'result.json'),
		JSON.stringify({ result: 'pass', checks, errors }, null, 2)
	);
	console.log(JSON.stringify({ result: 'pass', checks }));
} catch (error) {
	const livePage = page && !page.isClosed() ? page : null;
	const preview = await livePage
		?.locator(
			'.workbench-editor[data-panel-id="media-preview"], .workbench-editor[data-panel-id="composition"], .workbench-editor[data-panel-id="matrix"]'
		)
		.evaluateAll((panels) =>
			panels.map((panel) => {
				const image = panel.querySelector('canvas');
				return {
					panel: panel.getAttribute('data-panel-id'),
					binding: panel.getAttribute('data-spatial-media'),
					content: panel.textContent.slice(0, 500),
					viewport: panel.querySelector('.active-zone')?.getBoundingClientRect().toJSON(),
					image: image?.outerHTML,
					bounds: image?.getBoundingClientRect().toJSON()
				};
			})
		);
	const quality = await livePage
		?.getByRole('combobox', { name: 'Browser Preview Quality' })
		.getAttribute('data-effective-quality', { timeout: 1000 })
		.catch(() => null);
	const diagnostics = {
		errors,
		requests,
		responses: Object.fromEntries(responses),
		quality,
		checks,
		preview
	};
	await writeFile(
		path.join(directory, 'failure.log'),
		`${error.stack}\n${JSON.stringify(diagnostics)}\n${host.log()}`
	);
	throw error;
} finally {
	await browser?.close();
	await host.close();
}
