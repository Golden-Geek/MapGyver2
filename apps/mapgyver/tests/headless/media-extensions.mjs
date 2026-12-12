import assert from 'node:assert/strict';
import { mkdir, mkdtemp, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { openInitialScreenHeadless } from './initial-screen-host.mjs';

const directory = await mkdtemp(path.join(tmpdir(), 'mapgyver-media-extensions-'));
const profile = path.join(directory, 'installed');
const packageId = 'test.color';
const packageDirectory = path.join(profile, 'data', 'MapGyver', 'extensions', packageId);
const saved = path.join(directory, 'color.mapgyver');
const type = `mapgyver.media.extension:${packageId}:color`;
const fixtureColor = [0.25, 0.5, 0.75, 1];
const editedColor = [0.75, 0.25, 0.5, 1];

await mkdir(packageDirectory, { recursive: true });
await writeFile(
	path.join(packageDirectory, 'editor.html'),
	'<!doctype html><title>Color editor</title>'
);
await writeFile(
	path.join(packageDirectory, 'extension.json'),
	JSON.stringify({
		manifestVersion: 1,
		id: packageId,
		name: 'Color Fixture',
		version: '1.0.0',
		requires: { 'golden.extensions': 1, 'golden.extensions.panels': 1, 'mapgyver.media': 1 },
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

async function testHost(profile, test) {
	await mkdir(profile, { recursive: true });
	const host = await openInitialScreenHeadless(profile, {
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
		await test(post);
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

let reference;
await testHost(profile, async (post) => {
	const [panel] = await post('extension-panels');
	assert.equal(panel.id, packageId + ':editor');
	assert.deepEqual(panel.node_types, [packageId + ':settings']);
	let nodes = await graph(post);
	assert(offers(manager(nodes)));
	assert(
		!manager(nodes).creatable_user_items.some((choice) => choice.node_type.endsWith(':invalid'))
	);
	await mediaEdit(post, { kind: 'CreateMedia', media_kind: 'Extension', label: 'Invalid' }, false);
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
	const settings = child(nodes, media, 'extension_settings');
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
	assert.equal((await post('project-save', { path: saved })).ok, true);
	assert.equal((await post('project-new')).ok, true);
	assert(offers(manager(await graph(post))));
	await post('project-load', { path: saved });
	assert.deepEqual((await inspect(post, reference)).definition.source.rgba, editedColor);
});

await testHost(path.join(directory, 'missing'), async (post) => {
	await post('project-load', { path: saved });
	const nodes = await graph(post);
	assert(!offers(manager(nodes)));
	const media = nodes.find((node) => node.uuid === reference.media);
	const settings = child(nodes, media, 'extension_settings');
	assert.equal(settings.extension.available, false);
	assert.deepEqual(child(nodes, child(nodes, settings, 'look'), 'look/rgba').data.param.value, {
		Color: editedColor
	});
	assert.deepEqual((await inspect(post, reference)).definition.source, {
		kind: 'Extension',
		rgba: null
	});
});

console.log(
	'Installed media catalog, typed edits, project reload, and missing package state passed'
);
