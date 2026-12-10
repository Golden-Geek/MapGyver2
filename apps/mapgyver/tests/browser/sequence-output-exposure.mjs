import assert from 'node:assert/strict';
import { mkdtemp, readFile, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { chromium } from 'playwright-core';
import { openInitialScreenHeadless } from '../headless/initial-screen-host.mjs';
import { screenParameterControls } from './screen-parameters.mjs';
import { CHANNELS } from './channels-inspector.mjs';

const directory = await mkdtemp(path.resolve('target/sequence-output-exposure-'));
const host = await openInitialScreenHeadless(directory, { frontend: true });
let browser;
try {
	let token;
	async function post(route, data) {
		const response = await fetch(host.base + '/api/ui/' + route, {
			method: 'POST',
			headers: {
				'content-type': 'application/json',
				...(token && { authorization: 'Bearer ' + token })
			},
			body: JSON.stringify(data)
		});
		const result = await response.json();
		assert.ok(response.ok, JSON.stringify(result));
		return result;
	}
	token = (await post('session', {})).token;
	const intent = async (data, success = true) => {
		const ack = await post('intent', data);
		assert.equal(ack.success, success, JSON.stringify(ack));
		return ack.result?.value;
	};
	const edit = (payload, namespace = 'mapgyver.media') =>
		intent({ kind: 'invokeAppOperation', namespace, operation: 'edit', payload });
	const graph = async () => (await post('snapshot', { scope: 'wholeGraph' })).nodes;
	const children = (nodes, node) => nodes.filter((child) => node.children.includes(child.node_id));
	const slot = (nodes, parent, key) =>
		children(nodes, parent).find((child) => child.decl_id === key);
	const { reference: final } = await edit({
		kind: 'CreateMedia',
		media_kind: 'Sequence',
		label: 'Outputs'
	});
	const extent = { width: 160, height: 90 };
	await edit({
		kind: 'ConfigureMediaResolution',
		media: final.media,
		size: { kind: 'Fixed', extent }
	});
	const type = {
		group: 'golden.timeline.group',
		layer: 'mapgyver.sequence.media_layer',
		audio: 'mapgyver.sequence.audio_layer'
	};
	let nodes = await graph();
	const timeline = slot(
		nodes,
		nodes.find((node) => node.uuid === final.media),
		'timeline'
	);
	const add = async (parent, node_type) => {
		const before = new Set((await graph()).map((node) => node.uuid));
		await intent({ kind: 'createUserItem', parent: parent.node_id, node_type, initial_params: [] });
		const after = await graph();
		return after.find((node) => node.node_type === node_type && !before.has(node.uuid));
	};
	const group = await add(timeline, type.group);
	const groupSlots = async () => {
		const current = await graph();
		const node = current.find((item) => item.uuid === group.uuid);
		return (
			node &&
			children(current, node)
				.filter((child) => ['expose_channel', 'channel_output'].includes(child.decl_id))
				.map((child) => child.uuid)
		);
	};
	const originalSlots = await groupSlots();
	assert.equal(originalSlots.length, 2);
	await intent({ kind: 'undo' });
	assert.equal(await groupSlots(), undefined);
	await intent({ kind: 'redo' });
	assert.deepEqual(await groupSlots(), originalSlots);
	const nested = await add(group, type.group);
	const red = await add(nested, type.layer);
	const green = await add(group, type.layer);
	const blue = await add(timeline, type.layer);
	const audio = await add(group, type.audio);
	const channels = async (media = final.media) =>
		(await edit({ kind: 'InspectChannels', query: { media, start: 0, count: 32 } })).page.channels;
	const outputLabels = async () => (await channels()).map((channel) => channel.label);
	async function until(read, accepts) {
		const deadline = Date.now() + 5000;
		for (;;) {
			const current = await read();
			if (accepts(current)) return current;
			assert.ok(Date.now() < deadline, JSON.stringify(current));
			await delay(30);
		}
	}
	assert.deepEqual(await outputLabels(), ['Final']);
	assert.ok(!slot(await graph(), audio, 'expose_channel'));
	async function source(layer, name, rgba, position, size) {
		const { reference } = await edit({
			kind: 'CreateMedia',
			media_kind: 'SolidColor',
			label: name
		});
		await edit({ kind: 'ConfigureChannel', reference, source: { kind: 'SolidColor', rgba } });
		await edit({
			kind: 'DropSequenceSource',
			layer: layer.uuid,
			source: reference.channel,
			start_ms: 0,
			copy: false
		});
		if (position) {
			await edit({
				kind: 'SetSequencePositioning',
				media: final.media,
				item: layer.uuid,
				position,
				size,
				rotation: null
			});
		}
	}
	await source(red, 'Red', [1, 0, 0, 1], [0, 0], { width: 40, height: 90 });
	await source(green, 'Green', [0, 1, 0, 1], [120, 0], { width: 40, height: 90 });
	await source(blue, 'Blue', [0, 0, 1, 1]);
	const legacyProject = path.join(directory, 'Legacy.mapgyver');
	assert.ok((await post('project-save', { path: legacyProject })).ok);
	const legacy = JSON.parse(await readFile(legacyProject, 'utf8'));
	function stripOutputs(record) {
		if (!record.children) return;
		record.children = record.children.filter(
			(child) => !['expose_channel', 'channel_output'].includes(child.meta?.decl_id)
		);
		for (const child of record.children) stripOutputs(child);
	}
	stripOutputs(legacy.root);
	await writeFile(legacyProject, JSON.stringify(legacy));
	const { media: alias } = await edit({
		kind: 'CreateReference',
		target: final.media,
		label: 'Output reference'
	});

	browser = await chromium.launch();
	const page = await browser.newPage({ viewport: { width: 1600, height: 1000 } });
	page.setDefaultTimeout(10000);
	const errors = [];
	page.on('pageerror', (error) => errors.push(String(error)));
	await page.goto(host.base);
	const tab = (label) =>
		page.getByRole('tab').filter({ hasText: new RegExp('^' + label + '(?::|$)') });
	const selectMedia = async (label) => {
		await tab('Medias').click();
		await page
			.getByRole('region', { name: 'Medias', exact: true })
			.getByRole('button', { name: label, exact: true })
			.click();
	};
	const inspector = page.locator('.inspector[data-panel-id="inspector"]');
	const timelineRow = (node) => page.locator(`[data-sequence-layer-row="${node.uuid}"]`).first();
	await selectMedia('Outputs');
	await tab('Sequence Editor').click();
	for (const [node, label] of [
		[group, 'Visual group'],
		[red, 'Red layer']
	]) {
		const row = timelineRow(node);
		const name = row.getByRole('button', { name: node.meta.label, exact: true });
		await name.dblclick();
		const input = row.getByRole('textbox', { name: 'Layer name' });
		await input.fill(label);
		await input.press('Enter');
		await row.getByRole('button', { name: label, exact: true }).click();
		const current = await graph();
		const parameter = slot(
			current,
			current.find((item) => item.uuid === node.uuid),
			'expose_channel'
		);
		const exposed = inspector.locator(
			`.parameter-inspector[data-node-id="${parameter.node_id}"] input[type=checkbox]`
		);
		await exposed.waitFor();
		assert.equal(await exposed.isChecked(), false);
		await exposed.check();
		await until(outputLabels, (labels) => labels.includes(label));
	}
	assert.deepEqual(await outputLabels(), ['Final', 'Visual group', 'Red layer']);
	const [, groupOutput, redOutput] = (await channels()).map((channel) => channel.reference);
	await selectMedia('Outputs');
	const channelSection = inspector.locator(CHANNELS);
	await channelSection.getByText('Visual group', { exact: true }).waitFor();
	await channelSection.getByText('Red layer', { exact: true }).waitFor();

	await selectMedia('Output reference');
	const controls = screenParameterControls(page);
	await controls.reference('Channel', 'Visual group', 'Visual group');
	await until(
		() => channels(alias),
		(rows) => rows[0].definition.source.target?.channel === groupOutput.channel
	);
	nodes = await graph();
	const aliasNode = nodes.find((node) => node.uuid === alias);
	const params = slot(nodes, aliasNode, 'parameters');
	const picker = slot(nodes, params, 'parameters/channel').uuid;
	const pickPage = async (cursor, backwards) =>
		(
			await edit({
				kind: 'InspectTargetPicker',
				query: { parameter: picker, folder: null, cursor, backwards, limit: 1 }
			})
		).page;
	assert.equal((await pickPage(null, false)).after, final.channel);
	assert.equal((await pickPage(final.channel, false)).entries[0].id, groupOutput.channel);
	assert.equal((await pickPage(redOutput.channel, true)).entries[0].id, groupOutput.channel);
	assert.equal((await pickPage(null, true)).entries[0].id, redOutput.channel);

	await selectMedia('Outputs');
	await tab('Media Preview').click();
	const preview = '[data-panel-id="media-preview"] canvas[data-preview-state="available"]';
	async function pixels(selector, samples) {
		await page.waitForFunction(
			({ selector, samples }) => {
				const canvas = document.querySelector(selector);
				if (!canvas) return false;
				const context = canvas.getContext('2d');
				return samples.every(([x, rgb]) => {
					const pixel = context.getImageData(
						Math.floor(x * canvas.width),
						canvas.height >> 1,
						1,
						1
					).data;
					return rgb.every((value, i) => Math.abs(pixel[i] - value) < 16);
				});
			},
			{ selector, samples }
		);
	}
	const redPixel = [255, 0, 0],
		greenPixel = [0, 255, 0],
		bluePixel = [0, 0, 255],
		black = [0, 0, 0];
	const channelPicker = page.getByRole('combobox', { name: 'Preview channel' });
	for (const [output, colors] of [
		[final, [redPixel, bluePixel, greenPixel]],
		[groupOutput, [redPixel, black, greenPixel]],
		[redOutput, [redPixel, black, black]]
	]) {
		await channelPicker.selectOption(output.channel);
		await pixels(
			preview,
			[0.125, 0.5, 0.875].map((x, i) => [x, colors[i]])
		);
	}

	const screenEdit = (payload) => edit(payload, 'mapgyver.screens');
	const {
		snapshot: {
			screens: [screen]
		}
	} = await screenEdit({ kind: 'InspectManager' });
	const [surface] = screen.surfaces;
	await screenEdit({
		kind: 'ConfigureScreen',
		screen: screen.id,
		definition: {
			...screen.definition,
			enabled: true,
			target: { kind: 'Spout', sender: 'Sequence outputs ' + process.pid, extent }
		}
	});
	await screenEdit({
		kind: 'ConfigureSurface',
		reference: surface.reference,
		definition: { ...surface.definition, source: groupOutput, calibration: 'Off' }
	});
	await tab('Screens').click();
	await page
		.getByRole('region', { name: 'Screens', exact: true })
		.getByRole('button', { name: surface.label, exact: true })
		.click();
	await tab('Screen Warping').click();
	await pixels('[aria-label="Screen view"] canvas[data-preview-state="available"]', [
		[0.125, redPixel],
		[0.5, black],
		[0.875, greenPixel]
	]);

	nodes = await graph();
	const groupNode = nodes.find((node) => node.uuid === group.uuid);
	const toggle = slot(nodes, groupNode, 'expose_channel');
	const set = (value) =>
		intent({ kind: 'setParam', node: toggle.node_id, value: { Bool: value }, behaviour: 'Append' });
	await set(false);
	assert.deepEqual(await outputLabels(), ['Final', 'Red layer']);
	assert.deepEqual(
		(await channels(alias))[0].definition.source.target,
		groupOutput,
		'hiding retains the authored route'
	);
	await intent({ kind: 'undo' });
	assert.deepEqual((await channels())[1].reference, groupOutput);
	await intent({ kind: 'redo' });
	assert.deepEqual(await outputLabels(), ['Final', 'Red layer']);
	await intent({ kind: 'undo' });
	const project = path.join(directory, 'Outputs.mapgyver');
	assert.ok((await post('project-save', { path: project })).ok);
	await post('project-new', {});
	await post('project-load', { path: project });
	assert.deepEqual(
		(await channels()).map((channel) => channel.reference),
		[final, groupOutput, redOutput]
	);
	assert.deepEqual((await channels(alias))[0].definition.source.target, groupOutput);
	nodes = await graph();
	const savedGroup = nodes.find((node) => node.uuid === group.uuid);
	const savedTimeline = nodes.find((node) => node.uuid === timeline.uuid);
	await intent({
		kind: 'duplicateNode',
		source: savedGroup.node_id,
		new_parent: savedTimeline.node_id
	});
	const duplicated = await channels();
	assert.equal(duplicated.length, 5);
	assert.equal(new Set(duplicated.map((channel) => channel.reference.channel)).size, 5);
	await intent({ kind: 'undo' });
	assert.deepEqual(
		(await channels()).map((channel) => channel.reference),
		[final, groupOutput, redOutput]
	);
	await post('project-load', { path: legacyProject });
	assert.deepEqual(await outputLabels(), ['Final']);
	assert.equal((await groupSlots()).length, 2, 'older groups receive both slots after loading');
	assert.deepEqual(errors, []);
	console.log(
		'Sequence channel Inspector, picker paging, scoped preview and Screen pixels, undo/redo and project reload passed.'
	);
} finally {
	await browser?.close();
	await host.close();
}
