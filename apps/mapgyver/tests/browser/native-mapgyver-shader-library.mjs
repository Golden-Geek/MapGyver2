import assert from 'node:assert/strict';
import { mkdir, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openNativeEditor } from './native-editor.mjs';
import { readSearchField, verifyShaderCatalogLayout } from './shader-catalog-layout.mjs';

const args = process.argv.slice(2);
const directory = path.resolve(
	args.find((arg) => !arg.startsWith('--')) ?? '.work/shader-library-test'
);
const catalogOnly = args.includes('--catalog-only');
await mkdir(directory, { recursive: true });
const native = await openNativeEditor({ appDataDirectory: path.join(directory, 'profile') });
const { page } = native;
const errors = [];
page.on('pageerror', (error) => errors.push(String(error)));
let token;

const request = (route, body) =>
	fetch(native.base + route, {
		method: 'POST',
		headers: {
			'Content-Type': 'application/json',
			...(token ? { Authorization: `Bearer ${token}` } : {})
		},
		body: JSON.stringify(body),
		signal: AbortSignal.timeout(6000)
	});

async function post(route, body) {
	const response = await request(route, body);
	const result = await response.json();
	assert(response.ok, JSON.stringify(result));
	return result;
}

async function intent(body) {
	const ack = await post('/api/ui/intent', body);
	assert(ack.success, JSON.stringify(ack));
	return ack.result?.value;
}

const edit = (payload) =>
	intent({ kind: 'invokeAppOperation', namespace: 'mapgyver.media', operation: 'edit', payload });
const importedMedia = async (label) =>
	(await edit({ kind: 'InspectManager' })).snapshot.media.find((media) => media.label === label);

async function wait(read, accept, label, timeout = 10000) {
	const deadline = performance.now() + timeout;
	for (;;) {
		const result = await read();
		if (accept(result)) return result;
		assert(performance.now() < deadline, `${label}: ${JSON.stringify(result)}\n${native.log()}`);
		await delay(60);
	}
}

async function sample(reference) {
	const response = await request('/api/ui/browser-preview', {
		source: JSON.stringify({ kind: 'Channel', reference }),
		quality: 'high',
		after: null
	});
	if (!response.ok) assert.fail(await response.text());
	if (response.status === 204) return null;
	const bytes = Buffer.from(await response.arrayBuffer()).toString('base64');
	return page.evaluate(async (jpeg) => {
		const image = await createImageBitmap(
			new Blob([Uint8Array.fromBase64(jpeg)], { type: 'image/jpeg' })
		);
		const canvas = new OffscreenCanvas(image.width, image.height);
		const context = canvas.getContext('2d');
		context.drawImage(image, 0, 0);
		image.close();
		return [0.2, 0.8].map((x) =>
			Array.from(
				context.getImageData(Math.floor(canvas.width * x), canvas.height >> 1, 1, 1).data
			).slice(0, 3)
		);
	}, bytes);
}

const red = (pixel) => pixel[0] > 220 && pixel[1] < 30;
const green = (pixel) => pixel[1] > 220 && pixel[0] < 30;
const cyan = (pixel) => pixel[0] < 30 && pixel[1] > 150 && pixel[2] > 150;

try {
	token = (await post('/api/ui/session', {})).token;
	const tab = (name) => page.getByRole('tab').filter({ hasText: new RegExp(`^${name}$`) });
	if ((await tab('Medias').getAttribute('aria-selected')) !== 'true') await tab('Medias').click();
	const mediaSearch = await readSearchField(
		page.locator('section[aria-label="Medias"]').getByPlaceholder('Search media…')
	);
	await tab('Shader Library').click();
	const library = page.locator('section[aria-label="Shader Library"]');
	const provider = library.getByRole('combobox', { name: 'Shader library source' });
	assert.equal(await provider.inputValue(), 'mapgyver');
	assert.equal(await provider.locator('option:checked').innerText(), 'Official');
	assert(!(await provider.locator('option').allTextContents()).includes('Local'));
	const grid = library.getByRole('button', { name: 'Shader catalog grid view' });
	assert.equal(await grid.getAttribute('aria-pressed'), 'true');
	const catalog = library.getByRole('list', { name: 'Official catalog' });
	await catalog.getByText('Signal Bars', { exact: true }).waitFor({ timeout: 20000 });
	const listed = await catalog.getByRole('listitem').count();
	assert(listed >= 18, `Expected the starter collection, saw ${listed}`);
	const hasFxChip = (label) =>
		catalog
			.locator('li[draggable]')
			.filter({ hasText: label })
			.getByText('fx', { exact: true })
			.count();
	assert.equal(await hasFxChip('Signal Bars'), 0);
	assert.equal(await hasFxChip('Flow Warp'), 1);
	const search = library.getByRole('searchbox', { name: 'Search Official shaders' });
	assert.deepEqual(await readSearchField(search), mediaSearch);
	await search.fill('luminance');
	await catalog.getByText('Luma Dissolve', { exact: true }).waitFor();
	assert((await catalog.getByRole('listitem').count()) < listed);
	await search.fill('no-matching-shader-93');
	await library.getByText('No shaders found', { exact: true }).waitFor();
	await search.clear();
	const refresh = library.getByRole('button', { name: 'Refresh Official catalog' });
	await refresh.click();
	await wait(() => refresh.isEnabled(), Boolean, 'Refresh completes');
	await wait(
		() => catalog.getByRole('listitem').count(),
		(count) => count === listed,
		'Refresh'
	);
	assert.equal(await grid.getAttribute('aria-pressed'), 'true');
	assert.equal(await hasFxChip('Signal Bars'), 0);
	assert.equal(await hasFxChip('Flow Warp'), 1);
	const signalBars = catalog.getByRole('listitem').filter({ hasText: 'Signal Bars' });
	const preview = signalBars.locator('img.catalog-thumbnail');
	const thumbnailSize = await wait(
		() => preview.evaluate((image) => image.complete && [image.naturalWidth, image.naturalHeight]),
		(size) => size?.[0] === 320 && size[1] === 180,
		'Decode the catalog-provided thumbnail'
	);
	const gridLayouts = await verifyShaderCatalogLayout(library);
	await grid.click();
	assert.equal(await grid.getAttribute('aria-pressed'), 'false');
	await wait(
		() => preview.evaluate((image) => image.naturalWidth > 0 && image.clientWidth),
		(width) => width > 0 && width < 60,
		'The same preview appears at a compact size in the list'
	);
	await grid.click();
	const { folder } = await edit({ kind: 'CreateFolder', parent: null, label: 'Online shaders' });
	const medias = page.getByRole('region', { name: 'Medias', exact: true });
	const target = medias.getByRole('button', { name: 'Online shaders', exact: true });
	const importShader = async (label, id) => {
		await search.fill(label);
		await catalog.getByRole('listitem').filter({ hasText: label }).locator('.cover').dragTo(target);
		const media = await wait(() => importedMedia(label), Boolean, `Import ${label}`);
		const channel = media.channels[0];
		const source = channel.definition.source;
		assert.equal(media.media_kind, 'Shader');
		assert.equal(source.input.kind, 'Embedded');
		assert.equal(source.format, 'ISF');
		assert(source.input.code.includes(`MapGyver2-Shader-Library/blob/main/shaders/${id}.fs`));
		assert.match(source.input.code, /Permission is hereby granted/);
		const { nodes } = await post('/api/ui/snapshot', { scope: 'wholeGraph' });
		const owner = nodes.find(({ uuid }) => uuid === channel.reference.media);
		assert(nodes.find(({ uuid }) => uuid === folder).children.includes(owner.node_id));
		return channel;
	};
	const bind = async (channel, textures) => {
		await edit({
			kind: 'ConfigureChannel',
			reference: channel.reference,
			source: { ...channel.definition.source, textures }
		});
	};
	const color = (reference, rgba) =>
		edit({ kind: 'ConfigureChannel', reference, source: { kind: 'SolidColor', rgba } });
	const createColor = async (label, rgba) => {
		const { reference } = await edit({ kind: 'CreateMedia', media_kind: 'SolidColor', label });
		await color(reference, rgba);
		return reference;
	};

	const bars = await importShader('Signal Bars', 'signal-bars');
	await intent({ kind: 'undo' });
	assert.equal(await importedMedia('Signal Bars'), undefined);
	await intent({ kind: 'redo' });
	assert.deepEqual((await importedMedia('Signal Bars')).channels[0], bars);
	const uniforms = await edit({ kind: 'InspectShaderUniforms', reference: bars.reference });
	assert.deepEqual(
		uniforms.rows.map(({ name }) => name),
		['level', 'rampHeight', 'stepped', 'pointerPosition']
	);
	const proof = { listed, thumbnailSize, gridLayouts };
	if (!catalogOnly) {
		proof.barsPixels = await wait(
			() => sample(bars.reference),
			(pixels) => pixels && cyan(pixels[0]),
			'Signal Bars output'
		);
	}

	const dissolve = await importShader('Luma Dissolve', 'luma-dissolve');
	const textureSlots = async () => {
		const { nodes } = await post('/api/ui/snapshot', { scope: 'wholeGraph' });
		const channel = nodes.find(({ uuid }) => uuid === dissolve.reference.channel);
		const child = (parent, decl) =>
			nodes.find(({ node_id, decl_id }) => parent.children.includes(node_id) && decl_id === decl);
		const textures = child(child(channel, 'parameters'), 'parameters/shader_textures');
		return [0, 1, 2, 3].map((slot) =>
			child(textures, `parameters/shader_textures/shader_texture_${slot}`)
		);
	};
	const namedSlots = await wait(
		textureSlots,
		(slots) =>
			slots.map(({ meta }) => meta.label).join('|') === 'Source A|Source B|Optional Mask|Texture 3',
		'Named ISF inputs'
	);
	proof.textureLabels = namedSlots.map(({ meta }) => meta.label);
	const first = await createColor('Dissolve red', [1, 0, 0, 1]);
	const second = await createColor('Dissolve green', [0, 1, 0, 1]);
	await bind(dissolve, [first.media, second.media, null, null]);
	const split = (pixels) => pixels && green(pixels[0]) && red(pixels[1]);
	if (!catalogOnly) {
		proof.dissolvePixels = await wait(
			() => sample(dissolve.reference),
			split,
			'Two input dissolve'
		);
	}
	const project = path.join(directory, 'Online shaders.mapgyver');
	assert((await post('/api/ui/project-save', { path: project })).ok);
	assert.equal((await post('/api/ui/project-load', { path: project })).path, project);
	const reopened = (await importedMedia('Luma Dissolve')).channels[0];
	assert.deepEqual(reopened.definition.source.textures, [first.media, second.media, null, null]);
	assert.equal(reopened.definition.source.input.code, dissolve.definition.source.input.code);
	await wait(
		textureSlots,
		(slots) =>
			slots.every(
				({ uuid, meta }, index) =>
					uuid === namedSlots[index].uuid && meta.label === namedSlots[index].meta.label
			),
		'Reopened texture labels retain their original parameter identities'
	);
	if (!catalogOnly) {
		await wait(() => sample(reopened.reference), split, 'Reopened dissolve');
		const mask = await createColor('Dissolve mask', [1, 1, 1, 1]);
		await bind(reopened, [first.media, second.media, mask.media, null]);
		proof.maskedDissolvePixels = await wait(
			() => sample(reopened.reference),
			(pixels) => pixels && pixels.every(red),
			'White mask holds source A'
		);
	}

	const echo = await importShader('Echo Trails', 'echo-trails');
	assert.match(echo.definition.source.input.code, /"PERSISTENT"\s*:\s*true/);
	if (!catalogOnly) {
		await bind(echo, [first.media, null, null, null]);
		await wait(
			() => sample(echo.reference),
			(pixels) => pixels && red(pixels[0]),
			'Echo with red input'
		);
		await color(first, [0, 0, 0, 1]);
		proof.trail = await wait(
			() => sample(echo.reference),
			(pixels) => pixels && pixels[0][0] > 45 && pixels[0][0] < 210,
			'Fading red history'
		);
		proof.faded = await wait(
			() => sample(echo.reference),
			(pixels) => pixels && pixels[0][0] < 17,
			'History fades'
		);
	}
	assert.deepEqual(errors, []);
	await writeFile(path.join(directory, 'proof.json'), JSON.stringify(proof, null, 2));
	console.log(
		`Verified ${listed} shaders, embedded import, Undo/Redo and reopened texture bindings.`
	);
	if (!catalogOnly)
		console.log('Verified rendered generator, three-input dissolve and persistent feedback.');
} finally {
	await native.close();
}
