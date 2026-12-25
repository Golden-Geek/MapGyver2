import assert from 'node:assert/strict';
import { writeFile } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { picture } from './gesture-mixed-sources.mjs';
import { openInstalledMedia } from './installed-media.mjs';

const { native, root, proof, errors, session, post, intent, set, refresh, node, child, children, verifyHost } =
	await openInstalledMedia([{ name: 'image-window' }, { name: 'image-mixer' }], {
		archiveDirectory: process.argv[3]
	});
const { page, base } = native;
const edit = (payload) =>
	intent({ kind: 'invokeAppOperation', namespace: 'mapgyver.media', operation: 'edit', payload });
const zero = '00000000-0000-0000-0000-000000000000';
let stage = 'create media';
try {
	const token = await session();
	const project = path.join(root, 'Raster Images.mapgyver');
	assert((await post('project-save', { path: project })).ok);
	const create = async (name) =>
		(await edit({ kind: 'CreateMediaByType', media_type: `blueprint::extensions::studio.${name}:source` })).reference;
	const window = await create('image-window');
	const mixer = await create('image-mixer');
	const red = (await edit({ kind: 'CreateMedia', media_kind: 'Picture', label: 'Red picture' })).reference;
	const image = path.join(root, 'red.png');
	await picture(image, [255, 0, 0]);
	await edit({ kind: 'ImportPicture', target: red, locator: { kind: 'project_relative', path: 'red.png' } });
	const blue = (await edit({ kind: 'CreateMedia', media_kind: 'SolidColor', label: 'Blue layer' })).reference;
	await edit({ kind: 'ConfigureChannel', reference: blue, source: { kind: 'SolidColor', rgba: [0, 0, 1, 1] } });

	await refresh();
	const view = (media, id) => ({
		media,
		channel: children(child(node(media), 'channels')).find((channel) => channel.decl_id === 'view/' + id).uuid
	});
	const param = (media, id) =>
		child(child(child(node(media), 'parameters'), 'extension_settings'), id);
	const reference = (media, id, uuid) => set(param(media, id), { Reference: { uuid } });
	const color = view(window.media, 'color');
	const under = view(mixer.media, 'base');
	const mixed = view(mixer.media, 'mix');
	const closeTo = (actual, expected) => actual.every((value, i) => Math.abs(value - expected[i]) < 22);
	const decode = (data) => page.evaluate(async (data) => {
		const image = await createImageBitmap(new Blob([
			Uint8Array.from(atob(data), (c) => c.charCodeAt(0))
		], { type: 'image/jpeg' }));
		const canvas = document.createElement('canvas');
		const context = canvas.getContext('2d');
		context.drawImage(image, -Math.floor(image.width / 2), -Math.floor(image.height / 2));
		const extent = { width: image.width, height: image.height };
		image.close();
		return { extent, rgb: [...context.getImageData(0, 0, 1, 1).data].slice(0, 3) };
	}, data);
	const spatial = (media) => intent({
		kind: 'invokeAppOperation',
		namespace: 'mapgyver.media',
		operation: 'spatialScene',
		payload: { media: node(media).node_id }
	});
	async function freeze(label, media, expected, dimensions) {
		stage = label;
		const prior = await spatial(media);
		const result = await page.evaluate((request) =>
			window.__TAURI_INTERNALS__.invoke('plugin:mapgyver-media-preview|freeze_frame', { request }),
			{ id: crypto.randomUUID(), media, guard: prior.guard }
		);
		assert.equal(result.reviewView, prior.reviewView);
		assert.deepEqual(result.guides.items, []);
		const { extent, rgb } = await decode(result.image);
		assert(closeTo(rgb, expected), `Expected ${expected}, received ${rgb}`);
		if (dimensions) assert.deepEqual(extent, dimensions);
		const next = await spatial(media);
		assert.deepEqual(next.extent, prior.extent);
		assert.deepEqual(next.guard, prior.guard);
		proof.cases.push({ label, rgb, extent });
	}

	async function sample(label, reference, expected) {
		stage = label;
		const deadline = Date.now() + 12000;
		let rgb;
		do {
			const response = await fetch(base + '/api/ui/browser-preview', {
				method: 'POST',
				headers: { 'content-type': 'application/json', authorization: 'Bearer ' + token },
				body: JSON.stringify({ source: JSON.stringify({ kind: 'Channel', reference }), quality: 'low', refresh: true }),
				signal: AbortSignal.timeout(6000)
			});
			assert(response.ok, 'Preview request failed ' + response.status);
			if (response.status === 200) {
				const bytes = Buffer.from(await response.arrayBuffer());
				({ rgb } = await decode(bytes.toString('base64')));
				if (closeTo(rgb, expected)) {
					proof.cases.push({ label, rgb });
					return;
				}
			}
			await delay(120);
		} while (Date.now() < deadline);
		assert.fail(`Expected ${expected}, received ${rgb}`);
	}

	const crimson = [255, 0, 0], violet = [188, 0, 188], missing = [255, 0, 255];
	assert.equal(param(window.media, 'shift').data.param.value.Bool, false);
	assert.equal(param(mixer.media, 'mix').data.param.value.Bool, true);
	await sample('unset image has zero coverage', color, missing);
	await freeze('freeze an unset image', window.media, missing);
	await reference(window.media, 'picture', red.media);
	await reference(mixer.media, 'under', color.channel);
	await reference(mixer.media, 'over', blue.channel);
	await edit({ kind: 'ConfigureMediaResolution', media: window.media, size: {
		kind: 'Fixed', extent: { width: 1403, height: 789 }
	} });
	await freeze('freeze a cold project-relative Picture', window.media, crimson, { width: 1024, height: 576 });
	await freeze('freeze a resolved view with two media producers', mixer.media, violet);
	await set(param(window.media, 'mode'), { Enum: 'matte' });
	await sample('enum shader lane selects the matte', color, [0, 255, 0]);
	await freeze('freeze uses the selected enum shader lane', window.media, [0, 255, 0]);
	await set(param(window.media, 'matte'), { Color: [0, 0, 1, 1] });
	await sample('compatible color setting supplies an optional uniform', color, [0, 0, 255]);
	await freeze('freeze captures the edited optional uniform', window.media, [0, 0, 255]);
	await set(param(window.media, 'mode'), { Enum: 'image' });
	await sample('Picture through a Media Reference', color, crimson);
	await set(param(window.media, 'shift'), { Bool: true });
	await sample('compatible switch enables an independent color resolve', color, [0, 0, 255]);
	await freeze('freeze the independent color resolve', window.media, [0, 0, 255]);
	await set(param(window.media, 'shift'), { Bool: false });
	await freeze('freeze the independent color resolve bypass', window.media, crimson);
	await sample('direct view uses the first image', under, crimson);
	await sample('two independent images in the resolve', mixed, violet);
	await set(param(mixer.media, 'mix'), { Bool: false });
	await sample('optional resolve can be bypassed', mixed, crimson);
	await freeze('freeze with the resolve bypassed', mixer.media, crimson);
	await set(param(mixer.media, 'mix'), { Bool: true });

	stage = 'disable and restore the second producer';
	const toggle = (id, enabled) => intent({ kind: 'patchMeta', node: node(id).node_id, patch: { enabled } });
	await toggle(blue.channel, false);
	await sample('disabled image has zero coverage', mixed, crimson);
	await freeze('freeze with a disabled image input', mixer.media, crimson);
	await sample('other package keeps its image', color, crimson);
	await toggle(blue.channel, true);
	await sample('re-enabled image is sampled again', mixed, violet);

	await reference(window.media, 'picture', color.channel);
	await sample('self-reference is fenced', color, [0, 0, 0]);
	await reference(window.media, 'picture', zero);
	await sample('clearing the cycle restores the missing image behavior', color, missing);
	await reference(window.media, 'picture', red.channel);
	stage = 'save and reopen';
	assert((await post('project-save', { path: project })).ok);
	await post('project-new', {});
	assert.equal((await post('project-load', { path: project })).path, project);
	await refresh();
	assert.equal(param(window.media, 'picture').data.param.value.Reference.uuid, red.channel);
	await sample('saved Channel Reference is restored', color, crimson);
	await sample('restored mixed output', mixed, violet);
	await freeze('freeze the reopened mixed output', mixer.media, violet);
	assert.deepEqual(errors, []);
	await verifyHost();
	await writeFile(path.join(root, 'proof.json'), JSON.stringify(proof, null, 2) + '\n');
	console.log(JSON.stringify(proof));
} catch (error) {
	await writeFile(path.join(root, 'failure.log'), stage + '\n' + native.log() + '\n' + errors.join('\n'));
	throw new Error(stage, { cause: error });
} finally {
	await native.close();
}
