import assert from 'node:assert/strict';
import { readFile, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { openNativeEditor } from './native-editor.mjs';

const native = await openNativeEditor();
const { page } = native;
let token;

async function post(route, body) {
	const response = await fetch(native.base + route, {
		method: 'POST',
		headers: {
			'Content-Type': 'application/json',
			...(token ? { Authorization: `Bearer ${token}` } : {})
		},
		body: JSON.stringify(body),
		signal: AbortSignal.timeout(10000)
	});
	const data = await response.json();
	assert(response.ok, JSON.stringify(data));
	return data;
}
async function edit(namespace, payload) {
	const ack = await post('/api/ui/intent', {
		kind: 'invokeAppOperation',
		namespace: `mapgyver.${namespace}`,
		operation: 'edit',
		payload
	});
	assert(ack.success, JSON.stringify(ack));
	return ack.result.value;
}

const tab = (name) => page.getByRole('tab').filter({ hasText: new RegExp(`^${name}(?::|$)`) });
const rgb = (r, g, b, a = 1) => ({ r: r / 255, g: g / 255, b: b / 255, a });
const mediaColor = rgb(103, 197, 145);
const matrixColor = rgb(185, 165, 240);
const screenColor = rgb(119, 175, 233);
const appColor = rgb(234, 174, 105);
const audioColor = rgb(88, 199, 196);
const folderColor = rgb(147, 165, 187);
const customColor = { r: 0.75, g: 0.25, b: 0.5, a: 1 };
const mediaLabel = 'Palette Video';
const matrixLabel = 'Palette Matrix';

async function graph() {
	const { nodes } = await post('/api/ui/snapshot', { scope: 'wholeGraph' });
	const byId = new Map(nodes.map((node) => [node.node_id, node]));
	return {
		owner: (uuid) => nodes.find((node) => node.uuid === uuid),
		child: (node, declaration) =>
			node.children.map((id) => byId.get(id)).find((child) => child.decl_id === declaration)
	};
}
async function checkInspector(node, channels) {
	const section = page.locator(`.node-inspector[data-node-id="${node.node_id}"]`);
	await section.waitFor();
	const color = await section.evaluate((element) =>
		getComputedStyle(element).getPropertyValue('--container-color').replaceAll(' ', '')
	);
	assert.equal(color, `rgba(${channels})`);
}

try {
	token = (await post('/api/ui/session', {})).token;
	const create = async (label, media_kind) =>
		(await edit('media', { kind: 'CreateMedia', media_kind, label })).reference;
	const video = await create(mediaLabel, 'Video');
	const matrix = await create(matrixLabel, 'Matrix');
	const axis = (operation) =>
		edit('media', { kind: 'Matrix', media: matrix.media, edit: operation });
	const { snapshot } = await axis({ kind: 'Inspect' });
	const [column] = snapshot.columns;
	const layer = snapshot.items.find((item) => item.id.kind === 'Layer').id.id;
	const { cell } = await axis({ kind: 'EnsureCell', layer, column: column.id });
	const {
		items: [group]
	} = await axis({ kind: 'AddGroup', parent: null, label: 'Palette Layer Group' });
	const { group: columnGroup } = await axis({
		kind: 'AddColumnGroup',
		parent: null,
		label: 'Palette Column Group'
	});
	const { folder } = await edit('media', {
		kind: 'CreateFolder',
		parent: null,
		label: 'Palette Folder'
	});
	const { surface } = await edit('screens', { kind: 'CreateScreen', label: 'Palette Screen' });
	const { owner, child } = await graph();
	const parameters = (uuid) => child(owner(uuid), 'parameters');
	const matrixParameters = parameters(matrix.media);
	const app = child(owner(matrix.media), 'app_control');
	const expected = [
		[parameters(video.media), mediaColor],
		[parameters(video.channel), mediaColor],
		[matrixParameters, mediaColor],
		[parameters(layer), matrixColor],
		[parameters(column.id), matrixColor],
		[parameters(cell), matrixColor],
		[parameters(group.id), matrixColor],
		[parameters(columnGroup), matrixColor],
		[parameters(surface.screen), screenColor],
		[parameters(surface.surface), screenColor],
		[child(parameters(surface.surface), 'parameters/warp'), screenColor],
		[child(parameters(video.channel), 'parameters/video_audio'), audioColor],
		[child(parameters(video.channel), 'parameters/video_subtitles'), folderColor],
		[child(parameters(app.uuid), 'parameters/oscquery'), appColor],
		[owner(folder), folderColor]
	];
	for (const [node, color] of expected) {
		assert(node, 'the expected folder exists');
		assert.deepEqual(node.meta.presentation?.default_color, color, node.decl_id);
		assert.equal(node.meta.presentation?.color ?? null, null, 'the palette is not a custom color');
	}

	const selectMedia = async (label) => {
		await tab('Medias').click();
		await page
			.getByRole('region', { name: 'Medias', exact: true })
			.getByRole('button', { name: label, exact: true })
			.click();
	};
	await selectMedia(mediaLabel);
	await checkInspector(parameters(video.media), '103,197,145,1');
	await selectMedia(matrixLabel);
	await tab('Matrix').click();
	await page
		.locator(`[data-column-id="${column.id}"][role="columnheader"] .column-label button`)
		.click();
	await checkInspector(parameters(column.id), '185,165,240,1');
	const collapse = await post('/api/ui/intent', {
		kind: 'patchMeta',
		node: parameters(column.id).node_id,
		patch: { presentation: { default_color: matrixColor, collapsed: true } }
	});
	assert(collapse.success, JSON.stringify(collapse));

	const original = path.join(native.directory, 'palette.mapgyver');
	assert((await post('/api/ui/project-save', { path: original })).ok);
	const legacy = JSON.parse(await readFile(original, 'utf8'));
	function find(node, uuid) {
		if (node.uuid === uuid) return node;
		for (const child of node.children ?? []) {
			const match = find(child, uuid);
			if (match) return match;
		}
	}
	const legacyColumn = find(legacy.root, parameters(column.id).uuid);
	legacyColumn.meta.presentation = { collapsed: true };
	const legacyMediaFolder = find(legacy.root, folder);
	legacyMediaFolder.meta.presentation = { color: customColor, collapsed: true };
	const legacyPath = path.join(native.directory, 'legacy-palette.mapgyver');
	await writeFile(legacyPath, JSON.stringify(legacy));
	assert.equal((await post('/api/ui/project-load', { path: legacyPath })).path, legacyPath);
	const restored = await graph();
	const restoredColumn = restored.owner(legacyColumn.uuid).meta.presentation;
	assert.equal(restoredColumn.collapsed, true);
	assert.deepEqual(restoredColumn.default_color, matrixColor);
	assert.deepEqual(restored.owner(folder).meta.presentation.color, customColor);
	assert.deepEqual(restored.owner(folder).meta.presentation.default_color, folderColor);
	console.log(
		'Folder defaults render in the Inspector and survive legacy collapse and custom-color overrides'
	);
} finally {
	await native.close();
}
