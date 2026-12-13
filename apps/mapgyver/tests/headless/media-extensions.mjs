import assert from 'node:assert/strict';
import { mkdir, mkdtemp, readFile, writeFile } from 'node:fs/promises';
import { createRequire, stripTypeScriptTypes } from 'node:module';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { openInitialScreenHeadless } from './initial-screen-host.mjs';
import { observeRejectedRequests } from '../browser/intent-observer.mjs';
import { mediaExtensionSettings } from '../browser/media-extension-host.mjs';

const directory = await mkdtemp(path.join(tmpdir(), 'mapgyver-media-extensions-'));
const profile = path.join(directory, 'installed');
const packageId = 'test.color';
const packageDirectory = path.join(profile, 'data', 'MapGyver', 'extensions', packageId);
const saved = path.join(directory, 'color.mapgyver');
const type = `mapgyver.media.extension:${packageId}:color`;
const fixtureColor = [0.25, 0.5, 0.75, 1];
const editedColor = [0.75, 0.25, 0.5, 1];
const strokePoints = [
	[0.25, 0.5, 1],
	[0.5, 0.6, 0.4]
];

await mkdir(packageDirectory, { recursive: true });
await writeFile(
	path.join(packageDirectory, 'editor.html'),
	'<!doctype html><title>Color editor</title><output></output><button disabled>Change Color</button><script type="module" src="editor.js"></script>'
);
const publicBridge = new URL(
	'../../../../golden/packages/golden-ui/extensions/panel.ts',
	import.meta.url
);
await writeFile(
	path.join(packageDirectory, 'bridge.js'),
	stripTypeScriptTypes(await readFile(publicBridge, 'utf8'))
);
await writeFile(
	path.join(packageDirectory, 'editor.js'),
	[
		"import { connectExtensionPanel } from './bridge.js';",
		'const bridge = connectExtensionPanel();',
		"const output = document.querySelector('output');",
		"const button = document.querySelector('button');",
		"bridge.observeTarget((target) => { output.textContent = target?.uuid ?? ''; button.disabled = !target; });",
		"button.onclick = () => bridge.edit(output.textContent, [{ path: 'look/rgba', value: { kind: 'color', value: [0.75, 0.25, 0.5, 1] } }]);"
	].join('\n')
);
await writeFile(
	path.join(packageDirectory, 'extension.json'),
	JSON.stringify({
		manifestVersion: 1,
		id: packageId,
		name: 'Color Fixture',
		version: '1.0.0',
		requires: {
			'golden.extensions': 1,
			'golden.extensions.panels': 1,
			'golden.extensions.records': 1,
			'mapgyver.media': 1
		},
		panels: [{ id: 'editor', label: 'Color Editor', entry: 'editor.html', nodes: ['settings'] }],
		nodes: [
			{
				id: 'settings',
				label: 'Color Settings',
				schemaVersion: 1,
				fields: [
					{
						kind: 'folder',
						id: 'look',
						label: 'Look',
						fields: [
							{ kind: 'parameter', id: 'rgba', label: 'Color', default: { Color: fixtureColor } }
						]
					},
					{
						kind: 'collection',
						id: 'strokes',
						label: 'Strokes',
						rowLabel: 'Stroke',
						maxRows: 16,
						fields: [
							{ kind: 'parameter', id: 'radius', label: 'Radius', default: { Float: 0.02 } },
							{
								kind: 'collection',
								id: 'samples',
								label: 'Samples',
								rowLabel: 'Sample',
								maxRows: 16,
								fields: [
									{ kind: 'parameter', id: 'point', label: 'Point', default: { Vec3: [0, 0, 1] } }
								]
							}
						]
					}
				]
			}
		],
		contributions: [
			{
				id: 'color',
				point: 'mapgyver.media',
				definition: {
					label: 'Package Color',
					node: 'settings',
					editor: 'editor',
					renderer: { kind: 'flatColor', parameter: 'look/rgba' }
				}
			},
			{
				id: 'without-editor',
				point: 'mapgyver.media',
				definition: {
					label: 'Color Without Editor',
					node: 'settings',
					renderer: { kind: 'flatColor', parameter: 'look/rgba' }
				}
			},
			{
				id: 'invalid',
				point: 'mapgyver.media',
				definition: {
					label: 'Invalid Color',
					node: 'settings',
					renderer: { kind: 'flatColor', parameter: 'look/other' }
				}
			}
		]
	})
);

process.env.MAPGYVER_TEST_BINARY ??= path.resolve(
	'target/debug',
	process.platform === 'win32' ? 'MapGyver.exe' : 'MapGyver'
);

async function testHost(profile, test, frontend = false) {
	await mkdir(profile, { recursive: true });
	const host = await openInitialScreenHeadless(profile, {
		frontend,
		environment: { MAPGYVER_AUTOMATION_DISABLE_DISPLAY_OUTPUTS: '1' }
	});
	let token;
	async function post(route, body = {}) {
		const response = await fetch(`${host.base}/api/ui/${route}`, {
			method: 'POST',
			headers: {
				'Content-Type': 'application/json',
				...(token && { Authorization: `Bearer ${token}` })
			},
			body: JSON.stringify(body),
			signal: AbortSignal.timeout(8000)
		});
		const result = await response.json();
		assert(response.ok, `${route}: ${JSON.stringify(result)}`);
		return result;
	}
	try {
		token = (await post('session')).token;
		await test(post, host.base);
	} finally {
		await host.close();
	}
}

function graph(post) {
	return post('snapshot', { scope: 'wholeGraph' }).then(({ nodes }) => nodes);
}
const manager = (nodes) => nodes.find((node) => node.node_type === 'mapgyver.media.manager');
const offers = (node) => node.creatable_user_items?.some((choice) => choice.node_type === type);
const child = (nodes, parent, decl) =>
	nodes.find((node) => parent.children?.includes(node.node_id) && node.decl_id === decl);

async function invoke(post, intent, success = true) {
	const result = await post('intent', intent);
	assert.equal(result.success, success, JSON.stringify(result));
	return result.result?.value;
}
function mediaEdit(post, payload, success) {
	return invoke(
		post,
		{ kind: 'invokeAppOperation', namespace: 'mapgyver.media', operation: 'edit', payload },
		success
	);
}
function create(post, parent, nodeType, label) {
	return invoke(post, {
		kind: 'createUserItem',
		parent: parent.node_id,
		node_type: nodeType,
		label
	});
}
async function inspect(post, reference) {
	return (await mediaEdit(post, { kind: 'InspectChannel', reference })).snapshot;
}

async function inspectOwned(post, owner, mediaId, label, rgba = fixtureColor) {
	const nodes = await graph(post);
	const parent = nodes.find((node) => node.uuid === owner);
	const media = nodes.find((node) => node.uuid === mediaId);
	assert(parent.children.includes(media.node_id), 'expected an owned Media node');
	assert.equal(media.meta.label, label);
	const settings = mediaExtensionSettings(nodes, media);
	assert.equal(settings.extension.type_id, packageId + ':settings');
	const channels = child(nodes, media, 'channels');
	const final = nodes.find(
		(node) => channels.children.includes(node.node_id) && node.meta.label === 'Final'
	);
	const reference = { media: mediaId, channel: final.uuid };
	assert.deepEqual((await inspect(post, reference)).definition.source, { kind: 'Extension', rgba });
}

async function createOwnedMedia(post, folder) {
	const createOwner = async (media_kind) =>
		(await mediaEdit(post, { kind: 'CreateMedia', media_kind, label: media_kind })).reference;
	const choice = { media_kind: 'Extension', media_type: type, label: 'Package Color' };
	const { reference: direct } = await mediaEdit(post, {
		kind: 'CreateMediaByType',
		media_type: type,
		folder,
		label: 'Automation'
	});
	await inspectOwned(post, folder, direct.media, 'Automation');

	const composition = await createOwner('Composition');
	const { page } = await mediaEdit(post, {
		kind: 'InspectCompositionEditor',
		query: { selected: composition.media, start: 0, count: 16 }
	});
	assert.deepEqual(
		page.media_types.find((option) => option.media_type === type),
		choice
	);
	const createChild = (media_type, success) =>
		mediaEdit(
			post,
			{
				kind: 'Composition',
				reference: composition,
				edit: {
					kind: 'CreateMediaByType',
					media_type,
					label: 'Owned Color',
					position: { x: 90, y: 120 }
				}
			},
			success
		);
	await createChild(type + '-missing', false);
	const {
		instances: [{ instance }]
	} = await createChild(type);
	await inspectOwned(post, composition.media, instance, 'Owned Color');

	const matrix = await createOwner('Matrix');
	const { page: grid } = await mediaEdit(post, {
		kind: 'InspectMatrixEditor',
		query: {
			selected: matrix.media,
			viewport: { row_start: 0, row_count: 3, axis_start: 0, axis_count: 3 }
		}
	});
	const { media_types, rows, columns } = grid.snapshot;
	assert.deepEqual(
		media_types.find((option) => option.media_type === type),
		choice
	);
	const createCell = () =>
		mediaEdit(post, {
			kind: 'Matrix',
			media: matrix.media,
			edit: {
				kind: 'CreateCellMediaByType',
				layer: rows[0].item.id.id,
				column: columns[0].id,
				media_type: type
			}
		});
	const cell = await createCell();
	await inspectOwned(post, cell.cell, cell.media, 'Package Color');
	await invoke(post, { kind: 'undo' });
	assert(!(await graph(post)).some((node) => node.uuid === cell.media));
	await invoke(post, { kind: 'redo' });
	await inspectOwned(post, cell.cell, cell.media, 'Package Color');

	const sequence = await createOwner('Sequence');
	let nodes = await graph(post);
	const timeline = child(
		nodes,
		nodes.find((node) => node.uuid === sequence.media),
		'timeline'
	);
	await create(post, timeline, 'mapgyver.sequence.media_layer', 'Extension Layer');
	nodes = await graph(post);
	const layer = nodes.find((node) => node.meta.label === 'Extension Layer');
	const block = await mediaEdit(post, {
		kind: 'CreateSequenceMedia',
		layer: layer.uuid,
		media_type: type,
		start_ms: 0
	});
	await inspectOwned(post, block.block, block.media, 'Package Color');
	return [
		[composition.media, instance, 'Owned Color'],
		[cell.cell, cell.media, 'Package Color'],
		[block.block, block.media, 'Package Color']
	];
}

async function verifyPackageEditors(post, page) {
	async function make(label, media_type = type) {
		const { reference } = await mediaEdit(post, { kind: 'CreateMediaByType', media_type, label });
		const nodes = await graph(post);
		const media = nodes.find((node) => node.uuid === reference.media);
		return { label, reference, settings: mediaExtensionSettings(nodes, media).uuid };
	}
	const a = await make('Editor A');
	const b = await make('Editor B');
	const none = await make('No Editor', type.replace(/:color$/, ':without-editor'));
	const medias = page.locator('[data-panel-id="media-manager"]');
	const row = (item) => medias.getByRole('treeitem', { name: item.label, exact: true });
	const editorButton = (item) => row(item).getByRole('button', { name: 'Open Color Editor' });
	const frame = page.frameLocator('iframe[title="Color Editor"]:visible');
	const selectMedias = () =>
		page
			.getByRole('tab')
			.filter({ hasText: /^Medias$/ })
			.click();
	async function open(item) {
		await selectMedias();
		await editorButton(item).click();
		await frame.getByText(item.settings, { exact: true }).waitFor();
	}

	await open(a);
	await frame.getByRole('button', { name: 'Change Color' }).click();
	const deadline = Date.now() + 7000;
	while (
		JSON.stringify((await inspect(post, a.reference)).definition.source.rgba) !==
		JSON.stringify(editedColor)
	) {
		assert(Date.now() < deadline, 'editor did not commit its typed edit');
		await delay(25);
	}
	assert.deepEqual((await inspect(post, b.reference)).definition.source.rgba, fixtureColor);
	await invoke(post, { kind: 'undo' });
	assert.deepEqual((await inspect(post, a.reference)).definition.source.rgba, fixtureColor);

	await open(b);
	const panels = 'iframe[title="Color Editor"]';
	assert.equal(await page.locator(panels).count(), 2);
	await open(a);
	assert.equal(await page.locator(panels).count(), 2, 'reopen should focus the existing editor');

	await selectMedias();
	await row(none).waitFor();
	assert.equal(
		await editorButton(none).count(),
		0,
		'a schema shared with an editor does not declare one'
	);
}

async function verifyEditorMenus(post, base) {
	const { chromium } = createRequire(import.meta.url)('playwright-core');
	const browser = await chromium.launch({ headless: true });
	try {
		const page = await browser.newPage({ viewport: { width: 1600, height: 1100 } });
		page.setDefaultTimeout(7000);
		const rejected = observeRejectedRequests(page, () => 'installed media menu');
		await page.goto(base);
		async function openEditor(name, editor = name) {
			await page
				.getByRole('tab')
				.filter({ hasText: /^Medias$/ })
				.click();
			const row = page
				.locator('[data-panel-id="media-manager"]')
				.getByRole('treeitem', { name, exact: true });
			await row.getByRole('button', { name: 'Open ' + editor, exact: true }).click();
		}
		async function choose(parentType) {
			const seen = new Set((await graph(post)).map((node) => node.uuid));
			await page.getByRole('menuitem', { name: 'Package Color', exact: true }).click();
			const deadline = Date.now() + 7000;
			for (;;) {
				const nodes = await graph(post);
				const media = nodes.find(
					(node) =>
						!seen.has(node.uuid) &&
						node.meta.label === 'Package Color' &&
						node.node_type === 'mapgyver.media'
				);
				if (media) {
					const parent = nodes.find((node) => node.children?.includes(media.node_id));
					assert.equal(parent.node_type, parentType);
					await inspectOwned(post, parent.uuid, media.uuid, 'Package Color');
					return;
				}
				assert(
					Date.now() < deadline,
					JSON.stringify({
						parentType,
						rejected,
						media: nodes
							.filter((node) => !seen.has(node.uuid) && node.node_type === 'mapgyver.media')
							.map((node) => node.meta.label)
					})
				);
				await delay(25);
			}
		}

		await openEditor('Composition');
		const canvas = page.locator('[data-panel-id="composition"]');
		await canvas.locator('.active-zone').waitFor();
		const zone = await canvas.locator('.active-zone').boundingBox();
		assert(zone);
		await canvas
			.locator('.source-drop-zone')
			.evaluate(
				(element, point) =>
					element.dispatchEvent(
						new MouseEvent('contextmenu', { bubbles: true, clientX: point.x, clientY: point.y })
					),
				{ x: zone.x + zone.width / 2, y: zone.y + zone.height / 2 }
			);
		await choose('mapgyver.media');

		await openEditor('Matrix');
		const grid = page.locator('[data-panel-id="matrix"]');
		await grid
			.getByRole('gridcell', { name: 'Layer 1 / Column 2', exact: true })
			.hover({ position: { x: 8, y: 8 } });
		await grid
			.getByRole('button', { name: 'Add Media to Layer 1 / Column 2', exact: true })
			.click();
		await choose('mapgyver.matrix.cell');

		await openEditor('Sequence', 'Sequence Editor');
		await page
			.locator('[data-panel-id="timeline"] [data-sequence-layer-row] .source-drop-zone')
			.first()
			.click({ button: 'right', position: { x: 200, y: 7 } });
		await choose('mapgyver.sequence.media_block');
		await verifyPackageEditors(post, page);
	} finally {
		await browser.close();
	}
}

const checkBrowser = process.argv.includes('--browser');
async function inspectStroke(post, settings, stroke, radius = 0.04) {
	const nodes = await graph(post);
	const owner = nodes.find((node) => node.uuid === settings);
	const strokes = child(nodes, owner, 'strokes');
	const entry = nodes.find((node) => node.uuid === stroke);
	assert(strokes.children.includes(entry.node_id));
	assert.equal(child(nodes, entry, 'radius').data.param.value.Float, radius);
	const samples = child(nodes, entry, 'samples');
	assert.deepEqual(
		samples.children.map(
			(id) =>
				child(
					nodes,
					nodes.find((node) => node.node_id === id),
					'point'
				).data.param.value.Vec3
		),
		strokePoints
	);
}

let reference, settingsUuid, strokeUuid;
await testHost(
	profile,
	async (post, base) => {
		const [panel] = await post('extension-panels');
		assert.equal(panel.id, packageId + ':editor');
		assert.deepEqual(panel.node_types, [packageId + ':settings']);
		const { editors } = await mediaEdit(post, { kind: 'InspectExtensionEditors' });
		assert.deepEqual(editors, [
			{
				extension_type: packageId + ':color',
				panel_id: panel.id,
				node_type: panel.node_types[0],
				label: panel.label,
				viewport: null
			}
		]);
		let nodes = await graph(post);
		assert(offers(manager(nodes)));
		assert(
			!manager(nodes).creatable_user_items.some((choice) => choice.node_type.endsWith(':invalid'))
		);
		await mediaEdit(
			post,
			{ kind: 'CreateMedia', media_kind: 'Extension', label: 'Invalid' },
			false
		);
		await create(post, manager(nodes), 'mapgyver.media.folder', 'Installed Media');
		nodes = await graph(post);
		const folder = nodes.find((node) => node.meta.label === 'Installed Media');
		assert(offers(folder));
		await create(post, folder, type, 'Editable Color');
		nodes = await graph(post);
		const media = nodes.find((node) => node.meta.label === 'Editable Color');
		const channels = child(nodes, media, 'channels');
		const final = nodes.find(
			(node) => channels.children.includes(node.node_id) && node.meta.label === 'Final'
		);
		reference = { media: media.uuid, channel: final.uuid };
		const settings = mediaExtensionSettings(nodes, media);
		assert.deepEqual(settings.extension, {
			type_id: `${packageId}:settings`,
			schema_version: 1,
			available: true
		});
		const look = child(nodes, settings, 'look');
		assert.equal(look.meta.can_be_disabled, false);
		const color = child(nodes, look, 'look/rgba');
		await invoke(post, { kind: 'removeNode', node: settings.node_id }, false);
		assert.deepEqual(color.data.param.value, { Color: fixtureColor });
		assert.deepEqual((await inspect(post, reference)).definition.source, {
			kind: 'Extension',
			rgba: fixtureColor
		});
		await invoke(post, {
			kind: 'setParam',
			node: color.node_id,
			value: { Color: editedColor },
			behaviour: 'Append'
		});
		assert.deepEqual((await inspect(post, reference)).definition.source.rgba, editedColor);
		await invoke(post, { kind: 'undo' });
		assert.deepEqual((await inspect(post, reference)).definition.source.rgba, fixtureColor);
		await invoke(post, { kind: 'redo' });
		assert.deepEqual((await inspect(post, reference)).definition.source.rgba, editedColor);
		settingsUuid = settings.uuid;
		const appended = await invoke(post, {
			kind: 'invokeAppOperation',
			namespace: 'golden.extensions',
			operation: 'append-record',
			payload: {
				target: settingsUuid,
				collection: 'strokes',
				record: {
					values: { radius: { Float: 0.04 } },
					collections: {
						samples: strokePoints.map((point) => ({ values: { point: { Vec3: point } } }))
					}
				}
			}
		});
		strokeUuid = appended.uuid;
		await inspectStroke(post, settingsUuid, strokeUuid);
		await invoke(post, { kind: 'undo' });
		assert(!(await graph(post)).some((node) => node.uuid === strokeUuid));
		await invoke(post, { kind: 'redo' });
		await inspectStroke(post, settingsUuid, strokeUuid);

		const existing = new Set((await graph(post)).map((node) => node.uuid));
		await invoke(post, {
			kind: 'duplicateNode',
			source: media.node_id,
			new_parent: folder.node_id
		});
		const duplicated = await graph(post);
		const copy = duplicated.find(
			(node) => node.node_type === 'mapgyver.media' && !existing.has(node.uuid)
		);
		const copySettings = mediaExtensionSettings(duplicated, copy);
		const copyStrokes = child(duplicated, copySettings, 'strokes');
		const copyStroke = duplicated.find((node) => copyStrokes.children.includes(node.node_id));
		assert.notEqual(copySettings.uuid, settingsUuid);
		assert.notEqual(copyStroke.uuid, strokeUuid);
		await inspectStroke(post, copySettings.uuid, copyStroke.uuid);
		await invoke(post, {
			kind: 'setParam',
			node: child(duplicated, copyStroke, 'radius').node_id,
			value: { Float: 0.08 },
			behaviour: 'Append'
		});
		await inspectStroke(post, copySettings.uuid, copyStroke.uuid, 0.08);
		await inspectStroke(post, settingsUuid, strokeUuid);

		const owned = await createOwnedMedia(post, folder.uuid);
		assert.equal((await post('project-save', { path: saved })).ok, true);
		assert.equal((await post('project-new')).ok, true);
		assert(offers(manager(await graph(post))));
		await post('project-load', { path: saved });
		assert.deepEqual((await inspect(post, reference)).definition.source.rgba, editedColor);
		for (const item of owned) await inspectOwned(post, ...item);
		await inspectStroke(post, settingsUuid, strokeUuid);
		if (checkBrowser) await verifyEditorMenus(post, base);
	},
	checkBrowser
);

await testHost(path.join(directory, 'missing'), async (post) => {
	await post('project-load', { path: saved });
	const nodes = await graph(post);
	assert(!offers(manager(nodes)));
	assert.deepEqual((await mediaEdit(post, { kind: 'InspectExtensionEditors' })).editors, []);
	const media = nodes.find((node) => node.uuid === reference.media);
	const settings = mediaExtensionSettings(nodes, media);
	assert.equal(settings.extension.available, false);
	await inspectStroke(post, settingsUuid, strokeUuid);
	assert.deepEqual(child(nodes, child(nodes, settings, 'look'), 'look/rgba').data.param.value, {
		Color: editedColor
	});
	assert.deepEqual((await inspect(post, reference)).definition.source, {
		kind: 'Extension',
		rgba: null
	});
});

console.log(
	'Installed media catalogs, ownership, typed edits, project reload, and missing package state passed'
);
