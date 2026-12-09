import assert from 'node:assert/strict';
import { mkdtemp } from 'node:fs/promises';
import path from 'node:path';
import { chromium } from 'playwright-core';
import { openInitialScreenHeadless } from '../headless/initial-screen-host.mjs';

const directory = await mkdtemp(path.resolve('target/sequence-positioning-'));
const host = await openInitialScreenHeadless(directory, { frontend: true });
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
	const edit = (payload) =>
		intent({ kind: 'invokeAppOperation', namespace: 'mapgyver.media', operation: 'edit', payload });
	const fields = (nodes, owner) => owner.children.map((id) => nodes.find((n) => n.node_id === id));
	const field = (nodes, owner, key) => fields(nodes, owner).find((n) => n.decl_id === key);
	const get = (uuid, nodes) => nodes.find((n) => n.uuid === uuid);
	const canvasSize = { width: 160, height: 90 };
	const { reference: sequence } = await edit({
		kind: 'CreateMedia',
		media_kind: 'Sequence',
		label: 'Positioning Sequence'
	});
	await edit({
		kind: 'ConfigureMediaResolution',
		media: sequence.media,
		size: { kind: 'Fixed', extent: canvasSize }
	});
	const { reference: media } = await edit({
		kind: 'CreateMedia',
		media_kind: 'SolidColor',
		label: 'Red Clip'
	});
	await edit({
		kind: 'ConfigureMediaResolution',
		media: media.media,
		size: { kind: 'Fixed', extent: canvasSize }
	});
	await edit({
		kind: 'ConfigureChannel',
		reference: media,
		source: { kind: 'SolidColor', rgba: [1, 0, 0, 1] }
	});

	let nodes = await graph();
	const timeline = field(nodes, get(sequence.media, nodes), 'timeline');
	await intent({
		kind: 'createUserItem',
		parent: timeline.node_id,
		node_type: 'mapgyver.sequence.media_layer',
		initial_params: []
	});
	nodes = await graph();
	const layer = fields(nodes, get(timeline.uuid, nodes)).find(
		(node) => node.node_type === 'mapgyver.sequence.media_layer'
	);
	await edit({
		kind: 'DropSequenceSource',
		layer: layer.uuid,
		source: media.channel,
		start_ms: 0,
		copy: false
	});
	nodes = await graph();
	const block = fields(nodes, get(layer.uuid, nodes)).find(
		(node) => node.node_type === 'mapgyver.sequence.media_block'
	);
	const params = field(nodes, block, 'parameters');
	assert.equal(params.meta.label, 'Parameters');
	assert.equal(field(nodes, params, 'parameters/timing').meta.label, 'Block Timing');
	const legacyOutput = field(nodes, params, 'parameters/output');
	assert.ok(!legacyOutput || !legacyOutput.meta.show_in_inspector_content);
	assert.equal(field(nodes, params, 'parameters/mute'), undefined);

	function positioning(nodes, owner) {
		const children = fields(nodes, owner);
		const options =
			children.find((n) => n.node_type === 'mapgyver.sequence.positioning') ??
			fields(nodes, field(nodes, owner, 'parameters')).find(
				(n) => n.node_type === 'mapgyver.sequence.positioning'
			);
		assert.equal(options.meta.label, 'Positioning');
		return (name) => field(nodes, options, name);
	}
	for (const item of [layer, block]) {
		const p = positioning(nodes, item);
		assert.equal(p('position').meta.enabled, false);
		assert.equal(p('size').meta.enabled, false);
		assert.equal(p('rotation').data.param.value.Float, 0);
		assert.equal(p('fit_mode').data.param.value.Enum, 'Fit');
	}

	browser = await chromium.launch({ headless: true });
	const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
	const errors = [];
	page.on('pageerror', (error) => errors.push(String(error)));
	await page.goto(host.base);
	const tabs = page.getByRole('tab');
	await tabs.filter({ hasText: /^Medias$/ }).click();
	await page
		.getByRole('region', { name: 'Medias', exact: true })
		.getByRole('button', { name: 'Positioning Sequence', exact: true })
		.click();
	await tabs.filter({ hasText: /^Composition(?::|$)/ }).click();
	const editor = page.getByRole('region', { name: 'Sequence 2D Editor' });
	await editor.waitFor();
	async function pixel(points) {
		await page.waitForFunction(
			(points) => {
				const canvas = document.querySelector(
					'[aria-label="Sequence 2D Editor"] canvas[data-preview-state="available"]'
				);
				if (!canvas) return false;
				const ctx = canvas.getContext('2d');
				return points.every(([x, y, red]) => {
					const value = ctx.getImageData(
						Math.floor((x * canvas.width) / 160),
						Math.floor((y * canvas.height) / 90),
						1,
						1
					).data;
					return red ? value[0] > 230 && value[1] < 30 : value[0] < 35;
				});
			},
			points,
			{ timeout: 10000 }
		);
	}
	await pixel([
		[3, 3, true],
		[154, 80, true]
	]);
	const place = (item, position, size, rotation = null) =>
		edit({
			kind: 'SetSequencePositioning',
			media: sequence.media,
			item: item.uuid,
			position,
			size,
			rotation
		});
	await place(layer, [20, 15], { width: 80, height: 45 });
	await pixel([
		[25, 20, true],
		[110, 75, false]
	]);
	await place(block, null, { width: 80, height: 45 });
	await pixel([
		[60, 37, true],
		[25, 20, false],
		[100, 60, false]
	]);

	const picker = editor.getByRole('combobox', { name: 'Sequence Layer or Clip' });
	await picker.selectOption(layer.uuid);
	const shape = editor.getByRole('button', { name: 'Move Media Layer', exact: true });
	await shape.waitFor();
	const mouseDrag = async (control, dx, dy) => {
		const box = await control.boundingBox();
		await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
		await page.mouse.down();
		await page.mouse.move(box.x + box.width / 2 + dx, box.y + box.height / 2 + dy, { steps: 4 });
		await page.mouse.up();
	};
	const canvas = editor.locator('svg[aria-label="Sequence transform controls"]');
	const viewport = await canvas.boundingBox();
	await mouseDrag(shape, viewport.width / 16, 0);
	async function expectParam(item, key, accept) {
		const deadline = Date.now() + 7000;
		for (;;) {
			const nodes = await graph();
			const current = positioning(nodes, get(item.uuid, nodes))(key);
			if (current.meta.enabled && accept(current.data.param.value)) return;
			assert.ok(Date.now() < deadline, JSON.stringify({ item: item.uuid, key, current }));
			await new Promise((resolve) => setTimeout(resolve, 40));
		}
	}
	await expectParam(layer, 'position', ({ Vec2 }) => Math.abs(Vec2[0] - 30) < 1);
	await picker.selectOption(block.uuid);
	await editor.getByRole('button', { name: 'Edit Layers', exact: true }).waitFor();
	await mouseDrag(
		editor.getByRole('button', { name: 'Move Red Clip', exact: true }),
		viewport.width / 32,
		0
	);
	await expectParam(block, 'position', ({ Vec2 }) => Math.abs(Vec2[0] - 50) < 1);
	await mouseDrag(
		editor.getByRole('button', { name: 'Resize Red Clip bottom right' }),
		viewport.width / 32,
		0
	);
	await expectParam(block, 'size', ({ Vec2 }) => Math.abs(Vec2[0] - 90) < 2);
	await mouseDrag(editor.getByRole('button', { name: 'Rotate Red Clip' }), viewport.width / 12, 0);
	await expectParam(block, 'rotation', ({ Float }) => Math.abs(Float) > 10);
	await intent({ kind: 'undo' });
	await expectParam(block, 'rotation', ({ Float }) => Math.abs(Float) < 0.001);
	assert.deepEqual(errors, []);
	console.log(
		'Sequence positioning defaults, layer and clip pixels, 2D move/resize/rotate, and undo passed.'
	);
} finally {
	await browser?.close();
	await host.close();
}
