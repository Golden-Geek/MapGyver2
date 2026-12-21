// Package two unrelated triangle programs against an already-built Windows host.
import assert from 'node:assert/strict';
import { writeFile } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openInstalledMedia } from './installed-media.mjs';

const cases = [
	{ name: 'enamel', label: 'Enamel tiles', ids: ['beauty', 'distance'] },
	{ name: 'fold', label: 'Paper fold', ids: ['front', 'reverse'] }
];

const {
	native,
	root,
	proof,
	errors,
	session,
	post,
	intent,
	set,
	refresh,
	node,
	children,
	child,
	verifyHost
} = await openInstalledMedia(cases);
const { page, base } = native;
let token;
const project = path.join(root, 'Views.mapgyver');
let stage = 'start';
async function until(test) {
	const deadline = Date.now() + 8000;
	for (;;) {
		await refresh();
		if (test()) return;
		assert(Date.now() < deadline, 'Timed out during ' + stage);
		await delay(60);
	}
}

async function sample(reference, matches) {
	const deadline = Date.now() + 12000;
	let rgb;
	while (Date.now() < deadline) {
		const response = await fetch(base + '/api/ui/browser-preview', {
			method: 'POST',
			headers: { 'content-type': 'application/json', authorization: 'Bearer ' + token },
			body: JSON.stringify({
				source: JSON.stringify({ kind: 'Channel', reference }),
				quality: 'low',
				refresh: true
			}),
			signal: AbortSignal.timeout(6000)
		});
		assert(response.ok, 'Preview request failed ' + response.status);
		if (response.status === 200) {
			const bytes = Buffer.from(await response.arrayBuffer());
			rgb = await page.evaluate(async (data) => {
				const image = await createImageBitmap(
					new Blob([Uint8Array.from(atob(data), (c) => c.charCodeAt(0))], { type: 'image/jpeg' })
				);
				const canvas = document.createElement('canvas');
				const context = canvas.getContext('2d');
				context.drawImage(image, -Math.floor(image.width / 2), -Math.floor(image.height / 2));
				image.close();
				return [...context.getImageData(0, 0, 1, 1).data].slice(0, 3);
			}, bytes.toString('base64'));
			if (matches(rgb)) {
				await writeFile(path.join(root, stage + '.jpg'), bytes);
				proof.cases.push({ stage, rgb });
				return rgb;
			}
		}
		await delay(120);
	}
	throw Error('Incorrect center pixel ' + JSON.stringify(rgb));
}
const red = ([r, g, b]) => r > 160 && g < 45 && b < 45;
const green = ([r, g, b]) => r < 45 && g > 160 && b < 45;
const grey = (rgb) => Math.max(...rgb) - Math.min(...rgb) < 7;
const toggle = (id, enabled) =>
	intent({ kind: 'patchMeta', node: node(id).node_id, patch: { enabled } });
const views = [];
try {
	token = await session();
	for (const { name, label, ids } of cases) {
		stage = name + ' create';
		const { reference } = await intent({
			kind: 'invokeAppOperation',
			namespace: 'mapgyver.media',
			operation: 'edit',
			payload: {
				kind: 'CreateMediaByType',
				media_type: 'blueprint::extensions::studio.' + name + ':source',
				label
			}
		});
		const id = reference.media;
		await refresh();
		const outputs = children(child(node(id), 'channels'));
		assert.deepEqual(
			outputs.map((n) => n.decl_id),
			ids.map((k) => 'view/' + k)
		);
		assert.equal(outputs[0].uuid, reference.channel);
		for (const output of outputs) {
			assert.equal(output.meta.user_permissions?.can_remove_and_duplicate ?? false, false);
			assert.equal(output.meta.can_be_disabled, true);
		}
		assert.equal(outputs[1].meta.enabled, name === 'fold');
		views.push(outputs.map((n) => ({ media: id, channel: n.uuid })));
	}
	const [[color, depth], [front, back]] = views;
	stage = 'enable depth';
	await toggle(depth.channel, true);
	await until(() => node(depth.channel).meta.enabled);
	stage = 'depth first';
	const near = await sample(depth, (rgb) => grey(rgb) && rgb[0] > 35 && rgb[0] < 170);
	stage = 'color';
	await sample(color, red);
	const settings = child(child(node(color.media), 'parameters'), 'extension_settings');
	const tiles = child(settings, 'tiles');
	assert.equal(children(tiles).length, 1);
	stage = 'edit depth';
	await set(child(children(tiles)[0], 'z'), { Float: 0.72 });
	await sample(depth, (rgb) => grey(rgb) && rgb[0] > near[0] + 45);
	stage = 'edit paint';
	await set(child(children(tiles)[0], 'paint'), { Color: [0, 1, 0, 1] });
	await sample(color, green);
	stage = 'additional tile';
	await intent({
		kind: 'createUserItem',
		parent: tiles.node_id,
		node_type: 'golden.extension.row',
		initial_params: []
	});
	await sample(color, red);
	stage = 'undo row';
	await intent({ kind: 'undo' });
	await sample(color, green);
	stage = 'reverse ink';
	await sample(back, red);
	stage = 'front ink';
	await sample(front, green);
	stage = 'nested uniform';
	const paper = child(child(child(node(front.media), 'parameters'), 'extension_settings'), 'paper');
	await set(child(paper, 'ink'), { Color: [1, 0, 0, 1] });
	await sample(front, red);
	stage = 'undo uniform';
	await intent({ kind: 'undo' });
	await sample(front, green);
	stage = 'disable first channel';
	await toggle(front.channel, false);
	await until(() => !node(front.channel).meta.enabled);
	stage = 'save and reopen';
	assert((await post('project-save', { path: project })).ok);
	await post('project-new', {});
	await until(() => !node(color.media));
	assert.equal((await post('project-load', { path: project })).path, project);
	await until(() => node(color.media) && node(front.media));
	for (const outputs of views)
		for (const { channel } of outputs)
			assert.equal(node(channel).meta.user_permissions?.can_remove_and_duplicate ?? false, false);
	assert.equal(node(depth.channel).meta.enabled, true);
	assert.equal(node(front.channel).meta.enabled, false);
	stage = 'reopened back only';
	await sample(back, red);
	stage = 'reopened color';
	await sample(color, green);
	stage = 'reopened depth';
	await sample(depth, (rgb) => grey(rgb) && rgb[0] > near[0] + 45);
	await verifyHost();
	assert.deepEqual(errors, []);
	await writeFile(path.join(root, 'proof.json'), JSON.stringify(proof, null, 2) + '\n');
	console.log(JSON.stringify(proof));
} catch (error) {
	await page.screenshot({ path: path.join(root, 'failed.png') }).catch(() => {});
	await writeFile(
		path.join(root, 'failure.log'),
		stage + '\n' + native.log() + '\n' + errors.join('\n')
	);
	throw new Error(stage, { cause: error });
} finally {
	await native.close();
}
