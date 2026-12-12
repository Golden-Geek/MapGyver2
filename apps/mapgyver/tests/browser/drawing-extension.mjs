// Exercise the packaged editor and sampled pixels from MapGyver's ordinary headless host.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtemp } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { chromium } from 'playwright-core';
import { openInitialScreenHeadless } from '../headless/initial-screen-host.mjs';

assert(process.env.MAPGYVER_TEST_BINARY, 'Select a MapGyver build with browser preview enabled');
const directory = await mkdtemp(path.join(tmpdir(), 'mapgyver-drawing-'));
const installed = path.join(
	directory,
	'data',
	'MapGyver',
	'extensions',
	'mapgyver.examples.drawing'
);
execFileSync(process.execPath, ['apps/mapgyver/examples/extensions/drawing/build.mjs', installed], {
	stdio: 'inherit'
});
const host = await openInitialScreenHeadless(directory, {
	frontend: true,
	environment: { MAPGYVER_AUTOMATION_DISABLE_DISPLAY_OUTPUTS: '1' }
});
let browser;
let token;

async function request(route, payload) {
	const response = await fetch(host.base + '/api/ui/' + route, {
		method: 'POST',
		headers: {
			'content-type': 'application/json',
			...(token ? { authorization: 'Bearer ' + token } : {})
		},
		body: JSON.stringify(payload),
		signal: AbortSignal.timeout(8000)
	});
	assert(
		response.ok,
		route + ': ' + response.status + ' ' + (response.ok ? '' : await response.text())
	);
	return response;
}
const post = async (route, payload) => (await request(route, payload)).json();
async function intent(value) {
	const ack = await post('intent', value);
	assert(ack.success, JSON.stringify(ack) + '\n' + host.log().slice(-3000));
	return ack.result?.value;
}
const edit = (payload, namespace = 'mapgyver.media') =>
	intent({ kind: 'invokeAppOperation', namespace, operation: 'edit', payload });
const graph = async () => (await post('snapshot', { scope: 'wholeGraph' })).nodes;
function child(nodes, parent, decl) {
	return nodes.find((node) => parent.children?.includes(node.node_id) && node.decl_id === decl);
}
async function wait(read, accept, label) {
	const deadline = Date.now() + 12000;
	for (;;) {
		const value = await read();
		if (accept(value)) return value;
		assert(
			Date.now() < deadline,
			label + ': ' + JSON.stringify(value) + '\n' + host.log().slice(-3000)
		);
		await delay(40);
	}
}

try {
	token = (await post('session', {})).token;
	const extent = { width: 320, height: 180 };
	const { reference } = await edit({
		kind: 'CreateMediaByType',
		media_type: 'mapgyver.media.extension:mapgyver.examples.drawing:drawing',
		label: 'Drawing'
	});
	await edit({
		kind: 'ConfigureMediaResolution',
		media: reference.media,
		size: { kind: 'Fixed', extent }
	});
	assert.equal(
		(await edit({ kind: 'InspectChannel', reference })).snapshot.definition.source.kind,
		'ExtensionCanvas'
	);
	browser = await chromium.launch({ headless: true });
	const page = await browser.newPage({ viewport: { width: 1440, height: 1000 } });
	page.setDefaultTimeout(10000);
	const errors = [];
	page.on('pageerror', (error) => errors.push(String(error)));
	await page.goto(host.base);
	await page
		.getByRole('tab')
		.filter({ hasText: /^Medias$/ })
		.click();
	await page
		.locator('[data-panel-id="media-manager"]')
		.getByRole('button', { name: 'Open Drawing Editor' })
		.click();
	const panel = page.frameLocator('iframe[title="Drawing Editor"]');
	const canvas = panel.locator('canvas');
	const capture = await page.context().newCDPSession(page);

	async function brush(path, value) {
		const input = panel.locator('#' + path);
		await input.evaluate((element, value) => {
			element.valueAsNumber = value;
			element.dispatchEvent(new Event('change', { bubbles: true }));
		}, value);
		await wait(
			async () => {
				const nodes = await graph();
				const owner = nodes.find((node) => node.uuid === reference.media);
				const settings = child(nodes, owner, 'extension_settings');
				return child(nodes, child(nodes, settings, 'brush'), 'brush/' + path).data.param.value
					.Float;
			},
			(actual) => actual === value,
			'Brush parameter'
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
	async function strokes() {
		const nodes = await graph();
		const owner = nodes.find((node) => node.uuid === reference.media);
		const settings = child(nodes, owner, 'extension_settings');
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
	async function pixels(source, positions) {
		const response = await request('browser-preview', {
			source: JSON.stringify(source),
			quality: 'high',
			refresh: true
		});
		if (response.status !== 200 || !response.headers.get('content-type')?.includes('image/'))
			return null;
		return page.evaluate(
			async ({ bytes, positions }) => {
				const bitmap = await createImageBitmap(new Blob([new Uint8Array(bytes)]));
				const ctx = new OffscreenCanvas(bitmap.width, bitmap.height).getContext('2d');
				ctx.drawImage(bitmap, 0, 0);
				bitmap.close();
				return positions.map(([x, y]) =>
					[...ctx.getImageData(x * ctx.canvas.width, y * ctx.canvas.height, 1, 1).data].slice(0, 3)
				);
			},
			{ bytes: [...new Uint8Array(await response.arrayBuffer())], positions }
		);
	}
	const drawing = { kind: 'Channel', reference };
	const positions = [
		[0.5, 0.32],
		[0.5, 0.68],
		[0.04, 0.95]
	];
	const painted = ([r, g, b]) => g > 65 && b > 90 && b > r + 30;
	const blank = (rgb) => rgb.every((value) => value < 22);

	await panel.getByLabel('Size').waitFor();
	await brush('radius', 0.07);
	await brush('wetness', 1);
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

	await brush('wetness', 0);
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
	const project = path.join(directory, 'drawing.mapgyver');
	assert.equal((await post('project-save', { path: project })).ok, true);
	assert.equal((await post('project-new', {})).ok, true);
	await post('project-load', { path: project });
	assert.deepEqual(await strokes(), savedStrokes);
	await wait(() => pixels(drawing, positions), accepts, 'Drawing replay after project reopen');
	assert.deepEqual(errors, []);
	console.log(
		'Drawing package passed mouse and pen authoring, undo and redo, Preview, Composition, mapped Screen, and reload'
	);
} finally {
	await browser?.close();
	await host.close();
}
