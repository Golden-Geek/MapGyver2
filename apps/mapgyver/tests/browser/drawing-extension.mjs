// Exercise the packaged editor and sampled pixels through the ordinary MapGyver host.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtemp } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { chromium } from 'playwright-core';
import {
	child,
	editorPixels,
	installExtensionArchive,
	mediaExtensionHost,
	mediaExtensionSettings,
	panelParameterControl
} from './media-extension-host.mjs';
import {
	openInitialScreenDesktop,
	openInitialScreenHeadless
} from '../headless/initial-screen-host.mjs';

assert(process.env.MAPGYVER_TEST_BINARY, 'Select a MapGyver build with browser preview enabled');
const directory = await mkdtemp(path.join(tmpdir(), 'mapgyver-drawing-'));
const archive = process.env.MAPGYVER_TEST_DRAWING_PACKAGE;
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
	if (archive) {
		await installExtensionArchive(directory, archive);
	} else {
		const installed = path.join(
			directory,
			'data',
			'MapGyver',
			'extensions',
			'mapgyver.examples.drawing'
		);
		execFileSync(
			process.execPath,
			['apps/mapgyver/examples/extensions/drawing/build.mjs', installed],
			{
				stdio: 'inherit'
			}
		);
	}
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
	verifyInspectorParameter,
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
	await page.addInitScript(() => {
		if (!new URLSearchParams(location.hash.slice(1)).has('goldenPanel')) return;
		const PanelChannel = window.MessageChannel;
		window.MessageChannel = class extends PanelChannel {
			constructor() {
				super();
				this.port1.addEventListener('message', ({ data }) => {
					if (data.kind === 'target') {
						window.drawingTestParameters = data.target?.parameters ?? [];
					}
				});
			}
		};
	});
	if (!nativeWindows) await page.goto(host.base);
	await page
		.getByRole('tab')
		.filter({ hasText: /^Medias$/ })
		.click();
	const reference = await createFromMenu(page, 'Drawing', 'Extensions');
	await verifyInspectorParameter(page, reference.media, 'Drawing', 'brush', 'radius', 0.04);
	await edit({
		kind: 'ConfigureMediaResolution',
		media: reference.media,
		size: { kind: 'Fixed', extent }
	});
	assert.equal(
		(await edit({ kind: 'InspectChannel', reference })).snapshot.definition.source.kind,
		'ExtensionCanvas'
	);
	await page
		.locator('[data-panel-id="media-manager"]')
		.getByRole('button', { name: 'Open Drawing Editor' })
		.click();
	const panel = page.frameLocator('iframe[title="Drawing Editor"]');
	const controls = page.getByRole('complementary', { name: 'Editor controls' });
	const canvas = panel.locator('canvas');
	const capture = await page.context().newCDPSession(page);

	async function brush(path, label, value) {
		const input = panelParameterControl(controls, label, 'input.number-field');
		await input.fill(String(value));
		await input.press('Enter');
		await wait(
			async () => {
				const nodes = await graph();
				const owner = nodes.find((node) => node.uuid === reference.media);
				const settings = mediaExtensionSettings(nodes, owner);
				return child(nodes, child(nodes, settings, 'brush'), 'brush/' + path).data.param.value
					.Float;
			},
			(actual) => actual === value,
			'Brush parameter'
		);
		await wait(
			() =>
				canvas.evaluate(
					(_, path) =>
						window.drawingTestParameters?.find((parameter) => parameter.path === path)?.value
							?.value,
					'brush/' + path
				),
			(actual) => actual === value,
			'Brush parameter delivered to the package editor'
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
		const settings = mediaExtensionSettings(nodes, owner);
		const folder = child(nodes, settings, 'strokes');
		const read = (id) => nodes.find((node) => node.node_id === id);
		return (folder.children ?? []).map((id) => {
			const row = read(id);
			const samples = child(nodes, row, 'samples');
			return {
				id: row.uuid,
				radius: child(nodes, row, 'radius').data.param.value.Float,
				wetness: child(nodes, row, 'wetness').data.param.value.Float,
				points: samples.children.map(
					(point) => child(nodes, read(point), 'point').data.param.value.Vec3
				)
			};
		});
	}
	const drawing = { kind: 'Channel', reference };
	const positions = [
		[0.5, 0.32],
		[0.5, 0.68],
		[0.04, 0.95]
	];
	const painted = ([r, g, b]) => g > 65 && b > 90 && b > r + 30;
	const blank = (rgb) => rgb.every((value) => value < 22);

	await wait(
		() => editorPixels(panel, positions),
		(rgb) => !!rgb,
		'First editor frame'
	);
	await brush('radius', 'Brush radius', 0.07);
	await brush('wetness', 'Wetness', 1);
	await draw(0.32, 'mouse', [0.5, 0.5, 0.5, 0.5]);
	const [wet] = await wait(strokes, (rows) => rows.length === 1, 'Committed mouse stroke');
	assert.equal(wet.radius, 0.07);
	assert.equal(wet.wetness, 1);
	assert(wet.points.length >= 3 && wet.points.every((point) => point[2] === 1));
	await wait(
		() => pixels(drawing, positions),
		(rgb) => rgb && painted(rgb[0]) && blank(rgb[1]),
		'Drawing Preview'
	);
	await intent({ kind: 'undo' });
	assert.deepEqual(await strokes(), []);
	await wait(
		() => pixels(drawing, positions),
		(rgb) => rgb && rgb.every(blank),
		'Undo clears Drawing'
	);
	await intent({ kind: 'redo' });
	assert.deepEqual(await strokes(), [wet]);

	await brush('wetness', 'Wetness', 0);
	await draw(0.68, 'pen', [0.2, 0.35, 0.65, 1]);
	const savedStrokes = await wait(
		strokes,
		(rows) => rows.length === 2,
		'Committed pressure stroke'
	);
	const dry = savedStrokes[1];
	assert.equal(dry.wetness, 0);
	assert(dry.points.some((point) => point[2] < 0.3));
	assert(dry.points.some((point) => point[2] > 0.8));
	const accepts = (rgb) =>
		rgb && painted(rgb[0]) && rgb[1][2] > 30 && rgb[0][2] > rgb[1][2] + 30 && blank(rgb[2]);
	await wait(() => pixels(drawing, positions), accepts, 'Wet and dry Preview pixels');

	await wait(() => editorPixels(panel, positions), accepts, 'Host-rendered editor viewport');
	const strokeRow = controls.getByRole('button', { name: 'Stroke 2', exact: true });
	await strokeRow.click();
	await controls
		.locator('.outliner-item-content.selected')
		.getByRole('button', { name: 'Stroke 2', exact: true })
		.waitFor();
	await page.getByRole('button', { name: 'Open Drawing menu' }).click();
	await page.getByRole('menuitem', { name: 'Clear drawing', exact: true }).click();
	await wait(strokes, (rows) => rows.length === 0, 'Drawing menu clears all strokes');
	await intent({ kind: 'undo' });
	await wait(
		strokes,
		(rows) => rows.length === 2,
		'One Undo restores both strokes cleared from the Drawing menu'
	);
	assert.deepEqual(await strokes(), savedStrokes);

	const { reference: composition } = await edit({
		kind: 'CreateMedia',
		media_kind: 'Composition',
		label: 'Drawing Composition'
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
	await wait(() => pixels(composite, positions), accepts, 'Drawing in Composition');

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
			target: { kind: 'Spout', sender: 'Drawing Fixture Screen', extent }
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
	await wait(() => pixels(output, mapped), accepts, 'Drawing on mapped Screen');

	await page
		.getByRole('tab')
		.filter({ hasText: /^Drawing Editor/ })
		.getByRole('button', { name: 'Close panel' })
		.click();
	await page.locator('iframe[title="Drawing Editor"]').waitFor({ state: 'detached' });
	for (const [source, points] of [
		[drawing, positions],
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

	const project = path.join(directory, 'drawing.mapgyver');
	assert.equal((await post('project-save', { path: project })).ok, true);
	assert.equal((await post('project-new', {})).ok, true);
	await post('project-load', { path: project });
	assert.deepEqual(await strokes(), savedStrokes);
	await wait(() => pixels(drawing, positions), accepts, 'Drawing replay after project reopen');
	assert.deepEqual(errors, []);
	console.log(
		'Drawing package passed mouse and pen authoring, undo and redo, editor viewport, Preview, Composition, mapped Screen, and reload'
	);
} finally {
	await browser?.close();
	await host.close();
}
