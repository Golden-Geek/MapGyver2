import assert from 'node:assert/strict';
import { writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openInstalledMedia } from './installed-media.mjs';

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
	child,
	children,
	verifyHost
} = await openInstalledMedia([{ name: 'palette-tool' }, { name: 'exposure-tool' }], {
	archiveDirectory: process.argv[3]
});
const { page, base } = native;
let stage = 'create';

async function until(test) {
	const deadline = Date.now() + 10000;
	do {
		await refresh();
		if (test()) return;
		await delay(80);
	} while (Date.now() < deadline);
	assert.fail('Timed out during ' + stage);
}

async function create(source, label) {
	const { reference } = await intent({
		kind: 'invokeAppOperation',
		namespace: 'mapgyver.media',
		operation: 'edit',
		payload: { kind: 'CreateMediaByType', media_type: 'blueprint::extensions::' + source, label }
	});
	await refresh();
	return reference;
}

const settings = (reference) =>
	child(child(node(reference.media), 'parameters'), 'extension_settings');
const value = (parameter) => parameter.data.param.value;
const binding = (parameter) => child(parameter, 'reference')?.data.param.value.Reference.uuid;

async function add(parent, nodeType, label) {
	await intent({
		kind: 'createUserItem',
		parent: parent.node_id,
		node_type: nodeType,
		label,
		initial_params: []
	});
	await refresh();
	const item = children(node(parent.uuid)).find(
		(candidate) => !parent.children?.includes(candidate.node_id)
	);
	assert(item, label);
	return item;
}

async function open(reference, editor, action) {
	await page.locator('.gc-dv-tab[data-content-panel-id="media-manager"]').click();
	const row = page
		.locator(
			'section[data-panel-id="media-manager"] [data-tree-node-id="' +
				node(reference.media).node_id +
				'"]'
		)
		.first();
	await row.getByRole('button', { name: 'Open ' + editor, exact: true }).click();
	const trigger = page.getByRole('button', { name: action, exact: true });
	await trigger.click();
	const review = page.getByRole('dialog', { name: action });
	await review.getByRole('button', { name: 'Apply changes' }).waitFor();
	return { trigger, review };
}

async function preview(reference, token, matches) {
	const deadline = Date.now() + 12000;
	let rgb;
	do {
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
				const context = document.createElement('canvas').getContext('2d');
				context.drawImage(image, -Math.floor(image.width / 2), -Math.floor(image.height / 2));
				image.close();
				return [...context.getImageData(0, 0, 1, 1).data].slice(0, 3);
			}, bytes.toString('base64'));
			if (matches(rgb)) {
				await writeFile(join(root, stage + '.jpg'), bytes);
				proof.cases.push({ stage, rgb });
				return;
			}
		}
		await delay(120);
	} while (Date.now() < deadline);
	assert.fail('Unexpected center pixel ' + JSON.stringify(rgb));
}

try {
	const token = await session();
	const palette = await create('studio.palette-tool:palette', 'Palette');
	const exposure = await create('studio.exposure-tool:source', 'Exposure');
	const sequence = child(node(exposure.media), 'timeline');
	const layer = await add(sequence, 'golden.timeline.clips', 'Exposures');
	const clip = await add(layer, 'golden.timeline.clip', 'Shot');
	const color = () => child(settings(palette), 'color');
	const swatch = () => child(settings(palette), 'swatch');
	const level = () => child(settings(exposure), 'exposure');
	const knobs = () => children(child(child(node(clip.uuid), 'extension_settings'), 'knobs'));
	const gain = () => knobs()[0] && child(knobs()[0], 'gain');

	stage = 'review a binding between equal colors';
	const pane = await open(palette, 'Palette Editor', 'Link swatch');
	const colors = pane.review.getByRole('list', { name: 'Parameter bindings' });
	await colors.getByText(/Color ↔ .*Swatch/).waitFor();
	await refresh();
	assert.equal(binding(swatch()), undefined);
	assert.deepEqual(value(swatch()), value(color()));
	await pane.review.screenshot({ path: join(root, 'color-review.png') });
	await pane.review.getByRole('button', { name: 'Discard' }).click();
	await pane.review.waitFor({ state: 'hidden' });
	await refresh();
	assert.equal(binding(swatch()), undefined);
	await pane.trigger.click();
	await pane.review.getByRole('button', { name: 'Apply changes' }).click();
	await until(() => binding(swatch()) === color().uuid);
	proof.cases.push(stage);

	stage = 'color edit reaches the renderer';
	await set(swatch(), { Color: [0, 1, 0, 1] });
	await until(() => value(color()).Color[1] === 1);
	await preview(palette, token, ([r, g, b]) => r < 35 && g > 200 && b < 35);

	stage = 'review a new typed exposure knob';
	const knob = await open(exposure, 'Exposure Controls', 'Add linked exposure knob');
	const links = knob.review.getByRole('list', { name: 'Parameter bindings' });
	await links.getByText(/Exposure ↔ .*Exposure knob \/ Gain/).waitFor();
	await refresh();
	assert.equal(knobs().length, 0);
	await knob.review.getByRole('button', { name: 'Apply changes' }).click();
	await until(() => knobs().length === 1 && binding(gain()) === level().uuid);
	assert.deepEqual(value(gain()), { Float: 0.25 });
	const ids = {
		level: level().uuid,
		gain: gain().uuid,
		color: color().uuid,
		swatch: swatch().uuid
	};
	await intent({ kind: 'undo' });
	await until(() => knobs().length === 0);
	assert.deepEqual(value(color()), { Color: [0, 1, 0, 1] });
	await intent({ kind: 'redo' });
	await until(() => gain()?.uuid === ids.gain && binding(gain()) === ids.level);
	proof.cases.push(stage);

	stage = 'exposure edit reaches the renderer';
	await set(gain(), { Float: 1 });
	await until(() => value(level()).Float === 1);
	await preview(exposure, token, (rgb) => rgb.every((component) => component > 235));

	stage = 'both bindings survive project reload and edit in the reverse direction';
	const path = join(root, 'Bindings.mapgyver');
	assert((await post('project-save', { path })).ok);
	await post('project-new', {});
	await until(() => !node(palette.media) && !node(exposure.media));
	assert.equal((await post('project-load', { path })).path, path);
	await until(() => node(ids.gain) && node(ids.swatch));
	assert.equal(binding(gain()), ids.level);
	assert.equal(binding(swatch()), ids.color);
	await set(level(), { Float: 0.5 });
	await set(color(), { Color: [0, 0, 1, 1] });
	await until(() => value(gain()).Float === 0.5 && value(swatch()).Color[2] === 1);
	proof.cases.push(stage);
	await verifyHost();
	assert.deepEqual(errors, []);
	await writeFile(join(root, 'proof.json'), JSON.stringify(proof, null, 2) + '\n');
	console.log(JSON.stringify(proof));
} catch (error) {
	await page.screenshot({ path: join(root, 'failed.png') }).catch(() => {});
	await writeFile(
		join(root, 'failure.log'),
		stage + '\n' + errors.join('\n') + '\n' + native.log()
	);
	throw Error(stage, { cause: error });
} finally {
	await native.close();
}
