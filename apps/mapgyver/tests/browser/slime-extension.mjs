// Exercise the packaged editor and sampled pixels through the ordinary MapGyver host.
import assert from 'node:assert/strict';
import { mkdtemp } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { chromium } from 'playwright-core';
import {
	child,
	editorPixels,
	installExtensionArchive,
	mediaExtensionHost
} from './media-extension-host.mjs';
import {
	openInitialScreenDesktop,
	openInitialScreenHeadless
} from '../headless/initial-screen-host.mjs';

assert(process.env.MAPGYVER_TEST_BINARY, 'Select a MapGyver build with browser preview enabled');
const directory = await mkdtemp(path.join(tmpdir(), 'mapgyver-slime-'));
const archive = process.env.MAPGYVER_TEST_SLIME_PACKAGE;
const desktop = process.argv.includes('--desktop');
const nativeWindows = desktop && process.platform === 'win32';
const environment = { MAPGYVER_AUTOMATION_DISABLE_DISPLAY_OUTPUTS: '1' };
let host;
if (nativeWindows) {
	assert(archive, 'Select an installed extension archive for the native desktop');
	const { openNativeEditor } = await import('./native-editor.mjs');
	host = await openNativeEditor({
		prepareProfile: (data) => installExtensionArchive(path.dirname(data), archive),
		environment
	});
} else {
	assert(archive, 'Select a packed Slime extension archive');
	await installExtensionArchive(directory, archive);
	host = desktop
		? await openInitialScreenDesktop(directory, { environment })
		: await openInitialScreenHeadless(directory, { frontend: true, environment });
}
let browser;
const {
	authenticate,
	post,
	intent,
	edit,
	graph,
	wait,
	createFromMenu,
	duplicateMedia,
	pixels: samplePixels
} = mediaExtensionHost(host);

try {
	await authenticate();
	const extent = { width: 320, height: 180 };
	if (!nativeWindows) browser = await chromium.launch({ headless: true });
	const page = nativeWindows
		? host.page
		: await browser.newPage({ viewport: { width: 1440, height: 1000 } });
	page.setDefaultTimeout(10000);
	const pixels = (source, positions) => samplePixels(page, source, positions);
	const errors = [];
	page.on('pageerror', (error) => errors.push(String(error)));
	if (!nativeWindows) await page.goto(host.base);
	await page
		.getByRole('tab')
		.filter({ hasText: /^Medias$/ })
		.click();
	const reference = await createFromMenu(page, 'Slime');
	await edit({
		kind: 'ConfigureMediaResolution',
		media: reference.media,
		size: { kind: 'Fixed', extent }
	});
	assert.equal(
		(await edit({ kind: 'InspectChannel', reference })).snapshot.definition.source.kind,
		'ExtensionCompute'
	);
	await page
		.locator('[data-panel-id="media-manager"]')
		.getByRole('button', { name: 'Open Slime Editor' })
		.click();
	const panel = page.frameLocator('iframe[title="Slime Editor"]');
	const canvas = panel.locator('canvas');
	const capture = await page.context().newCDPSession(page);

	async function setting(folder, field) {
		const nodes = await graph();
		const owner = nodes.find((node) => node.uuid === reference.media);
		const settings = child(nodes, owner, 'extension_settings');
		return child(nodes, child(nodes, settings, folder), folder + '/' + field).data.param.value;
	}
	async function setPaused(paused) {
		await panel.getByLabel('Pause').setChecked(paused);
		await wait(
			() => setting('simulation', 'paused'),
			(value) => value.Bool === paused,
			'Pause setting'
		);
	}
	async function draw(y, pointerType, forces) {
		const bounds = await canvas.boundingBox();
		assert(bounds);
		const submit = (type, x, force, buttons) =>
			capture.send('Input.dispatchMouseEvent', {
				type,
				x: bounds.x + bounds.width * x,
				y: bounds.y + bounds.height * y,
				pointerType,
				force,
				button: type === 'mouseMoved' ? 'none' : 'left',
				buttons,
				clickCount: 1
			});
		await submit('mousePressed', 0.18, forces[0], 1);
		for (let i = 1; i < forces.length; i++)
			await submit('mouseMoved', 0.18 + (i / (forces.length - 1)) * 0.64, forces[i], 1);
		await wait(
			() =>
				canvas.evaluate((surface, y) => {
					const ctx = surface.getContext('2d');
					return ctx.getImageData(surface.width / 2, surface.height * y, 1, 1).data[3];
				}, y),
			(alpha) => alpha > 0,
			'Live brush overlay'
		);
		await submit('mouseReleased', 0.82, 0, 0);
	}
	async function strokes(media = reference.media) {
		const nodes = await graph();
		const owner = nodes.find((node) => node.uuid === media);
		const settings = child(nodes, owner, 'extension_settings');
		const folder = child(nodes, settings, 'seeds');
		const read = (id) => nodes.find((node) => node.node_id === id);
		return (folder.children ?? []).map((id) => {
			const row = read(id);
			const samples = child(nodes, row, 'samples');
			return {
				id: row.uuid,
				radius: child(nodes, row, 'radius').data.param.value.Float,
				points: samples.children.map(
					(point) => child(nodes, read(point), 'point').data.param.value.Vec3
				)
			};
		});
	}
	const slime = { kind: 'Channel', reference };
	const positions = [
		[0.5, 0.32],
		[0.5, 0.68],
		[0.04, 0.95]
	];
	const painted = ([r, g]) => g > 65 && g > r + 10;
	const blank = (rgb) => rgb.every((value) => value < 22);
	const accepts = (rgb) => rgb && painted(rgb[0]) && painted(rgb[1]) && blank(rgb[2]);

	await wait(
		() => editorPixels(panel, positions),
		(rgb) => !!rgb,
		'First editor frame'
	);
	await setPaused(true);
	await panel.getByLabel('Speed', { exact: true }).evaluate((input) => {
		input.valueAsNumber = 2;
		input.dispatchEvent(new Event('change', { bubbles: true }));
	});
	await wait(
		() => setting('simulation', 'speed'),
		(value) => value.Float === 2,
		'Speed setting'
	);
	await draw(0.32, 'mouse', [0.5, 0.5, 0.5, 0.5]);
	const [mouse] = await wait(strokes, (rows) => rows.length === 1, 'Committed mouse stroke');
	assert.equal(mouse.radius, 0.028);
	assert(mouse.points.length >= 3 && mouse.points.every((point) => point[2] === 1));
	await wait(
		() => pixels(slime, positions),
		(rgb) => rgb && painted(rgb[0]) && blank(rgb[1]),
		'GPU seed in Preview'
	);
	await intent({ kind: 'undo' });
	assert.deepEqual(await strokes(), []);
	await wait(
		() => pixels(slime, positions),
		(rgb) => rgb?.every(blank),
		'Undo clears GPU seed'
	);
	await intent({ kind: 'redo' });
	assert.deepEqual(await strokes(), [mouse]);

	await draw(0.68, 'pen', [0.2, 0.35, 0.65, 1]);
	const savedStrokes = await wait(strokes, (rows) => rows.length === 2, 'Committed pen stroke');
	assert(savedStrokes[1].points.some((point) => point[2] < 0.3));
	assert(savedStrokes[1].points.some((point) => point[2] > 0.8));
	const seeded = await wait(() => pixels(slime, positions), accepts, 'Both GPU seeds in Preview');

	await wait(() => editorPixels(panel, positions), accepts, 'Host-rendered editor viewport');

	const { reference: composition } = await edit({
		kind: 'CreateMedia',
		media_kind: 'Composition',
		label: 'Slime Composition'
	});
	await edit({
		kind: 'ConfigureMediaResolution',
		media: composition.media,
		size: { kind: 'Fixed', extent }
	});
	await edit({
		kind: 'Composition',
		reference: composition,
		edit: { kind: 'AddInstances', sources: [reference] }
	});
	const composite = { kind: 'Channel', reference: composition };
	await wait(() => pixels(composite, positions), accepts, 'Slime in Composition');

	const screenEdit = (payload) => edit(payload, 'mapgyver.screens');
	const {
		snapshot: {
			screens: [screen]
		}
	} = await screenEdit({ kind: 'InspectManager' });
	await screenEdit({
		kind: 'ConfigureScreen',
		screen: screen.id,
		definition: {
			...screen.definition,
			enabled: true,
			target: { kind: 'Spout', sender: 'Slime Fixture Screen', extent }
		}
	});
	const [surface] = screen.surfaces;
	const corners = [
		{ x: 0.16, y: 0.1 },
		{ x: 0.84, y: 0.1 },
		{ x: 0.84, y: 0.9 },
		{ x: 0.16, y: 0.9 }
	];
	await screenEdit({
		kind: 'ConfigureSurface',
		reference: surface.reference,
		definition: { ...surface.definition, source: reference, quad: { corners }, calibration: 'Off' }
	});
	const output = { kind: 'Screen', screen: screen.id };
	const mapped = positions.map(([x, y]) => [0.16 + x * 0.68, 0.1 + y * 0.8]);
	await wait(() => pixels(output, mapped), accepts, 'Slime on mapped Screen');

	await page
		.getByRole('tab')
		.filter({ hasText: /^Slime Editor/ })
		.getByRole('button', { name: 'Close panel' })
		.click();
	await page.locator('iframe[title="Slime Editor"]').waitFor({ state: 'detached' });
	for (const [source, points] of [
		[slime, positions],
		[composite, positions],
		[output, mapped]
	])
		await wait(() => pixels(source, points), accepts, 'Pixels with the editor closed');
	const duplicate = await duplicateMedia(reference.media);
	const copiedStrokes = await strokes(duplicate);
	assert.deepEqual(
		copiedStrokes.map(({ id, ...stroke }) => stroke),
		savedStrokes.map(({ id, ...stroke }) => stroke)
	);
	assert(copiedStrokes.every((stroke, index) => stroke.id !== savedStrokes[index].id));
	await edit({ kind: 'RemoveMedia', media: duplicate });
	assert.deepEqual(await strokes(), savedStrokes);

	const project = path.join(directory, 'slime.mapgyver');
	assert.equal((await post('project-save', { path: project })).ok, true);
	assert.equal((await post('project-new', {})).ok, true);
	await post('project-load', { path: project });
	assert.deepEqual(await strokes(), savedStrokes);
	await wait(() => pixels(slime, positions), accepts, 'Slime seed restored after project reopen');
	assert.equal((await setting('simulation', 'speed')).Float, 2);
	assert.equal((await setting('simulation', 'paused')).Bool, true);
	await page
		.locator('[data-panel-id="media-manager"]')
		.getByRole('button', { name: 'Open Slime Editor' })
		.click();
	await setPaused(false);
	const changed = (rgb) =>
		rgb &&
		rgb.some((pixel, index) =>
			pixel.some((value, component) => Math.abs(value - seeded[index][component]) > 25)
		);
	await wait(() => pixels(slime, positions), changed, 'GPU simulation advances');
	assert.deepEqual(errors, []);
	console.log(
		'Slime archive passed installation, pressure authoring, undo and redo, duplication, simulation, editor viewport, Preview, Composition, mapped Screen, and reload'
	);
} finally {
	await browser?.close();
	await host.close();
}
