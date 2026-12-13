import assert from 'node:assert/strict';
import { mkdtemp } from 'node:fs/promises';
import { resolve } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { chromium } from 'playwright-core';
import { openInitialScreenHeadless } from '../headless/initial-screen-host.mjs';
import { openNativeEditor } from './native-editor.mjs';
import { videoFile } from './video-file-fixture.mjs';

const directory = await mkdtemp(resolve('target/sequence-feedback-'));
const native = process.argv.includes('--native');
const host = native
	? await openNativeEditor()
	: await openInitialScreenHeadless(directory, { frontend: true });
let browser;
try {
	let token;
	async function post(route, payload) {
		const response = await fetch(host.base + '/api/ui/' + route, {
			method: 'POST',
			headers: {
				'content-type': 'application/json',
				...(token && { authorization: 'Bearer ' + token })
			},
			body: JSON.stringify(payload)
		});
		const result = await response.json();
		assert.ok(response.ok, JSON.stringify(result));
		return result;
	}
	token = (await post('session', {})).token;
	const graph = async () => (await post('snapshot', { scope: 'wholeGraph' })).nodes;
	const intent = async (payload) => {
		const ack = await post('intent', payload);
		assert.ok(ack.success, JSON.stringify(ack));
		return ack.result?.value;
	};
	const edit = (payload, namespace = 'mapgyver.media') =>
		intent({ kind: 'invokeAppOperation', namespace, operation: 'edit', payload });
	const set = (node, value) =>
		intent({ kind: 'setParam', node: node.node_id, value, behaviour: 'Append' });
	const children = (nodes, parent) =>
		parent.children.map((id) => nodes.find((n) => n.node_id === id));
	const field = (nodes, parent, decl) => children(nodes, parent).find((n) => n.decl_id === decl);

	const clips = await Promise.all([
		videoFile(directory, 'first.mp4', 'red', 'green'),
		videoFile(directory, 'second.mp4', 'yellow', 'cyan')
	]);
	const videos = [];
	for (const [index, file] of clips.entries()) {
		const { reference } = await edit({
			kind: 'CreateMedia',
			media_kind: 'Video',
			label: 'Movie ' + (index + 1)
		});
		await edit({ kind: 'ConfigureVideoFile', reference, file });
		videos.push(reference);
	}
	const { reference: shader } = await edit({
		kind: 'CreateMedia',
		media_kind: 'Shader',
		label: 'Clock Shader'
	});
	let nodes = await graph();
	const channel = nodes.find((n) => n.uuid === shader.channel);
	const shaderFields = children(nodes, field(nodes, channel, 'parameters'));
	const code = shaderFields.find((node) => node.decl_id.split('/').at(-1) === 'shader_code');
	assert.ok(code, JSON.stringify(shaderFields.map((node) => node.decl_id)));
	await set(code, {
		Str: 'void main() { float red = step(2.5, iTime); fragColor = vec4(red, 0.0, 1.0 - red, 1.0); }'
	});

	const { reference: sequence } = await edit({
		kind: 'CreateMedia',
		media_kind: 'Sequence',
		label: 'Mixed Timeline'
	});
	await edit({
		kind: 'ConfigureMediaResolution',
		media: sequence.media,
		size: { kind: 'Fixed', extent: { width: 160, height: 90 } }
	});
	nodes = await graph();
	const timeline = field(
		nodes,
		nodes.find((n) => n.uuid === sequence.media),
		'timeline'
	);
	const position = field(nodes, timeline, 'position_ms');
	const looping = field(nodes, timeline, 'looping');
	await set(field(nodes, timeline, 'duration_ms'), { Float: 4000 });
	await set(looping, { Bool: true });
	await intent({
		kind: 'createUserItem',
		parent: timeline.node_id,
		node_type: 'mapgyver.sequence.media_layer',
		initial_params: []
	});
	nodes = await graph();
	const layer = children(
		nodes,
		nodes.find((n) => n.uuid === timeline.uuid)
	).find((n) => n.node_type === 'mapgyver.sequence.media_layer');
	const blocks = [];
	let shaderStart;
	for (const [i, source] of [...videos, shader].entries()) {
		const before = new Set(nodes.map((n) => n.uuid));
		await edit({
			kind: 'DropSequenceSource',
			layer: layer.uuid,
			source: source.channel,
			start_ms: [0, 400, 850][i],
			copy: false
		});
		nodes = await graph();
		const owner = nodes.find(
			(n) => n.node_type === 'mapgyver.sequence.media_block' && !before.has(n.uuid)
		);
		const timing = field(nodes, field(nodes, owner, 'parameters'), 'parameters/timing');
		await set(field(nodes, timing, 'length_ms'), { Float: [2100, 1700, 3150][i] });
		if (source === shader) shaderStart = field(nodes, timing, 'start_ms');
		blocks.push(owner);
	}

	browser = await chromium.launch({ headless: true });
	const page = host.page ?? (await browser.newPage({ viewport: { width: 1600, height: 1000 } }));
	page.setDefaultTimeout(10000);
	const errors = [];
	page.on('pageerror', (error) => errors.push(String(error)));
	let thumbnailRequests = 0;
	page.on('request', (request) => {
		if (request.postData()?.includes('sequence-thumbnail:')) thumbnailRequests++;
	});
	async function openSequence(workbench, tab) {
		if (workbench !== host.page) await workbench.goto(host.base);
		await workbench
			.getByRole('tab')
			.filter({ hasText: /^Medias$/ })
			.click();
		await workbench
			.getByRole('region', { name: 'Medias', exact: true })
			.getByRole('button', { name: 'Mixed Timeline', exact: true })
			.click();
		await workbench.getByRole('tab').filter({ hasText: tab }).click();
	}
	await openSequence(page, /^Sequence Editor/);
	const witness = await browser.newPage({ viewport: { width: 1100, height: 800 } });
	witness.setDefaultTimeout(10000);
	await set(position, { Float: 1200 });
	await openSequence(witness, /^Media Preview(?::|$)/);
	const canvas = '[data-panel-id="media-preview"] canvas[data-preview-state="available"]';
	await witness.locator(canvas).waitFor();
	const editor = page.locator('[data-panel-id="timeline"]');
	const play = editor.getByRole('button', { name: 'Play', exact: true });
	const pause = editor.getByRole('button', { name: 'Pause', exact: true });
	const clock = editor.getByRole('slider', { name: 'Sequence playhead' });
	const block = (i) => editor.getByRole('group', { name: blocks[i].meta.label, exact: true });
	if (!process.argv.includes('--baseline')) {
		await block(2).locator('.filmstrip:not(.movie) img').first().waitFor({ timeout: 20000 });
		await page.waitForFunction(
			() => {
				const images = document.querySelectorAll('[aria-label="Clock Shader"] .filmstrip img');
				const ctx = document.createElement('canvas').getContext('2d');
				const hues = new Set();
				for (const image of images) {
					if (!image.complete || !image.naturalWidth) continue;
					ctx.drawImage(image, 0, 0, 1, 1);
					const [r, , b] = ctx.getImageData(0, 0, 1, 1).data;
					if (r > 200 && b < 60) hues.add('red');
					if (b > 200 && r < 60) hues.add('blue');
				}
				return hues.size === 2;
			},
			null,
			{ timeout: 25000 }
		);
		assert.equal(await block(2).locator('[data-block-label] img').count(), 1);
	}
	const handle = block(0).getByRole('button', { name: 'Fade in', exact: true });
	if (!process.argv.includes('--baseline')) {
		await editor.locator('.clip-overlap').waitFor();
		const [first, second, stripe] = await Promise.all(
			[block(0), block(1), editor.locator('.clip-overlap')].map((item) => item.boundingBox())
		);
		assert.ok(Math.abs(stripe.x - second.x) < 2);
		assert.ok(Math.abs(stripe.x + stripe.width - first.x - first.width) < 2);
		const grip = handle.locator('.fade-grip');
		const fill = await grip.evaluate((n) => getComputedStyle(n).fill);
		await handle.hover();
		assert.equal(await handle.evaluate((n) => getComputedStyle(n).cursor), 'ew-resize');
		assert.notEqual(await grip.evaluate((n) => getComputedStyle(n).fill), fill);
		const rect = await handle.boundingBox();
		await page.mouse.down();
		await page.mouse.move(rect.x + 28, rect.y + rect.height / 2);
		await block(0).locator('[data-fade="in"]').waitFor({ state: 'attached' });
		await page.mouse.up();
		await block(0).locator('[data-fade="in"]').waitFor({ state: 'attached' });
		if (process.env.MAPGYVER_SEQUENCE_FADE_SCREENSHOT) {
			await page.mouse.move(0, 0);
			await block(0).screenshot({ path: process.env.MAPGYVER_SEQUENCE_FADE_SCREENSHOT });
		}
	}

	// Click real transport controls while two videos and a shader share a media layer.
	const clickMs = [];
	for (let i = 0; i < 4; i++) {
		await set(position, { Float: 950 });
		await play.click();
		await pause.waitFor();
		await page.waitForFunction(
			() =>
				Number(
					document.querySelector('[aria-label="Sequence playhead"]').getAttribute('aria-valuenow')
				) >= 1050
		);
		if (i === 0 && !process.argv.includes('--baseline')) {
			// A zoom creates new thumbnail keys, but must not start a seek queue while playing.
			const before = thumbnailRequests;
			await clock.hover();
			await page.mouse.wheel(0, -180);
			await delay(160);
			assert.equal(thumbnailRequests, before, 'Filmstrip work must yield to playback');
		}
		const started = performance.now();
		await pause.click();
		await play.waitFor();
		clickMs.push(Math.round(performance.now() - started));
		assert.ok(
			Number(await clock.getAttribute('aria-valuenow')) < 2100,
			'Pause should reach the engine before the videos leave the overlap'
		);
	}
	console.log('Mixed playback pause clicks (ms)', clickMs);
	if (native) {
		const installed = () =>
			[...host.log().matchAll(/\[mapgyver-preview\] native layout (\d+) installed/g)].at(-1)?.[0];
		const previous = installed();
		await set(position, { Float: 1100 });
		await page
			.getByRole('tab')
			.filter({ hasText: /^Medias$/ })
			.click();
		await page
			.getByRole('region', { name: 'Medias', exact: true })
			.getByRole('button', { name: 'Mixed Timeline', exact: true })
			.click();
		await page
			.getByRole('tab')
			.filter({ hasText: /^Media Preview(?::|$)/ })
			.click();
		const deadline = Date.now() + 5000;
		while (!installed() || installed() === previous) {
			assert.ok(Date.now() < deadline, 'Native preview never installed its layout');
			await delay(40);
		}
		const before = installed();
		const installations = () => host.log().split(before).length - 1;
		const count = installations();
		await set(field(nodes, timeline, 'play'), { Trigger: [] });
		await delay(800);
		assert.ok(
			installations() <= count,
			'Playback must not repeatedly reinstall the same preview geometry'
		);
		await set(field(nodes, timeline, 'pause'), { Trigger: [] });
		await page.getByRole('tab').filter({ hasText: /^Sequence Editor/ }).click();
	}
	if (!process.argv.includes('--baseline')) {
		async function expectPixel(red) {
			await witness.waitForFunction(
				({ canvas, red }) => {
					const image = document.querySelector(canvas);
					if (!image) return false;
					const pixel = image
						.getContext('2d')
						.getImageData(image.width >> 1, image.height >> 1, 1, 1).data;
					return pixel[red ? 0 : 2] > 245 && pixel[red ? 2 : 0] < 10 && pixel[1] < 10;
				},
				{ canvas, red },
				{ polling: 50 }
			);
		}
		// With the block at 850 ms, iTime reaches 2.5 s at Sequence time 3350 ms.
		for (const [ms, red] of [
			[3200, false],
			[3600, true],
			[3200, false]
		]) {
			await set(position, { Float: ms });
			await expectPixel(red);
			await delay(200);
			await expectPixel(red);
		}
		// The shader advances during a drag even while the playhead is paused.
		const clip = await block(2).boundingBox();
		const body = await block(2).locator('button.body').boundingBox();
		assert(clip && body);
		const x = body.x + body.width * 0.6;
		const y = body.y + body.height / 2;
		await page.mouse.move(x, y);
		await page.mouse.down();
		try {
			await page.mouse.move(x - (350 / 3150) * clip.width, y);
			await expectPixel(true);
		} finally {
			await page.mouse.up();
		}
		assert.equal(
			(await graph()).find((n) => n.uuid === position.uuid).data.param.value.Float,
			3200
		);
		await set(shaderStart, { Float: 850 });
		await expectPixel(false);
		await witness.bringToFront();
		await set(field(nodes, timeline, 'play'), { Trigger: [] });
		await expectPixel(true);
		await expectPixel(false); // The loop returned to the lower shader time.
		await set(field(nodes, timeline, 'stop'), { Trigger: [] });
		await witness
			.getByRole('tab')
			.filter({ hasText: /^Medias$/ })
			.click();
		await witness
			.getByRole('region', { name: 'Medias', exact: true })
			.getByRole('button', { name: 'Clock Shader', exact: true })
			.click();
		await witness
			.getByRole('tab')
			.filter({ hasText: /^Media Preview(?::|$)/ })
			.click();
		await expectPixel(true); // The standalone shader still uses the renderer's advancing clock.
	}
	assert.deepEqual(errors, []);
} finally {
	await browser?.close();
	await host.close();
}
