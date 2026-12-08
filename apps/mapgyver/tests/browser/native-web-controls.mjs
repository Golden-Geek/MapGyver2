import { CHANNELS } from './channels-inspector.mjs';
import assert from 'node:assert/strict';
import { once } from 'node:events';
import { mkdir, mkdtemp, readFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openNativeEditor } from './native-editor.mjs';
import { createPreviewOutputObserver } from './preview-output-observer.mjs';

const output = path.resolve('target/mapgyver-native-web-controls');
await mkdir(output, { recursive: true });
const directory = await mkdtemp(path.join(output, 'run-'));
const project = path.join(directory, 'Web Controls.mapgyver');
const fixture = await readFile(new URL('../fixtures/web/controls.html', import.meta.url));
const server = createServer((request, response) => {
	if (!['/original', '/replacement'].includes(request.url)) return response.writeHead(404).end();
	response
		.writeHead(200, { 'Content-Type': 'text/html', 'Cache-Control': 'no-store' })
		.end(fixture);
});
server.listen(0, '127.0.0.1');
await once(server, 'listening');
const origin = `http://127.0.0.1:${server.address().port}`;
let native;
let token;

async function post(route, body) {
	const response = await fetch(native.base + route, {
		method: 'POST',
		headers: {
			'Content-Type': 'application/json',
			...(token ? { Authorization: `Bearer ${token}` } : {})
		},
		body: JSON.stringify(body),
		signal: AbortSignal.timeout(5000)
	});
	const value = await response.json();
	assert(response.ok, JSON.stringify(value));
	return value;
}

const mediaIntent = (payload) => ({
	kind: 'invokeAppOperation',
	namespace: 'mapgyver.media',
	operation: 'edit',
	payload
});

async function intent(payload) {
	const ack = await post('/api/ui/intent', payload);
	assert(ack.success, JSON.stringify(ack));
	return ack.result?.value;
}

const media = (payload) => intent(mediaIntent(payload));
const parameterEdit = (node, value) => ({ kind: 'setParam', node, value, behaviour: 'Append' });
const controlCount = 6;

async function readUntil(read, ready, failure) {
	const deadline = Date.now() + 15_000;
	for (;;) {
		const state = await read();
		if (ready(state)) return state;
		assert(Date.now() < deadline, failure);
		await delay(80);
	}
}

async function observe(observer, phase, color) {
	const deadline = Date.now() + 20_000;
	for (let attempt = 1; ; attempt++) {
		try {
			await observer.observePixels(`${phase}-${attempt}`, color);
			return;
		} catch (error) {
			if (error.code !== 'ERR_ASSERTION' || Date.now() >= deadline) throw error;
			await delay(200);
		}
	}
}

async function openInspector(page) {
	const tab = (name) => page.getByRole('tab').filter({ hasText: name });
	await tab(/^Screen Warping/).click();
	await tab(/^Medias$/).click();
	await page
		.locator('[data-panel-id="media-manager"]')
		.getByRole('button', { name: 'Controlled Web', exact: true })
		.click();
	return page.locator(CHANNELS);
}

try {
	native = await openNativeEditor({
		environment: {
			MAPGYVER_WEB_PROFILE_ROOT: path.join(directory, 'profiles'),
			MAPGYVER_WEB_DIAGNOSTICS: '1'
		}
	});
	token = (await post('/api/ui/session', {})).token;
	const { reference } = await media({
		kind: 'CreateMedia',
		media_kind: 'Web',
		label: 'Controlled Web'
	});
	await media({
		kind: 'ConfigureMediaResolution',
		media: reference.media,
		size: { kind: 'Fixed', extent: { width: 360, height: 240 } }
	});
	const source = (route) =>
		media({
			kind: 'ConfigureChannel',
			reference,
			source: { kind: 'Web', input: { kind: 'Url', url: origin + route } }
		});
	const inspect = () => media({ kind: 'InspectWebControls', reference });
	const parameters = async () => {
		const { nodes } = await post('/api/ui/snapshot', { scope: 'wholeGraph' });
		const byId = new Map(nodes.map((node) => [node.node_id, node]));
		const channel = nodes.find((node) => node.uuid === reference.channel);
		const folder = channel.children
			.map((id) => byId.get(id))
			.find((node) => node.decl_id === 'parameters');
		return folder.children.map((id) => byId.get(id));
	};
	const parameter = (nodes, id) =>
		nodes.find(
			(node) => node.decl_id.startsWith('parameters/web_page/') && node.decl_id.endsWith(`/${id}`)
		);
	const empty = (nodes) => !nodes.some((node) => node.decl_id.startsWith('parameters/web_page/'));

	await source('/original');
	let inspector = await openInspector(native.page);
	let controls = inspector.locator('details.page-parameters');
	assert.equal((await inspect()).document, null);
	await controls.getByRole('button', { name: 'Discover Page Parameters', exact: true }).click();
	const original = await readUntil(
		inspect,
		(value) => value.rows.length === controlCount,
		'The main page did not declare controls'
	);
	assert(original.rows.every((row) => !row.added));
	const observer = await createPreviewOutputObserver(post, directory, native.page);
	await observer.demand(reference);
	await observe(observer, 'declared-default', [0, 0, 255, 255]);
	await controls
		.getByRole('button', { name: 'Add Page overlay to Inspector', exact: true })
		.click();
	const single = await readUntil(
		async () => parameter(await parameters(), 'overlay'),
		Boolean,
		'Adding the overlay to the Inspector did not commit'
	);
	await controls.getByRole('button', { name: 'Add All', exact: true }).click();
	await readUntil(
		inspect,
		(value) => value.rows.length === controlCount && value.rows.every((row) => row.added),
		'Adding controls to the Inspector did not commit'
	);
	const initial = await parameters();
	const overlay = parameter(initial, 'overlay');
	assert.equal(overlay.uuid, single.uuid);
	const palette = parameter(initial, 'palette');
	const caption = parameter(initial, 'caption');
	const intensity = parameter(initial, 'intensity');
	const left = parameter(initial, 'left-hand');
	const right = parameter(initial, 'right-hand');
	assert.deepEqual(overlay.data.param.value, { Bool: false });
	assert.deepEqual(palette.data.param.value, { Int: 0 });
	assert.deepEqual(caption.data.param.value, { Str: '' });
	assert.deepEqual(left.data.param.value, { Vec2: [0.3, 0.5] });
	assert.deepEqual(right.data.param.value, { Vec2: [0.7, 0.5] });
	const checkbox = native.page
		.locator(`.inspector .parameter-inspector[data-node-id="${overlay.node_id}"]`)
		.getByRole('checkbox');
	await checkbox.check();
	await observe(observer, 'inspector-updated-output', [0, 255, 0, 255]);
	await intent(parameterEdit(caption.node_id, { Str: 'slider' }));
	await observe(observer, 'slider-initial-output', [160, 160, 160, 255]);
	const slider = native.page
		.locator(`.inspector .parameter-inspector[data-node-id="${intensity.node_id}"]`)
		.getByRole('slider');
	await slider.scrollIntoViewIfNeeded();
	const bounds = await slider.boundingBox();
	assert(bounds);
	const marker = { bits: 1, origin: [24, 32], step: 1, sentinel: [48, 32], threshold: 128 };
	const frames = await observer.observeFrames('held-slider', marker, async () => {
		const { mouse } = native.page;
		const x = bounds.x + bounds.width * 0.15;
		const y = bounds.y + bounds.height * 0.5;
		await delay(200);
		await mouse.move(x, y);
		await mouse.down();
		try {
			for (let step = 1; step <= 24; step++) {
				await mouse.move(x + (bounds.width * 0.6 * step) / 24, y);
				await delay(32);
			}
			const value = await readUntil(
				async () => parameter(await parameters(), 'intensity').data.param.value.Float,
				(value) => value >= 0.5,
				'Slider changes must reach Golden while the pointer is still held'
			);
			const gray = 160 + Math.round(value * 95);
			await observe(observer, 'held-slider-updated-output', [gray, gray, gray, 255]);
		} finally {
			await mouse.up();
		}
	});
	assert(frames.length >= 20, `Expected sustained Screen output, received ${frames.length} frames`);
	assert(
		frames.every(
			(frame, index) =>
				index === 0 || frame.spout_image.frame === frames[index - 1].spout_image.frame + 1
		),
		'The independent receiver must observe every Screen frame during the drag'
	);
	assert(
		frames.every((frame) => frame.binary_frame_code.Ok === 1),
		'Screen output lost the web page during the slider drag'
	);
	await intent(parameterEdit(caption.node_id, { Str: '' }));
	await intent(parameterEdit(palette.node_id, { Int: 1 }));
	await observe(observer, 'automation-updated-output', [255, 255, 0, 255]);
	await intent(parameterEdit(palette.node_id, { Int: -99 }));
	assert.deepEqual(parameter(await parameters(), 'palette').data.param.value, { Int: 0 });
	await observe(observer, 'constrained-automation-output', [0, 255, 0, 255]);
	await intent(parameterEdit(palette.node_id, { Int: 1 }));
	assert.equal(
		(await post('/api/ui/intent', parameterEdit(caption.node_id, { Str: 'more than eight' })))
			.success,
		false
	);
	await intent(parameterEdit(left.node_id, { Vec2: [0.2, 0.8] }));
	await observe(observer, 'left-hand-updated-output', [0, 255, 255, 255]);
	await intent(parameterEdit(right.node_id, { Vec2: [0.9, 0.1] }));
	await observe(observer, 'right-hand-updated-output', [255, 0, 255, 255]);
	assert.equal((await post('/api/ui/project-save', { path: project })).ok, true);

	const reload = initial.find((node) => node.decl_id === 'parameters/web_reload');
	await intent(parameterEdit(reload.node_id, { Trigger: [] }));
	const reloaded = await readUntil(
		inspect,
		(value) => value.rows.length === controlCount && value.document !== original.document,
		'Reload reused the previous document token'
	);
	assert(reloaded.rows.every((row) => row.added));
	await observe(observer, 'reloaded-authored-values', [255, 0, 255, 255]);

	assert.equal((await post('/api/ui/project-new', {})).ok, true);
	assert.equal(path.resolve((await post('/api/ui/project-load', { path: project })).path), project);
	const reopened = await readUntil(
		inspect,
		(value) => value.rows.length === controlCount && value.document !== reloaded.document,
		'Reopening did not restore the source'
	);
	assert(reopened.rows.every((row) => row.added));
	const reopenedNodes = await parameters();
	assert.equal(parameter(reopenedNodes, 'overlay').uuid, overlay.uuid);
	assert.deepEqual(parameter(reopenedNodes, 'palette').data.param.value, { Int: 1 });
	assert.deepEqual(parameter(reopenedNodes, 'left-hand').data.param.value, { Vec2: [0.2, 0.8] });
	assert.deepEqual(parameter(reopenedNodes, 'right-hand').data.param.value, { Vec2: [0.9, 0.1] });
	await observe(observer, 'reopened-authored-values', [255, 0, 255, 255]);

	inspector = await openInspector(native.page);
	controls = inspector.locator('details.page-parameters');
	await controls.getByRole('button', { name: 'Remove Right Hand', exact: true }).click();
	const remaining = await readUntil(
		parameters,
		(nodes) => !parameter(nodes, 'right-hand'),
		'Individual removal did not commit'
	);
	assert(parameter(remaining, 'left-hand'));
	await observe(observer, 'individual-removal-restores-default', [0, 255, 255, 255]);
	await intent({ kind: 'undo' });
	await observe(observer, 'individual-removal-undo', [255, 0, 255, 255]);
	await controls.getByRole('button', { name: 'Clear All', exact: true }).click();
	await readUntil(parameters, empty, 'Clear All did not commit');
	await observe(observer, 'clear-restores-defaults', [0, 0, 255, 255]);
	await intent({ kind: 'undo' });
	await observe(observer, 'clear-undo', [255, 0, 255, 255]);

	const url = inspector
		.locator('.parameter-inspector')
		.filter({ has: native.page.getByText('URL', { exact: true }) })
		.locator('input[type="text"]');
	await url.fill(origin + '/replacement');
	await url.press('Enter');
	const replacement = await readUntil(
		inspect,
		(value) => value.rows.length === controlCount && value.document !== reopened.document,
		'The replacement document did not declare controls'
	);
	assert(replacement.rows.every((row) => !row.added));
	assert(empty(await parameters()));
	const stale = await post(
		'/api/ui/intent',
		mediaIntent({ kind: 'AddWebControl', reference, document: reopened.document, id: 'overlay' })
	);
	assert.equal(stale.success, false);
	await observe(observer, 'replacement-defaults', [255, 0, 0, 255]);
	await intent({ kind: 'undo' });
	const restored = await parameters();
	assert.equal(parameter(restored, 'overlay').uuid, overlay.uuid);
	assert.deepEqual(parameter(restored, 'left-hand').data.param.value, { Vec2: [0.2, 0.8] });
	assert.deepEqual(parameter(restored, 'right-hand').data.param.value, { Vec2: [0.9, 0.1] });
	await observe(observer, 'source-change-undo', [255, 0, 255, 255]);
	await intent({ kind: 'redo' });
	await observe(observer, 'source-change-redo', [255, 0, 0, 255]);
	assert(empty(await parameters()));
	const redone = await readUntil(
		inspect,
		(value) => value.rows.length === controlCount && value.rows.every((row) => !row.added),
		'Redo did not restore the replacement source'
	);
	await media({ kind: 'AddWebControl', reference, document: redone.document, id: null });
	assert(parameter(await parameters(), 'overlay'));
	await source('/original');
	assert(empty(await parameters()));
	await observe(observer, 'return-to-original-starts-clear', [0, 0, 255, 255]);
	console.log(
		`Inspector page controls passed with ${frames.length} uninterrupted Screen frames during the slider drag.`
	);
} catch (error) {
	console.error(native?.log());
	throw error;
} finally {
	try {
		await native?.close();
	} finally {
		await new Promise((resolve) => server.close(resolve));
	}
}
