import assert from 'node:assert/strict';
import { mkdtemp, rm } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { openInitialScreenHeadless } from '../headless/initial-screen-host.mjs';

const { chromium } = createRequire(import.meta.url)('playwright-core');
const directory = await mkdtemp(path.join(tmpdir(), 'mapgyver-first-media-'));
let host, browser, token;

async function post(route, body) {
	const response = await fetch(host.base + '/api/ui/' + route, {
		method: 'POST',
		headers: {
			'Content-Type': 'application/json',
			...(token ? { Authorization: `Bearer ${token}` } : {})
		},
		body: JSON.stringify(body),
		signal: AbortSignal.timeout(7000)
	});
	const result = await response.json();
	assert(response.ok, JSON.stringify(result));
	return result;
}

async function intent(value) {
	const ack = await post('intent', value);
	assert(ack.success, JSON.stringify(ack));
	return ack.result?.value;
}

const edit = (domain, payload) =>
	intent({
		kind: 'invokeAppOperation',
		namespace: `mapgyver.${domain}`,
		operation: 'edit',
		payload
	});
const media = (payload) => edit('media', payload);
const screens = (payload) => edit('screens', payload);
const inspect = async () => (await screens({ kind: 'InspectManager' })).snapshot.screens;
const history = async () => (await post('snapshot', { scope: 'wholeGraph' })).history.undo_len;
const solid = { kind: 'CreateMedia', media_kind: 'SolidColor' };

async function freshScreen() {
	assert.equal((await post('project-new', {})).ok, true);
	const all = await inspect();
	assert.equal(all.length, 1);
	assert.equal(all[0].surfaces[0].definition.source, null);
	return all[0];
}

try {
	host = await openInitialScreenHeadless(directory, { frontend: true });
	token = (await post('session', {})).token;
	const initial = await freshScreen();
	assert.equal(await history(), 0);
	browser = await chromium.launch({ headless: true });
	const page = await browser.newPage({ viewport: { width: 1440, height: 1000 } });
	await page.goto(host.base);
	await page
		.getByRole('tab')
		.filter({ hasText: /^Medias$/ })
		.click();
	const manager = page.getByRole('region', { name: 'Medias', exact: true });
	await manager.getByRole('button', { name: 'Add child item', exact: true }).click();
	await page.getByRole('menuitem', { name: 'Generators', exact: true }).hover();
	await page.getByRole('menuitem', { name: 'Solid Color', exact: true }).click();
	await manager.getByRole('button', { name: 'Solid Color', exact: true }).waitFor();

	const original = initial.surfaces[0];
	const [created] = (await media({ kind: 'InspectManager' })).snapshot.media;
	const source = created.channels[0].reference;
	const surface = async () => (await inspect())[0].surfaces[0];
	assert.deepEqual((await surface()).reference, original.reference);
	assert.deepEqual((await surface()).definition, { ...original.definition, source });
	assert.equal(await history(), 1);
	await intent({ kind: 'undo' });
	assert.equal((await media({ kind: 'InspectManager' })).snapshot.media.length, 0);
	assert.deepEqual((await surface()).definition, original.definition);
	await intent({ kind: 'redo' });
	assert.deepEqual((await surface()).definition.source, source);
	await media(solid);
	assert.deepEqual(
		(await surface()).definition.source,
		source,
		'Later media must not reassign the Surface'
	);

	const { folder: savedFolder } = await media({ kind: 'CreateFolder', label: 'Media menu folder' });
	const file = path.join(directory, 'first-media.mapgyver');
	assert.equal((await post('project-save', { path: file })).ok, true);
	const beforeLoad = await post('snapshot', { scope: 'wholeGraph' });
	await post('project-load', { path: file });
	assert.notEqual(
		(await post('snapshot', { scope: 'wholeGraph' })).project_generation,
		beforeLoad.project_generation
	);
	assert.deepEqual((await surface()).definition.source, source);

	const folderRow = (name) => manager.getByRole('button', { name, exact: true });
	const menuItem = (name) => page.getByRole('menuitem', { name, exact: true });
	await folderRow('Media menu folder').click({ button: 'right' });
	await menuItem('Add').hover();
	await menuItem('Generators').hover();
	const newSolid = menuItem('Solid Color');
	await newSolid.waitFor();
	const loadedGraph = (await post('snapshot', { scope: 'wholeGraph' })).nodes;
	const loadedFolder = loadedGraph.find((node) => node.uuid === savedFolder);
	assert(loadedFolder);
	await intent({
		kind: 'patchMeta',
		node: loadedFolder.node_id,
		patch: { label: 'Renamed menu folder' }
	});
	await folderRow('Renamed menu folder').waitFor();
	assert.equal(await menuItem('Add').getAttribute('aria-expanded'), 'true');
	assert.equal(await menuItem('Generators').getAttribute('aria-expanded'), 'true');
	await newSolid.click();
	await manager
		.locator(`.outliner-item-content[data-node-id="${loadedFolder.node_id}"].has-arrow`)
		.waitFor();
	const updatedGraph = (await post('snapshot', { scope: 'wholeGraph' })).nodes;
	const folderChildren = updatedGraph.find((node) => node.uuid === savedFolder).children;
	assert.deepEqual(
		updatedGraph
			.filter((node) => folderChildren.includes(node.node_id))
			.map((node) => node.node_type),
		['mapgyver.media']
	);

	await screens({
		kind: 'ConfigureSurface',
		reference: original.reference,
		definition: original.definition
	});
	await media(solid);
	assert.equal(
		(await surface()).definition.source,
		null,
		'Later media must not refill a cleared Surface'
	);
	const { reference: variant } = await media({ kind: 'AddChannel', media: created.id });
	await media({ kind: 'ReorderChannel', reference: variant, after: null });
	const graph = (await post('snapshot', { scope: 'wholeGraph' })).nodes;
	const child = (parent, decl) =>
		graph.find((node) => parent.children.includes(node.node_id) && node.decl_id === decl);
	const surfaceNode = graph.find((node) => node.uuid === original.reference.surface);
	const target = child(child(surfaceNode, 'parameters'), 'parameters/source_media');
	await intent({
		kind: 'setParam',
		node: target.node_id,
		value: { Reference: { uuid: created.id } },
		behaviour: 'Append'
	});
	assert.deepEqual((await surface()).definition.source, variant);
	await intent({ kind: 'undo' });
	assert.equal((await surface()).definition.source, null);

	await freshScreen();
	await screens({ kind: 'CreateScreen' });
	const { folder } = await media({ kind: 'CreateFolder' });
	const { reference } = await media({ ...solid, kind: 'CreateMediaInFolder', folder });
	assert.deepEqual(
		(await inspect()).map((screen) => screen.surfaces[0].definition.source),
		[reference, null]
	);
	await media({ kind: 'RemoveMedia', media: reference.media });
	await media(solid);
	assert.deepEqual(
		(await surface()).definition.source,
		reference,
		'An authored missing source must stay pinned'
	);

	const empty = await freshScreen();
	await screens({ kind: 'RemoveSurface', reference: empty.surfaces[0].reference });
	const { reference: first } = await media(solid);
	assert.deepEqual((await surface()).definition.source, first);
	await intent({ kind: 'undo' });
	assert.equal((await inspect())[0].surfaces.length, 0);

	await freshScreen();
	const { media: alias } = await media({ kind: 'CreateReference' });
	const [referenceMedia] = (await media({ kind: 'InspectManager' })).snapshot.media;
	assert.equal(referenceMedia.id, alias);
	assert.deepEqual((await surface()).definition.source, referenceMedia.channels[0].reference);

	const last = await freshScreen();
	await screens({ kind: 'RemoveScreen', screen: last.id });
	await media(solid);
	assert.deepEqual(await inspect(), [], 'Creating media must not create a Screen');
	console.log(
		'First media routes to the existing Screen, and the folder context menu stays open through a live update after reload.'
	);
} finally {
	try {
		await browser?.close();
		await host?.close();
	} finally {
		await rm(directory, { recursive: true, force: true });
	}
}
