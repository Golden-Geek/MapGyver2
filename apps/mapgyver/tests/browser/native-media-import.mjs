// Verify authoring gestures in the Windows app. Release builds use the Official catalog.
import assert from 'node:assert/strict';
import { mkdir, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openNativeEditor } from './native-editor.mjs';
import { SHADERTOY_FIXTURE, startShaderToyFixture } from './shadertoy-catalog-fixture.mjs';

const args = process.argv.slice(2);
const development = args.includes('--dev');
const official = args.includes('--official');
const directory = path.resolve(
	args.find((arg) => !arg.startsWith('--')) ?? '.work/native-media-import'
);
await mkdir(directory, { recursive: true });
const filename = 'Local fixture.GLSL';
const file = path.join(directory, filename);
await writeFile(file, 'void main() { fragColor = vec4(0.0, 0.8, 0.2, 1.0); }');
const catalog = official ? null : await startShaderToyFixture();
let native;
let vite;
let stage = 'startup';

try {
	native = await openNativeEditor({
		development,
		prepareFrontend: development
			? async (port, profile) => {
					const { createServer } = await import('vite');
					vite = await createServer({
						root: path.resolve('apps/mapgyver/ui'),
						cacheDir: path.join(profile, 'vite-cache'),
						define: { 'import.meta.env.VITE_GC_UI_BACKEND_PORT': JSON.stringify(String(port)) },
						server: { host: '127.0.0.1', port: 0 }
					});
					await vite.listen();
					return vite.resolvedUrls.local[0];
				}
			: undefined,
		windowState: {
			version: 1,
			outer_position: { x: 24, y: 24 },
			local_position: { x: 24, y: 24 },
			outer_size: { width: 1440, height: 900 },
			monitor: null,
			maximized: false
		},
		environment: catalog ? { MAPGYVER_AUTOMATION_SHADERTOY_PORT: String(catalog.port) } : undefined
	});
	const { page } = native;
	if (development) page.setDefaultTimeout(20000);
	const errors = [];
	page.on('pageerror', (error) => errors.push(String(error)));
	let token;
	async function post(route, body) {
		const response = await fetch(`${native.base}/api/ui/${route}`, {
			method: 'POST',
			headers: {
				'Content-Type': 'application/json',
				...(token && { Authorization: `Bearer ${token}` })
			},
			body: JSON.stringify(body),
			signal: AbortSignal.timeout(6000)
		});
		const value = await response.json();
		assert(response.ok, JSON.stringify(value));
		return value;
	}
	async function intent(body) {
		const ack = await post('intent', body);
		assert(ack.success, JSON.stringify(ack));
		return ack.result?.value;
	}
	const operation = (namespace, operation, payload) =>
		intent({ kind: 'invokeAppOperation', namespace: `mapgyver.${namespace}`, operation, payload });
	const media = (payload) => operation('media', 'edit', payload);
	const screen = (payload) => operation('screens', 'edit', payload);
	const recorder = () => operation('recorder', 'inspect', null);
	async function undo() {
		const redo = page.getByTitle('Ctrl/Cmd+Shift+Z or Ctrl+Y', { exact: true });
		await redo.and(page.locator(':disabled')).waitFor();
		await intent({ kind: 'undo' });
		await redo.and(page.locator(':enabled')).waitFor();
	}
	const graph = async () => (await post('snapshot', { scope: 'wholeGraph' })).nodes;
	const channelSource = async (reference) =>
		(await media({ kind: 'InspectChannel', reference })).snapshot?.definition.source;
	const manage = async (label) =>
		(await media({ kind: 'InspectManager' })).snapshot.media.find((item) => item.label === label);
	const tab = (name) => page.getByRole('tab').filter({ hasText: new RegExp(`^${name}(?::|$)`) });
	const dockGroup = (panel) =>
		panel.locator('xpath=ancestor::*[contains(@class,"dv-groupview")][1]');
	const section = (id) => page.locator(`section[data-panel-id="${id}"]`);
	const sourceRow = (label) =>
		section('media-manager').getByRole('button', { name: label, exact: true });
	const create = async (media_kind, label) =>
		(await media({ kind: 'CreateMedia', media_kind, label })).reference;
	async function wait(read, matches = Boolean) {
		const end = Date.now() + 7000;
		for (;;) {
			const value = await read();
			if (matches(value)) return value;
			assert(Date.now() < end, `${stage}: ${JSON.stringify(value)}`);
			await delay(60);
		}
	}
	function assertEmbedded(source) {
		assert.equal(source?.kind, 'Shader');
		assert.equal(source.input.kind, 'Embedded');
		assert(source.input.code.trim());
		if (!official) assert(source.input.code.includes('MapGyver Fixture'));
	}
	async function addFromItem(item, action, toolbar) {
		const visible = () =>
			action.evaluate((button) => button.checkVisibility({ opacityProperty: true }));
		await toolbar.hover();
		assert.equal(await visible(), false);
		await item.hover();
		assert.equal(await visible(), true);
		await action.click();
		await toolbar.hover();
		assert.equal(await visible(), false);
	}
	const inspectSelected = (id) => page.locator(`.inspector[data-inspected-uuid="${id}"]`).waitFor();

	token = (await post('session', {})).token;
	const project = path.join(directory, 'Import.mapgyver');
	assert((await post('project-save', { path: project })).ok);
	await post('project-load', { path: project });
	const library = page.getByRole('region', { name: 'Shader Library', exact: true });
	const title = official ? 'Signal Bars' : SHADERTOY_FIXTURE.title;
	stage = 'catalog grid and list buttons while Medias is hidden';
	await tab('File Explorer').click();
	await tab('Shader Library').click();
	if (await section('media-manager').isVisible()) await tab('Screens').click();
	await section('media-manager').waitFor({ state: 'hidden' });
	if (!official)
		await library
			.getByRole('combobox', { name: 'Shader library source' })
			.selectOption('shadertoy');
	await library.getByRole('searchbox').fill(official ? title : SHADERTOY_FIXTURE.query);
	const shaderCard = library.locator('li[draggable=true]').filter({ hasText: title });
	const shaderGrid = library.getByRole('button', { name: 'Shader catalog grid view' });
	await shaderCard.waitFor({ timeout: 20000 });
	for (const grid of [true, false]) {
		assert.equal(await shaderGrid.getAttribute('aria-pressed'), String(grid));
		await addFromItem(
			shaderCard,
			library.getByRole('button', { name: `Add ${title} to Medias` }),
			shaderGrid
		);
		const imported = await wait(() => manage(title));
		assertEmbedded(imported.channels[0].definition.source);
		await inspectSelected(imported.id);
		await undo();
		await wait(
			() => manage(title),
			(item) => item === undefined
		);
		await shaderGrid.click();
	}

	stage = 'File Explorer list and grid buttons';
	await tab('File Explorer').click();
	const explorer = section('file-explorer');
	for (const grid of [false, true]) {
		const toggle = explorer.getByRole('button', { name: 'Grid view', exact: true });
		assert.equal(await toggle.getAttribute('aria-pressed'), String(grid));
		await addFromItem(
			explorer.getByText(filename, { exact: true }),
			explorer.getByRole('button', { name: `Add ${filename} to Medias` }),
			toggle
		);
		const imported = await wait(() => manage('Local fixture'));
		const source = imported.channels[0].definition.source;
		assert.deepEqual(source.input, { kind: 'File', file: { kind: 'absolute', path: file } });
		await inspectSelected(imported.id);
		await undo();
		await wait(
			() => manage('Local fixture'),
			(item) => item === undefined
		);
		await toggle.click();
	}

	stage = 'Matrix cell drop';
	await tab('Medias').click();
	await tab('Shader Library').click();
	const matrix = await create('Matrix', 'Import Matrix');
	await sourceRow('Import Matrix').click();
	await tab('Matrix').click();
	const inspectMatrix = async () =>
		(await media({ kind: 'Matrix', media: matrix.media, edit: { kind: 'Inspect' } })).snapshot;
	const matrixBefore = await inspectMatrix();
	const layer = matrixBefore.items[0].id.id;
	const column = matrixBefore.columns[0].id;
	await shaderCard.dragTo(
		page.locator(`[data-cell-layer="${layer}"][data-cell-column="${column}"]`)
	);
	const cell = await wait(async () => (await inspectMatrix()).cells[0]);
	assertEmbedded(await channelSource(cell.definition.source));
	await undo();
	await wait(inspectMatrix, ({ cells }) => cells.length === 0);

	stage = 'Composition canvas drop';
	const composition = await create('Composition', 'Import Composition');
	await sourceRow('Import Composition').click();
	await tab('Composition').click();
	const inspectComposition = async () =>
		(await media({ kind: 'Composition', reference: composition, edit: { kind: 'Inspect' } }))
			.snapshot;
	await shaderCard.dragTo(page.locator('[data-composition-drop-target]'));
	const instance = await wait(async () => (await inspectComposition()).instances[0]);
	assert.equal(instance.definition.source.media, instance.reference.instance);
	assertEmbedded(await channelSource(instance.definition.source));
	await undo();
	await wait(inspectComposition, ({ instances }) => instances.length === 0);

	stage = 'Surface Source drop';
	const [screenNode] = (await screen({ kind: 'InspectManager' })).snapshot.screens;
	const [surface] = screenNode.surfaces;
	await tab('Screens').click();
	await section('screen-manager').getByRole('button', { name: surface.label, exact: true }).click();
	await tab('Surface Source').click();
	const inspectSurface = async () =>
		(await screen({ kind: 'InspectSurface', reference: surface.reference })).snapshot.definition;
	await shaderCard.dragTo(page.locator('[data-surface-source-drop-target]'));
	const assigned = await wait(
		async () => (await inspectSurface()).source,
		(source) => source && source.media !== surface.definition.source?.media
	);
	assertEmbedded(await channelSource(assigned));
	await undo();
	assert.deepEqual(
		await wait(inspectSurface, ({ source }) => source?.media === surface.definition.source?.media),
		surface.definition
	);
	assert.equal(await manage(title), undefined);

	stage = 'Sequence media layer drop';
	const sequence = await create('Sequence', 'Import Sequence');
	const nodes = await graph();
	const owner = nodes.find(({ uuid }) => uuid === sequence.media);
	const timeline = nodes.find(
		(node) => owner.children.includes(node.node_id) && node.decl_id === 'timeline'
	);
	await intent({
		kind: 'createUserItem',
		parent: timeline.node_id,
		node_type: 'mapgyver.sequence.media_layer'
	});
	await sourceRow('Import Sequence').click();
	await tab('Sequence Editor').click();
	const timelineDrop = page.locator(
		'[data-panel-id="timeline"] [data-sequence-layer-row] .source-drop-zone'
	);
	await shaderCard.dragTo(timelineDrop);
	const block = timelineDrop.locator('[data-sequence-block]');
	await block.waitFor();
	const blockUuid = await block.getAttribute('data-sequence-block');
	const withBlock = await graph();
	const blockNode = withBlock.find(({ uuid }) => uuid === blockUuid);
	const owned = withBlock.find(
		(node) => blockNode.children.includes(node.node_id) && node.node_type === 'mapgyver.media'
	);
	assert.equal(owned.meta.label, title);
	await undo();
	await block.waitFor({ state: 'detached' });

	stage = 'Recorder track drops from list and grid';
	const solid = await create('SolidColor', 'Record this source');
	await tab('Recorder').click();
	if (!(await section('media-manager').isVisible())) {
		const group = dockGroup(tab('Inspector'));
		const box = await group.boundingBox();
		assert(box);
		await tab('Recorder').dragTo(group, {
			targetPosition: { x: box.width / 2, y: box.height * 0.9 }
		});
		await tab('Medias').click();
	}
	const recordArea = section('recorder');
	await recordArea
		.getByRole('button', { name: 'Add video track', exact: true })
		.and(page.locator(':enabled'))
		.waitFor();
	const mediaGrid = section('media-manager').getByRole('button', {
		name: 'Grid view',
		exact: true
	});
	const before = (await recorder()).tracks;
	for (const grid of [false, true]) {
		assert.equal(await mediaGrid.getAttribute('aria-pressed'), String(grid));
		const dragFrom = grid
			? section('media-manager')
					.locator('.media-grid-card')
					.filter({ hasText: 'Record this source' })
					.locator('.cover')
			: sourceRow('Record this source');
		await dragFrom.dragTo(recordArea.locator('.track-content'), { force: grid });
		const tracks = await wait(
			async () => (await recorder()).tracks,
			(tracks) => tracks.length === before.length + 1
		);
		const nodes = await graph();
		const track = nodes.find(({ uuid }) => uuid === tracks.at(-1).id);
		const source = nodes.find(
			(node) => track.children.includes(node.node_id) && node.decl_id === 'source'
		);
		assert.equal(source.data.param.value.Reference.uuid, solid.media);
		await undo();
		assert.deepEqual(
			await wait(
				async () => (await recorder()).tracks,
				({ length }) => length === before.length
			),
			before
		);
		await mediaGrid.click();
	}
	assert.deepEqual(errors, []);
	console.log(
		'Catalog and File Explorer buttons, four shader destinations, Recorder list and grid drops, and Undo passed.'
	);
} catch (error) {
	throw new Error(`${stage}: ${error.message}\n${native?.log() ?? ''}`, { cause: error });
} finally {
	try {
		await native?.close();
	} finally {
		await catalog?.close();
		await vite?.close();
	}
}
